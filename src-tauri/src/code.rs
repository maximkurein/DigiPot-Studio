//! «Правка кода» (desktop only): the USB bridge firmware edited in the studio or in
//! an outside editor, built with make and flashed with OpenOCD.
//!
//! `firmware/bridge/<board>` (C, bare metal, no Arduino): `common/` holds the
//! protocol BRIDGE 2, each board folder (blackpill, bluepill, any added later) its
//! `Core/Src/board.c`, Makefile, linker script and `wiring.json`. A folder with a
//! Makefile and a wiring.json is a board; the selected one is in the settings.
//! From the repository, or a copy in `~/Documents/DigiPot Studio/bridge` when the
//! studio runs elsewhere. Built with `make` (arm-none-eabi-gcc), flashed with
//! `make flash` (ST-Link + OpenOCD, program verify reset), then the bridge is asked
//! «?» over its serial port. The same folder opens in Pill Studio (`--project`).
//!
//! Outside editors: Zed, VS Code, Cursor, the system editor or a command of your
//! own (same rules as PLL Studio, DDS Studio and Pill Studio). An app started from
//! the Dock does not inherit the shell PATH, so install locations are checked first.

use digipot_core::transport::{Link, SerialBridge};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

/// Bridge firmware shipped with the app, relative to the bridge root; written to
/// `~/Documents/DigiPot Studio/bridge` when there is no repository. A new board folder
/// in the repository is found without being listed here.
const BRIDGE: [(&str, &str); 15] = [
    ("README.md", include_str!("../../firmware/bridge/README.md")),
    ("common/bridge.c", include_str!("../../firmware/bridge/common/bridge.c")),
    ("common/board.h", include_str!("../../firmware/bridge/common/board.h")),
    ("common/startup.c", include_str!("../../firmware/bridge/common/startup.c")),
    ("common/common.mk", include_str!("../../firmware/bridge/common/common.mk")),
    ("blackpill/Core/Src/board.c", include_str!("../../firmware/bridge/blackpill/Core/Src/board.c")),
    ("blackpill/Makefile", include_str!("../../firmware/bridge/blackpill/Makefile")),
    ("blackpill/wiring.json", include_str!("../../firmware/bridge/blackpill/wiring.json")),
    ("blackpill/STM32F411CEUX_FLASH.ld", include_str!("../../firmware/bridge/blackpill/STM32F411CEUX_FLASH.ld")),
    ("blackpill/.gitignore", "build/\n"),
    ("bluepill/Core/Src/board.c", include_str!("../../firmware/bridge/bluepill/Core/Src/board.c")),
    ("bluepill/Makefile", include_str!("../../firmware/bridge/bluepill/Makefile")),
    ("bluepill/wiring.json", include_str!("../../firmware/bridge/bluepill/wiring.json")),
    ("bluepill/STM32F103C8TX_FLASH.ld", include_str!("../../firmware/bridge/bluepill/STM32F103C8TX_FLASH.ld")),
    ("bluepill/.gitignore", "build/\n"),
];
pub const BRIDGE_ELF: &str = "build/digipot_bridge.elf";
// ───────────── settings ─────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CodeSettings {
    /// auto | zed | vscode | cursor | system | custom
    pub editor: String,
    /// own command with {file} and {line}
    pub editor_cmd: String,
    /// build the bridge after every save (also an outside editor's)
    pub autobuild: bool,
    /// serial port (USB-UART adapter) of the bridge, for the check after flashing
    pub port: String,
    /// bridge board: folder name under firmware/bridge (blackpill, bluepill, …)
    pub board: String,
}

