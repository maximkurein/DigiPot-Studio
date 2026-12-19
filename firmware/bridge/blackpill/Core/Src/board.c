/* DigiPot Studio — USB bridge: Black Pill (STM32F411CEU6). HSI 16 MHz, no PLL.
 *   PA5 SPI1_SCK → SCK   PA7 SPI1_MOSI ↔ MOSI (SDI/SDO)   PA4 → CS   PA6 MISO (not wired)
 *   PC13 LED (active low)   USART1 PA9 TX / PA10 RX, 115200 8N1
 * The same pins as the Blue Pill board, so one cable fits both. */
#include "board.h"

const char BOARD_NAME[] = "blackpill-f411";
const uint32_t BOARD_HZ = 16000000u;

#define RCC_AHB1ENR REG(0x40023830)
#define RCC_APB2ENR REG(0x40023844)
#define GPIOA 0x40020000u
#define GPIOC 0x40020800u
#define MODER(p) REG((p) + 0x00)
#define OSPEEDR(p) REG((p) + 0x08)
#define PUPDR(p) REG((p) + 0x0C)
#define IDR(p) REG((p) + 0x10)
#define ODR(p) REG((p) + 0x14)
#define BSRR(p) REG((p) + 0x18)
#define AFRL(p) REG((p) + 0x20)
#define AFRH(p) REG((p) + 0x24)
#define U1_SR REG(0x40011000)
#define U1_DR REG(0x40011004)
#define U1_BRR REG(0x40011008)
#define U1_CR1 REG(0x4001100C)
#define S1_CR1 REG(0x40013000)
#define S1_SR REG(0x40013008)
#define S1_DR REG(0x4001300C)

#define F_PCLK2 16000000u

static void pin_mode(uint32_t port, unsigned pin, unsigned mode) {
  MODER(port) = (MODER(port) & ~(3u << (2 * pin))) | (mode << (2 * pin));
}
static void pin_pull(uint32_t port, unsigned pin, unsigned pull) {
  PUPDR(port) = (PUPDR(port) & ~(3u << (2 * pin))) | (pull << (2 * pin));
}
static void pin_af(uint32_t port, unsigned pin, unsigned af) {
  if (pin < 8)
    AFRL(port) = (AFRL(port) & ~(0xFu << (4 * pin))) | (af << (4 * pin));
  else
    AFRH(port) = (AFRH(port) & ~(0xFu << (4 * (pin - 8)))) | (af << (4 * (pin - 8)));
  OSPEEDR(port) |= 3u << (2 * pin);
  pin_mode(port, pin, 2);
}
static void pin_write(uint32_t port, unsigned pin, int high) { BSRR(port) = high ? (1u << pin) : (1u << (pin + 16)); }

void board_init(void) {
  RCC_AHB1ENR |= (1u << 0) | (1u << 2); /* GPIOA, GPIOC */
  RCC_APB2ENR |= (1u << 4) | (1u << 12); /* USART1, SPI1 */
  (void)RCC_APB2ENR;

  pin_write(GPIOA, 4, 1); /* CS idle high before it becomes an output */
  pin_mode(GPIOA, 4, 1);
  pin_write(GPIOC, 13, 1);
  pin_mode(GPIOC, 13, 1);

  pin_af(GPIOA, 9, 7);
  pin_af(GPIOA, 10, 7);
  pin_pull(GPIOA, 10, 1); /* RX pull-up */
  U1_BRR = (F_PCLK2 + 115200 / 2) / 115200;
  U1_CR1 = (1u << 13) | (1u << 3) | (1u << 2); /* UE, TE, RE */

  pin_af(GPIOA, 5, 5);
  pin_af(GPIOA, 6, 5);
  pin_af(GPIOA, 7, 5);
  S1_CR1 = (1u << 2) | (1u << 9) | (1u << 8); /* MSTR, SSM, SSI */
}

uint32_t board_spi_config(uint32_t hz, unsigned mode) {
  unsigned br = 0; /* f = PCLK2 / 2^(br+1): 8 MHz … 62.5 kHz */
  while (br < 7 && (F_PCLK2 >> (br + 1)) > hz) br++;
  S1_CR1 &= ~(1u << 6);
  S1_CR1 = (S1_CR1 & ~((7u << 3) | 3u)) | (br << 3) | (mode & 3u); /* BR, CPOL, CPHA */
  S1_CR1 |= 1u << 6;
  return F_PCLK2 >> (br + 1);
}

uint8_t board_spi_byte(uint8_t b) {
  while (!(S1_SR & (1u << 1))) {
  }
  *(volatile uint8_t *)&S1_DR = b;
  while (!(S1_SR & (1u << 0))) {
  }
  return *(volatile uint8_t *)&S1_DR;
}

void board_spi_wait_idle(void) {
  while (S1_SR & (1u << 7)) {
  }
}

void board_cs(int high) { pin_write(GPIOA, 4, high); }
void board_led_toggle(void) { ODR(GPIOC) ^= 1u << 13; }

void board_bb_begin(void) {
  S1_CR1 &= ~(1u << 6); /* SPE off: the pins are ours */
  pin_write(GPIOA, 5, 0);
  pin_mode(GPIOA, 5, 1);
  pin_mode(GPIOA, 7, 1);
}
void board_bb_end(void) {
  pin_pull(GPIOA, 7, 0);
  pin_mode(GPIOA, 5, 2);
  pin_mode(GPIOA, 7, 2);
  S1_CR1 |= 1u << 6;
}
void board_bb_sck(int high) { pin_write(GPIOA, 5, high); }
void board_bb_mosi(int high) { pin_write(GPIOA, 7, high); }
void board_bb_release(void) {
  pin_pull(GPIOA, 7, 1);
  pin_mode(GPIOA, 7, 0);
}
int board_bb_read(void) { return (IDR(GPIOA) >> 7) & 1u; }

void board_uart_putc(char c) {
  while (!(U1_SR & (1u << 7))) {
  }
  U1_DR = (uint8_t)c;
}

int board_uart_poll(char *c) {
  uint32_t sr = U1_SR;
  if (sr & (1u << 3)) { /* ORE: reading SR then DR clears it */
    (void)U1_DR;
    return -1;
  }
  if (!(sr & (1u << 5))) return 0;
  *c = (char)U1_DR;
  return 1;
}
