/*
  DigiPot Studio — USB bridge for the MCP4161 (DIGI POT click), common to every board
  ----------------------------------------------------------------------------------
  Text protocol BRIDGE 2 over USART 115200 8N1 (a 3.3 V USB-UART adapter): the same
  commands the studio's SerialBridge sends. Bare metal, no HAL, no interrupts.
  Everything board-specific is in <board>/Core/Src/board.c behind common/board.h;
  wiring is in <board>/wiring.json (DigiPot Studio and Pill Studio draw it).

  !!! SPI levels equal the chip's VDD: power the click from the bridge's 3.3 V.
  !!! One SPI master only: if the click sits in a MikroE board, stop its program.

  Protocol (one command per line, replies end with \n, '#' starts a comment):
     ?                  -> BRIDGE 2 <board> spi,spi3,timing
     CFG <hz> <mode>    -> OK                SPI clock (rounded down) and mode 0-3
     S <hex>            -> OK <hex>          SPI full duplex, CS low for the whole frame
     T <hex> <bits>     -> OK <hex>          3-wire read, bit-banged mode 0 at ~100 kHz: drive
                                             <bits> bits on MOSI, release MOSI (pull-up) right
                                             after the rising edge of the last one, sample the rest.
                                             MCP41X1 has one SDI/SDO pin, the click wires it to MOSI.
     U                  -> OK <us>           duration of the last S or T frame, CS low -> high
     IW, IR, P, G       -> ERR unsupported   (no I2C and no named pins on this board)
*/
#include <stdlib.h>
#include <string.h>
#include "board.h"

/* Half period of the bit-banged read, µs: 5 → ~100 kHz (≤ 250 kHz without an
 * external pull-up, MCP4161 DS22059B Table 6-1). */
#define SPI3_HALF_US 5u

/* Seen over SWD in Pill Studio (symbol g_bridge). */
struct bridge_stats {
  uint32_t frames;    /* S frames */
  uint32_t reads3;    /* T frames */
  uint32_t last_us;   /* last frame on the bridge, µs */
  uint32_t commands;  /* lines handled */
  uint32_t bad;       /* unknown or malformed commands */
  uint32_t overruns;  /* USART overruns */
  uint32_t spi_hz;
  uint32_t spi_mode;
};
volatile struct bridge_stats g_bridge;

static uint8_t buf[128];

static void puts_(const char *s) {
  while (*s) board_uart_putc(*s++);
}
static void reply(const char *s) {
  puts_(s);
  board_uart_putc('\n');
}

static int hexval(char c) {
  if (c >= '0' && c <= '9') return c - '0';
  if (c >= 'a' && c <= 'f') return c - 'a' + 10;
  if (c >= 'A' && c <= 'F') return c - 'A' + 10;
  return -1;
}

/* "81 00 00" or "810000" → bytes; count or -1. */
static int parse_hex(const char *s, uint8_t *out, int maxn) {
  int n = 0, hi = -1;
  for (; *s; ++s) {
    if (*s == ' ') continue;
    int v = hexval(*s);
    if (v < 0) return -1;
    if (hi < 0) {
      hi = v;
    } else {
      if (n >= maxn) return -1;
      out[n++] = (uint8_t)((hi << 4) | v);
      hi = -1;
    }
  }
  return hi < 0 ? n : -1;
}

static void reply_hex(const uint8_t *b, int n) {
  static const char H[] = "0123456789ABCDEF";
  puts_("OK ");
  for (int i = 0; i < n; ++i) {
    board_uart_putc(H[b[i] >> 4]);
    board_uart_putc(H[b[i] & 15]);
  }
  board_uart_putc('\n');
}

static void reply_u32(uint32_t v) {
  char t[12];
  int i = 11;
  t[i] = 0;
  do {
    t[--i] = (char)('0' + v % 10);
    v /= 10;
  } while (v && i > 0);
  puts_("OK ");
  reply(t + i);
}

static uint32_t elapsed_us(uint32_t t0) { return (dwt_cycles() - t0) / (BOARD_HZ / 1000000u); }