impl Default for CodeSettings {
    fn default() -> Self {
        CodeSettings {
            editor: "auto".into(),
            editor_cmd: String::new(),
            autobuild: true,
            port: String::new(),
            board: "blackpill".into(),
        }
    }
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct JobState {
    pub kind: String,
    pub running: bool,
    pub ok: Option<bool>,
    pub lines: Vec<String>,
    /// after «Собрать и прошить»: what the bridge answered to «?»
    pub ident: Option<String>,
}

pub struct CodeCtx {
    cfg: Option<PathBuf>,
    settings: CodeSettings,
    job: Arc<Mutex<JobState>>,
}

impl CodeCtx {
    pub fn new(cfg: Option<PathBuf>) -> Self {
        let settings = cfg
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        CodeCtx { cfg, settings, job: Arc::new(Mutex::new(JobState::default())) }
    }

    fn save(&self) {
        if let Some(p) = &self.cfg {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(p, serde_json::to_string_pretty(&self.settings).unwrap_or_default());
        }
    }
}

// ───────────── paths and tools ─────────────

fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_default()
}

fn docs() -> PathBuf {
    home().join("Documents").join("DigiPot Studio")
}

/// The bridge firmware root: the repository's own when present, else a copy in Documents.
pub fn bridge_root() -> PathBuf {
    let cands = [
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../firmware/bridge"),
        home().join("Project/DigiPot-Studio/firmware/bridge"),
    ];
    cands
        .into_iter()
        .find(|p| p.join("common/bridge.c").is_file())
        .map(|p| p.canonicalize().unwrap_or(p))
        .unwrap_or_else(|| docs().join("bridge"))
}

/// A bridge board: a folder of the root with a Makefile and a wiring.json.
#[derive(Clone, Debug)]
pub struct Board {
    pub id: String,
    pub dir: PathBuf,
    pub wiring: Value,
}

impl Board {
    fn mcu(&self, k: &str) -> String {
        self.wiring["mcu"][k].as_str().unwrap_or("").to_string()
    }
    pub fn short(&self) -> String {
        let s = self.mcu("short");
        if s.is_empty() {
            self.id.clone()
        } else {
            s
        }
    }
}

pub fn boards(root: &Path) -> Vec<Board> {
    let mut v: Vec<Board> = std::fs::read_dir(root)
        .map(|rd| rd.flatten().map(|e| e.path()).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d.join("Makefile").is_file())
        .filter_map(|d| {
            let wiring: Value = serde_json::from_str(&std::fs::read_to_string(d.join("wiring.json")).ok()?).ok()?;
            Some(Board { id: d.file_name()?.to_string_lossy().into_owned(), dir: d, wiring })
        })
        .collect();
    // Black Pill first (the default), then by name.
    v.sort_by_key(|b| (b.id != "blackpill", b.id.clone()));
    v
}

/// The selected board, or the first one when the saved id is gone.
fn board(s: &CodeSettings) -> Option<Board> {
    let all = boards(&bridge_root());
    all.iter().find(|b| b.id == s.board).or(all.first()).cloned()
}

fn board_dir(s: &CodeSettings) -> PathBuf {
    board(s).map(|b| b.dir).unwrap_or_else(|| bridge_root().join("blackpill"))
}

/// Create the folders and the starting files once.
fn seed() {
    let k = bridge_root();
    if !k.join("common/bridge.c").is_file() {
        for (rel, text) in BRIDGE {
            let p = k.join(rel);
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(p, text);
        }
    }
}

/// PATH for child processes: the app from the Dock gets only /usr/bin:/bin, so Homebrew is added.
fn tool_path() -> std::ffi::OsString {
    let mut dirs: Vec<PathBuf> =
        std::env::var_os("PATH").map(|v| std::env::split_paths(&v).collect()).unwrap_or_default();
    if !cfg!(windows) {
        for d in ["/opt/homebrew/bin", "/usr/local/bin"] {
            let d = PathBuf::from(d);
            if !dirs.contains(&d) {
                dirs.push(d);
            }
        }
        dirs.push(home().join("bin"));
        dirs.push(home().join(".local/bin"));
    } else {
        dirs.push(r"C:\msys64\usr\bin".into());
        dirs.push(r"C:\Program Files (x86)\GNU Arm Embedded Toolchain\bin".into());
        dirs.push(r"C:\openocd\bin".into());
    }
    std::env::join_paths(dirs).unwrap_or_default()
}

