//! Diagnostics: self-test on a private virtual chip, bus statistics of the
//! active link and an editable text snapshot for an AI assistant.

use crate::app::{Act, Shared};
use crate::widgets::{self as w, Btn};
use digipot_core::diag::SelfTest;
use eframe::egui::{self, RichText, Stroke, Ui};
use serde_json::json;

#[derive(Default)]
pub struct DiagState {
    pub test: Option<SelfTest>,
    pub running: bool,
    pub report: String,
    /// Local model (Ollama): address, model name, last answer.
    pub url: String,
    pub model: String,
    pub asking: bool,
    pub answer: String,
    /// Last `bridge_timing` result.
    pub timing: Option<serde_json::Value>,
}

/// Microseconds → "123 мкс" / "1.23 мс"; `None` → "—".
fn us(v: Option<f64>) -> String {
    match v {
        None => "—".into(),
        Some(x) if x >= 1000.0 => format!("{:.2} мс", x / 1000.0),
        Some(x) => format!("{:.0} мкс", x),
    }
}

pub fn show(ui: &mut Ui, sh: &Shared, st: &mut DiagState) {
    let p = sh.pal;
    w::page_header(
        ui,
        &p,
        "🔬",
        "Диагностика",
        "Самопроверка модели на отдельном виртуальном кристалле, статистика обмена и снимок состояния для ИИ-помощника.",
        |_| {},
    );
    let half = ((ui.available_width() - 16.0) / 2.0).max(420.0);
    w::two_cols(
        ui,
        if ui.available_width() > 1000.0 { half } else { 420.0 },
        st,
        |ui, st| selftest(ui, sh, st),
        |ui, st| stats(ui, sh, st),
    );
    ui.add_space(12.0);
    report(ui, sh, st);
    ui.add_space(12.0);
    local_ai(ui, sh, st);
}

fn local_ai(ui: &mut Ui, sh: &Shared, st: &mut DiagState) {
    let p = sh.pal;
    if st.url.is_empty() {
        st.url = digipot_core::ai::DEFAULT_URL.into();
    }
    if st.model.is_empty() {
        st.model = digipot_core::ai::DEFAULT_MODEL.into();
    }
    w::card(
        ui,
        &p,
        "💬 Локальная модель",
        "Ollama на этом компьютере: снимок уходит только по кнопке и только на 127.0.0.1",
        |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Адрес").size(12.0).color(p.muted));
                ui.add(egui::TextEdit::singleline(&mut st.url).desired_width(220.0));
                ui.label(RichText::new("Модель").size(12.0).color(p.muted));
                ui.add(egui::TextEdit::singleline(&mut st.model).desired_width(140.0));
                let label = if st.asking { "Думает…" } else { "Спросить" };
                let can = !st.asking && !st.report.trim().is_empty();
                if ui.add_enabled(can, w::btn(&p, label, Btn::Primary)).clicked() {
                    sh.act(Act::Ask { url: st.url.clone(), model: st.model.clone(), prompt: st.report.clone() });
                }
                if st.asking {
                    ui.spinner();
                }
            });
            ui.add_space(6.0);
            if st.answer.is_empty() {
                w::hint_text(
                    ui,
                    &p,
                    p.accent,
                    "Соберите снимок выше и допишите вопрос. Нужна запущенная Ollama (ollama serve) и скачанная модель. \
                     Ключи и пароли не нужны и не хранятся.",
                );
            } else {
                egui::ScrollArea::vertical().id_salt("diag_answer").max_height(320.0).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(&st.answer).size(12.5)).wrap());
                });
            }
            ui.add_space(6.0);
            w::hint_text(
                ui,
                &p,
                p.warn,
                "Ответ модели — только текст: приложение его не выполняет. Совет сначала проверьте на экране «Опыты» на \
                 виртуальном кристалле.",
            );
        },
    );
}

fn selftest(ui: &mut Ui, sh: &Shared, st: &mut DiagState) {
    let p = sh.pal;
    w::card(
        ui,
        &p,
        "🔬 Самопроверка",
        "Свой виртуальный MCP4161 — к плате ничего не уходит",
        |ui| {
            ui.horizontal(|ui| {
                let label = if st.running { "Идёт…" } else { "Запустить" };
                if ui.add_enabled(!st.running, w::btn(&p, label, Btn::Primary)).clicked() {
                    sh.act(Act::SelfTest);
                }
                if let Some(t) = &st.test {
                    let all = t.passed == t.checks.len();
                    w::badge(ui, &p, &format!("{} из {}", t.passed, t.checks.len()), if all { p.ok } else { p.err });
                    ui.label(
                        RichText::new(format!(
                            "{:.1} мс на ПК · версия {} · виртуальный кристалл",
                            t.total_ms, t.version
                        ))
                        .size(11.5)
                        .color(p.muted),
                    );
                }
            });
            ui.add_space(6.0);
            match &st.test {
            None => w::hint_text(
                ui,
                &p,
                p.accent,
                "Девять сценариев: включение питания, запись и чтение движка, пределы инкремента, сверка всех \
                 регистров, неверная команда и восстановление связи, оборванный кадр, конфликт на линии SDI/SDO, \
                 EEPROM во время записи (EEWA) и цикл питания. Проверка идёт через тот же движок, что и экраны, но на \
                 собственном симуляторе — подключённая плата не получает ни одного кадра, ресурс EEPROM не расходуется.",
            ),
            Some(t) => {
                for c in &t.checks {
                    egui::Frame::new()
                        .fill(p.panel2)
                        .stroke(Stroke::new(1.0, p.line))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                w::led(ui, if c.ok { p.ok } else { p.err });
                                ui.vertical(|ui| {
                                    ui.set_max_width(ui.available_width() - 60.0);
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.label(RichText::new(&c.name).strong().size(12.5));
                                    ui.add(egui::Label::new(RichText::new(&c.detail).size(11.5).color(p.muted)).wrap());
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                                    ui.label(RichText::new(format!("{:.1} мс", c.ms)).size(11.0).color(p.muted));
                                });
                            });
                        });
                }
            }
        }
        },
    );
}

