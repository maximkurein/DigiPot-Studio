# DigiPot Studio — USB bridge: build rules shared by every board.
# A board Makefile sets BOARD_MCU, LDSCRIPT and OCD_CFG, then includes this file.
#   make            build/pll_bridge.elf, .bin, .hex
#   make flash      ST-Link + OpenOCD: program, verify, reset
#   make probe      ST-Link sees the chip
#   make clean
TARGET  := digipot_bridge
BUILD   := build
COMMON  := ../common
PREFIX  ?= arm-none-eabi-
CC      := $(PREFIX)gcc
OBJCOPY := $(PREFIX)objcopy
SIZE    := $(PREFIX)size
OPENOCD ?= openocd

CFLAGS  := $(BOARD_MCU) -Os -g3 -std=c11 -Wall -Wextra -ffunction-sections -fdata-sections -ffreestanding -I$(COMMON)
LDFLAGS := $(BOARD_MCU) -T $(LDSCRIPT) -nostartfiles --specs=nano.specs -Wl,--gc-sections -Wl,-Map=$(BUILD)/$(TARGET).map

OBJ := $(BUILD)/board.o $(BUILD)/bridge.o $(BUILD)/startup.o

all: $(BUILD)/$(TARGET).elf $(BUILD)/$(TARGET).bin $(BUILD)/$(TARGET).hex
	@$(SIZE) $(BUILD)/$(TARGET).elf

$(BUILD)/board.o: Core/Src/board.c $(COMMON)/board.h
	@mkdir -p $(BUILD)
	$(CC) $(CFLAGS) -c $< -o $@

$(BUILD)/%.o: $(COMMON)/%.c $(COMMON)/board.h
	@mkdir -p $(BUILD)
	$(CC) $(CFLAGS) -c $< -o $@

$(BUILD)/$(TARGET).elf: $(OBJ) $(LDSCRIPT)
	$(CC) $(OBJ) $(LDFLAGS) -o $@

$(BUILD)/%.bin: $(BUILD)/%.elf
	$(OBJCOPY) -O binary $< $@

$(BUILD)/%.hex: $(BUILD)/%.elf
	$(OBJCOPY) -O ihex $< $@

flash: all
	$(OPENOCD) $(OCD_CFG) -c "program $(BUILD)/$(TARGET).elf verify reset exit"

probe:
	$(OPENOCD) $(OCD_CFG) -c "init; dap info; exit"

clean:
	rm -rf $(BUILD)

.PHONY: all flash probe clean
