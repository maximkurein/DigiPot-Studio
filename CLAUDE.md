# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

DigiPot Studio: a desktop (Tauri 2, macOS + Windows; plus a native egui UI) and web app for controlling and studying the Microchip **MCP4161** (8-битный цифровой потенциометр с EEPROM и SPI) and its **DIGI POT click (MIKROE-923)** evaluation board. All engineering logic is Rust (`crates/digipot-core`); there are two UIs with the same screens: React 19 + Tailwind 4 (`src/`, Tauri and web) and egui/eframe (`crates/digipot-egui`). UI language: Russian; register/field names stay in English as in the datasheet.

## Commands

```bash
npm ci                         # first time
npm run app                    # desktop app, hot reload (Tauri dev; Vite on :1420)
make dev                       # web dev: digipot-server :7878 + Vite :1420 (Vite proxies /api)
npm run web                    # build UI, run release digipot-server on http://127.0.0.1:7878
make egui                      # native egui UI (cargo run --release -p digipot-egui)
make egui-shots                # screenshot every egui screen into target/egui-shots/

cargo test -p digipot-core         # model tests (registers, bus framing, model, simulator, RPC)
cargo test -p digipot-egui         # egui: formatting, engine thread, job coalescing
npm run build                  # tsc --noEmit + vite build
make check                     # version status + build + core and egui tests + cargo check
cargo run -p digipot-core --example probe   # CLI sanity probe of the model

python3 build_macos.py [--universal] [--with-server]   # .app + .dmg → release/vX.Y.Z/
python3 build_macos.py --egui [--universal]            # egui .app + .dmg (no Node), bundle id com.digipotstudio.egui
.\build_windows.ps1 [-Bundles nsis|msi] [-WithServer]  # NSIS/MSI → release\vX.Y.Z\
```

## Versioning and releases

- Single source of truth: `config/version.json` (`app_info.version`, `release_date`, `last_updated`). Never edit versions by hand. Use `python3 tools/update_version.py status | bump patch|minor|major | sync [X.Y.Z]`. It updates `Cargo.toml` (`[workspace.package]`), `Cargo.lock`, `package.json`, `package-lock.json`, `src-tauri/tauri.conf.json`, the README heading, `.github/ISSUE_TEMPLATE/bug.yml` and `crates/digipot-core/src/about.rs`.
- `config/version.json` also carries the project identity (`name`, `author` = Kurein M N, `license`, `repository`, `mirror`). The sync script writes it into `about.rs`, which `get_meta` returns as `meta.app` and the About screen (`src/views/AboutView.tsx`) displays. Repos: GitHub <https://github.com/maximkurein/DigiPot-Studio>, Forgejo mirror <http://100.64.0.12:3000/mxm/DigiPot-Studio>.
- `CHANGELOG.md` is hand-written (Keep a Changelog): `## [X.Y.Z] - YYYY-MM-DD`.
- Commit subjects: user-facing description, then `; bump to X.Y.Z` when the version changes.
- Build scripts refuse to build if `status` reports drift. Tag `vX.Y.Z` triggers `.github/workflows/release.yml` (tauri-action, draft release).

## Architecture

**One RPC for all runtimes.** `digipot_core::Engine::handle(cmd, args) -> Result<Value>` (`crates/digipot-core/src/api.rs`) is the whole backend API. Tauri exposes it as the `rpc` command (`src-tauri/src/lib.rs`), `digipot-server` as `POST /api/rpc` → `{ok, data|error}`. The frontend calls `rpc()` from `src/lib/api.ts`, which picks the transport. The egui UI calls `Engine::handle` directly from its engine thread. Add features by adding an RPC command in `api.rs`, mirroring its types in `src/lib/types.ts`, and adding it to both UIs.

