//! Experiments, history and recommendations.
//!
//! A trial is a series of N reads of WIPER0 and STATUS through `Engine::handle`
//! on a private virtual chip set up like the current one (board settings,
//! WIPER0, TCON). Automatic experiments run only there: the active link never
//! gets a frame. A recommendation names its basis, risk, expected effect, how to
//! check it and how to roll it back; "try" runs a baseline and a patched trial on
//! the virtual chip, "apply" is a separate user action that only changes model
//! settings (never EEPROM). Measurements are kept in a small JSON history.

use crate::api::{Engine, State};
use crate::model::Settings;
use crate::regs;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Instant;

const HISTORY_CAP: usize = 200;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Measurement {
    pub id: u64,
    /// Unix time, s.
    pub time: u64,
    pub label: String,
    #[serde(default)]
    pub note: String,
    /// "virtual" — every trial runs on a private simulator.
    pub source: String,
    pub settings: Settings,
    pub code: u32,
    pub n: usize,
    /// Reads rejected (CMDERR) or answered with a different value.
    pub errors: usize,
    pub frame_us_mean: Option<f64>,
    pub frame_us_max: Option<f64>,
    /// Model values at `code`.
    pub rwb: f64,
    pub vw: f64,
    /// Virtual multimeter on the simulated part.
    pub meter_rwb: Option<f64>,
    pub meter_vw: Option<f64>,
    /// (meter − model) / model for R_WB, %.
    pub dev_pct: Option<f64>,
    pub issues: Vec<String>,
    pub ms: f64,
    /// Recommendation this trial belongs to, and "before" | "after".
    #[serde(default)]
    pub advice: Option<String>,
    #[serde(default)]
    pub phase: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Advice {
    pub id: String,
    pub title: String,
    /// Why: the observation it is based on.
    pub basis: String,
    pub risk: String,
    pub effect: String,
    pub check: String,
    pub rollback: String,
    /// Settings patch that the virtual trial and "apply" use; `None` = a
    /// manual step on the bench (wiring, cable) that the app cannot try.
    pub patch: Option<Value>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TryResult {
    pub advice: Advice,
    pub before: Measurement,
    pub after: Measurement,
    /// (what, after − before).
    pub delta: Vec<(String, f64)>,
}

#[derive(Default)]
pub struct Lab {
    pub history: Vec<Measurement>,
    path: Option<PathBuf>,
    next_id: u64,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Lab {
    pub fn open(path: Option<PathBuf>) -> Lab {
        let history: Vec<Measurement> = path
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let next_id = history.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        Lab { history, path, next_id }
    }

    fn save(&self) {
        if let Some(p) = &self.path {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(p, serde_json::to_string_pretty(&self.history).unwrap_or_default());
        }
    }

    pub fn push(&mut self, mut m: Measurement) -> Measurement {
        m.id = self.next_id;
        self.next_id += 1;
        self.history.push(m.clone());
        if self.history.len() > HISTORY_CAP {
            self.history.remove(0);
        }
        self.save();
        m
    }

    pub fn note(&mut self, id: u64, note: String) -> bool {
        let Some(m) = self.history.iter_mut().find(|m| m.id == id) else { return false };
        m.note = note;
        self.save();
        true
    }

    pub fn delete(&mut self, id: u64) -> bool {
        let n = self.history.len();
        self.history.retain(|m| m.id != id);
        self.save();
        self.history.len() != n
    }

    pub fn clear(&mut self) {
        self.history.clear();
        self.save();
    }

    pub fn get(&self, id: u64) -> Option<&Measurement> {
        self.history.iter().find(|m| m.id == id)
    }
}

/// Settings with a JSON patch applied (unknown keys are an error).
pub fn patched(s: &Settings, patch: Option<&Value>) -> Result<Settings, String> {
    let mut v = serde_json::to_value(s).map_err(|e| e.to_string())?;
    if let Some(Value::Object(p)) = patch {
        for (k, x) in p {
            if v.get(k).is_none() {
                return Err(format!("неизвестная настройка {}", k));
            }
            v[k] = x.clone();
        }
    }
    serde_json::from_value(v).map_err(|e| e.to_string())
}

/// N reads of WIPER0 and STATUS on a private virtual chip set up like `st`.
pub fn trial(st: &State, settings: &Settings, n: usize, label: &str) -> Measurement {
    let t0 = Instant::now();
    let n = n.clamp(1, 1000);
    let mut e = Engine::new(None);
    let patch = serde_json::to_value(settings).unwrap_or(Value::Null);
    let _ = e.handle("set_settings", json!({ "patch": patch }));
    let code = st.desired[regs::R_WIPER0];
    let _ = e.handle("set_register", json!({ "index": regs::R_TCON, "value": st.desired[regs::R_TCON] }));
    let _ = e.handle("set_register", json!({ "index": regs::R_WIPER0, "value": code }));
    let _ = e.handle("apply", json!({}));
    let _ = e.handle("reset_stats", json!({}));
    let mut errors = 0;
    for _ in 0..n {
        match e.handle("read_register", json!({ "index": regs::R_WIPER0 })) {
            Ok(v) if v["value"].as_u64() == Some(code as u64) => {}
            _ => errors += 1,
        }
        if e.handle("read_register", json!({ "index": regs::R_STATUS })).is_err() {
            errors += 1;
        }
    }
    let s = e.state();
    let metric = |k: &str| s.derived.metrics.iter().find(|m| m.key == k).map(|m| m.value).unwrap_or(0.0);
    let rwb = metric("rwb");
    let meter_rwb = s.meter.as_ref().map(|m| m.rwb);
    Measurement {
        id: 0,
        time: now(),
        label: label.to_string(),
        note: String::new(),
        source: "virtual".into(),
        settings: settings.clone(),
        code,
        n,
        errors,
        frame_us_mean: s.stats.mean_us,
        frame_us_max: s.stats.max_us,
        rwb,
        vw: metric("vw"),
        meter_rwb,
        meter_vw: s.meter.as_ref().map(|m| m.vw),
        dev_pct: meter_rwb.filter(|_| rwb > 0.0).map(|m| (m - rwb) / rwb * 100.0),
        issues: s.derived.issues.iter().filter(|i| i.level != "info").map(|i| i.text.clone()).collect(),
        ms: t0.elapsed().as_secs_f64() * 1e3,
        advice: None,
        phase: None,
    }
}

/// Recommendations for the current state, most important first.
pub fn advise(st: &State, last: Option<&Measurement>) -> Vec<Advice> {
    let s = &st.settings;
    let mut out = vec![];
    let issue = |needle: &str| st.derived.issues.iter().find(|i| i.level == "error" && i.text.contains(needle));

    if let Some(i) = issue("Ток через цепочку") {
        let va = (s.vb + 2.4e-3 * s.rab_nominal * 0.8).min(s.vdd);
        out.push(Advice {
            id: "iab".into(),
            title: "Снизить напряжение на A".into(),
            basis: i.text.clone(),
            risk: "Перегрев и повреждение резистивной цепочки при токе выше 2.5 мА (абсолютный максимум).".into(),
            effect: format!("VA {:.2} → {:.2} В, ток A→B в пределах 2.5 мА с запасом по допуску R_AB −20 %.", s.va, va),
            check: "Замечание о токе исчезает, на плате — ток через A мультиметром.".into(),
            rollback: format!("Вернуть VA = {:.2} В в «Потенциометре».", s.va),
            patch: Some(json!({ "va": (va * 100.0).floor() / 100.0 })),
        });
    }
    if let Some(i) = issue("Нагрузка") {
        let load = 2.5_f64.max(s.vdd / 2.0e-3).ceil();
        out.push(Advice {
            id: "load".into(),
            title: "Увеличить сопротивление нагрузки на W".into(),
            basis: i.text.clone(),
            risk: "Ток движка выше 2.5 мА в крайних положениях.".into(),
            effect: format!("Нагрузка {:.0} → {:.0} Ом: ток движка не выше VDD / R_нагр ≈ 2 мА.", s.load_ohm, load),
            check: "Замечание о нагрузке исчезает; на плате — буфер на ОУ или нагрузка не меньше этой.".into(),
            rollback: format!("Вернуть нагрузку {:.0} Ом.", s.load_ohm),
            patch: Some(json!({ "load_ohm": load })),
        });
    }
    if let Some(i) = st.derived.issues.iter().find(|i| i.text.contains("проседает выход")) {
        let load = (st.derived.calc.p.rout * 100.0).ceil();
        out.push(Advice {
            id: "sag".into(),
            title: "Нагрузка не меньше 100 × R_out".into(),
            basis: i.text.clone(),
            risk: "Низкий: делитель работает, но V_W ниже расчётного без нагрузки.".into(),
            effect: format!("Нагрузка ≥ {:.0} Ом: просадка меньше 1 %.", load),
            check: "Сравнить V_W с нагрузкой и без в «Потенциометре», на плате — вольтметром.".into(),
            rollback: format!("Вернуть нагрузку {:.0} Ом.", s.load_ohm),
            patch: Some(json!({ "load_ohm": load })),
        });
    }
    if let Some(m) = last.filter(|m| m.dev_pct.is_some_and(|d| d.abs() > 3.0)) {
        let measured = m.meter_rwb.unwrap_or(0.0);
        let rab = if m.code > 0 { ((measured - s.rw_ohm) * 256.0 / m.code as f64).round() } else { s.rab_nominal };
        if m.code > 0 && rab > 0.0 {
            out.push(Advice {
                id: "rab".into(),
                title: "Уточнить R_AB по замеру".into(),
                basis: format!(
                    "Мультиметр показывает R_WB на {:+.1} % от модели при коде {} ({} Ом против {} Ом): у этого экземпляра R_AB отличается от номинала (допуск ±20 %).",
                    m.dev_pct.unwrap_or(0.0),
                    m.code,
                    measured.round(),
                    m.rwb.round()
                ),
                risk: "Низкий: меняется только модель, на плату ничего не пишется.".into(),
                effect: format!("R_AB в модели {:.0} → {:.0} Ом, расхождение с мультиметром около 0 %.", s.rab_nominal, rab),
                check: "Повторить опыт: отклонение R_WB должно стать меньше 1 %. На плате — R_AB мультиметром между A и B.".into(),
                rollback: format!("Вернуть R_AB = {:.0} Ом.", s.rab_nominal),
                // the simulated part is defined relative to the nominal: keep the
                // same part (same actual R_AB) when the nominal changes
                patch: Some(json!({
                    "rab_nominal": rab,
                    "sim_rab_dev_pct": (s.rab_nominal * (1.0 + s.sim_rab_dev_pct / 100.0) / rab - 1.0) * 100.0,
                })),
            });
        }
    }
    if st.readback.matches.contains(&Some(false)) {
        out.push(Advice {
            id: "readback".into(),
            title: "Проверить линию SDI/SDO и CS".into(),
            basis: "Сверка чтением: значение в кристалле отличается от записанного.".into(),
            risk: "Конфигурация на плате может быть не той, что на экране.".into(),
            effect: "После исправления «Прочитать всё» даёт ✓ у всех регистров.".into(),
            check: "«Регистры» → «Прочитать всё»; в журнале шины нет ответов из одних единиц.".into(),
            rollback: "Не требуется: это проверка проводки.".into(),
            patch: None,
        });
    }
    if st.stats.link_errors > 0 {
        out.push(Advice {
            id: "link".into(),
            title: "Устранить ошибки связи с мостом".into(),
            basis: format!("{} ошибок связи за {} кадров.", st.stats.link_errors, st.stats.frames),
            risk: "Часть записей могла не дойти до кристалла.".into(),
            effect: "Ноль ошибок в статистике обмена.".into(),
            check: "«Диагностика» → «Сбросить статистику», 10 раз «Прочитать всё», ошибок связи 0.".into(),
            rollback: "Не требуется.".into(),
            patch: None,
        });
    }
    if st.ee_writes >= 10 {
        out.push(Advice {
            id: "eeprom".into(),
            title: "Реже писать EEPROM".into(),
            basis: format!("{} записей EEPROM за сеанс.", st.ee_writes),
            risk: "Ресурс ~1 млн циклов на ячейку; частая запись сокращает срок службы.".into(),
            effect: "Подбор значения в WIPER0 (оперативный регистр), одна запись NV_WIPER0 в конце.".into(),
            check: "Счётчик записей EEPROM растёт только при сохранении итогового значения.".into(),
            rollback: "Не требуется.".into(),
            patch: None,
        });
    }
    if (s.temp_c - 25.0).abs() > 10.0 {
        out.push(Advice {
            id: "temp".into(),
            title: "Повторить опыт при 25 °C для сравнения".into(),
            basis: format!("Температура в модели {:.0} °C: R_AB дрейфует (температурный коэффициент).", s.temp_c),
            risk: "Низкий: сравнение замеров при разной температуре вводит в заблуждение.".into(),
            effect: "Замеры до и после изменения сделаны в одинаковых условиях.".into(),
            check: "В истории у сравниваемых замеров одинаковая температура.".into(),
            rollback: format!("Вернуть {:.0} °C.", s.temp_c),
            patch: Some(json!({ "temp_c": 25.0 })),
        });
    }
    out
}

fn delta(b: &Measurement, a: &Measurement) -> Vec<(String, f64)> {
    let mut d = vec![
        ("Ошибки".to_string(), a.errors as f64 - b.errors as f64),
        ("R_WB (модель), Ом".to_string(), a.rwb - b.rwb),
        ("V_W (модель), В".to_string(), a.vw - b.vw),
        ("Замечаний модели".to_string(), a.issues.len() as f64 - b.issues.len() as f64),
    ];
    if let (Some(x), Some(y)) = (b.dev_pct, a.dev_pct) {
        d.push(("Отклонение мультиметра, %".to_string(), y - x));
    }
    if let (Some(x), Some(y)) = (b.frame_us_mean, a.frame_us_mean) {
        d.push(("Время кадра (ПК), мкс".to_string(), y - x));
    }
    d
}

/// Baseline and patched trial on the virtual chip.
pub fn try_advice(st: &State, adv: &Advice, n: usize) -> Result<TryResult, String> {
    let patch = adv.patch.as_ref().ok_or("эту рекомендацию проверяют на плате вручную — опыта на симуляторе нет")?;
    let after_s = patched(&st.settings, Some(patch))?;
    let mut before = trial(st, &st.settings, n, &format!("{} — до", adv.title));
    let mut after = trial(st, &after_s, n, &format!("{} — после", adv.title));
    for (m, ph) in [(&mut before, "before"), (&mut after, "after")] {
        m.advice = Some(adv.id.clone());
        m.phase = Some(ph.into());
    }
    let delta = delta(&before, &after);
    Ok(TryResult { advice: adv.clone(), before, after, delta })
}

/// Differences between two stored measurements (B − A).
pub fn compare(a: &Measurement, b: &Measurement) -> Vec<(String, f64)> {
    delta(a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trial_runs_on_its_own_chip() {
        let mut e = Engine::new(None);
        e.handle("goto", json!({"target": "code", "value": 100})).unwrap();
        let st = e.state();
        let frames = st.stats.frames;
        let m = trial(&st, &st.settings, 10, "исходный");
        assert_eq!((m.n, m.errors, m.code), (10, 0, 100));
        assert!(m.meter_rwb.is_some() && m.dev_pct.is_some());
        assert_eq!(e.state().stats.frames, frames, "the active link got nothing");
    }

    #[test]
    fn rab_advice_reduces_the_deviation() {
        let mut e = Engine::new(None);
        e.handle("set_settings", json!({"patch": {"sim_rab_dev_pct": 12.0}})).unwrap();
        e.handle("goto", json!({"target": "code", "value": 200})).unwrap();
        let st = e.state();
        let m = trial(&st, &st.settings, 5, "исходный");
        assert!(m.dev_pct.unwrap() > 10.0);
        let adv = advise(&st, Some(&m));
        let rab = adv.iter().find(|a| a.id == "rab").expect("R_AB advice");
        assert!(rab.patch.is_some() && !rab.basis.is_empty() && !rab.rollback.is_empty());
        let r = try_advice(&st, rab, 5).unwrap();
        assert!(r.after.dev_pct.unwrap().abs() < 1.0, "{:?}", r.after.dev_pct);
        assert_eq!(e.state().settings.sim_rab_dev_pct, 12.0, "trying does not change the settings");
    }

    #[test]
    fn current_advice_and_manual_steps() {
        let mut e = Engine::new(None);
        e.handle("set_settings", json!({"patch": {"rab_nominal": 1000.0, "vdd": 5.0, "va": 5.0, "vb": 0.0}})).unwrap();
        let st = e.state();
        let adv = advise(&st, None);
        let a = adv.iter().find(|a| a.id == "iab").expect("current advice");
        let r = try_advice(&st, a, 2).unwrap();
        assert!(r.after.issues.len() < r.before.issues.len());
        let manual = Advice { patch: None, ..a.clone() };
        assert!(try_advice(&st, &manual, 2).is_err());
    }

    #[test]
    fn history_persists() {
        let dir = std::env::temp_dir().join(format!("digipot-lab-{}", std::process::id()));
        let p = dir.join("lab.json");
        let mut lab = Lab::open(Some(p.clone()));
        let e = Engine::new(None).state();
        let m = lab.push(trial(&e, &e.settings, 1, "x"));
        assert!(lab.note(m.id, "заметка".into()));
        let lab2 = Lab::open(Some(p));
        assert_eq!(lab2.history.len(), 1);
        assert_eq!(lab2.history[0].note, "заметка");
        let _ = std::fs::remove_dir_all(dir);
    }
}
