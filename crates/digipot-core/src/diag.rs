//! Diagnostics: a self-test suite that runs on its own virtual MCP4161 and a
//! plain-text snapshot of the engine for an AI assistant or a bug report.
//!
//! The self-test builds a private `Engine` with a fresh `VirtualChip`. It never
//! sends a frame to the active link, so it is safe while the USB bridge and a
//! real click are connected. Every check goes through `Engine::handle`, the same
//! path the UIs use, so the rules of the engine (EEPROM only with `confirm`,
//! increment limits, CMDERR handling) are exercised, not re-implemented.

use crate::about;
use crate::api::{Engine, Txn};
use crate::model::{self, Settings};
use crate::regs::{self, FULL_SCALE, NUM_REGS, REGS};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
    /// Time of the check on this PC, ms.
    pub ms: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SelfTest {
    pub checks: Vec<Check>,
    pub passed: usize,
    pub total_ms: f64,
    /// Always "virtual": results say nothing about a physical chip.
    pub source: String,
    pub version: String,
}

type Step = std::result::Result<String, String>;

fn fresh(settings: &Settings) -> Engine {
    let mut e = Engine::new(None);
    let patch = serde_json::to_value(settings).unwrap_or(Value::Null);
    let _ = e.handle("set_settings", json!({ "patch": patch }));
    e
}

fn call(e: &mut Engine, cmd: &str, args: Value) -> std::result::Result<Value, String> {
    e.handle(cmd, args).map_err(|x| format!("{}: {}", cmd, x))
}

fn read(e: &mut Engine, r: usize) -> std::result::Result<u32, String> {
    let v = call(e, "read_register", json!({ "index": r }))?;
    v["value"].as_u64().map(|x| x as u32).ok_or_else(|| "нет значения".into())
}

fn expect(what: &str, got: u32, want: u32) -> std::result::Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("{}: прочитано {:03X}h, ожидалось {:03X}h", what, got, want))
    }
}

fn goto(e: &mut Engine, code: u32) -> std::result::Result<(), String> {
    call(e, "goto", json!({ "target": "code", "value": code })).map(|_| ())
}

fn sim_errors(e: &mut Engine) -> u64 {
    e.state().stats.sim_errors
}

fn por(e: &mut Engine) -> Step {
    call(e, "power_cycle", json!({}))?;
    let nv = read(e, regs::R_NV_WIPER0)?;
    expect("WIPER0 после включения = NV_WIPER0", read(e, regs::R_WIPER0)?, nv)?;
    expect("TCON после включения", read(e, regs::R_TCON)?, 0x1FF)?;
    Ok(format!("движок загружен из EEPROM ({:03X}h), TCON = 1FFh", nv))
}

fn wiper_rw(e: &mut Engine) -> Step {
    for code in [0, 0x01, 0x80, 0xFF, FULL_SCALE] {
        goto(e, code)?;
        expect("WIPER0", read(e, regs::R_WIPER0)?, code)?;
    }
    Ok("коды 000h, 001h, 080h, 0FFh, 100h записаны и прочитаны".into())
}

fn step_limits(e: &mut Engine) -> Step {
    goto(e, FULL_SCALE - 1)?;
    call(e, "step", json!({ "up": true, "n": 4 }))?;
    expect("инкремент у верхней границы", read(e, regs::R_WIPER0)?, FULL_SCALE)?;
    goto(e, 1)?;
    call(e, "step", json!({ "up": false, "n": 4 }))?;
    expect("декремент у нижней границы", read(e, regs::R_WIPER0)?, 0)?;
    Ok("инкремент останавливается на 100h, декремент на 000h (табл. 5-1)".into())
}

fn readback_all(e: &mut Engine) -> Step {
    call(e, "write_all", json!({}))?;
    let s = call(e, "read_all", json!({}))?;
    let bad: Vec<&str> = (0..NUM_REGS).filter(|&r| s["readback"]["matches"][r] != true).map(|r| REGS[r].name).collect();
    if bad.is_empty() {
        Ok(format!("все {} регистров совпали с записанным", NUM_REGS))
    } else {
        Err(format!("расхождение: {}", bad.join(", ")))
    }
}

fn bad_command(e: &mut Engine) -> Step {
    goto(e, 0x55)?;
    let before = sim_errors(e);
    // increment of TCON (04h) is not a valid command (Table 7-2)
    call(e, "raw", json!({ "hex": "44" }))?;
    if sim_errors(e) != before + 1 {
        return Err("кристалл не отклонил инкремент TCON".into());
    }
    expect("связь после CMDERR", read(e, regs::R_WIPER0)?, 0x55)?;
    Ok("инкремент 04h отклонён (CMDERR), следующее чтение WIPER0 = 055h".into())
}

fn short_frame(e: &mut Engine) -> Step {
    goto(e, 0x40)?;
    // first byte of a 16-bit write to WIPER0, CS released early
    call(e, "raw", json!({ "hex": "00" }))?;
    expect("WIPER0 после оборванного кадра", read(e, regs::R_WIPER0)?, 0x40)?;
    Ok("половина 16-битной команды не выполнена (§7.3.1), значение 040h на месте".into())
}

