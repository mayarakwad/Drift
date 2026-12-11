// The app's chrome: sidebar, tab strip, search palette, settings, shortcuts and toasts.
// A child module of `app` (so it can reach the app's private state); the look comes from theme::kit.
use super::*;
use crate::motion;
use crate::theme::{kit, radius, ty};
use std::collections::HashMap as Map;

pub(super) const SIDEBAR_W: f32 = 280.0;
pub(super) const RAIL_W: f32 = 56.0;

/// How far the sidebar is open (0..1, glided): drives the panel width so it slides in and out.
pub(super) fn sidebar_progress(ctx: &egui::Context, open: bool, look: &Look) -> f32 {
    kit::set_motion(look.moves(look.motion_menus));
    let k = ctx.animate_bool_with_time(Id::unique("sidebar-open"), open, kit::dur(motion::SLOW as f32 * 1.1));
    motion::glide(k)
}

/// 0..1, glided, easing toward `on` over `secs` (instant when motion is off).
fn eased(ctx: &egui::Context, id: Id, on: bool, secs: f32) -> f32 {
    motion::glide(kit::anim(ctx, id, on, secs))
}

/// Text cut off with an ellipsis at `max_w`.
fn trunc(p: &egui::Painter, left_center: Pos2, text: &str, font: FontId, col: Color32, max_w: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(10.0));
    let g = p.layout_job(job);
    let pos = pos2(left_center.x, left_center.y - g.size().y / 2.0);
    p.galley(pos, g, col);
}

// ---------- checking the chrome by eye (screenshots only)

fn w2_wants() -> &'static Vec<String> {
    static W: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    W.get_or_init(|| std::env::var("DRIFT_W2_OPEN").map(|v| v.split(',').map(|s| s.trim().to_string()).collect()).unwrap_or_default())
}

static SETTINGS_PAGE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

const SETTINGS_PAGES: [(&str, Icon); 4] = [("Appearance", Icon::Appearance), ("Motion", Icon::Motion), ("AI", Icon::Ai), ("Setup", Icon::Download)];

impl DriftApp {
    /// With `--screenshot`, DRIFT_W2_OPEN=settings[:motion|ai|setup],palette[:query],help,toast[:text],tabs,chats,collapsed,light,skin:<id>
    /// opens that part of the chrome (never saved), so each can be captured.
    fn w2_hooks(&mut self, ctx: &egui::Context) {
        if self.shot.is_none() || w2_wants().is_empty() {
            return;
        }
        let once = Id::unique("w2-hooked");
        let first = !ctx.data(|d| d.get_temp::<bool>(once)).unwrap_or(false);
        ctx.data_mut(|d| d.insert_temp(once, true));
        for w in w2_wants() {
            let (head, arg) = w.split_once(':').unwrap_or((w.as_str(), ""));
            match head {
                "toast" => {
                    // Held fully shown (a still can't catch the slide).
                    let t = if arg.is_empty() { "Brought it back." } else { arg };
                    self.toast = Some((t.to_string(), self.now - 1.0));
                }
                _ if !first => {}
                "settings" => {
                    self.settings_open = true;
                    let page = SETTINGS_PAGES.iter().position(|(n, _)| n.to_lowercase() == arg).unwrap_or(0);
                    SETTINGS_PAGE.store(page as u8, Ordering::Relaxed);
                }
                "palette" => self.palette = Some(PaletteState { query: arg.to_string(), sel: 1, fresh: true }),
                "help" => self.help_open = true,
                "tabs" => {
                    let ids: Vec<u64> = self.doc.nodes.iter().filter(|n| n.id != MAIN_ID).map(|n| n.id).take(2).collect();
                    for id in ids {
                        self.tabs.push(Tab::Card(id));
                    }
                    self.active = self.tabs.len().saturating_sub(1).min(1);
                }
                "newtab" => self.new_tab(),
                "chats" => self.side_view = SideView::Chats,
                "collapsed" => self.doc.settings.sidebar_open = false,
                "light" => self.doc.settings.theme = ThemeMode::Light,
                "skin" => self.doc.settings.look.skin = arg.to_string(),
                _ => {}
            }
        }
    }

    // ---------- icon rail

