// The Agents view, in OpenBot's layout: a list of groups, projects and agents on the left, the
// conversation on the right, with a pill composer and @mention autocomplete. Agents are chat cards
// (Kind::Chat); a group is a set of them with a lead and one shared chat (talk.rs). Workflows run a prompt
// through agents in order, on demand or on a schedule.
use super::chrome;
use super::{DriftApp, Screen};
use crate::card;
use crate::icons::{self, Icon};
use crate::model::*;
use crate::motion;
use crate::providers::{self, PROVIDERS};
use crate::talk;
use crate::theme::kit::{self, AvatarKind, Btn, ListRow, Round};
use crate::theme::Palette;
use egui::{pos2, vec2, Align, Color32, CornerRadius, Id, Key, Layout, Modifiers, Rect, RichText, Sense, Stroke, Ui, UiBuilder};
use std::collections::HashMap;

#[path = "wf_intro.rs"]
mod wf_intro;

/// The colours an agent can be given (its avatar's tint). "Automatic" is its AI's colour.
const AGENT_COLORS: [u32; 8] = [0x5b8def, 0x7fe0a7, 0x6fd3e6, 0xeba86f, 0xe08c85, 0xf0c674, 0x9b8cff, 0xf07fb4];

/// Who a conversation is with: one agent, or a group.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Conv {
    Agent(u64),
    Group(u64),
}

/// A workflow's target, as picked in its editor.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Agent(u64),
    Group(u64),
}

/// What the Agents and Workflows views have open and typed, kept between frames.
#[derive(Default)]
pub struct AgentsUi {
    pub query: String,
    /// 0 = All, 1 = Unread.
    pub tab: usize,
    pub conv: Option<Conv>,
    /// Projects folded away in the list.
    pub collapsed: Vec<String>,
    /// The group composer's drafts, by group id.
    pub group_drafts: HashMap<u64, String>,
    /// When the view opened (its rows come in one after another from here).
    pub opened: f64,
    /// Messages seen in the open conversation, and when the newest arrived (for its entrance).
    pub seen: usize,
    pub arrived: f64,
    pub editor: Option<AgentEdit>,
    pub group_editor: Option<GroupEdit>,
    /// The New project dialog: its name while it's open.
    pub project_name: Option<String>,
    pub wf_editor: Option<WfEdit>,
    /// The Tasks panel of this group, while it is open.
    pub tasks_open: Option<u64>,
}

/// An agent being edited.
pub struct AgentEdit {
    pub id: u64,
    pub name: String,
    pub role: String,
    pub provider: String,
    pub model: String,
    pub color: Option<u32>,
    pub computer_use: bool,
}

/// A group being made or edited.
pub struct GroupEdit {
    pub id: Option<u64>,
    pub name: String,
    pub members: Vec<u64>,
    pub lead: u64,
    pub instructions: String,
}

/// A workflow being made or edited. `kind`: 0 manual, 1 daily, 2 every N hours.
pub struct WfEdit {
    pub id: Option<u64>,
    pub name: String,
    pub pick: Pick,
    pub prompt: String,
    pub kind: u8,
    pub time: String,
    pub hours: u32,
    pub steps: Vec<u64>,
    /// Each step's own prompt, in the order of `steps` (empty = continue from the previous answer).
    pub step_prompts: Vec<String>,
    pub enabled: bool,
}

/// A workflow run that is still passing answers along: `stages[at]` is the agent working on it now.
/// `prompts` lines up with `stages`: each stage's own prompt (the first one is the workflow's prompt).
pub struct WfRun {
    pub wid: u64,
    pub name: String,
    pub stages: Vec<u64>,
    pub prompts: Vec<String>,
    pub at: usize,
}

/// What a modal's buttons asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    Keep,
    Save,
    Cancel,
    Delete,
}

/// A conversation row in the list, with what it shows (owned, so the list can be drawn while it changes).
struct Row {
    id: u64,
    title: String,
    meta: String,
    preview: String,
    avatar: AvatarKind<'static>,
    working: bool,
    unread: bool,
    project: Option<String>,
}

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// An agent's colour: its own, or its AI's.
fn agent_color(n: &Node) -> Color32 {
    crate::card::agent_color(n)
}

/// An agent's avatar: the main assistant keeps the plain purple ball; the others get it in their colour.
fn avatar_of(n: &Node) -> AvatarKind<'static> {
    if n.id == MAIN_ID {
        AvatarKind::Brand
    } else {
        AvatarKind::Tinted(agent_color(n))
    }
}

fn matches(query: &str, title: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty() || title.to_lowercase().contains(&q)
}

/// The last thing said in a conversation, for the list's one-line preview.
fn preview_of(n: &Node) -> String {
    if n.state == RunState::Working {
        return "Working…".into();
    }
    match n.messages.iter().rev().find(|m| m.role != Role::Notice) {
        Some(m) => {
            let first = card::preview_text(m.text.lines().next().unwrap_or("").trim());
            if first.chars().count() > 60 {
                first.chars().take(60).collect::<String>() + "…"
            } else {
                first
            }
        }
        None => "No messages yet".into(),
    }
}

/// The @ being typed at the end of `s`, if there is one (the text after it).
fn mention_token(s: &str) -> Option<String> {
    let pos = s.rfind('@')?;
    if pos > 0 && !s[..pos].ends_with(char::is_whitespace) {
        return None;
    }
    let tail = &s[pos + 1..];
    if tail.chars().any(|c| c.is_whitespace()) {
        None
    } else {
        Some(tail.to_string())
    }
}

/// A person's message: a soft accent bubble on the right.
fn bubble_user(ui: &mut Ui, pal: &Palette, text: &str, maxw: f32) {
    card::sent_bubble(ui, pal, text, 13.0, maxw, None);
}

/// The colour of the agent a message came via: that chat's model colour, found by its name.
fn via_color(doc: &crate::model::Doc, name: &str) -> Color32 {
    doc.nodes.iter().find(|n| n.title == name).map(card::model_color).unwrap_or_else(|| card::node_color_for(name))
}

/// An agent's message: its avatar, its name in its colour, and the text (markdown) in its own box, tinted
/// with its model colour (`tint`), on the left.
#[allow(clippy::too_many_arguments)]
fn bubble_agent(ui: &mut Ui, pal: &Palette, who: &str, col: Color32, tint: Color32, avatar: AvatarKind, text: &str, secs: Option<f32>, maxw: f32, now: f64) {
    ui.horizontal_top(|ui| {
        let (ar, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        kit::paint_avatar(ui.painter(), pal, ar.center(), 30.0, avatar, now);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.set_max_width(maxw);
            ui.horizontal(|ui| {
                ui.label(RichText::new(who).size(12.0).strong().color(col));
                if let Some(s) = secs {
                    ui.label(kit::caption(pal, format!("· {s:.0}s")));
                }
            });
            ui.add_space(2.0);
            card::agent_bubble(ui, pal, tint, |ui| card::rich_text(ui, text, 13.0, pal.text, pal));
        });
    });
}

/// The working line under a conversation: who is busy, and three dots that take turns.
fn working_line(ui: &mut Ui, pal: &Palette, names: &[String], now: f64) {
    if names.is_empty() {
        return;
    }
    let dots = ".".repeat(1 + ((now * 2.5) as usize % 3));
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
        let k = 0.5 + 0.5 * (now * 4.0).sin() as f32;
        ui.painter().circle_filled(r.center(), 3.5, pal.accent_text.gamma_multiply(0.6 + 0.4 * k));
        ui.label(kit::caption(pal, format!("{} working{dots}", names.join(", "))));
    });
}

/// The header of a conversation: the avatars (stacked for a group), the name, a line under it, and Edit.
/// Returns (Edit was clicked, the extra button `extra` was clicked).
fn header(ui: &mut Ui, pal: &Palette, avatars: &[AvatarKind<'static>], title: &str, sub: &str, extra: Option<&str>) -> (bool, bool) {
    let mut edit = false;
    let mut more = false;
    ui.horizontal(|ui| {
        let n = avatars.len().clamp(1, 3);
        let (d, off) = if n == 1 { (40.0, 0.0) } else { (30.0, 18.0) };
        let w = d + off * (n as f32 - 1.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
        for (i, a) in avatars.iter().take(3).enumerate() {
            kit::paint_avatar(ui.painter(), pal, pos2(r.min.x + d / 2.0 + off * i as f32, r.center().y), d, *a, 0.0);
        }
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.label(kit::title(pal, title));
            ui.label(kit::caption(pal, sub));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            edit = kit::button(ui, pal, "Edit", Btn::Secondary).clicked();
            if let Some(label) = extra {
                more = kit::button(ui, pal, label, Btn::Secondary).clicked();
            }
        });
    });
    (edit, more)
}