fn duplex_conflict(e: &mut Engine) -> Step {
    let before = sim_errors(e);
    // a read sent as a plain full-duplex frame: bridge and chip both drive SDI/SDO
    call(e, "raw", json!({ "hex": "0CFF" }))?;
    if sim_errors(e) == before {
        return Err("конфликт на линии SDI/SDO не обнаружен".into());
    }
    Ok("полнодуплексное чтение распознано как конфликт; читать надо 3-проводным кадром (T)".into())
}

fn eeprom_busy(e: &mut Engine) -> Step {
    // direct EEPROM write of NV_WIPER0 = 020h without the engine's wait
    call(e, "raw", json!({ "hex": "2020" }))?;
    let st = read(e, regs::R_STATUS)?;
    if st & (1 << 4) == 0 {
        return Err(format!("EEWA = 0 сразу после записи EEPROM (STATUS = {:03X}h)", st));
    }
    if read(e, regs::R_NV_WIPER0).is_ok() {
        return Err("во время tWC кристалл принял чтение EEPROM".into());
    }
    std::thread::sleep(Duration::from_secs_f64(model::TWC_MAX_S + 0.002));
    expect("NV_WIPER0 после tWC", read(e, regs::R_NV_WIPER0)?, 0x020)?;
    Ok("EEWA = 1 во время записи, чтение 02h отклонено, после tWC NV_WIPER0 = 020h".into())
}

fn eeprom_power(e: &mut Engine) -> Step {
    if call(e, "nv_write", json!({ "index": regs::R_NV_WIPER0, "value": 0x30 })).is_ok() {
        return Err("запись EEPROM без confirm принята".into());
    }
    call(e, "nv_write", json!({ "index": regs::R_NV_WIPER0, "value": 0x30, "confirm": true }))?;
    goto(e, 0xC8)?;
    call(e, "power_cycle", json!({}))?;
    expect("WIPER0 после цикла питания", read(e, regs::R_WIPER0)?, 0x30)?;
    Ok("без подтверждения запись отклонена; 030h сохранено и загружено при включении".into())
}

type CheckFn = fn(&mut Engine) -> Step;

const CHECKS: &[(&str, CheckFn)] = &[
    ("Включение питания", por),
    ("Запись и чтение движка", wiper_rw),
    ("Пределы инкремента и декремента", step_limits),
    ("Сверка всех регистров", readback_all),
    ("Неверная команда и восстановление", bad_command),
    ("Оборванный кадр", short_frame),
    ("Конфликт линии SDI/SDO", duplex_conflict),
    ("EEPROM во время записи (EEWA)", eeprom_busy),
    ("EEPROM: подтверждение и цикл питания", eeprom_power),
];

/// Run every check on its own virtual chip with the given board settings.
pub fn selftest(settings: &Settings) -> SelfTest {
    let t0 = Instant::now();
    let mut checks = vec![];
    for (name, f) in CHECKS {
        let mut e = fresh(settings);
        let t = Instant::now();
        let r = f(&mut e);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let (ok, detail) = match r {
            Ok(d) => (true, d),
            Err(d) => (false, d),
        };
        checks.push(Check { name: name.to_string(), ok, detail, ms });
    }
    let passed = checks.iter().filter(|c| c.ok).count();
    SelfTest {
        checks,
        passed,
        total_ms: t0.elapsed().as_secs_f64() * 1e3,
        source: "virtual".into(),
        version: about::VERSION.into(),
    }
}

fn us(v: Option<f64>) -> String {
    v.map(|x| if x >= 1000.0 { format!("{:.2} мс", x / 1000.0) } else { format!("{:.0} мкс", x) })
        .unwrap_or_else(|| "нет данных".into())
}

fn txn_line(t: &Txn) -> String {
    let mut s = format!("{:>9.1} мс {:<5} {}", t.t_ms, t.op, t.note);
    if let Some(tx) = &t.tx {
        s.push_str(&format!(" | TX {}", tx));
    }
    if let Some(rx) = &t.rx {
        s.push_str(&format!(" | RX {}", rx));
    }
    if !t.ok {
        s.push_str(" | ОШИБКА");
    }
    s
}