    /// The thin icon rail on the far left: the brand ball, Canvas, Chats and Agents, and Help and Settings
    /// at the bottom. The lit item has a soft tile and an accent bar that glide to whichever is picked.
    pub(super) fn rail(&mut self, ui: &mut Ui, now: f64) {
        let pal = self.pal;
        let moving = {
            let l = &self.doc.settings.look;
            l.moves(l.motion_menus)
        };
        kit::set_motion(moving);
        let ctx = ui.ctx().clone();
        let r = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(r, 0.0, rail_fill(&pal));
        p.vline(r.max.x - 0.5, r.y_range(), Stroke::new(1.0, pal.line_soft));
        // The brand mark: always the Drift ball.
        icons::brand_ball(&p, pos2(r.center().x, r.min.y + 28.0), 30.0);
        let open = self.doc.settings.sidebar_open && !self.canvas_only;
        let cx = r.center().x;
        let y0 = r.min.y + 70.0;
        const STEP: f32 = 46.0;
        let tops: [(Icon, &str, u8); 4] = [
            (Icon::Canvas, "Canvas and projects", 0),
            (Icon::Chat, "Chats", 1),
            (Icon::Agents, "Agents", 2),
            (Icon::Workflow, "Workflows", 3),
        ];
        let active = match self.screen {
            Screen::Canvas if open => Some(if self.side_view == SideView::Projects { 0usize } else { 1 }),
            Screen::Canvas => None,
            Screen::Agents => Some(2),
            Screen::Workflows => Some(3),
        };
        let ay = motion::spring(&ctx, Id::unique("rail-hl"), y0 + active.unwrap_or(0) as f32 * STEP, 520.0, motion::critical_damping(520.0), moving);
        let ak = kit::anim(&ctx, Id::unique("rail-hl-on"), active.is_some(), 0.18);
        if ak > 0.0 {
            p.rect_filled(Rect::from_center_size(pos2(cx, ay), vec2(40.0, 40.0)), radius::of(radius::MD), pal.selected.gamma_multiply(ak));
            p.rect_filled(Rect::from_center_size(pos2(r.min.x + 1.5, ay), vec2(3.0, 18.0)), 1.5, pal.accent_text.gamma_multiply(ak));
        }
        // The items come in one after the other the first time the window opens.
        let t0 = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with::<f64>(Id::unique("rail-born"), || now));
        let mut clicked: Option<u8> = None;
        let mut n = 0usize;
        for (i, (icon, tip, code)) in tops.iter().enumerate() {
            let e = motion::power3_out(motion::stagger(now, t0 + 0.05, n, motion::SLOW, moving));
            n += 1;
            if rail_item(ui, &pal, Id::unique(("rail", *code)), pos2(cx - 8.0 * (1.0 - e), y0 + i as f32 * STEP), *icon, tip, active == Some(i), e) {
                clicked = Some(*code);
            }
        }
        for (i, (icon, tip, code)) in [(Icon::Help, "Shortcuts", 10u8), (Icon::Gear, "Settings (Ctrl+,)", 11)].into_iter().enumerate() {
            let e = motion::power3_out(motion::stagger(now, t0 + 0.05, n, motion::SLOW, moving));
            n += 1;
            let y = r.max.y - 30.0 - (1 - i) as f32 * STEP;
            if rail_item(ui, &pal, Id::unique(("rail", code)), pos2(cx - 8.0 * (1.0 - e), y), icon, tip, false, e) {
                clicked = Some(code);
            }
        }
        if (now - t0) < 0.6 {
            ctx.request_repaint();
        }
        match clicked {
            Some(c @ (0 | 1)) => {
                let v = if c == 0 { SideView::Projects } else { SideView::Chats };
                let was = self.screen;
                self.screen = Screen::Canvas;
                // Picking the lit item again folds the list away; picking another shows it.
                if was == Screen::Canvas && open && self.side_view == v {
                    self.doc.settings.sidebar_open = false;
                } else {
                    self.side_view = v;
                    self.doc.settings.sidebar_open = true;
                }
            }
            Some(2) => {
                self.screen = Screen::Agents;
                self.agents_ui.opened = 0.0; // the list's rows come in again
            }
            Some(3) => {
                self.screen = Screen::Workflows;
                self.agents_ui.opened = 0.0;
            }
            Some(10) => self.help_open = true,
            Some(11) => self.settings_open = true,
            _ => {}
        }
    }

    // ---------- list panel

    pub(super) fn sidebar(&mut self, ui: &mut Ui, now: f64) {
        let pal = self.pal;
        let (moving, mascot_on, mascot_moves) = {
            let l = &self.doc.settings.look;
            (l.moves(l.motion_menus), l.mascot, l.moves(l.motion_mascot))
        };
        kit::set_motion(moving);
        let ctx = ui.ctx().clone();
        // The panel grows and shrinks; the content keeps its width and slides with the panel's edge.
        let panel = ui.max_rect();
        let open_k = (panel.width() / SIDEBAR_W).clamp(0.0, 1.0);
        let full = Rect::from_min_max(pos2(panel.max.x - SIDEBAR_W, panel.min.y), pos2(panel.max.x, panel.max.y));
        let mut ui = ui.new_child(UiBuilder::new().max_rect(full).layout(Layout::top_down(Align::Min)));
        ui.shrink_clip_rect(panel);
        ui.set_opacity((open_k * 1.5 - 0.5).clamp(0.0, 1.0));
        kit::style_modal(&mut ui, &pal);
        ui.painter().vline(panel.max.x - 0.5, panel.y_range(), Stroke::new(1.0, pal.line));
        let ui = &mut ui;
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

        // The rows come in one after the other whenever the list is (re)shown: first open, a new view or tab.
        let key = (self.side_view as u8, self.list_tab as u8, open_k > 0.9);
        let key_id = Id::unique("list-key");
        let prev = ctx.data(|d| d.get_temp::<(u8, u8, bool)>(key_id));
        if prev.map_or(true, |p| p.0 != key.0 || p.1 != key.1 || (key.2 && !p.2)) {
            self.list_shown = now;
        }
        ctx.data_mut(|d| d.insert_temp(key_id, key));
        let list_shown = self.list_shown;
        let mut rows_seen = 0usize;
        let next_enter = |rows_seen: &mut usize| -> f32 {
            let e = motion::stagger(now, list_shown, *rows_seen, motion::SLOW, moving);
            *rows_seen += 1;
            e
        };
        if moving && now - list_shown < 0.8 {
            ctx.request_repaint();
        }

        let chats_view = self.side_view == SideView::Chats;
        let mut new_chat = false;

        // Search, filter and the round + : the top row.
        let (row, _) = ui.allocate_exact_size(vec2(SIDEBAR_W, 60.0), Sense::hover());
        let plus = Rect::from_center_size(pos2(row.max.x - 12.0 - 19.0, row.center().y + 2.0), vec2(38.0, 38.0));
        let pill = Rect::from_min_max(pos2(row.min.x + 14.0, row.center().y + 2.0 - 19.0), pos2(plus.min.x - 8.0, row.center().y + 2.0 + 19.0));
        let sresp = kit::search_pill(ui, &pal, pill, "Search", if chats_view { None } else { Some(&["Ctrl", "K"]) });
        if sresp.clicked() {
            self.palette = Some(PaletteState { query: String::new(), sel: 0, fresh: true });
        }
        let sort_id = Id::unique("list-sort");
        let by_name = ctx.data(|d| d.get_temp::<usize>(sort_id)).unwrap_or(0) == 1;
        if chats_view {
            let fr = Rect::from_center_size(pos2(pill.max.x - 20.0, pill.center().y), vec2(30.0, 30.0));
            let fresp = ui.interact(fr, Id::unique("list-filter"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Sort chats");
            let fh = motion::hover(&ctx, Id::unique("list-filter-h"), fresp.hovered(), moving);
            if fh > 0.0 {
                ui.painter().circle_filled(fr.center(), 15.0, pal.press.gamma_multiply(fh));
            }
            icons::draw(ui.painter(), Icon::Filter, fr.center(), 16.0, mix_c(pal.faint, pal.text, fh));
            egui::Popup::menu(&fresp).show(|ui| {
                ui.set_min_width(170.0);
                for (i, label) in ["Recent first", "By name"].into_iter().enumerate() {
                    if ui.selectable_label((i == 1) == by_name, label).clicked() {
                        ctx.data_mut(|d| d.insert_temp(sort_id, i));
                        ui.close();
                    }
                }
            });
        }
        let mut pui = ui.new_child(UiBuilder::new().max_rect(plus));
        if kit::round_button(&mut pui, &pal, "list-plus", Icon::Plus, 38.0, kit::Round::Inverted, true, "New chat (Ctrl+N)").clicked() {
            new_chat = true;
        }

        // The second row: All / Unread over the chats, or the view's name over the canvas.
        let (row2, _) = ui.allocate_exact_size(vec2(SIDEBAR_W, 36.0), Sense::hover());
        if chats_view {
            let mut tui = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(row2.min + vec2(20.0, 3.0), vec2(SIDEBAR_W - 40.0, 30.0))));
            kit::tab_strip(&mut tui, &pal, "list-tabs", &mut self.list_tab, &["All", "Unread"]);
        } else {
            ui.painter().text(pos2(row2.min.x + 20.0, row2.center().y), Align2::LEFT_CENTER, "Canvas", kit::semi(ty::HEADING), pal.text);
        }
        ui.painter().hline((row2.min.x + 14.0)..=(row2.max.x - 14.0), row2.max.y - 0.5, Stroke::new(1.0, pal.line_soft));

        let bottom_h = row_h() + 26.0;
        let tree_h = (ui.available_height() - bottom_h).max(60.0);
        let mut to_show: Option<u64> = None;
        let mut to_tab: Option<u64> = None;
        let mut fly_project: Option<String> = None;
        let mut delete_project: Option<String> = None;
        let mut ask_several = false;
        let mut open_saved: Option<usize> = None;
        let mut forget_saved: Option<usize> = None;
        let selected = self.selected.clone();
        let open_card = match self.tabs.get(self.active) {
            Some(Tab::Card(id)) => Some(*id),
            _ => None,
        };
        egui::ScrollArea::vertical().id_salt("tree").max_height(tree_h).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            match self.side_view {
                SideView::Projects => {
                    ui.add_space(6.0);
                    let e = next_enter(&mut rows_seen);
                    if staggered(ui, e, |ui| tree_row(ui, &pal, 0, Some(Icon::Home), None, "Home", "", false)).clicked() {
                        self.pending_fly_home = true;
                        self.show_canvas_tab();
                    }
                    let homes: Vec<(u64, Kind, String, RunState, egui::Color32)> =
                        self.doc.nodes.iter().filter(|n| n.project.is_none()).map(|n| (n.id, n.kind, n.title.clone(), n.state, card::agent_color(n))).collect();
                    for (id, kind, title, st, prov) in homes {
                        let e = next_enter(&mut rows_seen);
                        let r = staggered(ui, e, |ui| node_row(ui, &pal, id, kind, &title, prov, st, selected.contains(&id), now));
                        if r.clicked() {
                            to_show = Some(id);
                        }
                        if r.double_clicked() {
                            to_tab = Some(id);
                        }
                    }
                    let projects = self.doc.projects.clone();
                    if !projects.is_empty() {
                        side_caption(ui, &pal, "Projects");
                    }
                    for p in projects {
                        let count = self.doc.nodes.iter().filter(|n| n.project.as_deref() == Some(&p.name)).count();
                        let e = next_enter(&mut rows_seen);
                        let resp = staggered(ui, e, |ui| tree_row(ui, &pal, 0, None, Some(hex(PROJECT_COLORS[p.color % PROJECT_COLORS.len()])), &p.name, &count.to_string(), false));
                        if resp.clicked() {
                            fly_project = Some(p.name.clone());
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Delete project (keeps its cards)").clicked() {
                                delete_project = Some(p.name.clone());
                                ui.close();
                            }
                        });
                        let items: Vec<(u64, Kind, String, RunState, egui::Color32)> = self
                            .doc
                            .nodes
                            .iter()
                            .filter(|n| n.project.as_deref() == Some(&p.name))
                            .map(|n| (n.id, n.kind, n.title.clone(), n.state, card::agent_color(n)))
                            .collect();
                        for (id, kind, title, st, prov) in items {
                            let e = next_enter(&mut rows_seen);
                            let r = staggered(ui, e, |ui| node_row(ui, &pal, id, kind, &title, prov, st, selected.contains(&id), now));
                            if r.clicked() {
                                to_show = Some(id);
                            }
                            if r.double_clicked() {
                                to_tab = Some(id);
                            }
                        }
                        ui.add_space(4.0);
                    }
                    ui.add_space(6.0);
                    if self.new_project.is_some() {
                        let mut finished = false;
                        let mut name = String::new();
                        if let Some(buf) = &mut self.new_project {
                            ui.horizontal(|ui| {
                                ui.add_space(14.0);
                                let te = ui.add(
                                    egui::TextEdit::singleline(buf)
                                        .desired_width(SIDEBAR_W - 40.0)
                                        .margin(egui::Margin::symmetric(10, 6))
                                        .hint_text("Project name, then Enter"),
                                );
                                if !te.has_focus() && !te.lost_focus() {
                                    te.request_focus();
                                }
                                if te.lost_focus() || ui.input(|i| i.key_pressed(Key::Enter)) {
                                    finished = true;
                                    name = buf.trim().to_string();
                                }
                            });
                        }
                        if finished {
                            if !name.is_empty() && !self.doc.projects.iter().any(|p| p.name == name) {
                                let color = self.doc.projects.len();
                                self.doc.projects.push(Project { name: name.clone(), color, folder: String::new() });
                                for id in &self.selected {
                                    if let Some(n) = self.doc.nodes.iter_mut().find(|n| n.id == *id && !n.permanent) {
                                        n.project = Some(name.clone());
                                    }
                                }
                                self.dirty = true;
                            }
                            self.new_project_done = true;
                        }
                    } else {
                        let e = next_enter(&mut rows_seen);
                        if staggered(ui, e, |ui| tree_row(ui, &pal, 0, Some(Icon::Plus), None, "New project", "", false)).on_hover_text("Selected cards move into it").clicked() {
                            self.new_project = Some(String::new());
                        }
                    }
                    if !self.doc.saved_focuses.is_empty() {
                        side_caption(ui, &pal, "Saved focuses");
                        for (i, f) in self.doc.saved_focuses.clone().iter().enumerate() {
                            let e = next_enter(&mut rows_seen);
                            let resp = staggered(ui, e, |ui| tree_row(ui, &pal, 0, Some(Icon::Focus), None, &f.name, f.view.name(), false));
                            if resp.clicked() {
                                open_saved = Some(i);
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Forget this focus").clicked() {
                                    forget_saved = Some(i);
                                    ui.close();
                                }
                            });
                        }
                    }
                }
                SideView::Chats => {
                    // (id, title, state, preview, last time, AI, waiting on you)
                    let mut chats: Vec<(u64, String, RunState, String, f64, egui::Color32, bool)> = self
                        .doc
                        .nodes
                        .iter()
                        .filter(|n| n.kind == Kind::Chat)
                        .map(|n| {
                            let preview = if n.state == RunState::Working {
                                let s = n.stream.trim();
                                if s.is_empty() {
                                    "Working…".to_string()
                                } else {
                                    plain_preview(s)
                                }
                            } else {
                                n.messages
                                    .iter()
                                    .rev()
                                    .find(|m| m.role != Role::Notice)
                                    .map(|m| {
                                        let t = plain_preview(&m.text);
                                        if m.role == Role::User {
                                            format!("You: {t}")
                                        } else {
                                            t
                                        }
                                    })
                                    .unwrap_or_else(|| "No messages yet".to_string())
                            };
                            (n.id, n.title.clone(), n.state, preview, n.last_at, card::agent_color(n), n.permission.is_some())
                        })
                        .collect();
                    if self.list_tab == 1 {
                        chats.retain(|c| self.unread.contains(&c.0));
                    }
                    if by_name {
                        chats.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
                    } else {
                        chats.sort_by(|a, b| b.4.partial_cmp(&a.4).unwrap_or(std::cmp::Ordering::Equal));
                    }
                    ui.add_space(4.0);
                    if chats.is_empty() {
                        ui.add_space(48.0);
                        let (r, _) = ui.allocate_exact_size(vec2(SIDEBAR_W, 90.0), Sense::hover());
                        let c = r.center();
                        icons::draw(ui.painter(), Icon::Check, pos2(c.x, c.y - 20.0), 26.0, pal.faint);
                        ui.painter().text(pos2(c.x, c.y + 8.0), Align2::CENTER_CENTER, "You're all caught up", kit::semi(ty::BODY), pal.muted);
                        ui.painter().text(pos2(c.x, c.y + 28.0), Align2::CENTER_CENTER, "Chats that answer while you're away show here.", kit::font(ty::CAPTION), pal.faint);
                    }
                    for (id, title, st, preview, last_at, prov, waiting) in chats {
                        let mood = if waiting {
                            crate::motion::Mood::Waiting
                        } else if st == RunState::Working {
                            crate::motion::Mood::Working
                        } else {
                            crate::motion::Mood::Idle
                        };
                        let avatar = if id == MAIN_ID && mascot_on {
                            kit::AvatarKind::Mascot(mascot_style(), mood)
                        } else {
                            kit::AvatarKind::Tinted(prov)
                        };
                        let badge = match st {
                            RunState::Working => Some(card::status_color(&pal, st, now)),
                            RunState::Failed => Some(pal.danger),
                            _ => None,
                        };
                        let e = next_enter(&mut rows_seen);
                        let resp = kit::list_row(
                            ui,
                            &pal,
                            kit::ListRow {
                                avatar,
                                title: &title,
                                meta: &ago(last_at),
                                preview: &preview,
                                selected: selected.contains(&id) || open_card == Some(id),
                                badge,
                                unread: self.unread.contains(&id),
                                enter: e,
                                behind: pal.chrome,
                                t: if mascot_moves { now } else { 0.0 },
                            },
                        );
                        if resp.clicked() {
                            to_show = Some(id);
                        }
                        if resp.double_clicked() {
                            to_tab = Some(id);
                        }
                    }
                    ui.add_space(6.0);
                    let e = next_enter(&mut rows_seen);
                    if staggered(ui, e, |ui| tree_row(ui, &pal, 0, Some(Icon::Many), None, "Ask several AIs", "", false)).clicked() {
                        ask_several = true;
                    }
                }
            }
        });
        if new_chat {
            self.add_node(Kind::Chat, None);
        }
        if ask_several {
            let d = self.doc.settings.default_provider.clone();
            self.fanout = Some((String::new(), vec![d]));
        }
        if let Some(i) = open_saved {
            self.run_paction(PAction::OpenSaved(i), now);
        }
        if let Some(i) = forget_saved {
            if i < self.doc.saved_focuses.len() {
                self.doc.saved_focuses.remove(i);
                self.dirty = true;
            }
        }
        if self.new_project_done {
            self.new_project = None;
            self.new_project_done = false;
        }
        if let Some(p) = delete_project {
            self.doc.projects.retain(|x| x.name != p);
            for n in &mut self.doc.nodes {
                if n.project.as_deref() == Some(&p) {
                    n.project = None;
                }
            }
            self.dirty = true;
        }
        if let Some(id) = to_show {
            self.show_node(id);
        }
        if let Some(id) = to_tab {
            self.open_tab(id);
        }
        if let Some(p) = fly_project {
            self.show_project(&p);
        }
        // Footer: a hairline, then Recently deleted.
        let bin = self.doc.trash.len();
        let line_y = full.max.y - bottom_h + 8.0;
        ui.painter().hline((full.min.x + 14.0)..=(full.max.x - 14.0), line_y, Stroke::new(1.0, pal.line_soft));
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(12.0);
            if tree_row(ui, &pal, 0, Some(Icon::Bin), None, "Recently deleted", &bin.to_string(), false).clicked() {
                self.palette = Some(PaletteState { query: "Restore".into(), sel: 0, fresh: true });
            }
        });
    }

    // ---------- tab strip

    pub(super) fn titlebar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.w2_hooks(&ctx);
        let pal = self.pal;
        let now = self.now;
        let look = &self.doc.settings.look;
        let moving = look.moves(look.motion_menus);
        kit::set_motion(moving);
        let full = ui.max_rect();
        ui.painter().hline(full.x_range(), full.max.y - 0.5, Stroke::new(1.0, pal.line));
        // There's no Windows title bar: this strip's empty space is the window's handle (the tabs and buttons
        // laid over it take their own clicks).
        let handle = ui.interact(full, Id::unique("window-handle"), Sense::click_and_drag());
        window_handle(&ctx, &handle);
        let mut close: Option<usize> = None;
        let mut open_palette = false;
        let mut new_tab = false;
        let mut toggle_sidebar = false;
        let mut pick: Option<usize> = None;
        let mut active_tab: Option<Rect> = None;
        const TAB_H: f32 = 28.0;

        // Tabs that were just closed shrink away; new ones grow in.
        let ghost_id = Id::unique("tab-ghosts");
        let mut ghosts: Vec<TabGhost> = ctx.data(|d| d.get_temp::<Vec<TabGhost>>(ghost_id)).unwrap_or_default();
        let tabs = self.tabs.clone();
        let n_slots = (tabs.len() + ghosts.len()).max(1);
        // Room for the sidebar button, +, search, and the window's three buttons with their divider.
        let reserved = 8.0 + 34.0 + 6.0 + 36.0 + 34.0 + 24.0 + 132.0;
        let tab_w = ((full.width() - reserved) / n_slots as f32).clamp(110.0, 184.0);
        let mut animating = false;
        // The lit tab's pill is laid behind the tabs once we know where it is.
        let pill_slot = ui.painter().add(egui::Shape::Noop);

        ui.horizontal(|ui| {
            ui.set_height(full.height());
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(8.0);
            let open = self.doc.settings.sidebar_open;
            if icons::button(ui, Icon::Sidebar, 30.0, pal.faint, pal.hover, if open { "Hide the list (Ctrl+B)" } else { "Show the list (Ctrl+B)" }).clicked() {
                toggle_sidebar = true;
            }
            ui.add_space(2.0);
            let paint_ghosts = |ui: &mut Ui, at: usize, ghosts: &[TabGhost], animating: &mut bool| {
                for g in ghosts.iter().filter(|g| g.at == at) {
                    let k = 1.0 - motion::progress(now, g.t0, motion::SLOW, true);
                    if k <= 0.0 {
                        continue;
                    }
                    *animating = true;
                    let (r, _) = ui.allocate_exact_size(vec2((g.w * k).max(0.1), TAB_H), Sense::hover());
                    let p = ui.painter().with_clip_rect(r);
                    let col = pal.muted.gamma_multiply(k * k);
                    icons::draw(&p, if g.chat { Icon::Chat } else { Icon::Note }, pos2(r.min.x + 16.0, r.center().y), 14.0, col);
                    trunc(&p, pos2(r.min.x + 32.0, r.center().y), &g.label, kit::font(ty::SMALL), col, g.w - 50.0);
                }
            };
            for (i, t) in tabs.iter().copied().enumerate() {
                paint_ghosts(ui, i, &ghosts, &mut animating);
                let (label, icon) = match t {
                    Tab::Canvas => ("Home".to_string(), Icon::Home),
                    Tab::Board(id) => (self.slots.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_else(|| "Canvas".into()), Icon::Note),
                    Tab::Card(id) => match self.doc.node(id) {
                        Some(n) => (n.title.clone(), if n.kind == Kind::Chat { Icon::Chat } else { Icon::Note }),
                        None => ("(gone)".into(), Icon::Note),
                    },
                    Tab::New(_) => ("New tab".to_string(), Icon::Plus),
                };
                let key = match t {
                    Tab::Canvas => 0,
                    Tab::Board(id) => (1u64 << 40) + id,
                    Tab::Card(id) => id,
                    Tab::New(n) => (2u64 << 40) + n,
                };
                let open_k = match t {
                    Tab::Canvas | Tab::Board(_) | Tab::New(_) => 1.0,
                    Tab::Card(id) => {
                        let born = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with::<f64>(Id::unique(("tab-born", id)), || now));
                        let k = motion::progress(now, born, motion::SLOW, moving);
                        if k < 1.0 {
                            animating = true;
                        }
                        k
                    }
                };
                let w = tab_w * open_k;
                let (r, resp) = ui.allocate_exact_size(vec2(w.max(0.1), TAB_H), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let on = i == self.active;
                if on {
                    active_tab = Some(r);
                }
                let hov = motion::hover(&ctx, Id::unique(("tab-h", key)), resp.hovered() && !on, moving);
                let p = ui.painter().with_clip_rect(r.expand(2.0));
                if hov > 0.0 {
                    p.rect_filled(r, radius::pill(r), pal.hover.gamma_multiply(hov * 1.4));
                }
                let col = if on { pal.text } else { mix_c(pal.muted, pal.text, hov) }.gamma_multiply(open_k);
                icons::draw(&p, icon, pos2(r.min.x + 17.0, r.center().y), 14.0, if on { pal.accent_text.gamma_multiply(open_k) } else { col });
                let reserve = if t == Tab::Canvas { 14.0 } else { 34.0 };
                trunc(&p, pos2(r.min.x + 33.0, r.center().y), &label, if on { kit::semi(ty::SMALL) } else { kit::font(ty::SMALL) }, col, tab_w - 33.0 - reserve);
                if t != Tab::Canvas && open_k > 0.9 {
                    let cr = Rect::from_center_size(pos2(r.max.x - 16.0, r.center().y), vec2(20.0, 20.0));
                    let cresp = ui.interact(cr, Id::unique(("tabx", key)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let vis = kit::anim(&ctx, Id::unique(("tabx-v", key)), on || resp.hovered() || cresp.hovered(), 0.12);
                    let ch = motion::hover(&ctx, Id::unique(("tabx-h", key)), cresp.hovered(), moving);
                    if ch > 0.0 {
                        p.circle_filled(cr.center(), 10.0, pal.press.gamma_multiply(ch));
                    }
                    if vis > 0.0 {
                        icons::draw(&p, Icon::Close, cr.center(), 11.0, mix_c(pal.faint, pal.text, ch).gamma_multiply(vis));
                    }
                    if cresp.clicked() {
                        close = Some(i);
                    }
                }
                if resp.clicked() {
                    pick = Some(i);
                }
                if resp.middle_clicked() && t != Tab::Canvas {
                    close = Some(i);
                }
            }
            paint_ghosts(ui, tabs.len(), &ghosts, &mut animating);
            ui.add_space(2.0);
            if icons::button(ui, Icon::Plus, 30.0, pal.faint, pal.hover, "New tab (Ctrl+T)").clicked() {
                new_tab = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(5.0);
                window_buttons(ui, &pal, moving);
                ui.add_space(6.0);
                let (dr, _) = ui.allocate_exact_size(vec2(1.0, 16.0), Sense::hover());
                ui.painter().rect_filled(dr, 0.0, pal.line);
                ui.add_space(6.0);
                if icons::button(ui, Icon::Search, 30.0, pal.faint, pal.hover, "Search (Ctrl+K)").clicked() {
                    open_palette = true;
                }
            });
        });
        // The lit tab's pill glides to whichever tab is picked (a critically damped spring).
        if let Some(r) = active_tab {
            let d = motion::critical_damping(640.0);
            let x = motion::spring(&ctx, Id::unique("tab-pill-x"), r.min.x, 640.0, d, moving);
            let w = motion::spring(&ctx, Id::unique("tab-pill-w"), r.width(), 640.0, d, moving);
            let pill = Rect::from_min_size(pos2(x, r.min.y), vec2(w.max(8.0), r.height()));
            let shapes = vec![
                egui::Shape::from(pal.shadow(1).as_shape(pill, radius::pill(pill))),
                egui::Shape::rect_filled(pill, radius::pill(pill), pal.surface(1)),
                egui::Shape::rect_stroke(pill, radius::pill(pill), Stroke::new(1.0, pal.line), StrokeKind::Inside),
            ];
            ui.painter().set(pill_slot, egui::Shape::Vec(shapes));
        }
        if let Some(i) = pick {
            self.active = i;
        }
        if toggle_sidebar {
            self.doc.settings.sidebar_open = !self.doc.settings.sidebar_open;
        }
        if open_palette {
            self.palette = Some(PaletteState { query: String::new(), sel: 0, fresh: true });
        }
        if new_tab {
            self.new_tab();
        }
        if let Some(i) = close {
            if let Some(Tab::Board(id)) = self.tabs.get(i).copied() {
                self.close_board(id);
            } else if i < self.tabs.len() && i > 0 {
                if let Tab::Card(id) = self.tabs[i] {
                    ctx.data_mut(|d| d.remove::<f64>(Id::unique(("tab-born", id))));
                    if moving {
                        let (label, chat) = match self.doc.node(id) {
                            Some(n) => (n.title.clone(), n.kind == Kind::Chat),
                            None => ("(gone)".into(), false),
                        };
                        ghosts.push(TabGhost { at: i, label, chat, t0: now, w: tab_w });
                    }
                }
                self.tabs.remove(i);
                if self.active >= i {
                    self.active -= 1;
                }
            }
        }
        ghosts.retain(|g| now - g.t0 < motion::SLOW);
        ctx.data_mut(|d| d.insert_temp(ghost_id, ghosts));
        if animating {
            ctx.request_repaint();
        }
    }


    // ---------- the New tab page

    /// A blank page with four pill choices in the middle: New chat, New canvas, New focus, New note.
    pub(super) fn new_tab_page(&mut self, ui: &mut Ui, _id: u64, _now: f64) {
        let ctx = ui.ctx().clone();
        let pal = self.pal;
        let look = &self.doc.settings.look;
        let moving = look.moves(look.motion_menus);
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, pal.app);
        let p = ui.painter().clone();
        p.text(pos2(full.min.x + 24.0, full.min.y + 24.0), Align2::LEFT_CENTER, "New tab", kit::semi(ty::SMALL), pal.text);
        const W: f32 = 196.0;
        const H: f32 = 36.0;
        const GAP: f32 = 8.0;
        let rows: [(NewTabKind, Icon, &str, &str); 4] = [
            (NewTabKind::Chat, Icon::Chat, "New chat", "Ctrl+N"),
            (NewTabKind::Canvas, Icon::Canvas, "New canvas", ""),
            (NewTabKind::Focus, Icon::Focus, "New focus", ""),
            (NewTabKind::Note, Icon::Note, "New note", ""),
        ];
        let total = rows.len() as f32 * H + (rows.len() as f32 - 1.0) * GAP;
        let top = full.center().y - total / 2.0 + full.height() * 0.08;
        let mut picked: Option<NewTabKind> = None;
        for (i, (kind, icon, label, key)) in rows.iter().enumerate() {
            let r = Rect::from_min_size(pos2(full.center().x - W / 2.0, top + i as f32 * (H + GAP)), vec2(W, H));
            let resp = ui.interact(r, Id::unique(("newtab-pill", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let hov = motion::hover(&ctx, Id::unique(("newtab-pill-h", i)), resp.hovered(), moving);
            if hov > 0.0 {
                p.rect_filled(r, radius::pill(r), pal.hover.gamma_multiply(hov * 1.4));
            }
            p.rect_stroke(r, radius::pill(r), Stroke::new(1.0, mix_c(pal.line, pal.faint, hov)), StrokeKind::Inside);
            let col = mix_c(pal.muted, pal.text, hov.max(0.35));
            icons::draw(&p, *icon, pos2(r.min.x + 20.0, r.center().y), 14.0, col);
            p.text(pos2(r.min.x + 40.0, r.center().y), Align2::LEFT_CENTER, *label, kit::font(ty::SMALL), pal.text);
            if !key.is_empty() {
                let cap = Rect::from_center_size(pos2(r.max.x - 36.0, r.center().y), vec2(54.0, 20.0));
                p.rect_filled(cap, radius::pill(cap), pal.hover);
                p.text(cap.center(), Align2::CENTER_CENTER, *key, kit::font(ty::CAPTION), pal.muted);
            }
            if resp.clicked() {
                picked = Some(*kind);
            }
        }
        if let Some(k) = picked {
            self.pick_new_tab(k);
        }
    }

    // ---------- shortcuts

    pub(super) fn help_ui(&mut self, ctx: &egui::Context) {
        let look = &self.doc.settings.look;
        kit::set_motion(look.moves(look.motion_menus));
        let k = eased(ctx, Id::unique("help-open"), self.help_open, 0.2);
        if k <= 0.001 {
            return;
        }
        let pal = self.pal;
        let mut close = false;
        let rows: [(&str, &[&str]); 17] = [
            ("Search: jump to a chat, note or project, or run a command", &["Ctrl", "K"]),
            ("New tab: pick a chat, canvas, focus or note", &["Ctrl", "T"]),
            ("New chat in the middle of the screen", &["Ctrl", "N"]),
            ("New note", &["Ctrl", "Shift", "N"]),
            ("New chat where you click", &["Double-click"]),
            ("Zoom", &["Ctrl", "Scroll"]),
            ("Zoom in", &["Ctrl", "="]),
            ("Zoom out", &["Ctrl", "-"]),
            ("Zoom to 100%", &["Ctrl", "0"]),
            ("Next chat", &["F6"]),
            ("Previous chat", &["Shift", "F6"]),
            ("Undo", &["Ctrl", "Z"]),
            ("Redo", &["Ctrl", "Y"]),
            ("Delete the selected cards", &["Delete"]),
            ("Show or hide the sidebar", &["Ctrl", "B"]),
            ("Close tab", &["Ctrl", "W"]),
            ("Settings", &["Ctrl", ","]),
        ];
        let clicked = kit::modal(ctx, &pal, "help", k, vec2(540.0, 640.0), None, |ui, rect| {
            let (head, body) = split_header(rect, 60.0);
            if modal_header(ui, &pal, head, "Keyboard shortcuts", "Everything you can do without the mouse") {
                close = true;
            }
            let mut cui = ui.new_child(UiBuilder::new().max_rect(body.shrink2(vec2(24.0, 16.0))));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut cui, |ui| {
                kit::group_compact(ui, &pal, 42.0, |ui, g| {
                    for (what, keys) in rows {
                        g.row(ui, &pal, what, "", |ui| kit::kbds(ui, &pal, keys));
                    }
                    g.row(ui, &pal, "Leave focus, close search, clear the selection", "", |ui| kit::kbds(ui, &pal, &["Esc"]));
                });
            });
        });
        if close || clicked {
            self.help_open = false;
        }
    }

    // ---------- a card as a tab: unchanged (see app.rs `page`)

    // ---------- search palette

    pub(super) fn palette_ui(&mut self, ctx: &egui::Context, now: f64) {
        let look = &self.doc.settings.look;
        let moving = look.moves(look.motion_menus);
        kit::set_motion(moving);
        let pal = self.pal;
        let ghost_id = Id::unique("palette-ghost");
        let Some(mut st) = self.palette.take() else {
            // Closed: the last picture fades out.
            let Some(mut g) = ctx.data(|d| d.get_temp::<PaletteGhost>(ghost_id)) else { return };
            let closed = *g.closed_at.get_or_insert(now);
            ctx.data_mut(|d| d.insert_temp(ghost_id, g.clone()));
            let k = 1.0 - motion::progress(now, closed, motion::BASE, moving);
            if k <= 0.01 || !moving {
                ctx.data_mut(|d| d.remove::<PaletteGhost>(ghost_id));
                return;
            }
            ctx.request_repaint();
            let mut st = PaletteState { query: g.query.clone(), sel: g.sel, fresh: false };
            let h = palette_height(g.rows.len());
            kit::modal(ctx, &pal, "palette", k, vec2(620.0, h), Some(84.0), |ui, rect| {
                draw_palette(ui, rect, &pal, &mut st, &g.rows, false);
            });
            return;
        };
        let items = self.palette_items();
        let q = st.query.to_lowercase();
        let filtered: Vec<&(String, String, PAction)> = items
            .iter()
            .filter(|(a, b, _)| q.is_empty() || a.to_lowercase().contains(&q) || b.to_lowercase().contains(&q))
            .take(40)
            .collect();
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
            st.sel = (st.sel + 1).min(filtered.len().saturating_sub(1));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
            st.sel = st.sel.saturating_sub(1);
        }
        st.sel = st.sel.min(filtered.len().saturating_sub(1));
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        if st.fresh {
            self.palette_at = now;
        }
        let pop = eased_from(now, self.palette_at, moving);
        if pop < 1.0 {
            ctx.request_repaint();
        }
        let rows: Vec<(String, String)> = filtered.iter().map(|(a, b, _)| (a.clone(), b.clone())).collect();
        ctx.data_mut(|d| d.insert_temp(ghost_id, PaletteGhost { query: st.query.clone(), sel: st.sel, rows: rows.clone(), closed_at: None }));
        let mut chosen: Option<PAction> = None;
        let clicked = kit::modal(ctx, &pal, "palette", pop, vec2(620.0, palette_height(rows.len())), Some(84.0), |ui, rect| {
            if let Some(i) = draw_palette(ui, rect, &pal, &mut st, &rows, true) {
                chosen = filtered.get(i).map(|(_, _, a)| a.clone());
            }
        });
        if enter {
            if let Some((_, _, a)) = filtered.get(st.sel) {
                chosen = Some(a.clone());
            }
        }
        if let Some(a) = chosen {
            self.run_paction(a, now);
        } else if !clicked {
            self.palette = Some(st);
        }
    }

    // ---------- settings

    pub(super) fn settings_ui(&mut self, ctx: &egui::Context) {
        let look = &self.doc.settings.look;
        kit::set_motion(look.moves(look.motion_menus));
        let k = eased(ctx, Id::unique("settings-open"), self.settings_open, 0.22);
        if k <= 0.001 {
            if !self.settings_open && !self.status_cache.is_empty() {
                self.status_cache.clear();
            }
            return;
        }
        let pal = self.pal;
        if self.status_cache.is_empty() {
            self.refresh_status();
        }
        let mut close = false;
        let mut recheck = false;
        let mut keys_changed = false;
        let keys = &mut self.keys;
        let status = &self.status_cache;
        let s = &mut self.doc.settings;
        let before = (s.theme, s.accent, s.grid, s.claude_command.clone(), s.allow_edits, s.default_provider.clone(), s.providers.clone(), s.look.clone(), s.max_turns);
        let page = SETTINGS_PAGE.load(Ordering::Relaxed).min(SETTINGS_PAGES.len() as u8 - 1) as usize;
        let mut new_page = page;
        let live = self.settings_open;
        let clicked = kit::modal(ctx, &pal, "settings", k, vec2(860.0, 660.0), None, |ui, rect| {
            let (head, body) = split_header(rect, 62.0);
            if modal_header(ui, &pal, head, "Settings", SETTINGS_PAGES[page].0) {
                close = true;
            }
            // Left: the sections.
            let nav = Rect::from_min_max(body.min, pos2(body.min.x + 200.0, body.max.y));
            ui.painter().rect_filled(nav, CornerRadius { nw: 0, ne: 0, sw: radius::XL as u8, se: 0 }, kit_nav_fill(&pal));
            ui.painter().vline(nav.max.x - 0.5, nav.y_range(), Stroke::new(1.0, pal.line_soft));
            let mut y = nav.min.y + 14.0;
            // One highlight glides to the picked section on a critically damped spring.
            {
                let moving = kit::motion();
                let ty_ = motion::spring(ctx, Id::unique("settings-nav-hl"), nav.min.y + 14.0 + page as f32 * 40.0, 600.0, motion::critical_damping(600.0), moving);
                let hl = Rect::from_min_size(pos2(nav.min.x + 12.0, ty_), vec2(nav.width() - 24.0, 36.0));
                ui.painter().rect_filled(hl, radius::of(radius::MD), pal.accent_soft);
            }
            for (i, (name, icon)) in SETTINGS_PAGES.iter().enumerate() {
                let r = Rect::from_min_size(pos2(nav.min.x + 12.0, y), vec2(nav.width() - 24.0, 36.0));
                let resp = ui.interact(r, Id::unique(("settings-nav", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let on = i == page;
                let h = motion::hover(ctx, Id::unique(("settings-nav-h", i)), resp.hovered() && !on, kit::motion());
                let sel = kit::anim(ctx, Id::unique(("settings-nav-s", i)), on, 0.16);
                let p = ui.painter();
                if h > 0.0 {
                    p.rect_filled(r, radius::of(radius::MD), pal.hover.gamma_multiply(h * 1.5));
                }
                let col = mix_c(mix_c(pal.muted, pal.text, h), pal.accent_text, sel);
                icons::draw(p, *icon, pos2(r.min.x + 20.0, r.center().y), 16.0, col);
                p.text(pos2(r.min.x + 40.0, r.center().y), Align2::LEFT_CENTER, *name, if on { kit::semi(ty::BODY) } else { kit::font(ty::BODY) }, if on { pal.text } else { col });
                if resp.clicked() && live {
                    new_page = i;
                }
                y += 40.0;
            }
            ui.painter().text(pos2(nav.min.x + 24.0, nav.max.y - 22.0), Align2::LEFT_CENTER, format!("Drift {}", env!("CARGO_PKG_VERSION")), kit::font(ty::CAPTION), pal.faint);
            // Right: the page.
            let content = Rect::from_min_max(pos2(nav.max.x, body.min.y), body.max);
            let mut cui = ui.new_child(UiBuilder::new().max_rect(content.shrink2(vec2(28.0, 0.0))));
            kit::style_modal(&mut cui, &pal);
            egui::ScrollArea::vertical().id_salt(("settings-page", page)).auto_shrink([false, false]).show(&mut cui, |ui| {
                ui.set_width(ui.available_width() - 6.0);
                ui.add_space(22.0);
                match page {
                    0 => settings_appearance(ui, &pal, s, ctx),
                    1 => settings_motion(ui, &pal, s),
                    2 => settings_ai(ui, &pal, s, keys, status, ctx, &mut recheck, &mut keys_changed),
                    _ => settings_setup(ui, &pal),
                }
                ui.add_space(28.0);
            });
        });
        SETTINGS_PAGE.store(new_page as u8, Ordering::Relaxed);
        let after = (s.theme, s.accent, s.grid, s.claude_command.clone(), s.allow_edits, s.default_provider.clone(), s.providers.clone(), s.look.clone(), s.max_turns);
        let cfg_changed = before.6 != after.6;
        if before != after {
            self.dirty = true;
        }
        if keys_changed && self.path.is_some() {
            self.keys.retain(|_, v| !v.trim().is_empty());
            save_keys(&self.keys);
        }
        if recheck || cfg_changed || keys_changed {
            self.refresh_status();
        }
        if close || clicked {
            self.settings_open = false;
        }
    }

    // ---------- toasts

    pub(super) fn toast_ui(&mut self, ctx: &egui::Context, now: f64) {
        const SHOWN: f64 = 3.5;
        let Some((text, t0)) = self.toast.clone() else { return };
        let age = now - t0;
        if age > SHOWN {
            self.toast = None;
            return;
        }
        let pal = self.pal;
        let look = &self.doc.settings.look;
        let moving = look.moves(look.motion_menus);
        kit::set_motion(moving);
        let inn = motion::progress(now, t0, motion::SLOW, moving);
        let out = if moving && age > SHOWN - motion::BASE { ((SHOWN - age) / motion::BASE).clamp(0.0, 1.0) as f32 } else { 1.0 };
        let a = inn.min(out);
        let drop = if age > SHOWN - motion::BASE { (1.0 - a) * 12.0 } else { (1.0 - motion::back_out_s(inn, 1.4)) * 22.0 };
        let pos = pos2(self.stage.center().x, self.stage.min.y + 16.0 - drop);
        let (icon, tint) = if text.starts_with("Deleted") {
            (Icon::Bin, pal.danger)
        } else if text.starts_with("Connected") {
            (Icon::Link, pal.accent_text)
        } else if text.starts_with("Brought") || text.starts_with("Copied") || text.starts_with("Saved") {
            (Icon::Check, pal.success)
        } else {
            (Icon::Info, pal.accent_text)
        };
        egui::Area::new(Id::unique("toast")).fixed_pos(pos).pivot(Align2::CENTER_TOP).order(Order::Foreground).show(ctx, |ui| {
            ui.set_opacity(a);
            egui::Frame::new()
                .fill(pal.surface(2))
                .stroke(Stroke::new(1.0, pal.line))
                .corner_radius(CornerRadius::same(radius::XL as u8 + 4))
                .shadow(pal.shadow(2))
                .inner_margin(egui::Margin { left: 10, right: 16, top: 9, bottom: 9 })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 12.0, with_a(tint, 0.16));
                        icons::draw(ui.painter(), icon, r.center(), 14.0, tint);
                        ui.label(kit::body(&pal, text.clone()));
                    });
                });
        });
        // Repaint while it slides, and once when it is due to start leaving.
        if a < 1.0 {
            ctx.request_repaint();
        } else if age < SHOWN - motion::BASE {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((SHOWN - motion::BASE - age).max(0.0) + 0.02));
        } else {
            ctx.request_repaint();
        }
    }
}