fn stats(ui: &mut Ui, sh: &Shared, st: &mut DiagState) {
    let p = sh.pal;
    let k = &sh.st.stats;
    let who = if sh.is_sim() { "Симулятор".to_string() } else { sh.st.link.name.clone() };
    w::card(
        ui,
        &p,
        "⏱ Обмен с активным подключением",
        &format!("{} · с момента подключения", who),
        |ui| {
            let tiles = [
                ("Кадров", k.frames.to_string(), None, String::new()),
                ("Ошибок связи", k.link_errors.to_string(), (k.link_errors > 0).then_some(p.err), String::new()),
                (
                    "CMDERR (сим.)",
                    if sh.is_sim() { k.sim_errors.to_string() } else { "—".into() },
                    (k.sim_errors > 0).then_some(p.warn),
                    String::new(),
                ),
                ("Последний кадр", us(k.last_us), None, String::new()),
                ("Среднее", us(k.mean_us), None, format!("мин {}", us(k.min_us))),
                ("Максимум", us(k.max_us), None, String::new()),
            ];
            w::auto_grid(ui, 120.0, tiles.len(), |ui, i| {
                let (l, v, tone, sub) = &tiles[i];
                w::stat(ui, &p, l, v, *tone, sub);
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if w::button(ui, &p, "↺ Сбросить статистику", Btn::Subtle).clicked() {
                    sh.rpc("reset_stats", json!({}));
                }
                if w::button(ui, &p, "⏱ Время на мосте", Btn::Subtle)
                    .on_hover_text("50 чтений STATUS; мост (BRIDGE 2) сообщает длительность кадра от CS↓ до CS↑")
                    .clicked()
                {
                    sh.act(Act::BridgeTiming);
                }
            });
            if let Some(t) = &st.timing {
                ui.add_space(6.0);
                if t["supported"].as_bool() == Some(true) {
                    let f = |k: &str| us(t[k].as_f64());
                    w::kv(
                        ui,
                        &p,
                        "Кадр на мосте (сред / макс)",
                        &format!("{} / {}", f("bridge_us_mean"), f("bridge_us_max")),
                    );
                    w::kv(ui, &p, "Вызов на ПК (сред / макс)", &format!("{} / {}", f("pc_us_mean"), f("pc_us_max")));
                    w::kv(ui, &p, "USB, драйвер и ПК (сред)", &f("rest_us_mean"));
                    w::kv(ui, &p, "Чтений / ошибок", &format!("{} / {}", t["n"], t["errors"]));
                } else {
                    w::hint_text(ui, &p, p.warn, t["reason"].as_str().unwrap_or("замер недоступен"));
                }
            }
            ui.add_space(6.0);
            w::hint_text(
            ui,
            &p,
            p.accent,
            "Время измерено на этом компьютере вокруг одного вызова подключения. Для USB-моста в него входят драйвер \
             порта, USB и прошивка моста, а не только кадр SPI — это не замер на кристалле. Отказы CMDERR видит только \
             симулятор: настоящий MCP4161 молча игнорирует неверную команду, на плате их выдаёт сверка чтением.",
        );
        },
    );
}

fn report(ui: &mut Ui, sh: &Shared, st: &mut DiagState) {
    let p = sh.pal;
    w::card(
        ui,
        &p,
        "💬 Снимок для ИИ-помощника",
        "Версия, источник данных, регистры, расчёт, обмен и хвост журнала шины",
        |ui| {
            ui.horizontal(|ui| {
                if w::button(ui, &p, "Собрать снимок", Btn::Default).clicked() {
                    sh.act(Act::Report);
                }
                if ui.add_enabled(!st.report.is_empty(), w::btn(&p, "📋 Копировать", Btn::Primary)).clicked()
                {
                    sh.act(Act::Copy(st.report.clone()));
                }
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical().id_salt("diag_report").max_height(340.0).show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut st.report)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY)
                        .desired_rows(16)
                        .hint_text(
                            "Нажмите «Собрать снимок», допишите вопрос внизу и скопируйте текст в Cursor, Codex или Claude.",
                        ),
                );
            });
            ui.add_space(6.0);
            w::hint_text(
                ui,
                &p,
                p.warn,
                "Приложение не отправляет снимок само (только по кнопке «Спросить» локальной модели) и не выполняет ответы. Прежде чем применить совет на \
                 плате, проверьте его на симуляторе. Запись EEPROM остаётся ручной: каждое подтверждение тратит один из \
                 ~1 млн циклов.",
            );
        },
    );
}