fn find_tool(name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    std::env::split_paths(&tool_path()).map(|d| d.join(&file)).find(|p| p.is_file())
}

// ───────────── editors ─────────────

const EDITORS: [(&str, &str); 6] = [
    ("auto", "Автоматически"),
    ("zed", "Zed"),
    ("vscode", "VS Code"),
    ("cursor", "Cursor"),
    (
        "system",
        if cfg!(windows) {
            "Блокнот"
        } else if cfg!(target_os = "macos") {
            "TextEdit"
        } else {
            "Системный редактор"
        },
    ),
    ("custom", "Своя команда"),
];

fn first(cands: Vec<PathBuf>, on_path: &str) -> Option<String> {
    cands.into_iter().find(|p| p.is_file()).or_else(|| find_tool(on_path)).map(|p| p.to_string_lossy().into_owned())
}

fn find_editor(id: &str) -> Option<String> {
    let h = home();
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
    match id {
        "zed" => first(
            vec![
                "/Applications/Zed.app/Contents/MacOS/cli".into(),
                h.join("Applications/Zed.app/Contents/MacOS/cli"),
                h.join(".local/bin/zed"),
                local.join(r"Programs\Zed\bin\zed.exe"),
            ],
            "zed",
        ),
        "vscode" => first(
            vec![
                "/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code".into(),
                h.join("Applications/Visual Studio Code.app/Contents/Resources/app/bin/code"),
                local.join(r"Programs\Microsoft VS Code\bin\code.cmd"),
            ],
            "code",
        ),
        "cursor" => first(
            vec![
                "/Applications/Cursor.app/Contents/Resources/app/bin/cursor".into(),
                h.join("Applications/Cursor.app/Contents/Resources/app/bin/cursor"),
                local.join(r"Programs\cursor\resources\app\bin\cursor.cmd"),
            ],
            "cursor",
        ),
        "system" => Some(
            if cfg!(windows) {
                "notepad.exe"
            } else if cfg!(target_os = "macos") {
                "open"
            } else {
                "xdg-open"
            }
            .into(),
        ),
        _ => None,
    }
}

/// Split a command line on spaces outside quotes.
fn split(cmd: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote) = (vec![], String::new(), None);
    for c in cmd.chars() {
        match (c, quote) {
            ('"' | '\'', None) => quote = Some(c),
            (q, Some(open)) if q == open => quote = None,
            (' ', None) => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Program and arguments that open `file` at `line` in editor `id`.
fn editor_command(
    id: &str,
    custom: &str,
    file: &str,
    line: u32,
) -> Result<(String, Vec<String>, &'static str), String> {
    let at = format!("{file}:{line}");
    let id = if id == "auto" {
        ["zed", "cursor", "vscode", "system"].into_iter().find(|k| find_editor(k).is_some()).unwrap_or("system")
    } else {
        id
    };
    let label = EDITORS.iter().find(|e| e.0 == id).map(|e| e.1).unwrap_or("редактор");
    match id {
        "zed" => Ok((find_editor("zed").ok_or("Zed не найден")?, vec![at], label)),
        "vscode" | "cursor" => Ok((find_editor(id).ok_or(format!("{label} не найден"))?, vec!["-g".into(), at], label)),
        "system" => {
            if cfg!(target_os = "macos") {
                Ok(("open".into(), vec!["-a".into(), "TextEdit".into(), file.into()], label))
            } else {
                Ok((find_editor("system").unwrap_or_default(), vec![file.into()], label))
            }
        }
        "custom" => {
            let t = custom.trim();
            if t.is_empty() {
                return Err("не задана своя команда редактора".into());
            }
            if !t.contains("{file}") {
                return Ok((t.trim_matches('"').to_string(), vec!["-g".into(), at], label));
            }
            let mut w = split(t).into_iter().map(|w| w.replace("{file}", file).replace("{line}", &line.to_string()));
            let exe = w.next().unwrap_or_default();
            Ok((exe, w.collect(), label))
        }
        other => Err(format!("неизвестный редактор {other}")),
    }
}

// ───────────── files ─────────────

fn mtime_ms(p: &Path) -> Option<f64> {
    let t = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_secs_f64() * 1e3)
}

fn list(dir: &Path, exts: &[&str]) -> Vec<Value> {
    let mut v: Vec<PathBuf> =
        std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    v.retain(|p| {
        p.is_file() && p.extension().and_then(|e| e.to_str()).is_some_and(|e| exts.contains(&e.to_lowercase().as_str()))
    });
    v.sort();
    v.into_iter()
        .map(|p| {
            json!({
                "name": p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                "path": p.to_string_lossy(),
                "mtime_ms": mtime_ms(&p),
                "size": std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0),
            })
        })
        .collect()
}