#[derive(Clone)]
struct TabGhost {
    at: usize,
    label: String,
    chat: bool,
    t0: f64,
    w: f32,
}

#[derive(Clone)]
struct PaletteGhost {
    query: String,
    sel: usize,
    rows: Vec<(String, String)>,
    closed_at: Option<f64>,
}

// ---------- the window's own controls (Drift has no Windows title bar)

#[derive(Clone, Copy, PartialEq)]
enum WinBtn {
    Min,
    Max,
    Close,
}

/// Minimise, maximise or restore, and close, as soft rounded buttons that sit with the tabs. Close turns red under
/// the pointer, as on Windows. In a right-to-left layout, close comes first so it ends up rightmost.
pub(super) fn window_buttons(ui: &mut Ui, pal: &Palette, moving: bool) {
    let ctx = ui.ctx().clone();
    let maxed = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    let order = if ui.layout().prefer_right_to_left() { [WinBtn::Close, WinBtn::Max, WinBtn::Min] } else { [WinBtn::Min, WinBtn::Max, WinBtn::Close] };
    for (k, b) in order.into_iter().enumerate() {
        if k > 0 {
            ui.add_space(2.0);
        }
        let tip = match b {
            WinBtn::Min => "Minimise",
            WinBtn::Max if maxed => "Restore",
            WinBtn::Max => "Maximise",
            WinBtn::Close => "Close",
        };
        let (r, resp) = ui.allocate_exact_size(vec2(36.0, 28.0), Sense::click());
        let resp = resp.on_hover_text(tip);
        let h = motion::hover(&ctx, Id::unique(("win-btn", b as u8)), resp.hovered(), moving);
        let red = Color32::from_rgb(0xc4, 0x2b, 0x1c);
        let p = ui.painter();
        if h > 0.0 {
            let bg = if b == WinBtn::Close { red.gamma_multiply(h) } else { pal.hover.gamma_multiply(h * 1.4) };
            p.rect_filled(r, 8.0, bg);
        }
        let col = if b == WinBtn::Close { mix_c(pal.muted, Color32::WHITE, h) } else { mix_c(pal.muted, pal.text, h) };
        let c = r.center();
        let s = Stroke::new(1.2, col);
        match b {
            WinBtn::Min => {
                p.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], s);
            }
            WinBtn::Max if maxed => {
                // Restore: two squares, the back one peeking out at the top right.
                p.rect_stroke(Rect::from_center_size(c + vec2(-1.0, 1.0), vec2(8.0, 8.0)), 1.5, s, StrokeKind::Middle);
                p.add(egui::Shape::line(vec![c + vec2(-3.0, -3.0), c + vec2(-3.0, -5.0), c + vec2(5.0, -5.0), c + vec2(5.0, 3.0), c + vec2(3.0, 3.0)], s));
            }
            WinBtn::Max => {
                p.rect_stroke(Rect::from_center_size(c, vec2(10.0, 10.0)), 1.5, s, StrokeKind::Middle);
            }
            WinBtn::Close => {
                p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], s);
                p.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], s);
            }
        }
        if resp.clicked() {
            ctx.send_viewport_cmd(match b {
                WinBtn::Min => egui::ViewportCommand::Minimized(true),
                WinBtn::Max => egui::ViewportCommand::Maximized(!maxed),
                WinBtn::Close => egui::ViewportCommand::Close,
            });
        }
    }
}

