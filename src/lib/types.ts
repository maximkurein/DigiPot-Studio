// Mirrors of the Rust types serialized by digipot-core (api.rs / regs.rs / model.rs).
// Keep in sync when adding RPC commands or snapshot fields.

export type Access = "rw" | "ro" | "sticky" | "fixed";

export interface RegDef {
  addr: number;
  name: string;
  title: string;
  reset: number;
}

export interface FieldDef {
  name: string;
  reg: number;
  msb: number;
  lsb: number;
  access: Access;
  default: number;
  title: string;
  desc: string;
  options: [number, string][];
  block: string;
  unit: string;
  signed: boolean;
}

export interface PinDef {
  name: string;
  dir: "in" | "out";
  idle: boolean;
  title: string;
}

export interface ChipInfo {
  name: string;
  vendor: string;
  board: string;
  bus: string;
  data_bits: number;
  can_read: boolean;
  commit_reg: number | null;
  full_scale: number;
}

/** Сведения о программе (digipot-core `about.rs`). */
export interface AppInfo {
  name: string;
  version: string;
  /** DD.MM.YYYY */
  release_date: string;
  author: string;
  license: string;
  repository: string;
  /** Зеркало репозитория (Forgejo). */
  mirror: string;
}

export interface Meta {
  regs: RegDef[];
  fields: FieldDef[];
  defaults: number[];
  pins: PinDef[];
  /** true for EEPROM-backed registers (written only by nv_write). */
  nv: boolean[];
  /** [part suffix, RAB Ω] */
  rab_options: [string, number][];
  version: string;
  app: AppInfo;
  chip: ChipInfo;
}

export interface Metric {
  key: string;
  label: string;
  value: number;
  unit: string;
  block: string;
  top: boolean;
}

export interface Issue {
  level: "error" | "warn" | "info";
  block: string;
  text: string;
}

export interface Derived {
  metrics: Metric[];
  issues: Issue[];
  calc: Record<string, number | boolean>;
}

/** Board-level settings (model.rs `Settings`). */
export interface Settings {
  rab_nominal: number;
  vdd: number;
  va: number;
  vb: number;
  load_ohm: number;
  rw_ohm: number;
  temp_c: number;
  sim_rab_dev_pct: number;
}

/** Virtual multimeter on the simulated part (its RAB differs from nominal). */
export interface Meter {
  rab: number;
  rwb: number;
  rwa: number;
  vw: number;
}

/** model.rs `Curve`: transfer characteristic over codes 0…256. */
export interface Curve {
  code: number[];
  rwb: number[];
  rwa: number[];
  vw_ideal: number[];
  vw: number[];
  inl_lo: number[];
  inl_hi: number[];
}

export interface LinkInfo {
  kind: "sim" | "serial";
  name: string;
  detail: string;
  readback: boolean;
}

export interface SimStatus {
  state: "ok" | "busy" | "warn" | "fault" | "off";
  text: string;
  signals: { name: string; value: number; unit: string }[];
  pins: [string, boolean][];
}

export interface Snapshot {
  regs: number[];
  desired: number[];
  dev_regs: number[] | null;
  dirty: boolean[];
  fields: Record<string, number>;
  derived: Derived;
  settings: Settings;
  link: LinkInfo;
  link_error: string | null;
  auto_apply: boolean;
  pins: Record<string, boolean>;
  inputs: Record<string, boolean | null>;
  log_head: number;
  readback: { words: (number | null)[]; matches: (boolean | null)[] };
  sim: SimStatus | null;
  meter: Meter | null;
  ee_writes: number;
  stats: LinkStats;
  scope: ScopeStatus;
}

export interface ScopeStatus {
  on: boolean;
  n: number;
  interval_ms: number;
  duration_ms: number;
  fired_ms: number | null;
  trigger: string | null;
  rev: number;
  /** [name, samples] of slots A and B. */
  slots: [[string, number] | null, [string, number] | null];
}

export interface ScopeSample {
  t_ms: number;
  code: number;
  rwb: number;
  vw: number;
  meter_vw: number | null;
  meter_rwb: number | null;
  frame_us: number | null;
  link_errors: number;
  sim_errors: number;
  mismatch: boolean;
}

export interface ScopeMark {
  t_ms: number;
  kind: "write" | "read" | "error" | "trigger" | "note";
  text: string;
}

