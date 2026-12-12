//! Oscilloscope: record a session over time, cursors, triggers, A/B, CSV.
//! The data comes from the engine's recorder (`Shared::scope`); recording and
//! replay never send a frame to the board.

use crate::app::{Act, Shared};
use crate::fmt::eng;
use crate::widgets::{self as w, Btn};
use digipot_core::scope::{self, Sample, Session};
use eframe::egui::{self, Color32, RichText, Ui};
use egui_plot::{Legend, Line, LineStyle, Plot, PlotPoints, VLine};
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Show {
    Live,
    A,
    B,
    Ab,
}

const KEYS: [(&str, &str, &str); 5] = [
    ("code", "Код N", ""),
    ("rwb", "R_WB (модель)", "Ω"),
    ("vw", "V_W (модель)", "V"),
    ("meter_vw", "V_W (мультиметр симулятора)", "V"),
    ("frame_us", "Время кадра (ПК)", "µs"),
];

const TRIGGERS: [(&str, &str, bool); 6] = [
    ("none", "Без триггера", false),
    ("error", "Ошибка связи или отказ", false),
    ("mismatch", "Расхождение при сверке", false),
    ("frame_us_above", "Время кадра выше, мкс", true),
    ("code_above", "Код выше", true),
    ("code_below", "Код ниже", true),
];

pub struct ScopeState {
    pub show: Show,
    pub keys: [bool; 5],
    pub interval: f64,
    pub trig: usize,
    pub trig_val: f64,
    pub trig_stop: bool,
    /// Cursor positions, % of the shown duration.
    pub cur: [f64; 2],
}

impl Default for ScopeState {
    fn default() -> Self {
        ScopeState {
            show: Show::Live,
            keys: [true, false, true, false, false],
            interval: 350.0,
            trig: 0,
            trig_val: 200.0,
            trig_stop: true,
            cur: [0.0, 100.0],
        }
    }
}

fn sec(ms: f64) -> String {
    if ms < 10_000.0 {
        format!("{:.2} с", ms / 1000.0)
    } else {
        format!("{:.1} с", ms / 1000.0)
    }
}

fn fmt_ch(key: &str, v: Option<f64>) -> String {
    match v {
        Some(x) if x.is_finite() => match key {
            "code" => format!("{:.1}", x),
            "frame_us" => format!("{:.0} мкс", x),
            _ => eng(x, scope::CHANNELS.iter().find(|k| k.0 == key).map(|k| k.2).unwrap_or(""), 4),
        },
        _ => "—".into(),
    }
}

fn color(sh: &Shared, i: usize) -> Color32 {
    let p = sh.pal;
    [p.accent, p.sig, p.clk, p.pwr, p.warn][i]
}

pub fn show(ui: &mut Ui, sh: &Shared, st: &mut ScopeState) {
    let p = sh.pal;
    let status = &sh.scope.status;
    w::page_header(
        ui,
        &p,
        "〰",
        "Осциллограф",
        "Запись сеанса по времени: код, R_WB, V_W, время обмена и события шины. Запись и воспроизведение ничего не посылают плате.",
        |ui| {
            if status.on {
                if w::button(ui, &p, "■ Стоп", Btn::Danger).clicked() {
                    sh.rpc("scope_stop", json!({}));
                }
            } else if w::button(ui, &p, "● Запись", Btn::Primary).clicked() {
                let (kind, _, _) = TRIGGERS[st.trig];
                let trigger = (kind != "none").then(|| json!({ "kind": kind, "value": st.trig_val, "stop": st.trig_stop }));
                st.show = Show::Live;
                st.cur = [0.0, 100.0];
                sh.rpc("scope_start", json!({ "interval_ms": st.interval, "trigger": trigger, "name": "Запись" }));
            }
        },
    );
    w::two_cols(ui, 360.0, st, |ui, st| main(ui, sh, st), |ui, st| side(ui, sh, st));
}

fn session(sh: &Shared, which: Show) -> Option<&Session> {
    match which {
        Show::Live => Some(&sh.scope.live),
        Show::A | Show::Ab => sh.scope.slots[0].as_ref(),
        Show::B => sh.scope.slots[1].as_ref(),
    }
}

fn nearest(s: &Session, t: f64) -> Option<&Sample> {
    s.samples.iter().min_by(|a, b| (a.t_ms - t).abs().total_cmp(&(b.t_ms - t).abs()))
}

