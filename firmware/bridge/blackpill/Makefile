# DigiPot Studio — USB bridge on the Black Pill (STM32F411CEU6, Cortex-M4F).
# Rules: ../common/common.mk.
BOARD_MCU := -mcpu=cortex-m4 -mthumb -mfpu=fpv4-sp-d16 -mfloat-abi=hard
LDSCRIPT  := STM32F411CEUX_FLASH.ld
OCD_CFG   ?= -f interface/stlink.cfg -f target/stm32f4x.cfg
include ../common/common.mk
