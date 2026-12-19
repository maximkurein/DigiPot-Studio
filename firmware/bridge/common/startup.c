/* DigiPot Studio — USB bridge, any Cortex-M3/M4 STM32: vector table and reset handler.
 * Only the reset entry and the fault vectors are used; every interrupt
 * stays off (the main loop polls USART1 and SPI1). */
#include <stdint.h>

extern uint32_t _estack, _sidata, _sdata, _edata, _sbss, _ebss;
int main(void);

/* Last fault for SWD (Pill Studio reads it by symbol): vector number, PC. */
volatile uint32_t g_fault[2] __attribute__((section(".noinit")));

static void fault(uint32_t n) {
  g_fault[0] = n;
  for (;;) {
  }
}
void NMI_Handler(void) { fault(2); }
void HardFault_Handler(void) { fault(3); }
/* MemManage/BusFault/UsageFault exist on M3 and M4 alike. */
void MemManage_Handler(void) { fault(4); }
void BusFault_Handler(void) { fault(5); }
void UsageFault_Handler(void) { fault(6); }
void Default_Handler(void) { fault(0xFF); }

void Reset_Handler(void) {
  uint32_t *s = &_sidata, *d = &_sdata;
  while (d < &_edata) *d++ = *s++;
  for (d = &_sbss; d < &_ebss;) *d++ = 0;
#if defined(__ARM_FP)
  /* FPU on: the board builds with -mfloat-abi=hard (Cortex-M4F) */
  *(volatile uint32_t *)0xE000ED88 |= (0xFu << 20);
#endif
  main();
  for (;;) {
  }
}

__attribute__((section(".isr_vector"), used)) void (*const g_vectors[16])(void) = {
    (void (*)(void))(&_estack),
    Reset_Handler,
    NMI_Handler,
    HardFault_Handler,
    MemManage_Handler,
    BusFault_Handler,
    UsageFault_Handler,
    0, 0, 0, 0,
    Default_Handler, /* SVCall */
    Default_Handler, /* DebugMon */
    0,
    Default_Handler, /* PendSV */
    Default_Handler, /* SysTick */
};