/// Markdown snapshot of the engine for an AI assistant or an issue. It holds no
/// secrets: the app keeps none. The user edits it before copying.
pub fn report(e: &mut Engine, log_tail: usize) -> String {
    let st = e.state();
    let mut s = String::new();
    s.push_str(&format!("# DigiPot Studio {} — снимок для анализа\n\n", about::VERSION));
    s.push_str("Кристалл: Microchip MCP4161 на DIGI POT click (MIKROE-923), SPI.\n");
    let src = if st.link.kind == "sim" {
        "виртуальный кристалл (симулятор на ПК)"
    } else {
        "USB-мост и физическая плата"
    };
    s.push_str(&format!("Источник данных: {} — {} ({}).\n", src, st.link.name, st.link.detail));
    if let Some(err) = &st.link_error {
        s.push_str(&format!("Последняя ошибка связи: {}\n", err));
    }
    s.push_str(&format!(
        "Автозапись: {}. Записей EEPROM за сеанс: {}.\n\n",
        if st.auto_apply { "вкл" } else { "выкл" },
        st.ee_writes
    ));

    let set = &st.settings;
    s.push_str("## Условия на плате\n\n");
    s.push_str(&format!(
        "RAB ном. {:.0} Ом, VDD {:.2} В, VA {:.2} В, VB {:.2} В, нагрузка {}, RW {:.0} Ом, {:.1} °C\n\n",
        set.rab_nominal,
        set.vdd,
        set.va,
        set.vb,
        if set.load_ohm > 0.0 { format!("{:.0} Ом", set.load_ohm) } else { "нет".into() },
        set.rw_ohm,
        set.temp_c
    ));

    s.push_str("## Регистры\n\n| Адрес | Имя | Задано | В кристалле | Прочитано |\n|---|---|---|---|---|\n");
    for (r, def) in REGS.iter().enumerate() {
        let dev = st.dev_regs.map(|d| format!("{:03X}h", d[r])).unwrap_or_else(|| "?".into());
        let rb = match (st.readback.words[r], st.readback.matches[r]) {
            (Some(v), Some(true)) => format!("{:03X}h ✓", v),
            (Some(v), _) => format!("{:03X}h ≠", v),
            _ => "—".into(),
        };
        s.push_str(&format!("| {:02X}h | {} | {:03X}h | {} | {} |\n", def.addr, def.name, st.desired[r], dev, rb));
    }

    s.push_str("\n## Расчёт\n\n");
    for m in &st.derived.metrics {
        s.push_str(&format!("- {}: {:.6} {}\n", m.label, m.value, m.unit));
    }
    if let Some(mt) = &st.meter {
        s.push_str(&format!(
            "- Виртуальный мультиметр (не замер платы): RAB {:.1} Ом, RWB {:.1} Ом, VW {:.4} В\n",
            mt.rab, mt.rwb, mt.vw
        ));
    }
    if !st.derived.issues.is_empty() {
        s.push_str("\n## Замечания модели\n\n");
        for i in &st.derived.issues {
            s.push_str(&format!("- [{}] {}\n", i.level, i.text));
        }
    }

    let k = &st.stats;
    s.push_str("\n## Обмен (измерено на ПК, включая драйвер и мост)\n\n");
    s.push_str(&format!(
        "Кадров {}, ошибок связи {}, отклонено симулятором {}; время кадра: последнее {}, мин {}, сред {}, макс {}\n",
        k.frames,
        k.link_errors,
        k.sim_errors,
        us(k.last_us),
        us(k.min_us),
        us(k.mean_us),
        us(k.max_us)
    ));

    let head = e.log_head();
    let since = head.saturating_sub(log_tail as u64);
    let lines: Vec<String> = e.log_since(since).map(txn_line).collect();
    s.push_str(&format!("\n## Журнал шины (последние {})\n\n```text\n", lines.len()));
    for l in lines {
        s.push_str(&l);
        s.push('\n');
    }
    s.push_str("```\n\n## Вопрос\n\n<опишите, что наблюдаете и что ожидали>\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selftest_passes_on_the_virtual_chip() {
        let r = selftest(&Settings::default());
        for c in &r.checks {
            assert!(c.ok, "{}: {}", c.name, c.detail);
        }
        assert_eq!(r.passed, CHECKS.len());
        assert_eq!(r.source, "virtual");
    }

    #[test]
    fn selftest_never_touches_the_active_link() {
        let mut e = Engine::new(None);
        let frames = e.state().stats.frames;
        let head = e.log_head();
        let r = e.handle("selftest", json!({})).unwrap();
        assert_eq!(r["passed"].as_u64().unwrap() as usize, CHECKS.len());
        assert_eq!(e.state().stats.frames, frames, "no frame went to the active link");
        let added: Vec<&Txn> = e.log_since(head).collect();
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].op, "note");
    }

    #[test]
    fn stats_count_frames_and_sim_errors() {
        let mut e = Engine::new(None);
        e.handle("reset_stats", json!({})).unwrap();
        e.handle("read_register", json!({ "index": regs::R_WIPER0 })).unwrap();
        e.handle("raw", json!({ "hex": "44" })).unwrap();
        let k = e.state().stats;
        assert_eq!((k.frames, k.sim_errors, k.link_errors), (2, 1, 0));
        assert!(k.min_us.unwrap() <= k.max_us.unwrap());
        assert_eq!(k.source, "pc");
    }

    #[test]
    fn report_has_version_source_and_registers() {
        let mut e = Engine::new(None);
        let t = e.handle("diag_report", json!({ "log": 5 })).unwrap()["text"].as_str().unwrap().to_string();
        assert!(t.contains(about::VERSION));
        assert!(t.contains("виртуальный кристалл"));
        for def in REGS {
            assert!(t.contains(def.name), "{}", def.name);
        }
    }
}
