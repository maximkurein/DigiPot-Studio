# DigiPot Studio — USB bridge on the Blue Pill (STM32F103C8T6, Cortex-M3).
# Rules: ../common/common.mk. CPUTAPID 0 lets OpenOCD accept CS32F103/APM32 clones too.
BOARD_MCU := -mcpu=cortex-m3 -mthumb -mfloat-abi=soft
LDSCRIPT  := STM32F103C8TX_FLASH.ld
OCD_CFG   ?= -f interface/stlink.cfg -c "transport select hla_swd" -c "set CPUTAPID 0" -f target/stm32f1x.cfg
include ../common/common.mk