fn main(ui: &mut Ui, sh: &Shared, st: &mut ScopeState) {
    let p = sh.pal;
    let status = &sh.scope.status;
    let mut sub = format!("{} замеров · {}", status.n, sec(status.duration_ms));
    if let Some(t) = &status.trigger {
        sub.push_str(&format!(" · триггер: {}", t));
    }
    if let Some(f) = status.fired_ms {
        sub.push_str(&format!(" · сработал на {}", sec(f)));
    }
    let title = if status.on { "Идёт запись" } else { "Сеанс" };
    w::card(ui, &p, title, &sub, |ui| {
        ui.horizontal_wrapped(|ui| {
            let mut opts = vec![(Show::Live, "Запись")];
            if status.slots[0].is_some() {
                opts.push((Show::A, "A"));
            }
            if status.slots[1].is_some() {
                opts.push((Show::B, "B"));
            }
            if status.slots[0].is_some() && status.slots[1].is_some() {
                opts.push((Show::Ab, "A + B"));
            }
            // a slot may still be loading: show the recording meanwhile, keep the choice
            let cur = if opts.iter().any(|o| o.0 == st.show) { st.show } else { Show::Live };
            if let Some(v) = w::segmented(ui, &p, cur, &opts) {
                st.show = v;
            }
            ui.add_space(8.0);
            for (i, (_, label, _)) in KEYS.iter().enumerate() {
                let on = st.keys[i];
                let b =
                    egui::Button::new(RichText::new(*label).size(11.5).color(if on { color(sh, i) } else { p.muted }))
                        .selected(on);
                if ui.add(b).clicked() {
                    st.keys[i] = !on;
                }
            }
        });
        ui.add_space(6.0);

        let show = if session(sh, st.show).is_some() { st.show } else { Show::Live };
        let shown: Vec<(&str, &Session, bool)> = match show {
            Show::Ab => [("A", sh.scope.slots[0].as_ref(), false), ("B", sh.scope.slots[1].as_ref(), true)]
                .into_iter()
                .filter_map(|(n, s, d)| s.map(|s| (n, s, d)))
                .collect(),
            w => session(sh, w).map(|s| vec![("Запись", s, false)]).unwrap_or_default(),
        };
        if shown.iter().all(|(_, s, _)| s.samples.is_empty()) {
            w::hint_text(
                ui,
                &p,
                p.accent,
                "Нажмите «Запись», затем меняйте код на «Потенциометре» или условия на плате — здесь появятся графики. \
                 Отметки: пунктир — запись на шину, красная — ошибка, жёлтая — триггер.",
            );
            return;
        }
        let dur = shown.iter().map(|(_, s, _)| s.duration_ms()).fold(1.0, f64::max);
        let (from, to) = (st.cur[0] / 100.0 * dur, st.cur[1] / 100.0 * dur);
        let first = shown[0].1;

        for (i, (key, label, unit)) in KEYS.iter().enumerate().filter(|(i, _)| st.keys[*i]) {
            ui.label(
                RichText::new(if unit.is_empty() { label.to_string() } else { format!("{}, {}", label, unit) })
                    .size(11.5)
                    .color(p.muted),
            );
            let unit = *unit;
            Plot::new(("scope", *key))
                .height(140.0)
                .legend(Legend::default().position(egui_plot::Corner::LeftTop))
                .allow_drag(false)
                .allow_zoom(false)
                .allow_scroll(false)
                .allow_boxed_zoom(false)
                .y_axis_min_width(56.0)
                .x_axis_formatter(|m, _| format!("{:.1} с", m.value))
                .y_axis_formatter(
                    move |m, _| if unit.is_empty() { format!("{:.0}", m.value) } else { eng(m.value, unit, 3) },
                )
                .show(ui, |pu| {
                    for (name, s, dashed) in &shown {
                        let pts: PlotPoints = s
                            .samples
                            .iter()
                            .filter_map(|x| scope::channel(x, key).map(|v| [x.t_ms / 1000.0, v]))
                            .collect();
                        let mut l = Line::new(format!("{}: {}", name, label), pts).width(1.8);
                        l = if *dashed {
                            l.color(p.fg2).style(LineStyle::Dashed { length: 5.0 })
                        } else {
                            l.color(color(sh, i))
                        };
                        pu.line(l);
                    }
                    let writes: Vec<_> = first.marks.iter().filter(|m| m.kind == "write").collect();
                    for m in writes.iter().rev().take(40) {
                        pu.vline(
                            VLine::new("", m.t_ms / 1000.0).color(p.line2).style(LineStyle::Dashed { length: 3.0 }),
                        );
                    }
                    for m in first.marks.iter().filter(|m| m.kind == "error" || m.kind == "trigger") {
                        pu.vline(
                            VLine::new("", m.t_ms / 1000.0)
                                .color(if m.kind == "error" { p.err } else { p.warn })
                                .width(1.5),
                        );
                    }
                    for c in [from, to] {
                        pu.vline(VLine::new("", c / 1000.0).color(p.accent).width(1.2));
                    }
                });
        }

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            // two labels (~120 px each) and two sliders must fit the column
            let half = ((ui.available_width() - 280.0) / 2.0).max(80.0);
            ui.spacing_mut().slider_width = half;
            ui.label(RichText::new(format!("Курсор 1: {}", sec(from))).size(11.5).color(p.muted));
            let mut a = st.cur[0];
            if ui.add(egui::Slider::new(&mut a, 0.0..=100.0).show_value(false)).changed() {
                st.cur[0] = a.min(st.cur[1]);
            }
            ui.label(RichText::new(format!("Курсор 2: {}", sec(to))).size(11.5).color(p.muted));
            let mut b = st.cur[1];
            if ui.add(egui::Slider::new(&mut b, 0.0..=100.0).show_value(false)).changed() {
                st.cur[1] = b.max(st.cur[0]);
            }
        });
        if let (Some(c1), Some(c2)) = (nearest(first, from), nearest(first, to)) {
            egui::Grid::new("scope_cursors").striped(true).num_columns(4).spacing([18.0, 4.0]).show(ui, |ui| {
                for h in ["Канал", "Курсор 1", "Курсор 2", "Разница"] {
                    ui.label(RichText::new(h).size(11.5).color(p.muted));
                }
                ui.end_row();
                for (key, label, _) in KEYS {
                    let (a, b) = (scope::channel(c1, key), scope::channel(c2, key));
                    ui.label(RichText::new(label).size(11.5));
                    ui.label(RichText::new(fmt_ch(key, a)).size(11.5).monospace());
                    ui.label(RichText::new(fmt_ch(key, b)).size(11.5).monospace());
                    ui.label(RichText::new(fmt_ch(key, a.zip(b).map(|(a, b)| b - a))).size(11.5).monospace());
                    ui.end_row();
                }
                ui.label(RichText::new("Время").size(11.5));
                ui.label(RichText::new(sec(c1.t_ms)).size(11.5).monospace());
                ui.label(RichText::new(sec(c2.t_ms)).size(11.5).monospace());
                ui.label(RichText::new(sec(c2.t_ms - c1.t_ms)).size(11.5).monospace());
                ui.end_row();
            });
        }
    });

    let [a, b] = &sh.scope.slots;
    if a.is_some() || b.is_some() {
        let c = scope::compare(a.as_ref(), b.as_ref());
        w::card(
            ui,
            &p,
            "⇄ Сравнение A / B",
            "Время отсчитывается от первого замера каждого сеанса",
            |ui| {
                egui::Grid::new("scope_cmp").striped(true).num_columns(4).spacing([18.0, 4.0]).show(ui, |ui| {
                    let name = |s: &Option<scope::SessionStats>| s.as_ref().map(|x| x.name.clone()).unwrap_or_default();
                    for h in [
                        "Показатель".to_string(),
                        format!("A {}", name(&c.a)),
                        format!("B {}", name(&c.b)),
                        "B − A".into(),
                    ] {
                        ui.label(RichText::new(h).size(11.5).color(p.muted));
                    }
                    ui.end_row();
                    let row = |ui: &mut Ui, l: &str, x: String, y: String, d: String| {
                        ui.label(RichText::new(l).size(11.5));
                        ui.label(RichText::new(x).size(11.5).monospace());
                        ui.label(RichText::new(y).size(11.5).monospace());
                        ui.label(RichText::new(d).size(11.5).monospace());
                        ui.end_row();
                    };
                    let f = |s: &Option<scope::SessionStats>, g: &dyn Fn(&scope::SessionStats) -> String| {
                        s.as_ref().map(g).unwrap_or_else(|| "—".into())
                    };
                    row(ui, "Источник", f(&c.a, &|s| s.source.clone()), f(&c.b, &|s| s.source.clone()), String::new());
                    row(ui, "Замеров", f(&c.a, &|s| s.n.to_string()), f(&c.b, &|s| s.n.to_string()), String::new());
                    row(
                        ui,
                        "Длительность",
                        f(&c.a, &|s| sec(s.duration_ms)),
                        f(&c.b, &|s| sec(s.duration_ms)),
                        String::new(),
                    );
                    let rate = |s: &scope::SessionStats| {
                        s.rate_hz.map(|r| format!("{:.2} Гц", r)).unwrap_or_else(|| "—".into())
                    };
                    row(ui, "Частота наблюдения", f(&c.a, &rate), f(&c.b, &rate), String::new());
                    row(
                        ui,
                        "Пропуски",
                        f(&c.a, &|s| s.gaps.to_string()),
                        f(&c.b, &|s| s.gaps.to_string()),
                        String::new(),
                    );
                    row(
                        ui,
                        "Ошибки",
                        f(&c.a, &|s| s.errors.to_string()),
                        f(&c.b, &|s| s.errors.to_string()),
                        String::new(),
                    );
                    let chans = c.a.as_ref().or(c.b.as_ref()).map(|s| s.channels.clone()).unwrap_or_default();
                    for (i, ch) in chans.iter().enumerate() {
                        let mean = |s: &Option<scope::SessionStats>| {
                            fmt_ch(&ch.key, s.as_ref().and_then(|x| x.channels[i].mean))
                        };
                        let d = c.delta.iter().find(|(k, _)| *k == ch.key).map(|x| x.1);
                        row(ui, &format!("{}, среднее", ch.label), mean(&c.a), mean(&c.b), fmt_ch(&ch.key, d));
                    }
                });
            },
        );
    }
}