/// Make `resp` (an empty strip of chrome) the window's handle: drag it to move the window, double-click to maximise.
pub(super) fn window_handle(ctx: &egui::Context, resp: &egui::Response) {
    if resp.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if resp.double_clicked() {
        let maxed = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maxed));
    }
}

/// Canvas only hides the tab bar, so the window's controls float in the top right corner: a grip to move the
/// window, then minimise, maximise and close, on a small raised pill.
pub(super) fn floating_window_buttons(ctx: &egui::Context, pal: &Palette, moving: bool) {
    egui::Area::new(Id::unique("win-float"))
        .anchor(Align2::RIGHT_TOP, vec2(-10.0, 10.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(pal.surface(1))
                .stroke(Stroke::new(1.0, pal.line))
                .corner_radius(12.0)
                .inner_margin(egui::Margin::same(3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let (r, resp) = ui.allocate_exact_size(vec2(20.0, 28.0), Sense::click_and_drag());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::Grab).on_hover_text("Drag to move the window");
                        for dy in [-4.0, 0.0, 4.0] {
                            for dx in [-2.0, 2.0] {
                                ui.painter().circle_filled(r.center() + vec2(dx, dy), 1.1, pal.faint);
                            }
                        }
                        window_handle(ctx, &resp);
                        window_buttons(ui, pal, moving);
                    });
                });
        });
}