/// Only files of the bridge can be read or written from the page.
fn allowed(_s: &CodeSettings, path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path);
    let parent = p.parent().ok_or("неверный путь")?;
    let parent = parent.canonicalize().map_err(|e| format!("{}: {e}", parent.display()))?;
    let root = bridge_root();
    let mut roots = vec![root.join("common"), root.clone()];
    for b in boards(&root) {
        roots.extend([b.dir.join("Core/Src"), b.dir.join("Core/Inc"), b.dir]);
    }
    let ok = roots.iter().any(|r| r.canonicalize().is_ok_and(|r| parent == r));
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if !ok || !(["txt", "h", "c", "ld", "mk", "json", "md"].contains(&ext.as_str()) || name == "Makefile") {
        return Err(format!("файл вне папок студии: {path}"));
    }
    Ok(parent.join(p.file_name().ok_or("неверный путь")?))
}

/// Protocol version in common/bridge.c (the reply to «?»: "BRIDGE 2 <board> …").
fn sketch_version(root: &Path) -> Option<String> {
    let t = std::fs::read_to_string(root.join("common/bridge.c")).ok()?;
    let i = t.find("puts_(\"BRIDGE ")?;
    let rest = &t[i + 14..];
    Some(rest.split([' ', '"']).next()?.to_string())
}

// ───────────── build / flash jobs (make, OpenOCD) ─────────────

