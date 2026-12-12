//! Experiments: trials on a private virtual chip, recommendations with basis,
//! risk, effect, check and rollback, and a history of measurements.

use crate::app::{Act, Shared};
use crate::fmt::eng;
use crate::widgets::{self as w, Btn};
use digipot_core::lab::{Advice, Measurement, TryResult};
use eframe::egui::{self, RichText, Stroke, Ui};
use serde_json::{json, Value};

#[derive(Default)]
pub struct LabState {
    pub loaded: bool,
    pub label: String,
    pub n: i64,
    pub history: Vec<Measurement>,
    pub advice: Vec<Advice>,
    pub tried: Option<TryResult>,
    pub armed: Option<String>,
    pub sel: Vec<u64>,
    pub compare: Option<Value>,
}

fn num(v: f64) -> String {
    if v == 0.0 {
        "0".into()
    } else if v.abs() >= 100.0 {
        format!("{:.0}", v)
    } else if v.abs() >= 1.0 {
        format!("{:.2}", v)
    } else {
        format!("{:.3}", v)
    }
}

fn signed(v: f64) -> String {
    format!("{}{}", if v > 0.0 { "+" } else { "" }, num(v))
}

fn lab(sh: &Shared, cmd: &'static str, args: Value) {
    sh.act(Act::Lab(cmd, args));
}

pub fn show(ui: &mut Ui, sh: &Shared, st: &mut LabState) {
    let p = sh.pal;
    if !st.loaded {
        st.loaded = true;
        if st.n == 0 {
            st.n = 10;
        }
        lab(sh, "lab_history", json!({}));
    }
    w::page_header(
        ui,
        &p,
        "🔧",
        "Опыты",
        "Замеры на виртуальном кристалле, рекомендации с основанием и откатом, история до и после изменений.",
        |_| {},
    );
    let half = ((ui.available_width() - 16.0) / 2.0).max(460.0);
    w::two_cols(
        ui,
        if ui.available_width() > 1000.0 { half } else { 460.0 },
        st,
        |ui, st| left(ui, sh, st),
        |ui, st| right(ui, sh, st),
    );
}