/// With no Windows frame, the window's edges are Drift's to handle: near an edge the pointer shows the resize
/// arrows and a press starts resizing. A one-pixel line round the window keeps it apart from what's behind.
pub(super) fn window_edges(ctx: &egui::Context, pal: &Palette) {
    let (maxed, full) = ctx.input(|i| (i.viewport().maximized.unwrap_or(false), i.viewport().fullscreen.unwrap_or(false)));
    if maxed || full {
        return;
    }
    let rect = ctx.content_rect();
    ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("window-border")))
        .rect_stroke(rect, 0.0, Stroke::new(1.0, pal.line), StrokeKind::Inside);
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let m = 5.0;
    let (l, r, t, b) = (p.x - rect.min.x < m, rect.max.x - p.x < m, p.y - rect.min.y < m, rect.max.y - p.y < m);
    use egui::{CursorIcon as C, ResizeDirection as D};
    let dir = match (l, r, t, b) {
        (true, _, true, _) => Some((D::NorthWest, C::ResizeNorthWest)),
        (_, true, true, _) => Some((D::NorthEast, C::ResizeNorthEast)),
        (true, _, _, true) => Some((D::SouthWest, C::ResizeSouthWest)),
        (_, true, _, true) => Some((D::SouthEast, C::ResizeSouthEast)),
        (true, _, _, _) => Some((D::West, C::ResizeWest)),
        (_, true, _, _) => Some((D::East, C::ResizeEast)),
        (_, _, true, _) => Some((D::North, C::ResizeNorth)),
        (_, _, _, true) => Some((D::South, C::ResizeSouth)),
        _ => None,
    };
    if let Some((d, c)) = dir {
        ctx.set_cursor_icon(c);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d));
        }
    }
}

fn mix_c(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(m(ar, br), m(ag, bg), m(ab, bb), m(aa, ba))
}

fn with_a(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0).round().clamp(0.0, 255.0) as u8)
}

fn eased_from(now: f64, start: f64, on: bool) -> f32 {
    motion::progress(now, start, motion::BASE, on)
}