**digipot-core modules**
- `regs.rs` — `REGS` (address, name, reset) and `FIELDS` (exact bit positions from the datasheet, access rw/ro/sticky/fixed, defaults, RU title/description, options, owning block, unit, signed), `defaults()` (datasheet power-on) vs `starter()` (working initial config), `write_order()`, optional `COMMIT_REG` for double-buffered chips.
- `bus.rs` — MCP4161 command format (`Cmd`: write/read 16-bit, inc/dec 8-bit), `parse()` for continuous commands, `Frame::Spi3` 3-wire read (MISO is NC on the click; SDI/SDO shares MOSI), CMDERR in `parse_read()`.
- `model.rs` — `Settings` (board-level parameters), `calc()` typed results, `derive()` → `{metrics, issues}` (RU messages, `block` key for UI).
- `sim.rs` — `VirtualChip`: POR loads NV wiper, EEPROM write cycle with EEWA, inc/dec limits, CMDERR rules, SDI/SDO contention on full-duplex reads, `meter()` with a per-part RAB deviation.
- `transport.rs` — `Link` trait (sim, `SerialBridge` text protocol `BRIDGE`), port listing, USB scan with vendor hints, `PINS`.
- `api.rs` — `Engine`: auto-apply writes only volatile WIPER0/TCON; EEPROM only via `nv_write {confirm: true}` (waits tWC); `step`, `goto`, `power_cycle` (sim), `curve`; bus log; snapshot; `LinkStats` (frames, errors, per-frame time measured on the PC — includes driver/USB/bridge, never presented as a chip measurement), `reset_stats`.
- `diag.rs` — `selftest`: nine scenarios through `Engine::handle` on a private `Engine` + `VirtualChip` (never the active link — a test guards it); `report()`: Markdown snapshot for an AI assistant (`diag_report`). The UI only copies it; nothing is sent or executed automatically.
- `scope.rs` — `Recorder`: samples from what the engine already knows (no frames), marks from the bus log, triggers, sessions as JSONL in slots A/B, `compare`, CSV of an interval (`scope_*` RPCs, `State.scope`).
- `lab.rs` — experiments: `trial` on a private `Engine` + `VirtualChip` (never the active link), `advise` (basis, risk, effect, check, rollback, optional model-settings patch), `try_advice` (before/after on the virtual chip), history in `digipot-lab.json` next to the config (`lab_*` RPCs). `lab_apply` changes model settings only and logs the rollback; it never writes EEPROM or the bus.
- `ai.rs` — optional local model (Ollama `/api/generate`), loopback URLs only, std TcpStream; Tauri `ai_ask`, server `POST /api/ai`, egui background thread. Sent only on an explicit button; the answer is text, never executed; no keys stored.
- `firmware/bridge/` — USB bridge firmware, C without HAL or Arduino: `common/` (protocol BRIDGE 2, `board.h` API, startup, make rules) and one folder per board (`blackpill/`, `bluepill/`: `Core/Src/board.c`, Makefile, linker script, `wiring.json`). Same pins on both. A new board is a new folder (`firmware/bridge/README.md`); add it to `BRIDGE` in `src-tauri/src/code.rs` and `BOARDS` in `crates/digipot-egui/src/wiring_data.rs` for the bundled copies.
- `src-tauri/src/code.rs` — «Правка кода» (Tauri `code` command, desktop only): bridge files, outside editors, `make` / `make flash` (OpenOCD) jobs, «?» check, `open_pill` (Pill Studio `--project`). `src/components/BridgeWiring.tsx` and `crates/digipot-egui/src/views/wiring.rs` draw `wiring.json` with the same no-crossing layout as PLL Studio and Pill Studio.
- `bridge_timing` RPC — reads STATUS N times and asks the bridge (`U`, BRIDGE 2 cap `timing`) for its own CS-low→high frame time, to split SPI time from USB/driver time.

**Plan and hardware checks** — `ROADMAP.md` (stages with acceptance criteria; keep "verified on PC / simulator / board" apart), `HARDWARE_TEST.md` (bench procedure), project skill `.agents/skills/digipot-studio/` with `scripts/verify.sh` (copy in `~/Project/AI/skills/digipot-studio`, keep in sync).

**Native UI (`crates/digipot-egui`)** — eframe 0.33 / egui_plot 0.34 (newest line that builds on Rust 1.88+). The `Engine` lives on its own thread (`worker.rs`): the UI sends `Job`s over a channel and once per frame takes the published typed `State`, new log entries and replies; repeated `set_field` for one field are coalesced. Views queue `Act`s; mutations still go through `Engine::handle`, so the same rules apply. File dialogs stay on the UI thread (macOS). Same screens and texts as the web UI (`content.rs` mirrors `blocks.ts`/`board.ts`/`lessons.ts` — keep in sync). Same config file as Tauri. `DIGIPOT_SHOTS=<dir>` (or `make egui-shots`) walks every view and saves BMP screenshots for visual checks. Walkthrough with code examples: `EGUI.md`.

**Frontend** — `src/lib/store.ts` (zustand): `snap` (full snapshot after every mutating RPC), `status` (polled every 350 ms), log, view routing. `src/components/fields.tsx` renders any register field from metadata. Views live in `src/views/*View.tsx`; the overview diagram is drawn from `src/lib/blocks.ts`, whose ids match `FieldDef.block`. Board facts live in `src/lib/board.ts`, lessons in `src/lib/lessons.ts`. Charts are the in-house `components/Plot.tsx` (SVG, log axes, dual y, hover).

## Conventions

- UI strings and model messages are Russian. Datasheet names stay English.
- Register bit positions come only from the datasheet — never guess; `regs.rs` tests guard overlaps, defaults and field round-trips.
- Keep physics in Rust; both UIs only format and plot. Do not duplicate model math in TS beyond trivial display formulas.
- `tsconfig` is strict with `noUnusedLocals/Parameters`; `npm run build` must pass.
- lucide-react 1.x has no brand icons (e.g. no `Github`).
- Hardware safety notes (SPI levels = chip VDD, one SPI master — stop a MikroE host board, A/W/B within 0…VDD and ≤ 2.5 mA) must stay in docs/UI.
- Never let auto-apply or UI sliders write EEPROM: each write costs one of ~1M cycles.