fn left(ui: &mut Ui, sh: &Shared, st: &mut LabState) {
    let p = sh.pal;
    w::card(
        ui,
        &p,
        "▶ Замер",
        "Серия чтений WIPER0 и STATUS на отдельном виртуальном кристалле с текущими настройками",
        |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut st.label)
                        .hint_text("Пояснение: что изменили")
                        .desired_width((ui.available_width() - 230.0).max(140.0)),
                );
                ui.label(RichText::new("повторов").size(12.0).color(p.muted));
                if let Some(v) = w::num_field(ui, st.n, 1, 1000, false, true) {
                    st.n = v;
                }
                if w::button(ui, &p, "Снять замер", Btn::Primary).clicked() {
                    lab(sh, "lab_trial", json!({ "n": st.n, "label": st.label }));
                }
            });
            ui.add_space(6.0);
            let link = if sh.is_sim() { "симулятор".to_string() } else { sh.st.link.name.clone() };
            w::hint_text(
                ui,
                &p,
                p.accent,
                &format!(
                "Порядок опыта: снимите исходный замер, измените одну настройку, повторите при той же температуре и \
                 запишите пояснение. Подключённая плата в опыте не участвует — автоматические эксперименты только на \
                 симуляторе. Сейчас подключено: {}.",
                link
            ),
            );
        },
    );

    w::card(
        ui,
        &p,
        "💡 Рекомендации",
        "По замечаниям модели, сверке чтением, статистике обмена и последнему замеру",
        |ui| {
            if w::button(ui, &p, "↻ Обновить", Btn::Subtle).clicked() {
                lab(sh, "lab_history", json!({}));
            }
            ui.add_space(4.0);
            if st.advice.is_empty() {
                w::hint_text(
                ui,
                &p,
                p.ok,
                "Замечаний нет. Снимите замер — по нему появятся рекомендации, если мультиметр симулятора разойдётся с моделью.",
            );
            }
            for a in &st.advice {
                egui::Frame::new()
                    .fill(p.panel2)
                    .stroke(Stroke::new(1.0, p.line))
                    .corner_radius(10)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&a.title).strong().size(13.0));
                            if a.patch.is_some() {
                                w::badge(ui, &p, "модель", p.accent);
                            } else {
                                w::badge(ui, &p, "ручной шаг на стенде", p.warn);
                            }
                        });
                        egui::Grid::new(("adv", &a.id)).num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
                            let mut rows = vec![
                                ("Основание", a.basis.clone()),
                                ("Риск", a.risk.clone()),
                                ("Ожидаемый эффект", a.effect.clone()),
                                ("Проверка", a.check.clone()),
                                ("Откат", a.rollback.clone()),
                            ];
                            if let Some(Value::Object(m)) = &a.patch {
                                let txt = m
                                    .iter()
                                    .map(|(k, v)| format!("{} = {}", k, v.as_f64().map(num).unwrap_or_default()))
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                rows.push(("Изменение", txt));
                            }
                            for (k, v) in rows {
                                ui.label(RichText::new(k).size(11.5).color(p.muted));
                                ui.add(egui::Label::new(RichText::new(v).size(11.5)).wrap());
                                ui.end_row();
                            }
                        });
                        if a.patch.is_some() {
                            ui.horizontal(|ui| {
                                if w::button(ui, &p, "▶ Проверить на симуляторе", Btn::Default).clicked()
                                {
                                    lab(sh, "lab_try", json!({ "id": a.id, "n": st.n }));
                                }
                                if st.armed.as_deref() == Some(a.id.as_str()) {
                                    if w::button(ui, &p, "Подтвердить: изменить настройки модели", Btn::Primary)
                                        .clicked()
                                    {
                                        st.armed = None;
                                        lab(sh, "lab_apply", json!({ "id": a.id }));
                                    }
                                    if w::button(ui, &p, "Отмена", Btn::Ghost).clicked() {
                                        st.armed = None;
                                    }
                                } else if w::button(ui, &p, "Применить к модели…", Btn::Subtle).clicked()
                                {
                                    st.armed = Some(a.id.clone());
                                }
                            });
                        }
                    });
            }
            ui.add_space(4.0);
            w::hint_text(
            ui,
            &p,
            p.warn,
            "«Применить к модели» меняет только настройки расчёта (R_AB, напряжения, нагрузку) и записывает откат в \
             журнал. На плату и в EEPROM ничего не пишется. Ручные шаги на стенде выполняет человек.",
        );
        },
    );

    if let Some(t) = &st.tried {
        let sub = format!("Замеры №{} (до) и №{} (после), виртуальный кристалл", t.before.id, t.after.id);
        w::card(ui, &p, &format!("✔ Проверка: {}", t.advice.title), &sub, |ui| {
            egui::Grid::new("lab_tried").striped(true).num_columns(2).spacing([24.0, 4.0]).show(ui, |ui| {
                for (k, v) in &t.delta {
                    ui.label(RichText::new(k).size(11.5));
                    ui.label(RichText::new(signed(*v)).size(11.5).monospace());
                    ui.end_row();
                }
            });
        });
    }
}