fn kit_nav_fill(pal: &Palette) -> Color32 {
    mix_c(pal.raised, pal.chrome, if pal.dark { 0.55 } else { 0.5 })
}

/// A modal's header strip and the rest below it.
fn split_header(rect: Rect, h: f32) -> (Rect, Rect) {
    (Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + h)), Rect::from_min_max(pos2(rect.min.x, rect.min.y + h), rect.max))
}

/// Title, a quiet subtitle, and a close button; true when close was clicked.
fn modal_header(ui: &mut Ui, pal: &Palette, head: Rect, title: &str, sub: &str) -> bool {
    ui.painter().hline(head.x_range(), head.max.y - 0.5, Stroke::new(1.0, pal.line_soft));
    ui.painter().text(pos2(head.min.x + 28.0, head.center().y - 1.0), Align2::LEFT_CENTER, title, kit::semi(ty::LEAD), pal.text);
    let tw = kit::text_width(ui.painter(), title, kit::semi(ty::LEAD));
    ui.painter().text(pos2(head.min.x + 28.0 + tw + 12.0, head.center().y), Align2::LEFT_CENTER, sub, kit::font(ty::SMALL), pal.faint);
    let kw = kit::kbds_width(ui.painter(), &["Esc"]);
    kit::paint_kbds(ui.painter(), pal, head.max.x - 62.0, head.center().y, &["Esc"]);
    let _ = kw;
    let mut b = ui.new_child(UiBuilder::new().max_rect(Rect::from_center_size(pos2(head.max.x - 30.0, head.center().y), vec2(32.0, 32.0))));
    icons::button(&mut b, Icon::Close, 32.0, pal.muted, pal.hover, "Close (Esc)").clicked()
}

// ---------- sidebar rows

/// The rail's fill: a step darker than the list panel in dark mode, a step off the chrome in light.
pub(super) fn rail_fill(pal: &Palette) -> Color32 {
    if pal.dark {
        mix_c(pal.chrome, Color32::BLACK, 0.28)
    } else {
        mix_c(pal.chrome, pal.text, 0.035)
    }
}

/// One rail icon: a 40 px hit tile centred on `c`, a soft tile on hover, the icon brightening. True when clicked.
#[allow(clippy::too_many_arguments)]
fn rail_item(ui: &mut Ui, pal: &Palette, id: Id, c: Pos2, icon: Icon, tip: &str, on: bool, enter: f32) -> bool {
    let r = Rect::from_center_size(c, vec2(40.0, 40.0));
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
    let moving = kit::motion();
    let h = motion::hover(ui.ctx(), id.with("h"), resp.hovered(), moving);
    let down = motion::press(ui.ctx(), id.with("d"), resp.is_pointer_button_down_on(), moving);
    let mut p = ui.painter().clone();
    p.multiply_opacity(enter);
    if !on && h > 0.0 {
        p.rect_filled(r.shrink(down * 2.0), radius::of(radius::MD), pal.hover.gamma_multiply(h * 1.6));
    }
    icons::draw(&p, icon, c, 21.0 * (1.0 - 0.1 * down), mix_c(pal.muted, pal.text, if on { 1.0 } else { h }));
    if resp.has_focus() {
        kit::focus_ring(&p, pal, r, radius::MD);
    }
    resp.clicked()
}

/// A row that comes in with a fade (its turn in a staggered entrance): `e` runs 0..1.
fn staggered<R>(ui: &mut Ui, e: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    if e >= 1.0 {
        return add(ui);
    }
    ui.scope(|ui| {
        ui.set_opacity(motion::power3_out(e));
        add(ui)
    })
    .inner
}

/// "now", "12m", "3h", "2d", "3w": how long ago, for the list's time column ("" when unknown).
pub(super) fn ago(last_at: f64) -> String {
    if last_at <= 0.0 {
        return String::new();
    }
    let s = (now_secs() - last_at).max(0.0);
    if s < 60.0 {
        "now".into()
    } else if s < 3600.0 {
        format!("{}m", (s / 60.0) as u32)
    } else if s < 86_400.0 {
        format!("{}h", (s / 3600.0) as u32)
    } else if s < 7.0 * 86_400.0 {
        format!("{}d", (s / 86_400.0) as u32)
    } else {
        format!("{}w", (s / (7.0 * 86_400.0)) as u32)
    }
}

fn side_caption(ui: &mut Ui, pal: &Palette, text: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    ui.painter().text(pos2(r.min.x + 20.0, r.max.y - 8.0), Align2::LEFT_BOTTOM, text.to_uppercase(), kit::semi(ty::CAPTION - 1.0), pal.faint);
}

/// A row's backdrop: a tint that eases in on a spring when hovered, a stronger one when pressed, and the
/// selected look. Rounded 12 (never more than a pill).
fn row_bg(ui: &Ui, pal: &Palette, r: Rect, resp: &egui::Response, on: bool) -> f32 {
    let k = motion::hover(ui.ctx(), resp.id.with("row-hover"), resp.hovered(), kit::motion());
    let p = ui.painter();
    let rr = radius::of(radius::MD.min(r.height() / 2.0));
    if on {
        p.rect_filled(r, rr, pal.selected);
    }
    if k > 0.0 {
        let c = if resp.is_pointer_button_down_on() { pal.press } else { pal.hover };
        p.rect_filled(r, rr, c.gamma_multiply(k));
    }
    k
}

/// What sits at a row's right edge: shortcut chips for "Ctrl N", else a quiet count.
fn row_trail(ui: &Ui, pal: &Palette, r: Rect, trail: &str) -> f32 {
    if trail.is_empty() {
        return 0.0;
    }
    let p = ui.painter();
    if trail.starts_with("Ctrl") {
        let keys: Vec<&str> = trail.split_whitespace().collect();
        let left = kit::paint_kbds(p, pal, r.max.x - 8.0, r.center().y, &keys);
        return r.max.x - left + 8.0;
    }
    let g = p.layout_no_wrap(trail.to_string(), kit::semi(ty::CAPTION), pal.faint);
    let w = (g.size().x + 12.0).max(22.0);
    let pill = Rect::from_center_size(pos2(r.max.x - 8.0 - w / 2.0, r.center().y), vec2(w, 18.0));
    p.rect_filled(pill, radius::pill(pill), with_a(pal.text, if pal.dark { 0.07 } else { 0.06 }));
    p.galley(pill.center() - g.size() / 2.0, g, pal.faint);
    w + 12.0
}

#[allow(clippy::too_many_arguments)]
pub(super) fn tree_row(ui: &mut Ui, pal: &Palette, depth: usize, icon: Option<Icon>, dot: Option<Color32>, label: &str, trail: &str, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h()), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let r = r.shrink2(vec2(8.0, 0.0));
    let k = row_bg(ui, pal, r, &resp, on);
    let x = r.min.x + 10.0 + depth as f32 * 16.0;
    let p = ui.painter();
    if let Some(i) = icon {
        icons::draw(p, i, pos2(x + 8.0, r.center().y), 16.0, mix_c(pal.muted, pal.text, if on { 1.0 } else { k }));
    }
    if let Some(c) = dot {
        p.rect_filled(Rect::from_center_size(pos2(x + 8.0, r.center().y), vec2(10.0, 10.0)), 3.0, c);
    }
    let used = row_trail(ui, pal, r, trail);
    trunc(ui.painter(), pos2(x + 28.0, r.center().y), label, kit::font(ty::BODY), pal.text, r.max.x - 10.0 - used - (x + 28.0));
    resp
}

#[allow(clippy::too_many_arguments)]
pub(super) fn node_row(ui: &mut Ui, pal: &Palette, id: u64, kind: Kind, title: &str, col: egui::Color32, st: RunState, on: bool, now: f64) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h()), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let r = r.shrink2(vec2(8.0, 0.0));
    let k = row_bg(ui, pal, r, &resp, on);
    let x = r.min.x + 26.0;
    let ic = mix_c(pal.muted, pal.text, if on { 1.0 } else { k });
    let p = ui.painter();
    if id == MAIN_ID {
        let mood = if st == RunState::Working { crate::motion::Mood::Working } else { crate::motion::Mood::Idle };
        card::mascot(p, pos2(x + 8.0, r.center().y), 7.5, pal, now, mascot_style(), mood);
    } else if kind == Kind::Chat {
        // The Drift ball in the chat's colour: the same one the chats list, the card header and Agents wear.
        kit::paint_avatar(p, pal, pos2(x + 8.0, r.center().y), 18.0, kit::AvatarKind::Tinted(col), 0.0);
    } else {
        let icon = match kind {
            Kind::Terminal => Icon::Terminal,
            Kind::Web => Icon::Globe,
            _ => Icon::Note,
        };
        icons::draw(p, icon, pos2(x + 8.0, r.center().y), 15.0, ic);
    }
    let busy = st == RunState::Working;
    if busy {
        p.circle_filled(pos2(r.max.x - 14.0, r.center().y), 3.5, card::status_color(pal, st, now));
    }
    trunc(ui.painter(), pos2(x + 26.0, r.center().y), title, kit::font(ty::BODY), pal.text, r.max.x - (x + 26.0) - if busy { 28.0 } else { 10.0 });
    resp
}

// ---------- search palette drawing

fn palette_height(rows: usize) -> f32 {
    let list = if rows == 0 { 150.0 } else { (rows as f32 * 42.0 + 16.0).min(366.0) };
    56.0 + list + 40.0
}

fn palette_meta(b: &str) -> (Icon, Vec<String>, String) {
    let head = b.split(" · ").next().unwrap_or(b);
    let icon = match head.split_whitespace().next().unwrap_or("") {
        "Chat" => Icon::Chat,
        "Note" => Icon::Note,
        "Terminal" => Icon::Terminal,
        "Web" => Icon::Globe,
        "Project" => Icon::Home,
        "Look" => Icon::Appearance,
        "Setup" => Icon::Download,
        "Add" => Icon::Plus,
        "Saved" => Icon::Focus,
        "Deleted" => Icon::Bin,
        _ => Icon::Many,
    };
    if let Some(rest) = b.strip_prefix("Command") {
        let rest = rest.trim();
        if !rest.is_empty() {
            return (icon, kit::split_keys(rest).into_iter().map(|s| s.to_string()).collect(), String::new());
        }
        return (icon, vec![], "Command".into());
    }
    (icon, vec![], b.to_string())
}

