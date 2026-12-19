# USB-мост DigiPot Studio: платы

Мост принимает текстовые команды DigiPot Studio (протокол `BRIDGE 2`) по USB-UART и ведёт
SPI кристалла MCP4161 на плате DIGI POT click, включая 3-проводное чтение по линии SDI/SDO.
Протокол один на все платы, отличаются только низкоуровневые функции. Arduino не нужен.

| Папка | Плата | Кристалл | SCK макс. |
|---|---|---|---|
| `blackpill/` | Black Pill | STM32F411CEU6, HSI 16 МГц | 8 МГц |
| `bluepill/` | Blue Pill | STM32F103C8T6, HSI 8 МГц (клоны CS32/APM32 тоже) | 4 МГц |

Выводы у обеих одинаковые (PA5 SCK, PA7 MOSI = SDI/SDO, PA4 CS, USART1 PA9/PA10, LED PC13),
так что жгут подходит к любой. Студия сама просит 4 МГц (`CFG`), чтение идёт программно ~100 кГц.

```
common/bridge.c    протокол BRIDGE 2 (?, CFG, S, T, U), счётчики g_bridge, главный цикл
common/board.h     что должна дать плата: SPI, CS, 3-проводное чтение, USART; DWT для мкс
common/startup.c   таблица векторов, Reset_Handler, g_fault (Cortex-M3/M4)
common/common.mk   правила make: all, flash, probe, clean
<плата>/Core/Src/board.c   регистры этой платы
<плата>/Makefile           -mcpu, линкер-скрипт, цели OpenOCD; include ../common/common.mk
<плата>/*.ld               линкер-скрипт (по нему Pill Studio узнаёт плату)
<плата>/wiring.json        разъёмы платы и провода к click, USB-UART, ST-Link
```

В DigiPot Studio плата выбирается на экране «Правка кода» (настройки или переключатель над
схемой соединения); сборка, прошивка, «Открыть в Pill Studio» и схема идут по выбранной.

## Новая плата

1. Скопируйте папку похожей платы: `cp -r bluepill myboard`.
2. В `Core/Src/board.c` перепишите функции из `common/board.h` под регистры кристалла, задайте
   `BOARD_NAME` (виден в ответе на `?`) и `BOARD_HZ` (частота ядра для счётчика DWT).
3. В `Makefile` — `BOARD_MCU`, `LDSCRIPT`, `OCD_CFG`.
4. Линкер-скрипт кристалла. Для Pill Studio нужны папка `Core/` и скрипт с известным ей именем
   (`STM32F103C8TX_FLASH.ld`, `STM32F411CEUX_FLASH.ld`), иначе проект откроется как «Только SWD».
5. `wiring.json`: в `mcu` — `id`, `short`, `name`, `chip`, `usb`, `color`, `spi_max`, разъёмы
   `left`, `right`, `swd` сверху вниз как на плате; в `wires` — вывод, плата (`click`, `uart`,
   `stlink`) и контакт.
6. `make` в папке платы. Студия из репозитория найдёт плату сама (папка с `Makefile` и
   `wiring.json`); в собранное приложение без репозитория её добавляют в список `BRIDGE` в
   `crates/digipot-core/src/code.rs`.

Ядро не Cortex-M3/M4 — свой `startup.c` и правило для него в `Makefile`; DWT заменить своим таймером.