static void spi_frame(uint8_t *b, int n) {
  board_cs(0);
  delay_us(1);
  for (int i = 0; i < n; ++i) b[i] = board_spi_byte(b[i]);
  board_spi_wait_idle();
  delay_us(1);
  board_cs(1);
}

/* 3-wire read (mode 0): drive `drive` bits, then listen on the same line. */
static void spi3(uint8_t *b, int n, int drive) {
  board_bb_begin();
  board_cs(0);
  delay_us(SPI3_HALF_US);
  int bit = 0;
  for (int i = 0; i < n; ++i) {
    uint8_t in = 0;
    for (int k = 7; k >= 0; --k, ++bit) {
      if (bit < drive) board_bb_mosi((b[i] >> k) & 1);
      delay_us(SPI3_HALF_US);
      board_bb_sck(1); /* chip latches SDI / SDO is valid on the rising edge */
      in = (uint8_t)((in << 1) | (board_bb_read() ? 1 : 0));
      if (bit == drive - 1) board_bb_release(); /* before the chip drives the line */
      delay_us(SPI3_HALF_US);
      board_bb_sck(0);
    }
    b[i] = in;
  }
  delay_us(SPI3_HALF_US);
  board_cs(1);
  board_bb_end();
}

static void handle(char *l) {
  while (*l == ' ') ++l;
  if (l[0] == 0 || l[0] == '#') return;
  g_bridge.commands++;
  if (l[0] == '?') {
    puts_("BRIDGE 2 ");
    puts_(BOARD_NAME);
    reply(" spi,spi3,timing");
  } else if (!strncmp(l, "CFG ", 4)) {
    char *p;
    unsigned long hz = strtoul(l + 4, &p, 10);
    long mode = strtol(p, NULL, 10);
    if (hz < 1000ul || hz > 50000000ul || mode < 0 || mode > 3) {
      g_bridge.bad++;
      return reply("ERR range");
    }
    g_bridge.spi_hz = board_spi_config((uint32_t)hz, (unsigned)mode);
    g_bridge.spi_mode = (uint32_t)mode;
    reply("OK");
  } else if (l[0] == 'S' && l[1] == ' ') {
    int n = parse_hex(l + 2, buf, sizeof(buf));
    if (n <= 0) {
      g_bridge.bad++;
      return reply("ERR hex");
    }
    uint32_t t0 = dwt_cycles();
    spi_frame(buf, n);
    g_bridge.last_us = elapsed_us(t0);
    g_bridge.frames++;
    board_led_toggle();
    reply_hex(buf, n);
  } else if (l[0] == 'T' && l[1] == ' ') {
    char *sp = strrchr(l + 2, ' ');
    if (!sp) {
      g_bridge.bad++;
      return reply("ERR args");
    }
    *sp = 0;
    int drive = atoi(sp + 1);
    int n = parse_hex(l + 2, buf, sizeof(buf));
    if (n <= 0 || drive < 0 || drive > n * 8) {
      g_bridge.bad++;
      return reply("ERR hex");
    }
    uint32_t t0 = dwt_cycles();
    spi3(buf, n, drive);
    g_bridge.last_us = elapsed_us(t0);
    g_bridge.reads3++;
    board_led_toggle();
    reply_hex(buf, n);
  } else if (l[0] == 'U' && l[1] == 0) {
    reply_u32(g_bridge.last_us);
  } else if (!strncmp(l, "IW ", 3) || !strncmp(l, "IR ", 3) || (l[0] == 'P' && l[1] == ' ') || (l[0] == 'G' && l[1] == ' ')) {
    reply("ERR unsupported");
  } else {
    g_bridge.bad++;
    reply("ERR unknown");
  }
}

int main(void) {
  dwt_init();
  board_init();
  g_bridge.spi_hz = board_spi_config(1000000u, 0);
  static char line[300];
  unsigned len = 0;
  for (;;) {
    char c;
    int got = board_uart_poll(&c);
    if (got < 0) {
      g_bridge.overruns++;
      len = 0;
      continue;
    }
    if (!got || c == '\r') continue;
    if (c == '\n') {
      line[len] = 0;
      handle(line);
      len = 0;
    } else if (len < sizeof(line) - 1) {
      line[len++] = c;
    }
  }
}