/// The palette's contents: the search box, the result rows, the hint bar. Returns the row clicked.
fn draw_palette(ui: &mut Ui, rect: Rect, pal: &Palette, st: &mut PaletteState, rows: &[(String, String)], live: bool) -> Option<usize> {
    let mut clicked = None;
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), 56.0));
    let foot = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 40.0), rect.max);
    let list = Rect::from_min_max(pos2(rect.min.x, top.max.y), pos2(rect.max.x, foot.min.y));
    // The search box.
    icons::draw(ui.painter(), Icon::Search, pos2(top.min.x + 28.0, top.center().y), 17.0, pal.faint);
    let entry = Rect::from_center_size(pos2((top.min.x + 50.0 + top.max.x - 76.0) / 2.0, top.center().y), vec2(top.max.x - 76.0 - (top.min.x + 50.0), 30.0));
    if live {
        let mut tui = ui.new_child(UiBuilder::new().max_rect(entry).layout(Layout::left_to_right(Align::Center)));
        let te = tui.add(
            egui::TextEdit::singleline(&mut st.query)
                .frame(egui::Frame::NONE)
                .desired_width(entry.width())
                .font(kit::font(16.0))
                .hint_text(RichText::new("Jump to a chat, note or project, or run a command").color(pal.faint)),
        );
        if st.fresh || !te.has_focus() {
            te.request_focus();
            st.fresh = false;
        }
        if te.changed() {
            st.sel = 0;
        }
    } else {
        ui.painter().text(pos2(entry.min.x, entry.center().y), Align2::LEFT_CENTER, &st.query, kit::font(16.0), pal.text);
    }
    kit::paint_kbds(ui.painter(), pal, top.max.x - 20.0, top.center().y, &["Esc"]);
    ui.painter().hline(top.x_range(), top.max.y - 0.5, Stroke::new(1.0, pal.line_soft));

    // The results.
    if rows.is_empty() {
        let c = list.center();
        icons::draw(ui.painter(), Icon::Search, pos2(c.x, c.y - 22.0), 26.0, pal.faint);
        ui.painter().text(pos2(c.x, c.y + 6.0), Align2::CENTER_CENTER, "Nothing matches", kit::semi(14.0), pal.muted);
        ui.painter().text(pos2(c.x, c.y + 26.0), Align2::CENTER_CENTER, "Try a chat's name, a project, or a command like “New note”.", kit::font(ty::SMALL), pal.faint);
    } else {
        let mut lui = ui.new_child(UiBuilder::new().max_rect(list.shrink2(vec2(8.0, 0.0))));
        let moved = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(list.height()).show(&mut lui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add_space(8.0);
            for (i, (a, b)) in rows.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), if live { Sense::click() } else { Sense::hover() });
                let on = i == st.sel;
                if live && resp.hovered() && moved {
                    st.sel = i;
                }
                if on {
                    resp.scroll_to_me(None);
                }
                let (icon, keys, sub) = palette_meta(b);
                let p = ui.painter();
                if on {
                    p.rect_filled(r, 10.0, pal.accent_soft);
                } else if resp.hovered() {
                    p.rect_filled(r, 10.0, pal.hover);
                }
                let tile = Rect::from_center_size(pos2(r.min.x + 24.0, r.center().y), vec2(28.0, 28.0));
                p.rect_filled(tile, 8.0, if on { with_a(pal.accent_text, 0.16) } else { with_a(pal.text, if pal.dark { 0.06 } else { 0.05 }) });
                icons::draw(p, icon, tile.center(), 15.0, if on { pal.accent_text } else { pal.muted });
                // Right side first, so the title knows how much room is left.
                let mut right = r.max.x - 12.0;
                if on {
                    right = kit::paint_kbds(p, pal, right, r.center().y, &["Enter"]) - 10.0;
                }
                if !keys.is_empty() {
                    let ks: Vec<&str> = keys.iter().map(|s| s.as_str()).collect();
                    if !on {
                        right = kit::paint_kbds(p, pal, right, r.center().y, &ks) - 10.0;
                    }
                } else if !sub.is_empty() {
                    let g = p.layout_no_wrap(sub.clone(), kit::font(ty::SMALL), if on { pal.muted } else { pal.faint });
                    let w = g.size().x.min(200.0);
                    trunc(p, pos2(right - w, r.center().y), &sub, kit::font(ty::SMALL), if on { pal.muted } else { pal.faint }, w);
                    right -= w + 12.0;
                }
                trunc(p, pos2(r.min.x + 46.0, r.center().y), a, kit::font(14.0), pal.text, right - (r.min.x + 46.0));
                if live && resp.clicked() {
                    clicked = Some(i);
                }
            }
            ui.add_space(8.0);
        });
    }

    // The hint bar.
    let p = ui.painter().clone();
    p.rect_filled(foot, CornerRadius { nw: 0, ne: 0, sw: radius::XL as u8, se: radius::XL as u8 }, mix_c(pal.raised, if pal.dark { Color32::BLACK } else { pal.text }, if pal.dark { 0.14 } else { 0.03 }));
    p.hline(foot.x_range(), foot.min.y + 0.5, Stroke::new(1.0, pal.line_soft));
    let mut x = foot.min.x + 20.0;
    for (keys, what) in [(&["Up", "Down"][..], "Navigate"), (&["Enter"][..], "Open"), (&["Esc"][..], "Close")] {
        let w = kit::kbds_width(&p, keys);
        kit::paint_kbds(&p, pal, x + w, foot.center().y, keys);
        x += w + 8.0;
        p.text(pos2(x, foot.center().y), Align2::LEFT_CENTER, what, kit::font(ty::SMALL), pal.faint);
        x += kit::text_width(&p, what, kit::font(ty::SMALL)) + 18.0;
    }
    let n = rows.len();
    p.text(pos2(foot.max.x - 20.0, foot.center().y), Align2::RIGHT_CENTER, if n == 1 { "1 result".to_string() } else { format!("{n} results") }, kit::font(ty::SMALL), pal.faint);
    clicked
}

// ---------- settings pages

use crate::providers::ProviderDef;

fn settings_appearance(ui: &mut Ui, pal: &Palette, s: &mut Settings, ctx: &egui::Context) {
    kit::section(ui, pal, "Theme", "How Drift looks all over.", true);
    kit::group(ui, pal, |ui, g| {
        g.row(ui, pal, "Mode", "Light or dark.", |ui| {
            kit::segmented(ui, pal, "theme", &mut s.theme, &[(ThemeMode::Dark, "Dark"), (ThemeMode::Light, "Light")]);
        });
        g.row(ui, pal, "Accent", "Highlights, buttons and selection.", |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for a in Accent::ALL.into_iter().rev() {
                let p = Palette::new(s.theme, a);
                let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                let resp = ui.interact(r, Id::unique(("accent", a.name())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let on = s.accent == a;
                let h = kit::anim(ctx, Id::unique(("accent-h", a.name())), resp.hovered(), 0.12);
                let sel = kit::anim(ctx, Id::unique(("accent-s", a.name())), on, 0.16);
                let c = r.center();
                ui.painter().circle_filled(c, 9.0 + 1.0 * h, p.accent);
                if sel > 0.0 {
                    ui.painter().circle_stroke(c, 12.0, Stroke::new(2.0, pal.text.gamma_multiply(sel)));
                    icons::draw(ui.painter(), Icon::Check, c, 11.0, kit::on_color(p.accent, p.on_accent).gamma_multiply(sel));
                }
                if resp.on_hover_text(a.name()).clicked() {
                    s.accent = a;
                }
            }
        });
        g.row(ui, pal, "Grid", "The pattern behind the canvas.", |ui| {
            kit::segmented(ui, pal, "grid", &mut s.grid, &[(GridStyle::Dots, "Dots"), (GridStyle::Lines, "Lines"), (GridStyle::None, "None")]);
        });
    });

    kit::section(ui, pal, "Skin", "A colour theme for the whole app. Skins without a light (or dark) set keep Classic there.", false);
    kit::group(ui, pal, |ui, g| {
        g.block(ui, pal, "Colour theme", "", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                let mut options: Vec<(&str, &str)> = vec![("classic", "Classic")];
                options.extend(crate::skins::SKINS.iter().map(|k| (k.id, k.name)));
                for (id, name) in options {
                    skin_card(ui, pal, s, ctx, id, name);
                }
            });
        });
        g.row(ui, pal, "Cards", "How cards are drawn on the canvas.", |ui| {
            kit::segmented(ui, pal, "cards", &mut s.look.card_style, &[(crate::theme::CardStyle::Solid, "Solid"), (crate::theme::CardStyle::Glass, "Glass"), (crate::theme::CardStyle::Outline, "Outline")]);
        });
    });

    kit::section(ui, pal, "Mascot", "The little companion beside your chats.", false);
    kit::group(ui, pal, |ui, g| {
        g.row(ui, pal, "Show the mascot", "", |ui| {
            kit::toggle(ui, pal, "mascot", &mut s.look.mascot);
        });
        g.block(ui, pal, "Style", "", |ui| {
            let t = if s.look.moves(s.look.motion_mascot) { ui.input(|i| i.time) } else { 0.0 };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for m in MascotStyle::ALL {
                    let (r, _) = ui.allocate_exact_size(vec2(46.0, 46.0), Sense::hover());
                    let resp = ui.interact(r, Id::unique(("mascot-style", m.name())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let on = s.look.mascot_style == m;
                    let h = kit::anim(ctx, Id::unique(("mascot-h", m.name())), resp.hovered(), 0.12);
                    let sel = kit::anim(ctx, Id::unique(("mascot-s", m.name())), on, 0.16);
                    let p = ui.painter();
                    p.rect_filled(r, 12.0, mix_c(mix_c(pal.field, pal.hover, h), pal.accent_soft, sel));
                    p.rect_stroke(r, 12.0, Stroke::new(1.0 + sel, mix_c(pal.line_soft, pal.accent_text, sel)), StrokeKind::Inside);
                    crate::motion::mascot(p, r.center(), 11.0, pal, t, m, crate::motion::Mood::Idle);
                    if resp.on_hover_text(m.name()).clicked() {
                        s.look.mascot_style = m;
                        s.look.mascot = true;
                    }
                }
            });
            if s.look.moves(s.look.motion_mascot) {
                ctx.request_repaint_after(std::time::Duration::from_millis(33));
            }
        });
        g.row(ui, pal, "Size", "", |ui| {
            kit::segmented(ui, pal, "mascot-size", &mut s.look.mascot_size, &[(MascotSize::Small, "Small"), (MascotSize::Medium, "Medium"), (MascotSize::Large, "Large")]);
        });
    });

    kit::section(ui, pal, "Canvas and text", "", false);
    kit::group(ui, pal, |ui, g| {
        g.row(ui, pal, "Background", "Drawn behind the canvas.", |ui| {
            egui::ComboBox::from_id_salt("bg").width(150.0).selected_text(s.look.background.name()).show_ui(ui, |ui| {
                for b in Background::ALL {
                    ui.selectable_value(&mut s.look.background, b, b.name());
                }
            });
        });
        g.row(ui, pal, "Background shade", "How strongly the background shows.", |ui| {
            kit::slider(ui, pal, "shade", &mut s.look.shade, 0.0..=1.3, 0.05, &|v| format!("{:.0}%", v * 100.0));
        });
        g.row(ui, pal, "Sidebar density", "The height of sidebar rows.", |ui| {
            kit::segmented(ui, pal, "density", &mut s.look.density, &[(Density::Compact, "Compact"), (Density::Comfortable, "Comfortable"), (Density::Spacious, "Spacious")]);
        });
        g.row(ui, pal, "Interface size", "Scales the whole window.", |ui| {
            kit::slider(ui, pal, "ui", &mut s.look.ui, 0.85..=1.25, 0.05, &|v| format!("{:.0}%", v * 100.0));
        });
        g.row(ui, pal, "Chat text size", "The text inside chats.", |ui| {
            kit::slider(ui, pal, "chat-text", &mut s.look.chat_text, 0.85..=1.3, 0.05, &|v| format!("{:.0}%", v * 100.0));
        });
    });
}