fn side(ui: &mut Ui, sh: &Shared, st: &mut ScopeState) {
    let p = sh.pal;
    let status = &sh.scope.status;
    w::card(ui, &p, "Настройки записи", "", |ui| {
        w::row(ui, &p, "Интервал, мс", "", |ui| {
            if let Some(v) = w::float_field(ui, st.interval, 50.0, 60_000.0, 10.0, "") {
                st.interval = v;
            }
        });
        w::row(ui, &p, "Триггер", "", |ui| {
            let opts: Vec<(usize, String)> = TRIGGERS.iter().enumerate().map(|(i, t)| (i, t.1.to_string())).collect();
            if let Some(v) = w::select(ui, "scope_trig", st.trig, &opts, 170.0) {
                st.trig = v;
            }
        });
        if TRIGGERS[st.trig].2 {
            w::row(ui, &p, "Порог", "", |ui| {
                if let Some(v) = w::float_field(ui, st.trig_val, 0.0, 1e7, 1.0, "") {
                    st.trig_val = v;
                }
            });
        }
        if st.trig != 0 {
            w::row(ui, &p, "Остановить при срабатывании", "", |ui| {
                w::toggle(ui, &p, &mut st.trig_stop);
            });
        }
        ui.add_space(4.0);
        w::hint_text(
            ui,
            &p,
            p.accent,
            "Замер берётся при каждом опросе движка, не чаще заданного интервала: при простое раз в 350 мс, при \
             работе — после каждого задания. Фактическая частота показана в сравнении. R_WB и V_W — расчёт модели по \
             записанному коду; мультиметр есть только у симулятора.",
        );
    });

    w::card(ui, &p, "Сеансы", "", |ui| {
        let which = match st.show {
            Show::Live => "live",
            Show::A | Show::Ab => "A",
            Show::B => "B",
        };
        let has = session(sh, st.show).is_some_and(|s| !s.samples.is_empty());
        let dur = session(sh, st.show).map(|s| s.duration_ms()).unwrap_or(0.0);
        egui::Grid::new("scope_sessions").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
            if ui.add_enabled(has, w::btn(&p, "CSV интервала", Btn::Default)).clicked() {
                sh.act(Act::ScopeExport {
                    which: which.into(),
                    format: "csv",
                    from_ms: Some(st.cur[0] / 100.0 * dur),
                    to_ms: Some(st.cur[1] / 100.0 * dur),
                });
            }
            if ui.add_enabled(has, w::btn(&p, "Сохранить сеанс", Btn::Default)).clicked() {
                sh.act(Act::ScopeExport { which: which.into(), format: "jsonl", from_ms: None, to_ms: None });
            }
            ui.end_row();
            for slot in ["A", "B"] {
                if ui.add_enabled(status.n > 0, w::btn(&p, &format!("Запись → {}", slot), Btn::Default)).clicked()
                {
                    sh.rpc("scope_keep", json!({ "slot": slot }));
                }
            }
            ui.end_row();
            for slot in ["A", "B"] {
                if w::button(ui, &p, &format!("Открыть в {}", slot), Btn::Default).clicked() {
                    sh.act(Act::ScopeLoad(slot));
                }
            }
            ui.end_row();
        });
        ui.add_space(6.0);
        for (i, slot) in ["A", "B"].iter().enumerate() {
            ui.horizontal(|ui| {
                w::badge(ui, &p, slot, if status.slots[i].is_some() { p.accent } else { p.muted });
                match &status.slots[i] {
                    Some((name, n)) => {
                        ui.label(RichText::new(format!("{} · {} замеров", name, n)).size(12.0));
                        if w::icon_button(ui, &p, "🗑", false).on_hover_text(format!("Очистить {}", slot)).clicked()
                        {
                            sh.rpc("scope_clear", json!({ "slot": slot }));
                        }
                    }
                    None => {
                        ui.label(RichText::new("пусто").size(12.0).color(p.muted));
                    }
                }
            });
        }
        ui.add_space(6.0);
        w::hint_text(
            ui,
            &p,
            p.ok,
            "Воспроизведение и сравнение работают только с сохранёнными данными: плата не получает команд, что бы ни \
             было в файле сеанса.",
        );
    });
}