export interface ScopeData {
  status: ScopeStatus;
  name: string;
  source: string;
  interval_ms: number;
  fired_ms: number | null;
  total: number;
  samples: ScopeSample[];
  marks: ScopeMark[];
}

export type TriggerKind = "error" | "mismatch" | "frame_us_above" | "code_above" | "code_below";

export interface ChannelStats {
  key: string;
  label: string;
  unit: string;
  n: number;
  mean: number | null;
  min: number | null;
  max: number | null;
}

export interface SessionStats {
  name: string;
  source: string;
  n: number;
  duration_ms: number;
  rate_hz: number | null;
  gaps: number;
  errors: number;
  channels: ChannelStats[];
}

export interface Measurement {
  id: number;
  time: number;
  label: string;
  note: string;
  source: "virtual";
  settings: Settings;
  code: number;
  n: number;
  errors: number;
  frame_us_mean: number | null;
  frame_us_max: number | null;
  rwb: number;
  vw: number;
  meter_rwb: number | null;
  meter_vw: number | null;
  dev_pct: number | null;
  issues: string[];
  ms: number;
  advice: string | null;
  phase: "before" | "after" | null;
}

export interface Advice {
  id: string;
  title: string;
  basis: string;
  risk: string;
  effect: string;
  check: string;
  rollback: string;
  patch: Record<string, number> | null;
}

export interface TryResult {
  advice: Advice;
  before: Measurement;
  after: Measurement;
  delta: [string, number][];
}

export interface ScopeCompare {
  a: SessionStats | null;
  b: SessionStats | null;
  delta: [string, number][];
}

/** Bus statistics of the active link, measured on the PC around each frame. */
export interface LinkStats {
  frames: number;
  link_errors: number;
  sim_errors: number;
  last_us: number | null;
  min_us: number | null;
  max_us: number | null;
  mean_us: number | null;
  source: "pc";
}

export interface SelfTestCheck {
  name: string;
  ok: boolean;
  detail: string;
  ms: number;
}

/** Result of `selftest`: always run on a private virtual chip. */
export interface SelfTest {
  checks: SelfTestCheck[];
  passed: number;
  total_ms: number;
  source: "virtual";
  version: string;
}

export interface Status {
  sim: SimStatus | null;
  meter: Meter | null;
  inputs: Record<string, boolean | null>;
  log_head: number;
  link_error: string | null;
  stats: LinkStats;
  scope: ScopeStatus;
}

export interface Txn {
  id: number;
  t_ms: number;
  op: "write" | "read" | "raw" | "pin" | "note";
  reg: number | null;
  tx: string | null;
  rx: string | null;
  value: number | null;
  changes: [string, number, number][];
  note: string;
  ok: boolean;
}

export interface PortInfo {
  path: string;
  kind: string;
  vid: number | null;
  pid: number | null;
  manufacturer: string | null;
  product: string | null;
  serial: string | null;
}

export interface UsbDev {
  vid: number;
  pid: number;
  manufacturer: string | null;
  product: string | null;
  serial: string | null;
  bus: number;
  address: number;
  hint: string | null;
  likely_bridge: boolean;
}

export type ViewId = "overview" | "pot" | "memory" | "board" | "registers" | "hardware" | "code" | "learn" | "scope" | "lab" | "diag" | "about";

// ───────────── «Правка кода» (desktop) ─────────────

export interface CodeFile {
  name: string;
  path: string;
  mtime_ms: number | null;
  size: number;
}

export interface CodeProject {
  id: "bridge";
  title: string;
  hint: string;
  dir: string;
  files: CodeFile[];
}

export interface CodeSettings {
  editor: string;
  editor_cmd: string;
  autobuild: boolean;
  port: string;
  /** bridge board folder under firmware/bridge: blackpill, bluepill, … */
  board: string;
}

export interface BridgeBoard {
  id: string;
  short: string;
  name: string;
  chip: string;
  dir: string;
  /** contents of the board's wiring.json */
  wiring: unknown;
}

export interface CodeInfo {
  settings: CodeSettings;
  projects: CodeProject[];
  board: string | null;
  boards: BridgeBoard[];
  bridge_root: string;
  editors: { id: string; label: string; found: boolean }[];
  tools: { name: string; path: string | null }[];
  sketch_version: string | null;
  elf: string | null;
  pill_studio: boolean;
}

export interface CodeJob {
  kind: string;
  running: boolean;
  ok: boolean | null;
  lines: string[];
  ident: string | null;
}