impl DriftApp {
    // ---------- the view

    /// The Agents view: the list on the left, the open conversation on the right.
    pub(super) fn agents_view(&mut self, ui: &mut Ui, now: f64) {
        let pal = self.pal;
        let full = ui.max_rect();
        let lw = (full.width() * 0.34).clamp(280.0, 340.0);
        let list = Rect::from_min_size(full.min, vec2(lw, full.height()));
        let pane = Rect::from_min_max(pos2(list.max.x, full.min.y), full.max);
        ui.painter().rect_filled(full, 0.0, pal.app);
        ui.painter().rect_filled(list, 0.0, pal.chrome);
        ui.painter().vline(list.max.x - 0.5, list.y_range(), Stroke::new(1.0, pal.line_soft));
        if self.agents_ui.opened == 0.0 {
            self.agents_ui.opened = now;
        }
        let mut lui = ui.new_child(UiBuilder::new().max_rect(list.shrink2(vec2(14.0, 16.0))));
        self.agents_list(&mut lui, now);
        let mut pui = ui.new_child(UiBuilder::new().max_rect(pane.shrink2(vec2(22.0, 16.0))));
        match self.agents_ui.conv {
            Some(Conv::Agent(id)) if self.doc.node(id).is_some() => self.agent_conv(&mut pui, id, now),
            Some(Conv::Group(g)) if self.doc.groups.iter().any(|x| x.id == g) => self.group_conv(&mut pui, g, now),
            _ => {
                pui.add_space(pui.available_height() * 0.35);
                pui.vertical_centered(|ui| {
                    ui.label(kit::heading(&pal, "Pick an agent or a group"));
                    ui.label(kit::caption(&pal, "Agents are chats you can talk to, alone or in a group."));
                });
            }
        }
    }