fn run_logged(job: &Arc<Mutex<JobState>>, dir: &Path, prog: &Path, args: &[String]) -> bool {
    let push = |l: String| job.lock().unwrap().lines.push(l);
    push(format!("$ {} {}", prog.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(), args.join(" ")));
    let child = Command::new(prog)
        .args(args)
        .current_dir(dir)
        .env("PATH", tool_path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            push(format!("не запустить: {e}"));
            return false;
        }
    };
    let err = child.stderr.take().map(|s| {
        let j = job.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(s).lines().map_while(|l| l.ok()) {
                j.lock().unwrap().lines.push(l);
            }
        })
    });
    if let Some(out) = child.stdout.take() {
        for l in BufReader::new(out).lines().map_while(|l| l.ok()) {
            push(l);
        }
    }
    if let Some(h) = err {
        let _ = h.join();
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

/// Tools the bridge needs: (name, found path).
fn tools() -> Vec<(&'static str, Option<String>)> {
    ["make", "arm-none-eabi-gcc", "openocd"]
        .into_iter()
        .map(|t| (t, find_tool(t).map(|p| p.to_string_lossy().into_owned())))
        .collect()
}

/// Ask the bridge «?» and compare its version with the source.
fn verify_bridge(job: &Arc<Mutex<JobState>>, port: &str, want: Option<String>) -> bool {
    job.lock().unwrap().lines.push(format!("Сверка: запрос «?» к мосту на {port}…"));
    match SerialBridge::open(port, 115_200) {
        Ok(b) => {
            let ident = b.info().detail;
            let ver = ident.split_whitespace().nth(1).map(str::to_string);
            let same = want.is_none() || ver == want;
            let mut j = job.lock().unwrap();
            j.lines.push(format!("Мост ответил: {ident}"));
            if !same {
                j.lines.push(format!(
                    "Версия {} не та, что в исходнике ({}): в плате другая прошивка",
                    ver.unwrap_or_default(),
                    want.unwrap_or_default()
                ));
            }
            j.ident = Some(ident);
            same
        }
        Err(e) => {
            job.lock().unwrap().lines.push(format!("Сверка не прошла: {e}"));
            false
        }
    }
}

fn start_job(ctx: &CodeCtx, kind: &str) -> Result<(), String> {
    if ctx.job.lock().unwrap().running {
        return Err("уже идёт сборка — дождитесь конца".into());
    }
    let s = ctx.settings.clone();
    let need: &[&str] = match kind {
        "compile" => &["make", "arm-none-eabi-gcc"],
        "flash" => &["make", "arm-none-eabi-gcc", "openocd"],
        "probe" => &["make", "openocd"],
        _ => &[],
    };
    let missing: Vec<&str> = need.iter().copied().filter(|t| find_tool(t).is_none()).collect();
    if !missing.is_empty() {
        return Err(format!(
            "не найдено: {} — на Mac: brew install --cask gcc-arm-embedded; brew install open-ocd (их же использует Pill Studio)",
            missing.join(", ")
        ));
    }
    let make = find_tool("make").expect("checked");
    let dir = board_dir(&s);
    let want = sketch_version(&bridge_root());
    *ctx.job.lock().unwrap() = JobState { kind: kind.into(), running: true, ..Default::default() };
    let job = ctx.job.clone();
    let kind = kind.to_string();
    std::thread::spawn(move || {
        let port = s.port.trim().to_string();
        let mut ok = match kind.as_str() {
            "probe" => run_logged(&job, &dir, &make, &["probe".into()]),
            "verify" => true,
            _ => run_logged(&job, &dir, &make, &["-j4".into()]),
        };
        if ok && kind == "flash" {
            // OpenOCD: program + verify (reads the flash back) + reset
            ok = run_logged(&job, &dir, &make, &["flash".into()]);
            if ok && !port.is_empty() {
                std::thread::sleep(Duration::from_millis(500));
                ok = verify_bridge(&job, &port, want.clone());
            } else if ok {
                job.lock()
                    .unwrap()
                    .lines
                    .push("Порт моста не выбран — ответ «?» не проверен (настройки «Правки кода»).".into());
            }
        }
        if ok && kind == "verify" {
            ok = !port.is_empty() && verify_bridge(&job, &port, want);
        }
        let mut j = job.lock().unwrap();
        j.lines.push(if ok { "Готово.".into() } else { "Остановлено с ошибкой.".into() });
        j.ok = Some(ok);
        j.running = false;
    });
    Ok(())
}

/// Open the bridge firmware in Pill Studio (SWD: registers, g_bridge, faults).
fn open_pill(s: &CodeSettings) -> Result<String, String> {
    let dir = board_dir(s);
    let d = dir.to_string_lossy().into_owned();
    if cfg!(target_os = "macos") {
        let app = ["/Applications/Pill Studio.app", &format!("{}/Applications/Pill Studio.app", home().display())]
            .into_iter()
            .find(|p| Path::new(p).is_dir())
            .map(str::to_string)
            .ok_or("Pill Studio не установлена в /Applications")?;
        Command::new("open")
            .args(["-a", &app, "--args", "--project", &d, "--elf", BRIDGE_ELF])
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(d)
    } else {
        Err(format!("Откройте Pill Studio и выберите проект {d}"))
    }
}

// ───────────── commands ─────────────

fn s_arg(a: &Value, k: &str) -> Result<String, String> {
    a.get(k).and_then(|v| v.as_str()).map(str::to_string).ok_or(format!("нет параметра {k}"))
}

fn file_entry(p: &Path, name: &str) -> Value {
    json!({ "name": name, "path": p.to_string_lossy(), "mtime_ms": mtime_ms(p), "size": std::fs::metadata(p).map(|m| m.len()).unwrap_or(0) })
}

/// Board files first, then the shared protocol under «common/».
fn bridge_files(b: &Path, root: &Path) -> Vec<Value> {
    let mut v = list(&b.join("Core/Src"), &["c"]);
    v.extend(list(&b.join("Core/Inc"), &["h"]));
    v.extend(list(b, &["ld"]));
    for name in ["Makefile", "wiring.json"] {
        let p = b.join(name);
        if p.is_file() {
            v.push(file_entry(&p, name));
        }
    }
    for name in ["bridge.c", "board.h", "startup.c", "common.mk"] {
        let p = root.join("common").join(name);
        if p.is_file() {
            v.push(file_entry(&p, &format!("common/{name}")));
        }
    }
    v
}

fn info(ctx: &CodeCtx) -> Value {
    let s = &ctx.settings;
    seed();
    let root = bridge_root();
    let all = boards(&root);
    let cur = board(s);
    let kd = cur.as_ref().map(|b| b.dir.clone()).unwrap_or_else(|| root.join("blackpill"));
    let (title, hint) = match &cur {
        Some(b) => (format!("Мост {}", b.short()), format!("{}, C, make + OpenOCD", b.mcu("chip"))),
        None => ("Мост".to_string(), "нет папок плат в firmware/bridge".to_string()),
    };
    json!({
        "settings": s,
        "projects": [
            { "id": "bridge", "title": title, "hint": hint, "dir": kd.to_string_lossy(), "files": bridge_files(&kd, &root) },
        ],
        "board": cur.as_ref().map(|b| b.id.clone()),
        "boards": all.iter().map(|b| json!({
            "id": b.id, "short": b.short(), "name": b.mcu("name"), "chip": b.mcu("chip"),
            "dir": b.dir.to_string_lossy(), "wiring": b.wiring,
        })).collect::<Vec<_>>(),
        "bridge_root": root.to_string_lossy(),
        "editors": EDITORS.iter().map(|(id, label)| json!({
            "id": id, "label": label,
            "found": matches!(*id, "auto" | "custom") || find_editor(id).is_some(),
        })).collect::<Vec<_>>(),
        "tools": tools().into_iter().map(|(n, p)| json!({ "name": n, "path": p })).collect::<Vec<_>>(),
        "sketch_version": sketch_version(&root),
        "elf": kd.join(BRIDGE_ELF).is_file().then(|| kd.join(BRIDGE_ELF).to_string_lossy().into_owned()),
        "pill_studio": cfg!(target_os = "macos") && Path::new("/Applications/Pill Studio.app").is_dir(),
    })
}

pub fn handle(ctx: &mut CodeCtx, cmd: &str, a: &Value) -> Result<Value, String> {
    match cmd {
        "info" => Ok(info(ctx)),
        "read" => {
            let p = allowed(&ctx.settings, &s_arg(a, "path")?)?;
            let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            Ok(json!({ "text": text, "mtime_ms": mtime_ms(&p) }))
        }
        "write" => {
            let p = allowed(&ctx.settings, &s_arg(a, "path")?)?;
            std::fs::write(&p, s_arg(a, "text")?).map_err(|e| format!("{}: {e}", p.display()))?;
            Ok(json!({ "mtime_ms": mtime_ms(&p) }))
        }
        "stat" => {
            let p = allowed(&ctx.settings, &s_arg(a, "path")?)?;
            Ok(json!({ "mtime_ms": mtime_ms(&p) }))
        }
        "open_external" => {
            let p = allowed(&ctx.settings, &s_arg(a, "path")?)?;
            let line = a.get("line").and_then(|v| v.as_u64()).unwrap_or(1).max(1) as u32;
            let id = a.get("editor").and_then(|v| v.as_str()).unwrap_or(&ctx.settings.editor).to_string();
            let (exe, args, label) = editor_command(&id, &ctx.settings.editor_cmd, &p.to_string_lossy(), line)?;
            Command::new(&exe).args(&args).env("PATH", tool_path()).spawn().map_err(|e| format!("{exe}: {e}"))?;
            Ok(json!({ "editor": label }))
        }
        "reveal" => {
            let p = PathBuf::from(s_arg(a, "path")?);
            let mut c = if cfg!(target_os = "macos") {
                let mut c = Command::new("open");
                c.arg("-R").arg(&p);
                c
            } else if cfg!(windows) {
                let mut c = Command::new("explorer");
                c.arg(format!("/select,{}", p.display()));
                c
            } else {
                let mut c = Command::new("xdg-open");
                c.arg(p.parent().unwrap_or(&p));
                c
            };
            c.spawn().map_err(|e| e.to_string())?;
            Ok(json!({}))
        }
        "set_settings" => {
            let mut cur = serde_json::to_value(&ctx.settings).map_err(|e| e.to_string())?;
            if let (Some(obj), Some(patch)) = (cur.as_object_mut(), a.get("patch").and_then(|p| p.as_object())) {
                for (k, v) in patch {
                    obj.insert(k.clone(), v.clone());
                }
            }
            ctx.settings = serde_json::from_value(cur).map_err(|e| e.to_string())?;
            ctx.save();
            Ok(info(ctx))
        }
        "job_start" => {
            let kind = s_arg(a, "kind")?;
            if !["compile", "flash", "probe", "verify"].contains(&kind.as_str()) {
                return Err("kind: compile | flash | probe | verify".into());
            }
            start_job(ctx, &kind)?;
            Ok(json!(ctx.job.lock().unwrap().clone()))
        }
        "job_poll" => Ok(json!(ctx.job.lock().unwrap().clone())),
        "open_pill" => Ok(json!({ "dir": open_pill(&ctx.settings)? })),
        other => Err(format!("неизвестная команда code_{other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_command_lines() {
        let (exe, args, _) =
            editor_command("custom", r#""/Apps/My Ed/ed" --line {line} {file}"#, "/a/b c.c", 3).unwrap();
        assert_eq!(exe, "/Apps/My Ed/ed");
        assert_eq!(args, vec!["--line", "3", "/a/b c.c"]);
        let (exe, args, _) = editor_command("custom", "cursor", "/x.c", 1).unwrap();
        assert_eq!((exe.as_str(), args), ("cursor", vec!["-g".to_string(), "/x.c:1".into()]));
        assert!(editor_command("custom", " ", "/x", 1).is_err());
    }

    #[test]
    fn only_bridge_folders_are_reachable_and_the_sketch_has_a_version() {
        let s = CodeSettings::default();
        assert!(allowed(&s, "/etc/hosts").is_err());
        assert!(allowed(&s, &bridge_root().join("common/../../x.c").to_string_lossy()).is_err());
        assert!(allowed(&s, &bridge_root().join("common/run.sh").to_string_lossy()).is_err());
        assert_eq!(sketch_version(&bridge_root()).as_deref(), Some("2"));
    }

    #[test]
    fn bundled_bridge_matches_the_repository() {
        for (rel, text) in BRIDGE {
            if rel.ends_with(".gitignore") {
                continue;
            }
            let disk = std::fs::read_to_string(bridge_root().join(rel)).unwrap();
            assert_eq!(disk, text, "{rel}");
        }
    }

    #[test]
    fn both_bridge_boards_are_found_with_their_wiring() {
        let all = boards(&bridge_root());
        let ids: Vec<&str> = all.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(&ids[..2], ["blackpill", "bluepill"]);
        assert_eq!(all[1].short(), "Blue Pill");
        assert_eq!(all[1].wiring["mcu"]["left"].as_array().map(|a| a.len()), Some(20));
        // a file of the shared protocol and of a board can be opened, a build product cannot
        let s = CodeSettings::default();
        assert!(allowed(&s, &bridge_root().join("common/bridge.c").to_string_lossy()).is_ok());
        assert!(allowed(&s, &bridge_root().join("bluepill/Core/Src/board.c").to_string_lossy()).is_ok());
        assert!(allowed(&s, &bridge_root().join("bluepill/build/digipot_bridge.bin").to_string_lossy()).is_err());
    }
}
