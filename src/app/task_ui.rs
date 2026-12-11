// The group pane's task cards and the Tasks panel (flow.rs starts and ends the tasks; tasks.rs has the rules).
use super::DriftApp;
use crate::card;
use crate::theme::kit::{self, Btn};
use crate::theme::Palette;
use crate::tasks::{Task, TaskState};
use egui::{vec2, Align, Color32, CornerRadius, Id, Layout, Margin, RichText, Sense, Stroke, Ui, UiBuilder};

/// What the Tasks panel asked for, applied once it has been drawn.
enum PanelAct {
    Stop(u64),
    StopAll,
    Retry(u64),
}

/// A task's state as a short word and its colour.
fn state_chip(state: TaskState, pal: &Palette) -> (&'static str, Color32) {
    match state {
        TaskState::Queued => ("queued", pal.muted),
        TaskState::Working => ("working", pal.accent),
        TaskState::Completed => ("done", pal.success),
        TaskState::Failed => ("failed", pal.danger),
        TaskState::Stopped => ("stopped", pal.muted),
    }
}

/// How long a task has taken (or has been going): "12s", or "3m".
fn age_text(now: f64, t: &Task) -> String {
    let end = if t.ended > 0.0 { t.ended } else { now };
    let s = (end - t.created).max(0.0);
    if s < 60.0 {
        format!("{s:.0}s")
    } else {
        format!("{:.0}m", s / 60.0)
    }
}

/// The first line of a brief, cut short.
fn first_line(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if line.chars().count() > 90 {
        line.chars().take(90).collect::<String>() + "…"
    } else {
        line.to_string()
    }
}

