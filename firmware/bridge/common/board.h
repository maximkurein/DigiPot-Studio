/* DigiPot Studio — USB bridge: what a board must provide.
 *
 * bridge.c (protocol BRIDGE 2, main loop) is the same on every board; each board
 * folder (blackpill/, bluepill/, …) has Core/Src/board.c with these functions.
 * To add a board, see ../README.md. */
#ifndef DIGIPOT_BRIDGE_BOARD_H
#define DIGIPOT_BRIDGE_BOARD_H

#include <stdint.h>

/* Short name in the reply to «?»: "BRIDGE 2 <BOARD_NAME> spi,spi3,timing". */
extern const char BOARD_NAME[];
/* Core clock, Hz: the DWT cycle counter turns into microseconds with it. */
extern const uint32_t BOARD_HZ;

/* Clocks, USART 115200 8N1, SPI master mode 0, MSB first, 1 MHz, CS high, LED off. */
void board_init(void);

/* SPI clock no faster than hz, mode 0–3; returns the clock actually set. */
uint32_t board_spi_config(uint32_t hz, unsigned mode);
uint8_t board_spi_byte(uint8_t b);
void board_spi_wait_idle(void);
void board_cs(int high);
void board_led_toggle(void);

/* 3-wire read (MCP41X1: one SDI/SDO pin, on the click it is wired to MOSI):
 * SCK and MOSI become GPIO for a bit-banged frame, then go back to the SPI. */
void board_bb_begin(void); /* SCK low, MOSI output */
void board_bb_end(void);   /* back to SPI alternate function */
void board_bb_sck(int high);
void board_bb_mosi(int high);
void board_bb_release(void); /* MOSI input with pull-up: the chip drives it now */
int board_bb_read(void);

void board_uart_putc(char c);
/* 1 and *c set: a byte; 0: nothing; -1: overrun (byte lost). */
int board_uart_poll(char *c);

#define REG(a) (*(volatile uint32_t *)(a))

/* DWT cycle counter: the same on Cortex-M3 and M4. */
static inline void dwt_init(void) {
  REG(0xE000EDFC) |= 1u << 24; /* DEMCR.TRCENA */
  REG(0xE0001004) = 0;         /* CYCCNT */
  REG(0xE0001000) |= 1u;       /* CYCCNTENA */
}
static inline uint32_t dwt_cycles(void) { return REG(0xE0001004); }
static inline void delay_us(uint32_t us) {
  uint32_t t0 = dwt_cycles(), n = us * (BOARD_HZ / 1000000u);
  while (dwt_cycles() - t0 < n) {
  }
}

#endif