/// One skin: a little canvas with a card, the accent colours, its name; a ring and a tick when picked.
fn skin_card(ui: &mut Ui, pal: &Palette, s: &mut Settings, ctx: &egui::Context, id: &str, name: &str) {
    let p = Palette::themed(s.theme, s.accent, id, s.look.card_style);
    let on = s.look.skin == id;
    let (r, _) = ui.allocate_exact_size(vec2(100.0, 70.0), Sense::hover());
    let resp = ui.interact(r, Id::unique(("skin", id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let h = kit::anim(ctx, Id::unique(("skin-h", id)), resp.hovered(), 0.12);
    let sel = kit::anim(ctx, Id::unique(("skin-s", id)), on, 0.16);
    let rr = r.expand(1.0 * h);
    let pt = ui.painter();
    pt.rect_filled(rr, 10.0, p.canvas);
    let card = Rect::from_min_size(rr.min + vec2(9.0, 9.0), vec2(44.0, 26.0));
    pt.rect_filled(card, 5.0, p.app);
    pt.rect_stroke(card, 5.0, Stroke::new(1.0, p.line), StrokeKind::Inside);
    pt.rect_filled(Rect::from_min_size(card.min + vec2(6.0, 7.0), vec2(22.0, 3.0)), 1.5, with_a(p.text, 0.55));
    pt.rect_filled(Rect::from_min_size(card.min + vec2(6.0, 14.0), vec2(14.0, 3.0)), 1.5, with_a(p.text, 0.3));
    pt.circle_filled(rr.min + vec2(68.0, 22.0), 6.0, p.accent);
    pt.circle_filled(rr.min + vec2(83.0, 22.0), 6.0, p.accent_text);
    pt.text(rr.min + vec2(9.0, 52.0), Align2::LEFT_CENTER, name, kit::semi(11.5), p.text);
    pt.rect_stroke(rr, 10.0, Stroke::new(1.0 + sel, mix_c(mix_c(pal.line, pal.text.gamma_multiply(0.4), h), pal.accent_text, sel)), StrokeKind::Outside);
    if sel > 0.0 {
        let b = pos2(rr.max.x - 4.0, rr.min.y + 4.0);
        pt.circle_filled(b, 9.0 * sel, pal.accent_text);
        icons::draw(pt, Icon::Check, b, 11.0 * sel, kit::on_color(pal.accent_text, pal.raised));
    }
    if kit::motion() {
        // nothing: the eases above repaint themselves
    }
    let credit = crate::skins::SKINS
        .iter()
        .find(|k| k.id == id)
        .map(|k| format!("{} · shows in {}", k.credit, match (k.dark.is_some(), k.light.is_some()) { (true, true) => "dark and light", (true, false) => "dark (light keeps Classic)", _ => "light (dark keeps Classic)" }))
        .unwrap_or_else(|| "Drift's own look".into());
    if resp.on_hover_text(credit).clicked() {
        s.look.skin = id.to_string();
    }
}

fn settings_motion(ui: &mut Ui, pal: &Palette, s: &mut Settings) {
    kit::section(ui, pal, "Motion", "Reduced turns every animation off, or makes it instant. Idle Drift uses almost no power either way.", true);
    kit::group(ui, pal, |ui, g| {
        g.row(ui, pal, "Animation", "", |ui| {
            kit::segmented(ui, pal, "reduced", &mut s.look.reduced_motion, &[(false, "Standard"), (true, "Reduced")]);
        });
    });
    kit::section(ui, pal, "What moves", "Each part can be switched off on its own.", false);
    let reduced = s.look.reduced_motion;
    kit::group(ui, pal, |ui, g| {
        let l = &mut s.look;
        for (label, desc, flag) in [
            ("Focus mode glides", "Cards slide into place when you focus.", &mut l.motion_focus),
            ("Camera flights and connector lights", "Moving to a card, and the light along connections.", &mut l.motion_flights),
            ("Cards, menus and panels", "Things fade and slide in and out.", &mut l.motion_menus),
            ("The mascot", "Bobbing, blinking and hopping.", &mut l.motion_mascot),
            ("Status pulses", "The glow on a chat that is working or waiting.", &mut l.motion_pulses),
            ("Animated backgrounds", "Aurora, motes, rain and the others.", &mut l.motion_background),
        ] {
            g.row(ui, pal, label, desc, |ui| {
                ui.add_enabled_ui(!reduced, |ui| {
                    kit::toggle(ui, pal, label, flag);
                });
            });
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn settings_ai(ui: &mut Ui, pal: &Palette, s: &mut Settings, keys: &mut std::collections::BTreeMap<String, String>, status: &Map<String, Result<String, String>>, ctx: &egui::Context, recheck: &mut bool, keys_changed: &mut bool) {
    kit::section(ui, pal, "Defaults", "Each chat talks to the AI you pick for it, in its ... menu. Coding agents run on this computer, each chat in its own folder; the APIs need a key.", true);
    kit::group(ui, pal, |ui, g| {
        g.row(ui, pal, "New chats use", "", |ui| {
            if kit::button(ui, pal, "Check again", kit::Btn::Secondary).on_hover_text("Look for installed AIs again").clicked() {
                *recheck = true;
            }
            egui::ComboBox::from_id_salt("default-ai").width(150.0).selected_text(providers::def(&s.default_provider).name).show_ui(ui, |ui| {
                for p in PROVIDERS {
                    ui.selectable_value(&mut s.default_provider, p.id.to_string(), p.name);
                }
            });
        });
        g.row(ui, pal, "Let chats change files", "Chats may create and change files in their own folders.", |ui| {
            kit::toggle(ui, pal, "allow-edits", &mut s.allow_edits);
        });
        g.row(ui, pal, "Hand-offs between chats", "Connected chats pass a message on up to this many times, then wait for you.", |ui| {
            kit::stepper(ui, pal, "max-turns", &mut s.max_turns, 1, 50);
        });
    });
    kit::section(ui, pal, "Providers", "Click one to set its start command, model, base URL or key.", false);
    ui.spacing_mut().item_spacing.y = 8.0;
    for p in PROVIDERS {
        provider_card(ui, pal, s, keys, status, ctx, p, keys_changed);
    }
    ui.add_space(4.0);
    ui.label(kit::caption(pal, "Keys are kept on this computer only, in keys.json beside the canvas file."));
    ui.add_space(8.0);
    if kit::button(ui, pal, "Open the chats' folder", kit::Btn::Secondary).clicked() {
        let dir = chats_dir();
        let _ = std::fs::create_dir_all(&dir);
        let opener = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let _ = std::process::Command::new(opener).arg(dir).spawn();
    }
}

#[allow(clippy::too_many_arguments)]
fn provider_card(ui: &mut Ui, pal: &Palette, s: &mut Settings, keys: &mut std::collections::BTreeMap<String, String>, status: &Map<String, Result<String, String>>, ctx: &egui::Context, p: &'static ProviderDef, keys_changed: &mut bool) {
    let st = status.get(p.id).cloned().unwrap_or_else(|| Err("…".into()));
    let (dot, line) = match &st {
        Ok(t) => (pal.success, t.clone()),
        Err(t) => (pal.faint, t.clone()),
    };
    let open_id = Id::unique(("prov-open", p.id));
    let mut open = ctx.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
    egui::Frame::new()
        .fill(mix_c(pal.raised, pal.text, if pal.dark { 0.032 } else { 0.018 }))
        .stroke(Stroke::new(1.0, pal.line))
        .corner_radius(CornerRadius::same(radius::LG as u8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
            let resp = ui.interact(r, Id::unique(("prov-head", p.id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let h = kit::anim(ctx, Id::unique(("prov-h", p.id)), resp.hovered(), 0.12);
            let pt = ui.painter();
            if h > 0.0 {
                pt.rect_filled(r, CornerRadius::same(radius::LG as u8), pal.hover.gamma_multiply(h));
            }
            pt.circle_filled(pos2(r.min.x + 22.0, r.center().y), 4.5, dot);
            pt.text(pos2(r.min.x + 40.0, r.center().y - 8.0), Align2::LEFT_CENTER, p.name, kit::semi(ty::BODY), pal.text);
            trunc(pt, pos2(r.min.x + 40.0, r.center().y + 9.0), &line, kit::font(ty::CAPTION + 0.5), pal.faint, r.width() - 80.0);
            icons::draw(pt, if open { Icon::ChevronDown } else { Icon::ChevronRight }, pos2(r.max.x - 22.0, r.center().y), 16.0, pal.muted);
            if resp.clicked() {
                open = !open;
            }
            if open {
                ui.painter().hline(r.x_range(), r.max.y, Stroke::new(1.0, pal.line_soft));
                egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 14)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(kit::small(pal, p.get_it));
                    ui.add_space(4.0);
                    let cfg = s.providers.entry(p.id.to_string()).or_default();
                    let field = |ui: &mut Ui, label: &str, text: &mut String, hint: &str, password: bool| -> bool {
                        ui.label(kit::caption(pal, label));
                        ui.add(egui::TextEdit::singleline(text).password(password).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)).hint_text(hint)).changed()
                    };
                    match p.engine {
                        providers::Engine::OpenAi | providers::Engine::Ollama => {
                            field(ui, "Base URL", &mut cfg.base_url, p.base_url, false);
                            if p.engine == providers::Engine::OpenAi {
                                let k = keys.entry(p.id.to_string()).or_default();
                                if field(ui, "Key", k, "paste it here", true) {
                                    *keys_changed = true;
                                }
                            }
                        }
                        _ => {
                            let hint = if p.program.is_empty() { "e.g. C:\\tools\\agent.exe --acp".to_string() } else { format!("{} {}", p.program, p.args.join(" ")) };
                            field(ui, "Start command", &mut cfg.command, hint.trim(), false);
                        }
                    }
                    let hint = if p.default_model.is_empty() { "its default" } else { p.default_model };
                    field(ui, "Model", &mut cfg.model, hint, false);
                });
            }
        });
    ctx.data_mut(|d| d.insert_temp(open_id, open));
}

fn settings_setup(ui: &mut Ui, pal: &Palette) {
    kit::section(ui, pal, "Install", "Put Drift in your Start menu and Windows' installed apps, or remove it. Your canvas and settings are kept separately.", true);
    kit::group(ui, pal, |ui, g| {
        g.row(ui, pal, "Install Drift on this computer", "Start menu, desktop shortcut, and an entry in Windows' installed apps.", |ui| {
            if kit::button(ui, pal, "Install…", kit::Btn::Primary).clicked() {
                open_setup(true);
            }
        });
        g.row(ui, pal, "Uninstall Drift", "Removes the app and its shortcuts; you choose whether your canvas goes too.", |ui| {
            if kit::button(ui, pal, "Uninstall…", kit::Btn::Danger).clicked() {
                open_setup(false);
            }
        });
    });
    kit::section(ui, pal, "About", "", false);
    kit::group(ui, pal, |ui, g| {
        g.row(ui, pal, "Version", "", |ui| {
            ui.label(kit::small(pal, env!("CARGO_PKG_VERSION")));
        });
        g.row(ui, pal, "Your canvas and settings", "", |ui| {
            ui.label(kit::small(pal, data_dir().display().to_string()));
        });
    });
}

/// A message as one plain line for the list: code fences dropped, line breaks as spaces.
fn plain_preview(text: &str) -> String {
    crate::card::preview_text(&text.lines().filter(|l| !l.trim_start().starts_with("```")).map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" "))
}