impl DriftApp {
    /// A task's card in the group's shared chat: who gave it to whom, its brief (more on request), its state
    /// chip, and the result under it once it has ended.
    pub(super) fn task_card(&self, ui: &mut Ui, t: &Task, maxw: f32, now: f64) {
        let pal = self.pal;
        let from = self.doc.node(t.from);
        let to = self.doc.node(t.to);
        let from_name = from.map(|n| n.title.clone()).unwrap_or_default();
        let to_name = to.map(|n| n.title.clone()).unwrap_or_default();
        let from_col = from.map(card::agent_color).unwrap_or(pal.muted);
        let to_col = to.map(card::agent_color).unwrap_or(pal.muted);
        let open_id = ui.make_persistent_id(("task-open", t.id));
        let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
        let lines = t.text.trim().lines().count();
        let long = lines > 2 || t.text.trim().chars().count() > 200;
        egui::Frame::new()
            .fill(pal.raised)
            .stroke(Stroke::new(1.0, pal.line))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_max_width(maxw);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&from_name).size(12.0).strong().color(from_col));
                    ui.label(kit::caption(&pal, "→"));
                    ui.label(RichText::new(&to_name).size(12.0).strong().color(to_col));
                    if t.state.ended() {
                        ui.label(kit::caption(&pal, format!("· {}", age_text(now, t))));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (label, col) = state_chip(t.state, &pal);
                        egui::Frame::new()
                            .fill(col.gamma_multiply(0.18))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.label(RichText::new(label).size(11.0).color(col));
                            });
                        if t.state == TaskState::Working {
                            let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                            let k = 0.5 + 0.5 * (now * 4.0).sin() as f32;
                            ui.painter().circle_filled(r.center(), 3.5, pal.accent.gamma_multiply(0.6 + 0.4 * k));
                        }
                    });
                });
                let brief = t.text.trim();
                let shown = if open || !long {
                    brief.to_string()
                } else {
                    brief.lines().take(2).collect::<Vec<_>>().join("\n") + " …"
                };
                card::rich_text(ui, &shown, 13.0, pal.text, &pal);
                ui.horizontal(|ui| {
                    if long && ui.small_button(if open { "Less" } else { "More" }).clicked() {
                        open = !open;
                        ui.data_mut(|d| d.insert_temp(open_id, open));
                    }
                    if t.state == TaskState::Queued && !t.after.is_empty() {
                        ui.label(kit::caption(&pal, format!("Waits for {} task(s).", t.after.len())));
                    }
                });
                if open && !t.expected.trim().is_empty() {
                    ui.label(kit::caption(&pal, format!("Expected: {}", t.expected.trim())));
                }
                if t.state.ended() {
                    ui.add_space(6.0);
                    egui::Frame::new().fill(pal.app).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(10, 8)).show(ui, |ui| {
                        ui.set_max_width(maxw - 24.0);
                        let text = if t.result.trim().is_empty() { "(no result)" } else { t.result.trim() };
                        if t.state == TaskState::Completed {
                            card::rich_text(ui, text, 13.0, pal.text, &pal);
                        } else {
                            let col = if t.state == TaskState::Failed { pal.danger } else { pal.muted };
                            ui.label(RichText::new(text).size(12.0).color(col));
                        }
                    });
                }
            });
    }

    /// The Tasks panel of the open group: every task with its state, assignee, age and expected result, and
    /// Stop per task, Stop all, and Retry for a stopped one.
    pub(super) fn tasks_panel_ui(&mut self, ctx: &egui::Context, now: f64) {
        let Some(gid) = self.agents_ui.tasks_open else { return };
        let pal = self.pal;
        let k = kit::anim(ctx, Id::unique("tasks-panel-k"), true, 0.2);
        let group_name = self.doc.groups.iter().find(|g| g.id == gid).map(|g| g.name.clone()).unwrap_or_default();
        let rows: Vec<(Task, String, String)> = self
            .doc
            .tasks
            .iter()
            .rev()
            .filter(|t| t.group == gid)
            .map(|t| {
                let from = self.doc.node(t.from).map(|n| n.title.clone()).unwrap_or_default();
                let to = self.doc.node(t.to).map(|n| n.title.clone()).unwrap_or_default();
                (t.clone(), from, to)
            })
            .collect();
        let any_running = rows.iter().any(|(t, _, _)| !t.state.ended());
        let mut act: Option<PanelAct> = None;
        let mut close = false;
        let closed = kit::modal(ctx, &pal, "tasks-panel", k, vec2(580.0, 580.0), None, |ui, rect| {
            ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(22.0)), |ui| {
                ui.horizontal(|ui| {
                    ui.label(kit::title(&pal, format!("Tasks · {group_name}")));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if kit::button(ui, &pal, "Close", Btn::Secondary).clicked() {
                            close = true;
                        }
                        if any_running && kit::button(ui, &pal, "Stop all", Btn::Danger).clicked() {
                            act = Some(PanelAct::StopAll);
                        }
                    });
                });
                ui.add_space(10.0);
                if rows.is_empty() {
                    ui.label(kit::caption(&pal, "No tasks yet. The lead gives them out when it's asked for work."));
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for (t, from, to) in &rows {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("{from} → {to}")).size(12.5).strong());
                            let (label, col) = state_chip(t.state, &pal);
                            ui.label(RichText::new(label).size(11.5).color(col));
                            ui.label(kit::caption(&pal, age_text(now, t)));
                        });
                        ui.label(kit::body(&pal, first_line(&t.text)));
                        if !t.expected.trim().is_empty() {
                            ui.label(kit::caption(&pal, format!("Expected: {}", first_line(&t.expected))));
                        }
                        if t.state.ended() && !t.result.trim().is_empty() {
                            ui.label(kit::caption(&pal, format!("Result: {}", first_line(&t.result))));
                        }
                        ui.horizontal(|ui| {
                            if !t.state.ended() && kit::button(ui, &pal, "Stop", Btn::Secondary).clicked() {
                                act = Some(PanelAct::Stop(t.id));
                            }
                            if t.state == TaskState::Stopped && kit::button(ui, &pal, "Retry", Btn::Primary).clicked() {
                                act = Some(PanelAct::Retry(t.id));
                            }
                        });
                        ui.add_space(10.0);
                    }
                });
            });
        });
        match act {
            Some(PanelAct::Stop(id)) => self.stop_task(id, ctx),
            Some(PanelAct::StopAll) => self.stop_group_tasks(gid, ctx),
            Some(PanelAct::Retry(id)) => self.retry_task(id, ctx),
            None => {}
        }
        if closed || close {
            self.agents_ui.tasks_open = None;
        }
    }
}