    /// The list panel: search and the new menu, All / Unread, the groups, the projects, the agents.
    fn agents_list(&mut self, ui: &mut Ui, now: f64) {
        let pal = self.pal;
        let moving = self.doc.settings.look.moves(self.doc.settings.look.motion_menus);
        let t0 = self.agents_ui.opened;
        let mut menu: Option<u8> = None;
        ui.horizontal(|ui| {
            let w = ui.available_width() - 40.0;
            ui.add_sized([w, 32.0], egui::TextEdit::singleline(&mut self.agents_ui.query).hint_text("Search agents").font(kit::font(13.0)));
            let plus = kit::round_button(ui, &pal, "agents-new", Icon::Plus, 32.0, Round::Inverted, true, "New");
            egui::Popup::menu(&plus).show(|ui| {
                ui.set_min_width(180.0);
                if ui.button("New agent").clicked() {
                    menu = Some(0);
                    ui.close();
                }
                if ui.button("New group").clicked() {
                    menu = Some(1);
                    ui.close();
                }
                if ui.button("New project").clicked() {
                    menu = Some(2);
                    ui.close();
                }
            });
        });
        ui.add_space(6.0);
        kit::tab_strip(ui, &pal, "agents-tabs", &mut self.agents_ui.tab, &["All", "Unread"]);
        ui.add_space(8.0);
        match menu {
            Some(0) => self.new_agent(now),
            Some(1) => self.open_group_editor(None),
            Some(2) => self.agents_ui.project_name = Some(String::new()),
            _ => {}
        }

        let unread_only = self.agents_ui.tab == 1;
        let query = self.agents_ui.query.clone();
        // The groups: a tile each, with the members' avatars stacked.
        let groups: Vec<(u64, String, Vec<AvatarKind<'static>>, String, bool)> = self
            .doc
            .groups
            .iter()
            .filter(|g| matches(&query, &g.name))
            .filter(|g| !unread_only || g.members.iter().any(|m| self.unread.contains(m)))
            .map(|g| {
                let avatars: Vec<AvatarKind<'static>> = g.members.iter().filter_map(|m| self.doc.node(*m)).map(avatar_of).collect();
                let lead = self.doc.node(g.lead).map(|n| n.title.clone()).unwrap_or_default();
                let busy = g.members.iter().any(|m| self.doc.node(*m).map(|n| n.state == RunState::Working).unwrap_or(false));
                (g.id, g.name.clone(), avatars, format!("{} members · lead {}", g.members.len(), lead), busy)
            })
            .collect();
        // The agents: every chat card, with its project.
        let rows: Vec<Row> = self
            .doc
            .nodes
            .iter()
            .filter(|n| n.kind == Kind::Chat && matches(&query, &n.title))
            .filter(|n| !unread_only || self.unread.contains(&n.id))
            .map(|n| Row {
                id: n.id,
                title: n.title.clone(),
                meta: chrome::ago(n.last_at),
                preview: preview_of(n),
                avatar: avatar_of(n),
                working: n.state == RunState::Working,
                unread: self.unread.contains(&n.id),
                project: n.project.clone(),
            })
            .collect();
        let projects: Vec<(String, usize)> = self
            .doc
            .projects
            .iter()
            .filter(|p| matches(&query, &p.name) || rows.iter().any(|r| r.project.as_deref() == Some(p.name.as_str())))
            .map(|p| (p.name.clone(), rows.iter().filter(|r| r.project.as_deref() == Some(p.name.as_str())).count()))
            .collect();

        let mut open: Option<Conv> = None;
        let mut toggle: Option<String> = None;
        let mut i = 0usize;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if !groups.is_empty() {
                ui.label(kit::caption(&pal, "Groups"));
                for (gid, name, avatars, sub, busy) in &groups {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::click());
                    let on = self.agents_ui.conv == Some(Conv::Group(*gid));
                    let hov = motion::hover(ui.ctx(), resp.id.with("grp-h"), resp.hovered(), moving);
                    let p = ui.painter();
                    p.rect_filled(r, CornerRadius::same(12), if on { pal.selected } else { pal.hover.gamma_multiply(hov) });
                    let n = avatars.len().clamp(1, 3);
                    let off = 16.0;
                    for (k, a) in avatars.iter().take(3).enumerate() {
                        let lift = if *busy { ((now * 5.0 + k as f64).sin() * 2.0) as f32 } else { 0.0 };
                        kit::paint_avatar(p, &pal, pos2(r.min.x + 22.0 + off * k as f32, r.center().y - 4.0 + lift), 28.0, *a, now);
                    }
                    let tx = r.min.x + 22.0 + off * (n as f32 - 1.0) + 26.0;
                    p.text(pos2(tx, r.center().y - 9.0), egui::Align2::LEFT_CENTER, name, kit::semi(14.0), pal.text);
                    p.text(pos2(tx, r.center().y + 10.0), egui::Align2::LEFT_CENTER, sub, kit::font(11.0), pal.faint);
                    if resp.clicked() {
                        open = Some(Conv::Group(*gid));
                    }
                }
                ui.add_space(10.0);
            }
            if !projects.is_empty() {
                ui.label(kit::caption(&pal, "Projects"));
                for (name, count) in &projects {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                    let folded = self.agents_ui.collapsed.contains(name);
                    let p = ui.painter();
                    if resp.hovered() {
                        p.rect_filled(r, CornerRadius::same(8), pal.hover);
                    }
                    icons::draw(p, Icon::Folder, pos2(r.min.x + 14.0, r.center().y), 14.0, pal.muted);
                    p.text(pos2(r.min.x + 30.0, r.center().y), egui::Align2::LEFT_CENTER, name, kit::semi(13.0), pal.text);
                    p.text(pos2(r.max.x - 10.0, r.center().y), egui::Align2::RIGHT_CENTER, format!("{count}{}", if folded { " ▸" } else { "" }), kit::font(11.0), pal.faint);
                    if resp.clicked() {
                        toggle = Some(name.clone());
                    }
                    if !folded {
                        for row in rows.iter().filter(|r| r.project.as_deref() == Some(name.as_str())) {
                            let e = motion::power3_out(motion::stagger(now, t0, i, motion::SLOW, moving));
                            i += 1;
                            if self.agent_row(ui, &pal, row, e, now) {
                                open = Some(Conv::Agent(row.id));
                            }
                        }
                    }
                }
                ui.add_space(10.0);
            }
            let loose: Vec<&Row> = rows.iter().filter(|r| r.project.is_none()).collect();
            if !loose.is_empty() {
                ui.label(kit::caption(&pal, "Agents"));
                for row in loose {
                    let e = motion::power3_out(motion::stagger(now, t0, i, motion::SLOW, moving));
                    i += 1;
                    if self.agent_row(ui, &pal, row, e, now) {
                        open = Some(Conv::Agent(row.id));
                    }
                }
            }
        });
        if let Some(name) = toggle {
            if let Some(i) = self.agents_ui.collapsed.iter().position(|c| *c == name) {
                self.agents_ui.collapsed.remove(i);
            } else {
                self.agents_ui.collapsed.push(name);
            }
        }
        if let Some(c) = open {
            self.open_conv(c);
        }
    }

    /// One agent in the list: the shared conversation row (kit::list_row) that comes in with a stagger.
    fn agent_row(&self, ui: &mut Ui, pal: &Palette, row: &Row, enter: f32, now: f64) -> bool {
        let selected = self.agents_ui.conv == Some(Conv::Agent(row.id));
        let resp = kit::list_row(
            ui,
            pal,
            ListRow {
                avatar: row.avatar,
                title: &row.title,
                meta: &row.meta,
                preview: &row.preview,
                selected,
                badge: if row.working { Some(pal.accent) } else { None },
                unread: row.unread,
                enter,
                behind: pal.chrome,
                t: now,
            },
        );
        resp.clicked()
    }

    /// Is this card's conversation (or its group's) open on the Agents page now? Its new answers are read.
    pub(super) fn agent_conv_open(&self, node: u64) -> bool {
        if !matches!(self.screen, Screen::Agents) {
            return false;
        }
        match &self.agents_ui.conv {
            Some(Conv::Agent(id)) => *id == node,
            Some(Conv::Group(g)) => self.doc.groups.iter().any(|x| x.id == *g && x.members.contains(&node)),
            None => false,
        }
    }

    /// Open a conversation: it's read, so it leaves the unread list.
    fn open_conv(&mut self, c: Conv) {
        match c {
            Conv::Agent(id) => {
                self.unread.remove(&id);
            }
            Conv::Group(g) => {
                if let Some(gr) = self.doc.groups.iter().find(|x| x.id == g) {
                    for m in gr.members.clone() {
                        self.unread.remove(&m);
                    }
                }
            }
        }
        self.agents_ui.conv = Some(c);
        self.agents_ui.seen = 0;
        self.agents_ui.editor = None;
    }

    // ---------- conversations

    /// A one-to-one conversation with an agent: its messages, the working line, and the composer.
    fn agent_conv(&mut self, ui: &mut Ui, id: u64, now: f64) {
        let pal = self.pal;
        let Some(n) = self.doc.node(id) else { return };
        let tint = card::model_color(n);
        let (title, avatar, sub) = (n.title.clone(), avatar_of(n), format!("{} · {}", providers::def(&n.provider).name, if n.role.trim().is_empty() { "no role set" } else { n.role.trim() }));
        let (edit, _) = header(ui, &pal, &[avatar], &title, &sub, None);
        ui.add_space(10.0);
        // The time an answer took is shown on the latest answer only (turn_secs keeps just the last one).
        let last_asst = n.messages.iter().rposition(|m| m.role == Role::Assistant);
        let msgs: Vec<(Role, Option<String>, String, Option<f32>)> = n
            .messages
            .iter()
            .enumerate()
            .map(|(k, m)| (m.role, m.from.clone(), m.text.clone(), if Some(k) == last_asst { self.turn_secs.get(&id).copied() } else { None }))
            .collect();
        let count = msgs.len();
        if count != self.agents_ui.seen {
            self.agents_ui.seen = count;
            self.agents_ui.arrived = now;
        }
        let working = if self.doc.node(id).map(|n| n.state == RunState::Working).unwrap_or(false) { vec![title.clone()] } else { vec![] };
        if edit {
            self.open_agent_editor(id);
        }
        let body_h = ui.available_height() - 118.0;
        let maxw = (ui.available_width() * 0.78).min(640.0);
        let arrived = self.agents_ui.arrived;
        let moving = self.doc.settings.look.moves(self.doc.settings.look.motion_menus);
        egui::ScrollArea::vertical().id_salt(("agent-conv", id)).max_height(body_h.max(60.0)).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            for (k, (role, from, text, secs)) in msgs.iter().enumerate() {
                let fade = if k + 1 == count { motion::progress(now, arrived, motion::SLOW, moving) } else { 1.0 };
                ui.scope(|ui| {
                    if fade < 1.0 {
                        ui.set_opacity(fade);
                        ui.add_space((1.0 - fade) * 8.0);
                    }
                    match role {
                        Role::User => {
                            // Another agent's message to this one: the same bubble, with "via Name" above it.
                            let via = from.as_deref().filter(|f| *f != talk::YOU).map(|f| (f, via_color(&self.doc, f)));
                            card::sent_bubble(ui, &pal, text, 13.0, maxw, via);
                        }
                        Role::Assistant => bubble_agent(ui, &pal, &title, pal.text, tint, avatar, text, *secs, maxw, now),
                        Role::Notice => {
                            ui.vertical_centered(|ui| ui.label(kit::caption(&pal, text.clone())));
                        }
                    }
                });
                ui.add_space(10.0);
            }
            working_line(ui, &pal, &working, now);
        });
        // The composer takes the agent's own draft; a send goes through the usual path (talk.rs routing).
        let mut draft = self.doc.node_mut(id).map(|n| std::mem::take(&mut n.draft)).unwrap_or_default();
        let candidates = self.mention_names(None);
        let key = Id::unique(("compose-agent", id));
        let send = self.composer(ui, key, &mut draft, &candidates);
        if let Some(n) = self.doc.node_mut(id) {
            n.draft = draft;
        }
        if send {
            let ctx = ui.ctx().clone();
            self.send(id, &ctx, now);
        }
    }

    /// A group's shared chat: every member's messages in order, with who said each; the composer sends to
    /// the members it names, or to the lead.
    fn group_conv(&mut self, ui: &mut Ui, gid: u64, now: f64) {
        let pal = self.pal;
        let Some(g) = self.doc.groups.iter().find(|x| x.id == gid).cloned() else { return };
        let avatars: Vec<AvatarKind<'static>> = g.members.iter().filter_map(|m| self.doc.node(*m)).map(avatar_of).collect();
        let names: Vec<String> = g.members.iter().filter_map(|m| self.doc.node(*m)).map(|n| n.title.clone()).collect();
        let lead = self.doc.node(g.lead).map(|n| n.title.clone()).unwrap_or_default();
        let sub = format!("{} · lead {} · {}", names.join(", "), lead, if g.instructions.trim().is_empty() { "no instructions" } else { "has instructions" });
        let (edit, tasks_btn) = header(ui, &pal, &avatars, &g.name, &sub, Some("Tasks"));
        if edit {
            self.agents_ui.group_editor = Some(GroupEdit { id: Some(g.id), name: g.name.clone(), members: g.members.clone(), lead: g.lead, instructions: g.instructions.clone() });
        }
        if tasks_btn {
            self.agents_ui.tasks_open = Some(g.id);
        }
        ui.add_space(10.0);
        // Messages and task cards in order (talk.rs); the index of each member's latest entry carries its answer time.
        let items = talk::group_items(&self.doc, &g.members, g.id, 200);
        let count = items.len();
        let last_of: HashMap<u64, usize> = items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| match it {
                talk::Item::Line { line, .. } => Some((line.who_id, i)),
                talk::Item::Task(_) => None,
            })
            .collect();
        if count != self.agents_ui.seen {
            self.agents_ui.seen = count;
            self.agents_ui.arrived = now;
        }
        let working: Vec<String> = g.members.iter().filter_map(|m| self.doc.node(*m)).filter(|n| n.state == RunState::Working).map(|n| n.title.clone()).collect();
        let body_h = ui.available_height() - 118.0;
        let maxw = (ui.available_width() * 0.78).min(640.0);
        let arrived = self.agents_ui.arrived;
        let moving = self.doc.settings.look.moves(self.doc.settings.look.motion_menus);
        // A fixed id keeps the scroll position across frames, so it follows the newest line until the person scrolls up.
        egui::ScrollArea::vertical().id_salt(("group-conv", gid)).max_height(body_h.max(60.0)).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            for (k, item) in items.iter().enumerate() {
                let fade = if k + 1 == count { motion::progress(now, arrived, motion::SLOW, moving) } else { 1.0 };
                ui.scope(|ui| {
                    if fade < 1.0 {
                        ui.set_opacity(fade);
                        ui.add_space((1.0 - fade) * 8.0);
                    }
                    match item {
                        talk::Item::Task(tid) => {
                            if let Some(t) = self.doc.tasks.iter().find(|t| t.id == *tid) {
                                self.task_card(ui, t, maxw, now);
                            }
                        }
                        talk::Item::Line { line: l, superseded } => {
                            let (col, tint, av) = match self.doc.node(l.who_id) {
                                Some(n) => (agent_color(n), card::model_color(n), avatar_of(n)),
                                None => (pal.muted, card::node_color_for(&l.who), AvatarKind::Brand),
                            };
                            let secs = if last_of.get(&l.who_id) == Some(&k) { self.turn_secs.get(&l.who_id).copied() } else { None };
                            let draw = |ui: &mut Ui| {
                                if l.who_id == talk::YOU_ID {
                                    bubble_user(ui, &pal, &l.text, maxw);
                                } else {
                                    bubble_agent(ui, &pal, &l.who, col, tint, av, &l.text, secs, maxw, now);
                                }
                            };
                            if *superseded {
                                // A lead's message its final answer replaced: one caption, shown in full on request.
                                let open_id = ui.make_persistent_id(("superseded", l.mid));
                                let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false);
                                ui.horizontal(|ui| {
                                    ui.label(kit::caption(&pal, format!("{}: earlier message, replaced by the final answer", l.who)));
                                    if ui.small_button(if open { "Hide" } else { "Show" }).clicked() {
                                        open = !open;
                                        ui.data_mut(|d| d.insert_temp(open_id, open));
                                    }
                                });
                                if open {
                                    ui.scope(|ui| {
                                        ui.set_opacity(0.55);
                                        draw(ui);
                                    });
                                }
                            } else {
                                draw(ui);
                            }
                        }
                    }
                });
                ui.add_space(10.0);
            }
            working_line(ui, &pal, &working, now);
        });
        let mut draft = self.agents_ui.group_drafts.remove(&gid).unwrap_or_default();
        let candidates = self.mention_names(Some(&g.members));
        let key = Id::unique(("compose-group", gid));
        let send = self.composer(ui, key, &mut draft, &candidates);
        self.agents_ui.group_drafts.insert(gid, draft.clone());
        if send && !draft.trim().is_empty() {
            let ctx = ui.ctx().clone();
            self.agents_ui.group_drafts.remove(&gid);
            self.post_group(gid, draft.trim().to_string(), &ctx);
        }
    }

    /// Who the composer can @mention: the members of a group (or all agents), and @everyone.
    fn mention_names(&self, members: Option<&[u64]>) -> Vec<String> {
        let mut out: Vec<String> = match members {
            Some(ids) => ids.iter().filter_map(|m| self.doc.node(*m)).map(|n| n.title.clone()).collect(),
            None => self.doc.nodes.iter().filter(|n| n.kind == Kind::Chat).map(|n| n.title.clone()).collect(),
        };
        out.push("everyone".into());
        out
    }

    /// The pill composer: + to mention, the box, and a round send. @ opens suggestions above it.
    /// Returns true when a message should be sent (Enter, or the send button).
    fn composer(&mut self, ui: &mut Ui, key: Id, draft: &mut String, candidates: &[String]) -> bool {
        let pal = self.pal;
        let focused = ui.memory(|m| m.has_focus(key));
        let enter = focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let mut picked: Option<String> = None;
        // The @ suggestions: drawn above the composer as their own layer, so the window's bottom edge can't clip them.
        let opts: Vec<String> = match mention_token(draft) {
            Some(part) => candidates.iter().filter(|c| c.to_lowercase().starts_with(&part.to_lowercase())).take(6).cloned().collect(),
            None => vec![],
        };
        let mut send = false;
        let bar = egui::Frame::new()
            .fill(pal.raised)
            .stroke(Stroke::new(1.0, pal.line))
            .corner_radius(CornerRadius::same(28))
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if kit::round_button(ui, &pal, ("compose-plus", key), Icon::Plus, 30.0, Round::Quiet, true, "Mention someone").clicked() {
                        draft.push('@');
                    }
                    let w = ui.available_width() - 44.0;
                    ui.add(egui::TextEdit::multiline(draft).id(key).frame(egui::Frame::NONE).desired_rows(1).desired_width(w).hint_text("Message…").font(kit::font(13.0)));
                    if kit::round_button(ui, &pal, ("compose-send", key), Icon::Send, 32.0, Round::Accent, !draft.trim().is_empty(), "Send").clicked() {
                        send = true;
                    }
                });
            });
        if !opts.is_empty() {
            let above = bar.response.rect.left_top() - vec2(0.0, 8.0);
            egui::Area::new(key.with("mention-popup")).order(egui::Order::Foreground).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(above).show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(pal.raised)
                    .stroke(Stroke::new(1.0, pal.line))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        for c in &opts {
                            if ui.selectable_label(false, format!("@{c}")).clicked() {
                                picked = Some(c.clone());
                            }
                        }
                    });
            });
        }
        if let Some(name) = picked {
            if let Some(pos) = draft.rfind('@') {
                draft.truncate(pos);
                draft.push_str(&format!("@{name} "));
            }
        }
        send || enter
    }

    // ---------- starting things

    /// A new agent: a new chat card, opened in the editor.
    fn new_agent(&mut self, now: f64) {
        let p = self.doc.settings.default_provider.clone();
        let id = self.add_node_with(Kind::Chat, None, &p);
        if let Some(n) = self.doc.node_mut(id) {
            n.title = "New agent".into();
            n.role = String::new();
        }
        self.agents_ui.conv = Some(Conv::Agent(id));
        self.agents_ui.seen = 0;
        self.open_agent_editor(id);
        let _ = now;
    }

    /// Open the agent editor on an agent.
    fn open_agent_editor(&mut self, id: u64) {
        if let Some(n) = self.doc.node(id) {
            self.agents_ui.editor = Some(AgentEdit { id, name: n.title.clone(), role: n.role.clone(), provider: n.provider.clone(), model: n.model.clone(), color: n.color, computer_use: n.computer_use });
        }
    }

    /// Open the group editor: a new group, or one to edit.
    fn open_group_editor(&mut self, id: Option<u64>) {
        let g = id.and_then(|i| self.doc.groups.iter().find(|x| x.id == i).cloned());
        self.agents_ui.group_editor = Some(match g {
            Some(g) => GroupEdit { id: Some(g.id), name: g.name, members: g.members, lead: g.lead, instructions: g.instructions },
            None => GroupEdit { id: None, name: "New group".into(), members: vec![], lead: 0, instructions: String::new() },
        });
    }

    /// A message to a group: to the members it names, or its lead.
    pub(super) fn post_group(&mut self, gid: u64, text: String, ctx: &egui::Context) {
        let Some(g) = self.doc.groups.iter().find(|x| x.id == gid).cloned() else { return };
        let targets = talk::route_group(&self.doc, &g.members, g.lead, &text);
        let origin = targets.first().copied().unwrap_or(g.lead);
        self.post(origin, targets, text, false, ctx);
    }

    // ---------- the modals

    /// The editors and dialogs, drawn over whatever view is open.
    pub(super) fn agents_modals(&mut self, ctx: &egui::Context, now: f64) {
        self.agent_editor_ui(ctx);
        self.group_editor_ui(ctx);
        self.tasks_panel_ui(ctx, now);
        self.project_ui(ctx, now);
        self.workflow_editor_ui(ctx);
    }

    fn agent_editor_ui(&mut self, ctx: &egui::Context) {
        let Some(mut e) = self.agents_ui.editor.take() else { return };
        let pal = self.pal;
        let k = kit::anim(ctx, Id::unique("agent-editor-k"), true, 0.2);
        let mut ans = Answer::Keep;
        let closed = kit::modal(ctx, &pal, "agent-editor", k, vec2(470.0, 450.0), None, |ui, rect| {
            ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(22.0)), |ui| {
                ui.label(kit::title(&pal, "Agent"));
                ui.add_space(12.0);
                field(ui, &pal, "Name");
                ui.add(egui::TextEdit::singleline(&mut e.name).desired_width(f32::INFINITY));
                ui.add_space(8.0);
                field(ui, &pal, "Role (one line: what it does)");
                ui.add(egui::TextEdit::singleline(&mut e.role).desired_width(f32::INFINITY).hint_text("e.g. reviews the design"));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        field(ui, &pal, "AI");
                        egui::ComboBox::from_id_salt(("agent-provider", e.id)).width(160.0).selected_text(providers::def(&e.provider).name).show_ui(ui, |ui| {
                            for p in PROVIDERS {
                                ui.selectable_value(&mut e.provider, p.id.to_string(), p.name);
                            }
                        });
                    });
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        field(ui, &pal, "Model (empty = its default)");
                        ui.add(egui::TextEdit::singleline(&mut e.model).desired_width(220.0));
                    });
                });
                ui.add_space(8.0);
                field(ui, &pal, "Colour");
                ui.horizontal(|ui| {
                    for c in AGENT_COLORS {
                        let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                        ui.painter().circle_filled(r.center(), 11.0, rgb(c));
                        if e.color == Some(c) {
                            ui.painter().circle_stroke(r.center(), 14.0, Stroke::new(2.0, pal.text));
                        }
                        if resp.clicked() {
                            e.color = Some(c);
                        }
                    }
                    if kit::button(ui, &pal, "Automatic", Btn::Ghost).clicked() {
                        e.color = None;
                    }
                });
                ui.add_space(10.0);
                // Computer use works with Claude only (it is given the tools through MCP).
                let claude = providers::def(&e.provider).engine == providers::Engine::Claude;
                let mut on = e.computer_use && claude;
                ui.add_enabled_ui(claude, |ui| {
                    kit::checkbox(ui, &pal, ("agent-cu", e.id), &mut on, "Computer use: it can see the screen and use the mouse and keyboard");
                })
                .response
                .on_disabled_hover_text("Claude only");
                e.computer_use = on;
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if kit::button(ui, &pal, "Save", Btn::Primary).clicked() {
                        ans = Answer::Save;
                    }
                    if kit::button(ui, &pal, "Cancel", Btn::Ghost).clicked() {
                        ans = Answer::Cancel;
                    }
                });
            });
        });
        if ans == Answer::Save {
            if let Some(n) = self.doc.node_mut(e.id) {
                if !e.name.trim().is_empty() {
                    n.title = e.name.trim().to_string();
                }
                n.role = e.role.trim().to_string();
                if n.provider != e.provider {
                    n.provider = e.provider.clone();
                    n.session = None; // another AI starts its own conversation
                }
                n.model = e.model.trim().to_string();
                n.color = e.color;
            }
            self.set_computer_use(e.id, e.computer_use);
            self.dirty = true;
        } else if ans == Answer::Keep && !closed {
            self.agents_ui.editor = Some(e);
        }
    }

    fn group_editor_ui(&mut self, ctx: &egui::Context) {
        let Some(mut e) = self.agents_ui.group_editor.take() else { return };
        let pal = self.pal;
        let k = kit::anim(ctx, Id::unique("group-editor-k"), true, 0.2);
        let chats: Vec<(u64, String)> = self.doc.nodes.iter().filter(|n| n.kind == Kind::Chat).map(|n| (n.id, n.title.clone())).collect();
        let mut ans = Answer::Keep;
        let closed = kit::modal(ctx, &pal, "group-editor", k, vec2(500.0, 560.0), None, |ui, rect| {
            ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(22.0)), |ui| {
                ui.label(kit::title(&pal, if e.id.is_some() { "Edit group" } else { "New group" }));
                ui.add_space(12.0);
                field(ui, &pal, "Name");
                ui.add(egui::TextEdit::singleline(&mut e.name).desired_width(f32::INFINITY));
                ui.add_space(8.0);
                field(ui, &pal, "Members");
                for (id, title) in &chats {
                    let mut on = e.members.contains(id);
                    if kit::checkbox(ui, &pal, ("gm", id), &mut on, title) {
                        if on {
                            e.members.push(*id);
                        } else {
                            e.members.retain(|m| m != id);
                        }
                    }
                }
                ui.add_space(8.0);
                field(ui, &pal, "Lead (answers when nobody is named)");
                let lead_name = chats.iter().find(|c| c.0 == e.lead).map(|c| c.1.clone()).unwrap_or_else(|| "Pick one".into());
                egui::ComboBox::from_id_salt(("group-lead", e.id)).width(220.0).selected_text(lead_name).show_ui(ui, |ui| {
                    for (id, title) in chats.iter().filter(|c| e.members.contains(&c.0)) {
                        ui.selectable_value(&mut e.lead, *id, title);
                    }
                });
                ui.add_space(8.0);
                field(ui, &pal, "Instructions for the group");
                ui.add(egui::TextEdit::multiline(&mut e.instructions).desired_rows(3).desired_width(f32::INFINITY));
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if kit::button(ui, &pal, "Save", Btn::Primary).clicked() {
                        ans = Answer::Save;
                    }
                    if kit::button(ui, &pal, "Cancel", Btn::Ghost).clicked() {
                        ans = Answer::Cancel;
                    }
                    if e.id.is_some() && kit::button(ui, &pal, "Delete group", Btn::Danger).clicked() {
                        ans = Answer::Delete;
                    }
                });
            });
        });
        match ans {
            Answer::Save if !e.members.is_empty() => {
                if !e.members.contains(&e.lead) {
                    e.lead = e.members[0];
                }
                let name = if e.name.trim().is_empty() { "Group".to_string() } else { e.name.trim().to_string() };
                match e.id {
                    Some(id) => {
                        if let Some(g) = self.doc.groups.iter_mut().find(|g| g.id == id) {
                            g.name = name;
                            g.members = e.members.clone();
                            g.lead = e.lead;
                            g.instructions = e.instructions.clone();
                        }
                    }
                    None => {
                        let id = self.doc.next_id;
                        self.doc.next_id += 1;
                        self.doc.groups.push(Group { id, name, members: e.members.clone(), lead: e.lead, instructions: e.instructions.clone() });
                        self.agents_ui.conv = Some(Conv::Group(id));
                        self.agents_ui.seen = 0;
                    }
                }
                self.dirty = true;
            }
            Answer::Delete => {
                if let Some(id) = e.id {
                    self.doc.groups.retain(|g| g.id != id);
                    self.doc.workflows.retain(|w| !(w.target_group && w.target == id));
                    if self.agents_ui.conv == Some(Conv::Group(id)) {
                        self.agents_ui.conv = None;
                    }
                }
                self.dirty = true;
            }
            Answer::Keep if !closed => self.agents_ui.group_editor = Some(e),
            _ => {}
        }
    }

    /// New project: a name, a folder under Documents\Drift\projects, and a fresh Claude chat in it.
    fn project_ui(&mut self, ctx: &egui::Context, now: f64) {
        let Some(mut name) = self.agents_ui.project_name.take() else { return };
        let pal = self.pal;
        let k = kit::anim(ctx, Id::unique("project-k"), true, 0.2);
        let mut ans = Answer::Keep;
        let closed = kit::modal(ctx, &pal, "project-dialog", k, vec2(430.0, 230.0), None, |ui, rect| {
            ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(22.0)), |ui| {
                ui.label(kit::title(&pal, "New project"));
                ui.label(kit::caption(&pal, "A project is a new Claude session in its own folder: its first chat starts fresh."));
                ui.add_space(12.0);
                field(ui, &pal, "Name");
                ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY).hint_text("e.g. Research"));
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if kit::button(ui, &pal, "Create", Btn::Primary).clicked() {
                        ans = Answer::Save;
                    }
                    if kit::button(ui, &pal, "Cancel", Btn::Ghost).clicked() {
                        ans = Answer::Cancel;
                    }
                });
            });
        });
        match ans {
            Answer::Save => {
                let clean: String = name.trim().chars().map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c }).collect();
                if clean.is_empty() {
                    self.toast("Give the project a name.", now);
                    self.agents_ui.project_name = Some(name);
                } else if self.doc.projects.iter().any(|p| p.name == clean) {
                    self.toast(format!("There's already a project called {clean}."), now);
                    self.agents_ui.project_name = Some(name);
                } else {
                    let folder = crate::model::chats_dir().join("projects").join(&clean);
                    let _ = std::fs::create_dir_all(&folder);
                    let color = self.doc.projects.len() % PROJECT_COLORS.len();
                    self.doc.projects.push(Project { name: clean.clone(), color, folder: folder.to_string_lossy().to_string() });
                    let id = self.add_node_with(Kind::Chat, None, "claude");
                    if let Some(n) = self.doc.node_mut(id) {
                        n.title = clean.clone();
                        n.project = Some(clean.clone());
                    }
                    self.agents_ui.conv = Some(Conv::Agent(id));
                    self.agents_ui.seen = 0;
                    self.toast(format!("Project {clean} is ready: a new Claude session."), now);
                    self.dirty = true;
                }
            }
            Answer::Keep if !closed => self.agents_ui.project_name = Some(name),
            _ => {}
        }
    }

    // ---------- Workflows

    /// Opens the editor on a blank workflow: what both New workflow buttons (the header's and the start screen's) do.
    fn new_workflow(&mut self) {
        self.agents_ui.wf_editor = Some(WfEdit { id: None, name: "New workflow".into(), pick: self.first_pick(), prompt: String::new(), kind: 0, time: "09:00".into(), hours: 24, steps: vec![], step_prompts: vec![], enabled: true });
    }

    /// The Workflows page: each workflow with its target, its steps, its trigger and its runs.
    pub(super) fn workflows_view(&mut self, ui: &mut Ui, now: f64) {
        let pal = self.pal;
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, pal.app);
        // The start screen's animation plays again each time the user goes to Workflows (the sidebar zeroes this).
        let restart = self.agents_ui.opened == 0.0;
        if restart {
            self.agents_ui.opened = now;
        }
        let empty = self.doc.workflows.is_empty() || wf_intro::forced();
        let mut area = ui.new_child(UiBuilder::new().max_rect(full.shrink2(vec2(40.0, 26.0))));
        let ui = &mut area;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(kit::title(&pal, "Workflows"));
                ui.label(kit::caption(&pal, "A prompt that runs on an agent or a group, once, on a schedule, or passed on through more agents."));
            });
            // While there are no workflows the start screen has its own big New workflow button.
            if !empty {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if kit::button(ui, &pal, "New workflow", Btn::Primary).clicked() {
                        self.new_workflow();
                    }
                });
            }
        });
        ui.add_space(18.0);
        if empty {
            let top = ui.cursor().top();
            if wf_intro::show(ui, &pal, now, full, top, restart) {
                self.new_workflow();
            }
            return;
        }
        let list: Vec<Workflow> = self.doc.workflows.clone();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for w in &list {
                let target = self.pick_label(if w.target_group { Pick::Group(w.target) } else { Pick::Agent(w.target) });
                let steps: Vec<String> = w.steps.iter().filter_map(|s| self.doc.node(*s)).map(|n| n.title.clone()).collect();
                let route = std::iter::once(target.clone()).chain(steps).collect::<Vec<_>>().join("  →  ");
                let trig = match w.trigger {
                    Trigger::Manual => "Run by hand".to_string(),
                    Trigger::Daily { minute } => format!("Every day at {:02}:{:02}", minute / 60, minute % 60),
                    Trigger::Every { hours } => format!("Every {hours} h"),
                };
                // "last run" is set when a run ends: while it runs the row says so, and a failed run shows its error.
                let running = self.wf_running(w.id);
                let last = if running {
                    "running…".to_string()
                } else if let Some(err) = self.wf_errors.get(&w.id) {
                    format!("last run failed: {err}")
                } else if w.last_run > 0.0 {
                    format!("last {}", chrome::ago(w.last_run))
                } else {
                    "never run".into()
                };
                let next = if w.next_run > 0.0 && w.enabled && w.trigger != Trigger::Manual { format!("next in {}", eta(w.next_run)) } else { String::new() };
                egui::Frame::new()
                    .fill(pal.raised)
                    .stroke(Stroke::new(1.0, pal.line_soft))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(egui::Margin::symmetric(18, 14))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                            kit::paint_avatar(ui.painter(), &pal, r.center(), 36.0, AvatarKind::Glyph(Icon::Workflow, pal.accent), now);
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&w.name).font(kit::semi(15.0)).color(pal.text));
                                ui.label(kit::caption(&pal, format!("{route}")));
                                ui.label(kit::caption(&pal, [trig.as_str(), last.as_str(), next.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("  ·  ")));
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if kit::button(ui, &pal, "Edit", Btn::Ghost).clicked() {
                                    self.open_wf_editor(w.id);
                                }
                                if kit::button(ui, &pal, "Run now", Btn::Secondary).clicked() {
                                    let ctx = ui.ctx().clone();
                                    self.run_workflow(w.id, &ctx);
                                }
                                let mut on = w.enabled;
                                if kit::toggle(ui, &pal, ("wf-on", w.id), &mut on) {
                                    if let Some(x) = self.doc.workflows.iter_mut().find(|x| x.id == w.id) {
                                        x.enabled = on;
                                        x.next_run = 0.0; // rescheduled from now on the next tick
                                    }
                                    self.dirty = true;
                                }
                            });
                        });
                    });
                ui.add_space(10.0);
            }
        });
    }

    fn first_pick(&self) -> Pick {
        if let Some(g) = self.doc.groups.first() {
            return Pick::Group(g.id);
        }
        Pick::Agent(self.doc.nodes.iter().find(|n| n.kind == Kind::Chat).map(|n| n.id).unwrap_or(MAIN_ID))
    }

    fn pick_label(&self, p: Pick) -> String {
        match p {
            Pick::Agent(id) => self.doc.node(id).map(|n| n.title.clone()).unwrap_or_else(|| "(deleted)".into()),
            Pick::Group(id) => self.doc.groups.iter().find(|g| g.id == id).map(|g| format!("{} (group)", g.name)).unwrap_or_else(|| "(deleted)".into()),
        }
    }

    fn open_wf_editor(&mut self, id: u64) {
        let Some(w) = self.doc.workflows.iter().find(|w| w.id == id).cloned() else { return };
        let (kind, time, hours) = match w.trigger {
            Trigger::Manual => (0, "09:00".to_string(), 24),
            Trigger::Daily { minute } => (1, format!("{:02}:{:02}", minute / 60, minute % 60), 24),
            Trigger::Every { hours } => (2, "09:00".to_string(), hours),
        };
        let pick = if w.target_group { Pick::Group(w.target) } else { Pick::Agent(w.target) };
        // Workflows saved before steps had prompts get an empty prompt for each step.
        let mut step_prompts = w.step_prompts.clone();
        step_prompts.resize(w.steps.len(), String::new());
        self.agents_ui.wf_editor = Some(WfEdit { id: Some(w.id), name: w.name, pick, prompt: w.prompt, kind, time, hours, steps: w.steps, step_prompts, enabled: w.enabled });
    }

    fn workflow_editor_ui(&mut self, ctx: &egui::Context) {
        let Some(mut e) = self.agents_ui.wf_editor.take() else { return };
        let pal = self.pal;
        let k = kit::anim(ctx, Id::unique("wf-editor-k"), true, 0.2);
        let agents: Vec<(u64, String)> = self.doc.nodes.iter().filter(|n| n.kind == Kind::Chat).map(|n| (n.id, n.title.clone())).collect();
        let groups: Vec<(u64, String)> = self.doc.groups.iter().map(|g| (g.id, g.name.clone())).collect();
        let labels: Vec<(Pick, String)> = agents.iter().map(|(id, t)| (Pick::Agent(*id), t.clone())).chain(groups.iter().map(|(id, t)| (Pick::Group(*id), format!("{t} (group)")))).collect();
        let mut ans = Answer::Keep;
        let closed = kit::modal(ctx, &pal, "wf-editor", k, vec2(540.0, 620.0), None, |ui, rect| {
            ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(22.0)), |ui| {
                ui.label(kit::title(&pal, if e.id.is_some() { "Edit workflow" } else { "New workflow" }));
                ui.add_space(10.0);
                field(ui, &pal, "Name");
                ui.add(egui::TextEdit::singleline(&mut e.name).desired_width(f32::INFINITY));
                ui.add_space(6.0);
                field(ui, &pal, "Runs on");
                let sel = labels.iter().find(|l| l.0 == e.pick).map(|l| l.1.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt(("wf-target", e.id)).width(300.0).selected_text(sel).show_ui(ui, |ui| {
                    for (p, t) in &labels {
                        ui.selectable_value(&mut e.pick, *p, t.as_str());
                    }
                });
                ui.add_space(6.0);
                field(ui, &pal, "Prompt");
                ui.add(egui::TextEdit::multiline(&mut e.prompt).desired_rows(3).desired_width(f32::INFINITY));
                ui.add_space(6.0);
                field(ui, &pal, "Then: each agent gets its own prompt, with the answer before it attached");
                e.step_prompts.resize(e.steps.len(), String::new());
                let mut remove: Option<usize> = None;
                for i in 0..e.steps.len() {
                    let s = e.steps[i];
                    ui.horizontal(|ui| {
                        ui.label(kit::body(&pal, format!("{}. {}", i + 1, agents.iter().find(|a| a.0 == s).map(|a| a.1.clone()).unwrap_or_default())));
                        if kit::round_button(ui, &pal, ("wf-rm", i), Icon::Close, 22.0, Round::Quiet, true, "Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                    ui.add(egui::TextEdit::singleline(&mut e.step_prompts[i]).desired_width(f32::INFINITY).hint_text("This step's prompt (empty: continue from the previous answer)"));
                }
                if let Some(i) = remove {
                    e.steps.remove(i);
                    e.step_prompts.remove(i);
                }
                egui::ComboBox::from_id_salt(("wf-add", e.id)).width(220.0).selected_text("Add an agent…").show_ui(ui, |ui| {
                    for (id, t) in &agents {
                        if ui.selectable_label(false, t.as_str()).clicked() {
                            e.steps.push(*id);
                            e.step_prompts.push(String::new());
                        }
                    }
                });
                ui.add_space(6.0);
                field(ui, &pal, "Runs");
                ui.horizontal(|ui| {
                    kit::segmented(ui, &pal, "wf-kind", &mut e.kind, &[(0u8, "By hand"), (1, "Every day"), (2, "Every N hours")]);
                });
                ui.horizontal(|ui| {
                    if e.kind == 1 {
                        ui.label(kit::body(&pal, "At"));
                        ui.add(egui::TextEdit::singleline(&mut e.time).desired_width(70.0).hint_text("09:00"));
                        ui.label(kit::caption(&pal, "local time"));
                    } else if e.kind == 2 {
                        kit::stepper(ui, &pal, "wf-hours", &mut e.hours, 1, 720);
                        ui.label(kit::body(&pal, "hours"));
                    }
                });
                ui.add_space(6.0);
                kit::toggle(ui, &pal, "wf-enabled", &mut e.enabled);
                ui.label(kit::caption(&pal, "On: it runs on its schedule. Run now works either way."));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if kit::button(ui, &pal, "Save", Btn::Primary).clicked() {
                        ans = Answer::Save;
                    }
                    if kit::button(ui, &pal, "Cancel", Btn::Ghost).clicked() {
                        ans = Answer::Cancel;
                    }
                    if e.id.is_some() && kit::button(ui, &pal, "Delete", Btn::Danger).clicked() {
                        ans = Answer::Delete;
                    }
                });
            });
        });
        match ans {
            Answer::Save if !e.prompt.trim().is_empty() => {
                let trigger = match e.kind {
                    1 => Trigger::Daily { minute: parse_minute(&e.time).unwrap_or(540) },
                    2 => Trigger::Every { hours: e.hours.max(1) },
                    _ => Trigger::Manual,
                };
                let (target, target_group) = match e.pick {
                    Pick::Agent(id) => (id, false),
                    Pick::Group(id) => (id, true),
                };
                let id = e.id.unwrap_or_else(|| {
                    let i = self.doc.next_id;
                    self.doc.next_id += 1;
                    i
                });
                let mut step_prompts = e.step_prompts.clone();
                step_prompts.resize(e.steps.len(), String::new());
                let mut w = Workflow { id, name: e.name.trim().to_string(), enabled: e.enabled, target, target_group, prompt: e.prompt.trim().to_string(), trigger, steps: e.steps.clone(), step_prompts, last_run: 0.0, next_run: 0.0 };
                if w.name.is_empty() {
                    w.name = "Workflow".into();
                }
                w.next_run = schedule_after(&w, now_secs());
                match self.doc.workflows.iter().position(|x| x.id == id) {
                    Some(i) => {
                        w.last_run = self.doc.workflows[i].last_run;
                        self.doc.workflows[i] = w;
                    }
                    None => self.doc.workflows.push(w),
                }
                self.dirty = true;
            }
            Answer::Delete => {
                if let Some(id) = e.id {
                    self.doc.workflows.retain(|w| w.id != id);
                }
                self.dirty = true;
            }
            Answer::Keep if !closed => self.agents_ui.wf_editor = Some(e),
            _ => {}
        }
    }

    /// Run a workflow now: its prompt goes to the target (or the group's lead), and each step after it
    /// gets the answer before it, in order.
    pub(super) fn run_workflow(&mut self, wid: u64, ctx: &egui::Context) {
        let Some(w) = self.doc.workflows.iter().find(|x| x.id == wid).cloned() else { return };
        let (first, targets) = if w.target_group {
            let Some(g) = self.doc.groups.iter().find(|x| x.id == w.target).cloned() else { return };
            let t = talk::route_group(&self.doc, &g.members, g.lead, &w.prompt);
            (t.first().copied().unwrap_or(g.lead), t)
        } else {
            (w.target, vec![w.target])
        };
        // Each step keeps its own prompt; the run is tracked until its last answer (or failure). "Last run"
        // is set then, not now, so the row can show "running…" meanwhile.
        if self.doc.node(first).is_none() {
            return;
        }
        let mut stages = vec![first];
        let mut prompts = vec![String::new()];
        for (i, s) in w.steps.iter().enumerate() {
            if *s != first {
                stages.push(*s);
                prompts.push(w.step_prompts.get(i).cloned().unwrap_or_default());
            }
        }
        self.wf_errors.remove(&wid);
        self.post(first, targets, w.prompt.clone(), false, ctx);
        self.wf_runs.push(WfRun { wid, name: w.name.clone(), stages, prompts, at: 0 });
        let now = now_secs();
        if let Some(x) = self.doc.workflows.iter_mut().find(|x| x.id == wid) {
            x.next_run = schedule_after(x, now);
        }
        self.dirty = true;
    }

    /// Run the workflows whose time has come (each enabled, scheduled one, once per time).
    pub(super) fn tick_workflows(&mut self, ctx: &egui::Context) {
        if self.doc.workflows.is_empty() {
            return;
        }
        // The app can sit idle for hours: wake every 30 s so a daily or every-N-hours run is not missed.
        ctx.request_repaint_after(std::time::Duration::from_secs(30));
        let now = now_secs();
        let due: Vec<u64> = self
            .doc
            .workflows
            .iter_mut()
            .filter(|w| w.enabled && w.trigger != Trigger::Manual)
            .filter_map(|w| {
                if w.next_run == 0.0 {
                    w.next_run = schedule_after(w, now);
                }
                if w.next_run <= now {
                    Some(w.id)
                } else {
                    None
                }
            })
            .collect();
        for id in due {
            self.run_workflow(id, ctx);
        }
    }

    /// An agent answered: a workflow waiting on it passes the answer to the next agent, and the time it
    /// took is kept for the conversation.
    pub(super) fn answered(&mut self, node: u64, text: &str, ctx: &egui::Context) {
        if let Some(since) = self.working_since.remove(&node) {
            self.turn_secs.insert(node, (now_secs() - since).max(0.0) as f32);
        }
        let name = self.doc.node(node).map(|n| n.title.clone()).unwrap_or_default();
        let mut i = 0;
        while i < self.wf_runs.len() {
            let r = &self.wf_runs[i];
            if r.stages.get(r.at) != Some(&node) {
                i += 1;
                continue;
            }
            match talk::next_stage(&r.stages, node) {
                Some(next) => {
                    let prompt = talk::stage_prompt(r.prompts.get(r.at + 1).map(|s| s.as_str()).unwrap_or(""), &name, text);
                    let shown = format!("{} · step {}", r.name, r.at + 2);
                    self.wf_runs[i].at += 1;
                    self.ask_stage(next, &shown, prompt, ctx);
                    i += 1;
                }
                None => {
                    let done = self.wf_runs.remove(i);
                    self.finish_workflow(done.wid, None);
                }
            }
        }
    }

    /// A workflow run ended: its row shows when it last ran, and the error if it failed.
    pub(super) fn finish_workflow(&mut self, wid: u64, error: Option<String>) {
        let now = now_secs();
        if let Some(x) = self.doc.workflows.iter_mut().find(|x| x.id == wid) {
            x.last_run = now;
        }
        if let Some(e) = error {
            self.wf_errors.insert(wid, e);
        }
        self.dirty = true;
    }

    /// An agent failed: the workflows waiting on it stop there, and show why.
    pub(super) fn workflow_failed(&mut self, node: u64, error: &str) {
        let failed: Vec<u64> = self.wf_runs.iter().filter(|r| r.stages.get(r.at) == Some(&node)).map(|r| r.wid).collect();
        self.wf_runs.retain(|r| r.stages.get(r.at) != Some(&node));
        let short: String = error.lines().next().unwrap_or("").chars().take(160).collect();
        for wid in failed {
            self.finish_workflow(wid, Some(short.clone()));
        }
        self.working_since.remove(&node);
    }

    /// Is a workflow run going now (its row says "running…")?
    pub(super) fn wf_running(&self, wid: u64) -> bool {
        self.wf_runs.iter().any(|r| r.wid == wid)
    }

    /// Ask a workflow's next agent: the step shows in its conversation, from "Workflow".
    fn ask_stage(&mut self, node: u64, shown: &str, prompt: String, ctx: &egui::Context) {
        let mid = self.doc.next_id;
        self.doc.next_id += 1;
        let key = talk::group_key(&self.doc, node);
        let Some(n) = self.doc.node_mut(node) else { return };
        if n.state == RunState::Working {
            return;
        }
        n.messages.push(Message { group: key, mid, from: Some("Workflow".into()), role: Role::User, text: shown.to_string() });
        n.state = RunState::Working;
        n.stream.clear();
        n.hops = 0;
        let snapshot = n.clone();
        let ask = self.ask_for(&snapshot, prompt, false, mid);
        self.workers.send(ask, self.tx.clone(), ctx.clone());
        self.working_since.entry(node).or_insert_with(now_secs);
        self.dirty = true;
    }

    // ---------- demo data (screenshots only: never saved, and nothing is sent to an AI)

    /// Fill the canvas with three agents, a group, a project and two workflows, and open the view named.
    pub(super) fn seed_demo(&mut self, view: &str) {
        let now = now_secs();
        let providers_ids: Vec<String> = PROVIDERS.iter().take(3).map(|p| p.id.to_string()).collect();
        let mut ids = vec![];
        let demo = [("Ada", "Lead: plans the work", 0x5b8def), ("Grace", "Reviews the design", 0x7fe0a7), ("Linus", "Writes the summaries", 0xeba86f)];
        for (i, (name, role, col)) in demo.iter().enumerate() {
            let id = self.doc.next_id;
            self.doc.next_id += 1;
            let mut n = Node::new(id, Kind::Chat, name, pos2(900.0 + i as f32 * 40.0, 200.0), NEW_CHAT_SIZE);
            n.provider = providers_ids[i % providers_ids.len()].clone();
            n.role = role.to_string();
            n.color = Some(*col);
            n.last_at = now - 600.0 * (i as f64 + 1.0);
            self.doc.nodes.push(n);
            ids.push(id);
        }
        let (ada, grace, linus) = (ids[0], ids[1], ids[2]);
        // One shared conversation in the group: a person's message, then the members' answers.
        let script = [
            (YOU_TAG, ada, "@everyone what's the plan for the group chat?"),
            (ada, ada, "Plan: @Grace reviews the routing, then @Linus writes a short summary."),
            (grace, grace, "Reviewed. The routing is right; @Linus, the transcript is the last 20 lines."),
            (linus, linus, "Summary: one plan, one review, one summary. Done."),
        ];
        for (who, _, text) in script {
            let mid = self.doc.next_id;
            self.doc.next_id += 1;
            for id in [ada, grace, linus] {
                let from = if who == YOU_TAG { Some(talk::YOU.to_string()) } else { None };
                let role = if who == YOU_TAG { Role::User } else { Role::Assistant };
                let show = who == YOU_TAG || who == id;
                if show {
                    if let Some(n) = self.doc.node_mut(id) {
                        n.messages.push(Message { group: ada, mid, from: from.clone(), role, text: text.to_string() });
                        n.last_at = now - 60.0;
                    }
                }
            }
        }
        // How long the last answers took, and (for the group shot) Linus busy with the next one and a draft that
        // names him, so the autocomplete shows.
        self.turn_secs.insert(ada, 12.0);
        self.turn_secs.insert(grace, 8.0);
        if view == "group" {
            if let Some(n) = self.doc.node_mut(linus) {
                n.state = RunState::Working;
            }
        }
        self.doc.groups.push(Group { id: self.doc.next_id, name: "Team".into(), members: vec![ada, grace, linus], lead: ada, instructions: "Keep answers to three sentences.".into() });
        self.doc.next_id += 1;
        let team = self.doc.groups[0].id;
        if view == "group" {
            self.agents_ui.group_drafts.insert(team, "Thanks @Li".into());
        }
        // A project with its first chat.
        self.doc.projects.push(Project { name: "Research".into(), color: 1, folder: crate::model::chats_dir().join("projects").join("Research").to_string_lossy().to_string() });
        let rid = self.doc.next_id;
        self.doc.next_id += 1;
        let mut r = Node::new(rid, Kind::Chat, "Research", pos2(900.0, 520.0), NEW_CHAT_SIZE);
        r.project = Some("Research".into());
        r.last_at = now - 3600.0;
        self.doc.nodes.push(r);
        // Two workflows.
        let wf1 = self.doc.next_id;
        self.doc.next_id += 1;
        self.doc.workflows.push(Workflow { id: wf1, name: "Morning brief".into(), enabled: true, target: ada, target_group: false, prompt: "Summarise yesterday's notes in three lines.".into(), trigger: Trigger::Daily { minute: 540 }, steps: vec![linus], step_prompts: vec!["Write a one-line summary of it.".into()], last_run: now - 86_400.0 * 0.5, next_run: talk::next_daily(now, crate::model::local_offset_secs(), 540) });
        let wf2 = self.doc.next_id;
        self.doc.next_id += 1;
        self.doc.workflows.push(Workflow { id: wf2, name: "Weekly review".into(), enabled: false, target: team, target_group: true, prompt: "@everyone review this week's work: one point each.".into(), trigger: Trigger::Every { hours: 168 }, steps: vec![], step_prompts: vec![], last_run: now - 86_400.0 * 3.0, next_run: now + 86_400.0 * 4.0 });
        self.screen = Screen::Agents;
        match view {
            "group" => self.agents_ui.conv = Some(Conv::Group(team)),
            "agent" => self.agents_ui.conv = Some(Conv::Agent(ada)),
            "editor" => {
                self.agents_ui.conv = Some(Conv::Agent(ada));
                self.open_agent_editor(ada);
            }
            "project" => {
                self.agents_ui.conv = Some(Conv::Group(team));
                self.agents_ui.project_name = Some("Taxes".into());
            }
            "workflows" => self.screen = Screen::Workflows,
            "wfeditor" => {
                self.screen = Screen::Workflows;
                self.open_wf_editor(wf1);
            }
            _ => self.agents_ui.conv = Some(Conv::Group(team)),
        }
    }
}