fn right(ui: &mut Ui, sh: &Shared, st: &mut LabState) {
    let p = sh.pal;
    w::card(
        ui,
        &p,
        "🕑 История замеров",
        "Отметьте два замера для сравнения",
        |ui| {
            if st.history.is_empty() {
                w::hint_text(
                    ui,
                    &p,
                    p.accent,
                    "История пуста. Она хранится рядом с настройками приложения и переживает перезапуск.",
                );
                return;
            }
            if w::button(ui, &p, "🗑 Очистить историю", Btn::Subtle).clicked() {
                st.sel.clear();
                st.compare = None;
                lab(sh, "lab_clear", json!({}));
            }
            ui.add_space(4.0);
            let mut toggle = None;
            egui::ScrollArea::vertical()
                .id_salt("lab_hist")
                .min_scrolled_height((st.history.len() as f32 * 30.0 + 40.0).min(520.0))
                .max_height(520.0)
                .show(ui, |ui| {
                    egui::Grid::new("lab_hist_grid").striped(true).num_columns(8).spacing([8.0, 4.0]).show(ui, |ui| {
                        for h in ["", "№", "Пояснение", "Код", "Ошибки", "R_WB", "Отклонение", "Кадр"]
                        {
                            ui.label(RichText::new(h).size(11.0).color(p.muted));
                        }
                        ui.end_row();
                        for m in st.history.iter().rev() {
                            let mut on = st.sel.contains(&m.id);
                            if ui.checkbox(&mut on, "").changed() {
                                toggle = Some(m.id);
                            }
                            ui.label(RichText::new(m.id.to_string()).size(11.5).monospace());
                            let mut lbl = m.label.clone();
                            if lbl.chars().count() > 24 {
                                lbl = lbl.chars().take(23).collect::<String>() + "…";
                            }
                            ui.label(RichText::new(lbl).size(11.5))
                                .on_hover_text(format!("{}\n{:.0} °C\n{}", m.label, m.settings.temp_c, m.note));
                            ui.label(RichText::new(m.code.to_string()).size(11.5).monospace());
                            ui.label(
                                RichText::new(format!("{}/{}", m.errors, m.n * 2))
                                    .size(11.5)
                                    .monospace()
                                    .color(if m.errors > 0 { p.err } else { p.fg }),
                            );
                            ui.label(RichText::new(eng(m.rwb, "Ω", 3)).size(11.5).monospace());
                            ui.label(
                                RichText::new(m.dev_pct.map(|d| format!("{:+.2} %", d)).unwrap_or_else(|| "—".into()))
                                    .size(11.5)
                                    .monospace(),
                            );
                            ui.label(
                                RichText::new(
                                    m.frame_us_mean.map(|f| format!("{:.0} мкс", f)).unwrap_or_else(|| "—".into()),
                                )
                                .size(11.5)
                                .monospace(),
                            );
                            ui.end_row();
                        }
                    });
                });
            if let Some(id) = toggle {
                if let Some(i) = st.sel.iter().position(|x| *x == id) {
                    st.sel.remove(i);
                } else {
                    st.sel.push(id);
                    if st.sel.len() > 2 {
                        st.sel.remove(0);
                    }
                }
                st.compare = None;
                if st.sel.len() == 2 {
                    lab(sh, "lab_compare", json!({ "a": st.sel[0], "b": st.sel[1] }));
                }
            }
        },
    );

    if let Some(c) = &st.compare {
        let title = format!("⇄ Сравнение №{} → №{}", c["a"]["id"], c["b"]["id"]);
        let sub = format!("{} → {}", c["a"]["label"].as_str().unwrap_or(""), c["b"]["label"].as_str().unwrap_or(""));
        w::card(ui, &p, &title, &sub, |ui| {
            egui::Grid::new("lab_cmp").striped(true).num_columns(2).spacing([24.0, 4.0]).show(ui, |ui| {
                for d in c["delta"].as_array().into_iter().flatten() {
                    ui.label(RichText::new(d[0].as_str().unwrap_or("")).size(11.5));
                    ui.label(RichText::new(signed(d[1].as_f64().unwrap_or(0.0))).size(11.5).monospace());
                    ui.end_row();
                }
            });
            if c["a"]["settings"]["temp_c"] != c["b"]["settings"]["temp_c"] {
                w::hint_text(
                    ui,
                    &p,
                    p.warn,
                    "Замеры сделаны при разной температуре — разница может быть вызвана дрейфом R_AB.",
                );
            }
        });
    }
}
