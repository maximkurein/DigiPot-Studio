//! Oscilloscope and sessions: periodic samples of the engine state, event
//! marks from the bus log, triggers, A/B comparison, JSONL sessions and CSV.
//!
//! Recording only reads what the engine already knows (model values, the
//! simulator's meter, link statistics). It never sends a frame to the link, and
//! a loaded session is plain data: replaying or comparing it cannot command the
//! board. The sample rate follows whoever polls the engine (the web UI every
//! 350 ms, the egui worker on every job and every 350 ms when idle), so each
//! session reports the observed rate and the gaps instead of trusting the
//! requested interval.

use serde::{Deserialize, Serialize};

/// Most samples kept in one session (about an hour at 350 ms).
pub const MAX_SAMPLES: usize = 12_000;
const MAX_MARKS: usize = 4_000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Sample {
    /// Time from the first sample of the session, ms (PC clock).
    pub t_ms: f64,
    pub code: u32,
    /// Model R_WB, Ω.
    pub rwb: f64,
    /// Model V_W, V.
    pub vw: f64,
    /// Virtual multimeter (simulator only), V and Ω.
    #[serde(default)]
    pub meter_vw: Option<f64>,
    #[serde(default)]
    pub meter_rwb: Option<f64>,
    /// Last frame time on the PC, µs.
    #[serde(default)]
    pub frame_us: Option<f64>,
    pub link_errors: u64,
    pub sim_errors: u64,
    /// A register read back differently from what was written.
    #[serde(default)]
    pub mismatch: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Mark {
    pub t_ms: f64,
    /// "write" | "read" | "error" | "trigger" | "note"
    pub kind: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Trigger {
    /// "error" (link or simulator error), "mismatch" (readback), "frame_us_above",
    /// "code_above", "code_below"
    pub kind: String,
    #[serde(default)]
    pub value: f64,
    /// Stop recording when the trigger fires.
    #[serde(default)]
    pub stop: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub name: String,
    pub version: String,
    /// "sim" | "serial" — where the data came from.
    pub source: String,
    pub interval_ms: f64,
    pub samples: Vec<Sample>,
    pub marks: Vec<Mark>,
    /// Time the trigger fired, ms.
    #[serde(default)]
    pub fired_ms: Option<f64>,
}

/// Per-channel numbers of one session.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChannelStats {
    pub key: String,
    pub label: String,
    pub unit: String,
    pub n: usize,
    pub mean: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SessionStats {
    pub name: String,
    pub source: String,
    pub n: usize,
    pub duration_ms: f64,
    /// Samples per second actually observed.
    pub rate_hz: Option<f64>,
    /// Intervals longer than twice the median interval.
    pub gaps: usize,
    pub errors: usize,
    pub channels: Vec<ChannelStats>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Compare {
    pub a: Option<SessionStats>,
    pub b: Option<SessionStats>,
    /// (key, B mean − A mean) where both exist.
    pub delta: Vec<(String, f64)>,
}

pub const CHANNELS: &[(&str, &str, &str)] = &[
    ("code", "Код N", ""),
    ("rwb", "R_WB (модель)", "Ω"),
    ("vw", "V_W (модель)", "V"),
    ("meter_vw", "V_W (мультиметр симулятора)", "V"),
    ("meter_rwb", "R_WB (мультиметр симулятора)", "Ω"),
    ("frame_us", "Время кадра (ПК)", "µs"),
];

pub fn channel(s: &Sample, key: &str) -> Option<f64> {
    match key {
        "code" => Some(s.code as f64),
        "rwb" => Some(s.rwb),
        "vw" => Some(s.vw),
        "meter_vw" => s.meter_vw,
        "meter_rwb" => s.meter_rwb,
        "frame_us" => s.frame_us,
        _ => None,
    }
}

impl Trigger {
    pub fn validate(&self) -> Result<(), String> {
        match self.kind.as_str() {
            "error" | "mismatch" | "frame_us_above" | "code_above" | "code_below" => Ok(()),
            k => Err(format!("неизвестный триггер {}", k)),
        }
    }

    /// Does `s` fire the trigger, given the previous sample?
    pub fn fires(&self, prev: Option<&Sample>, s: &Sample) -> bool {
        match self.kind.as_str() {
            "error" => prev.is_some_and(|p| s.link_errors > p.link_errors || s.sim_errors > p.sim_errors),
            "mismatch" => s.mismatch,
            "frame_us_above" => s.frame_us.is_some_and(|f| f > self.value),
            "code_above" => s.code as f64 > self.value,
            "code_below" => (s.code as f64) < self.value,
            _ => false,
        }
    }

    pub fn describe(&self) -> String {
        match self.kind.as_str() {
            "error" => "ошибка связи или отказ симулятора".into(),
            "mismatch" => "расхождение при сверке чтением".into(),
            "frame_us_above" => format!("время кадра > {:.0} мкс", self.value),
            "code_above" => format!("код > {:.0}", self.value),
            "code_below" => format!("код < {:.0}", self.value),
            k => k.into(),
        }
    }
}

impl Session {
    pub fn duration_ms(&self) -> f64 {
        self.samples.last().map(|s| s.t_ms).unwrap_or(0.0)
    }

    pub fn push_mark(&mut self, m: Mark) {
        self.marks.push(m);
        if self.marks.len() > MAX_MARKS {
            self.marks.remove(0);
        }
    }

    pub fn stats(&self) -> SessionStats {
        let n = self.samples.len();
        let mut dts: Vec<f64> = self.samples.windows(2).map(|w| w[1].t_ms - w[0].t_ms).collect();
        dts.sort_by(|a, b| a.total_cmp(b));
        let median = dts.get(dts.len() / 2).copied();
        let gaps = median.map_or(0, |m| dts.iter().filter(|&&d| d > 2.0 * m).count());
        let dur = self.duration_ms();
        let channels = CHANNELS
            .iter()
            .map(|(key, label, unit)| {
                let v: Vec<f64> = self.samples.iter().filter_map(|s| channel(s, key)).collect();
                let mean = (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
                ChannelStats {
                    key: key.to_string(),
                    label: label.to_string(),
                    unit: unit.to_string(),
                    n: v.len(),
                    mean,
                    min: v.iter().copied().reduce(f64::min),
                    max: v.iter().copied().reduce(f64::max),
                }
            })
            .collect();
        SessionStats {
            name: self.name.clone(),
            source: self.source.clone(),
            n,
            duration_ms: dur,
            rate_hz: (n > 1 && dur > 0.0).then(|| (n - 1) as f64 / (dur / 1000.0)),
            gaps,
            errors: self.marks.iter().filter(|m| m.kind == "error").count(),
            channels,
        }
    }

    fn in_range(t: f64, from: Option<f64>, to: Option<f64>) -> bool {
        from.is_none_or(|f| t >= f) && to.is_none_or(|x| t <= x)
    }

    /// CSV of the samples between `from` and `to` (ms, inclusive).
    pub fn csv(&self, from: Option<f64>, to: Option<f64>) -> String {
        let opt = |v: Option<f64>| v.map(|x| format!("{}", x)).unwrap_or_default();
        let mut s =
            String::from("t_ms,code,rwb_ohm,vw_v,meter_vw_v,meter_rwb_ohm,frame_us,link_errors,sim_errors,mismatch\n");
        for x in self.samples.iter().filter(|x| Self::in_range(x.t_ms, from, to)) {
            s.push_str(&format!(
                "{:.1},{},{},{},{},{},{},{},{},{}\n",
                x.t_ms,
                x.code,
                x.rwb,
                x.vw,
                opt(x.meter_vw),
                opt(x.meter_rwb),
                opt(x.frame_us),
                x.link_errors,
                x.sim_errors,
                u8::from(x.mismatch)
            ));
        }
        s
    }

    /// JSONL: a header line, then one line per sample and per mark.
    pub fn jsonl(&self) -> String {
        let head = serde_json::json!({
            "type": "session", "name": self.name, "version": self.version, "source": self.source,
            "interval_ms": self.interval_ms, "fired_ms": self.fired_ms,
        });
        let mut s = format!("{}\n", head);
        for x in &self.samples {
            let mut v = serde_json::to_value(x).unwrap_or_default();
            v["type"] = "sample".into();
            s.push_str(&format!("{}\n", v));
        }
        for m in &self.marks {
            let mut v = serde_json::to_value(m).unwrap_or_default();
            v["type"] = "mark".into();
            s.push_str(&format!("{}\n", v));
        }
        s
    }

    pub fn from_jsonl(text: &str) -> Result<Session, String> {
        let mut out = Session::default();
        let mut head = false;
        for (i, line) in text.lines().map(str::trim).enumerate().filter(|(_, l)| !l.is_empty()) {
            let v: serde_json::Value =
                serde_json::from_str(line).map_err(|e| format!("строка {}: не JSON ({})", i + 1, e))?;
            match v["type"].as_str() {
                Some("session") => {
                    head = true;
                    out.name = v["name"].as_str().unwrap_or("сеанс").into();
                    out.version = v["version"].as_str().unwrap_or("").into();
                    out.source = v["source"].as_str().unwrap_or("").into();
                    out.interval_ms = v["interval_ms"].as_f64().unwrap_or(0.0);
                    out.fired_ms = v["fired_ms"].as_f64();
                }
                Some("sample") => {
                    let s: Sample = serde_json::from_value(v).map_err(|e| format!("строка {}: {}", i + 1, e))?;
                    if out.samples.len() < MAX_SAMPLES {
                        out.samples.push(s);
                    }
                }
                Some("mark") => {
                    let m: Mark = serde_json::from_value(v).map_err(|e| format!("строка {}: {}", i + 1, e))?;
                    out.push_mark(m);
                }
                _ => return Err(format!("строка {}: неизвестный тип записи", i + 1)),
            }
        }
        if !head {
            return Err("нет заголовка сеанса (первая строка {\"type\":\"session\"…})".into());
        }
        out.samples.sort_by(|a, b| a.t_ms.total_cmp(&b.t_ms));
        Ok(out)
    }
}

/// Live recording plus the two comparison slots (A, B).
#[derive(Default)]
pub struct Recorder {
    pub on: bool,
    pub interval_ms: f64,
    pub trigger: Option<Trigger>,
    pub live: Session,
    pub slots: [Option<Session>; 2],
    /// Bumped on every change, so a UI can skip unchanged copies.
    pub rev: u64,
    /// Newest bus-log id already turned into a mark.
    pub log_cursor: u64,
    /// Engine clock (ms) at the first sample; marks are placed relative to it.
    start_engine_ms: Option<f64>,
    last_engine_ms: Option<f64>,
}

/// Small summary that travels with every engine state.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ScopeStatus {
    pub on: bool,
    pub n: usize,
    pub interval_ms: f64,
    pub duration_ms: f64,
    pub fired_ms: Option<f64>,
    pub trigger: Option<String>,
    pub rev: u64,
    /// (name, samples) of slots A and B.
    pub slots: [Option<(String, usize)>; 2],
}

/// Copy of the recorder for a native UI.
#[derive(Clone, Debug, Default)]
pub struct ScopeData {
    pub status: ScopeStatus,
    pub live: Session,
    pub slots: [Option<Session>; 2],
}

impl Recorder {
    pub fn data(&self) -> ScopeData {
        ScopeData { status: self.status(), live: self.live.clone(), slots: self.slots.clone() }
    }

    pub fn start(&mut self, name: String, source: &str, interval_ms: f64, trigger: Option<Trigger>, log_head: u64) {
        self.live = Session {
            name,
            version: crate::about::VERSION.into(),
            source: source.into(),
            interval_ms,
            ..Default::default()
        };
        self.on = true;
        self.interval_ms = interval_ms;
        self.trigger = trigger;
        self.log_cursor = log_head;
        self.start_engine_ms = None;
        self.last_engine_ms = None;
        self.rev += 1;
    }

    pub fn stop(&mut self) {
        self.on = false;
        self.rev += 1;
    }

    /// Is a sample due at engine time `now_ms`?
    pub fn due(&self, now_ms: f64) -> bool {
        self.on && self.last_engine_ms.is_none_or(|l| now_ms - l >= self.interval_ms)
    }

    /// Engine time → session time.
    pub fn rel(&self, engine_ms: f64) -> f64 {
        engine_ms - self.start_engine_ms.unwrap_or(engine_ms)
    }

    /// Add a sample taken at engine time `now_ms` plus marks (already relative).
    pub fn add(&mut self, now_ms: f64, mut sample: Sample, marks: Vec<Mark>) {
        if self.start_engine_ms.is_none() {
            self.start_engine_ms = Some(now_ms);
        }
        self.last_engine_ms = Some(now_ms);
        sample.t_ms = self.rel(now_ms);
        for m in marks {
            self.live.push_mark(m);
        }
        if let Some(tr) = self.trigger.clone() {
            if self.live.fired_ms.is_none() && tr.fires(self.live.samples.last(), &sample) {
                self.live.fired_ms = Some(sample.t_ms);
                self.live.push_mark(Mark { t_ms: sample.t_ms, kind: "trigger".into(), text: tr.describe() });
                if tr.stop {
                    self.on = false;
                }
            }
        }
        self.live.samples.push(sample);
        if self.live.samples.len() >= MAX_SAMPLES {
            self.on = false;
            self.live.push_mark(Mark {
                t_ms: self.live.duration_ms(),
                kind: "note".into(),
                text: format!("запись остановлена: {} замеров", MAX_SAMPLES),
            });
        }
        self.rev += 1;
    }

    pub fn status(&self) -> ScopeStatus {
        ScopeStatus {
            on: self.on,
            n: self.live.samples.len(),
            interval_ms: self.interval_ms,
            duration_ms: self.live.duration_ms(),
            fired_ms: self.live.fired_ms,
            trigger: self.trigger.as_ref().map(Trigger::describe),
            rev: self.rev,
            slots: std::array::from_fn(|i| self.slots[i].as_ref().map(|s| (s.name.clone(), s.samples.len()))),
        }
    }

    pub fn slot_index(name: &str) -> Result<usize, String> {
        match name {
            "A" | "a" => Ok(0),
            "B" | "b" => Ok(1),
            x => Err(format!("слот {} — ожидается A или B", x)),
        }
    }

    /// "live", "A" or "B".
    pub fn session(&self, which: &str) -> Result<&Session, String> {
        if which == "live" {
            return Ok(&self.live);
        }
        self.slots[Self::slot_index(which)?].as_ref().ok_or_else(|| format!("слот {} пуст", which))
    }
}

pub fn compare(a: Option<&Session>, b: Option<&Session>) -> Compare {
    let (sa, sb) = (a.map(Session::stats), b.map(Session::stats));
    let mut delta = vec![];
    if let (Some(x), Some(y)) = (&sa, &sb) {
        for (cx, cy) in x.channels.iter().zip(&y.channels) {
            if let (Some(ma), Some(mb)) = (cx.mean, cy.mean) {
                delta.push((cx.key.clone(), mb - ma));
            }
        }
    }
    Compare { a: sa, b: sb, delta }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(t: f64, code: u32) -> Sample {
        Sample {
            t_ms: t,
            code,
            rwb: code as f64 * 10.0,
            vw: code as f64 / 100.0,
            meter_vw: None,
            meter_rwb: None,
            frame_us: Some(50.0),
            link_errors: 0,
            sim_errors: 0,
            mismatch: false,
        }
    }

    fn session(name: &str, codes: &[u32]) -> Session {
        Session {
            name: name.into(),
            source: "sim".into(),
            interval_ms: 100.0,
            samples: codes.iter().enumerate().map(|(i, &c)| s(i as f64 * 100.0, c)).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn jsonl_round_trip() {
        let mut x = session("A", &[1, 2, 3]);
        x.push_mark(Mark { t_ms: 100.0, kind: "write".into(), text: "WIPER0".into() });
        x.fired_ms = Some(200.0);
        let y = Session::from_jsonl(&x.jsonl()).unwrap();
        assert_eq!(x, y);
        assert!(Session::from_jsonl("{\"type\":\"sample\"}").is_err());
        assert!(Session::from_jsonl("not json").is_err());
    }

    #[test]
    fn stats_rate_gaps_and_compare() {
        let mut a = session("A", &[10, 10, 10, 10]);
        a.samples[3].t_ms = 900.0; // one long pause
        let st = a.stats();
        assert_eq!(st.n, 4);
        assert_eq!(st.gaps, 1);
        assert!((st.rate_hz.unwrap() - 3.0 / 0.9).abs() < 1e-9);
        let b = session("B", &[20, 20]);
        let c = compare(Some(&a), Some(&b));
        let d = c.delta.iter().find(|(k, _)| k == "code").unwrap().1;
        assert_eq!(d, 10.0);
    }

    #[test]
    fn csv_interval() {
        let x = session("A", &[1, 2, 3, 4]);
        let csv = x.csv(Some(100.0), Some(200.0));
        assert_eq!(csv.lines().count(), 3, "header + 2 rows");
        assert!(csv.lines().nth(1).unwrap().starts_with("100.0,2,"));
    }

    #[test]
    fn triggers() {
        let mut p = s(0.0, 10);
        let mut n = s(100.0, 10);
        let t = |k: &str, v: f64| Trigger { kind: k.into(), value: v, stop: false };
        assert!(!t("error", 0.0).fires(Some(&p), &n));
        n.link_errors = 1;
        assert!(t("error", 0.0).fires(Some(&p), &n));
        assert!(t("code_above", 5.0).fires(None, &n));
        assert!(t("code_below", 20.0).fires(None, &n));
        assert!(t("frame_us_above", 40.0).fires(None, &n));
        assert!(!t("frame_us_above", 60.0).fires(None, &n));
        p.mismatch = true;
        assert!(t("mismatch", 0.0).fires(None, &p));
        assert!(t("bogus", 0.0).validate().is_err());
    }
}