/// Stands in for the "you" speaker in the demo script (never a node id).
const YOU_TAG: u64 = talk::YOU_ID;

/// A small label above a field.
fn field(ui: &mut Ui, pal: &Palette, text: &str) {
    ui.label(kit::caption(pal, text));
}

/// "09:30" → minutes of the day.
fn parse_minute(s: &str) -> Option<u32> {
    let (h, m) = s.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    if h < 24 && m < 60 {
        Some(h * 60 + m)
    } else {
        None
    }
}

/// When a workflow runs next after `now`, by its trigger (0 for a manual one).
fn schedule_after(w: &Workflow, now: f64) -> f64 {
    match w.trigger {
        Trigger::Manual => 0.0,
        Trigger::Daily { minute } => talk::next_daily(now, crate::model::local_offset_secs(), minute),
        Trigger::Every { hours } => now + hours as f64 * 3600.0,
    }
}

/// "in 3h", "in 12m" for a time in the future.
fn eta(t: f64) -> String {
    let s = (t - now_secs()).max(0.0);
    if s < 3600.0 {
        format!("{}m", (s / 60.0).ceil() as u32)
    } else if s < 86_400.0 {
        format!("{}h", (s / 3600.0) as u32)
    } else {
        format!("{}d", (s / 86_400.0) as u32)
    }
}
