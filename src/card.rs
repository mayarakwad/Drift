// One card on the canvas: a chat or a note.
use crate::icons::{self, Icon};
use crate::model::{Kind, Node, Role, RunState, MAIN_ID};
use crate::theme::{kit, kit::AvatarKind, Palette};
use egui::{
    epaint::Shadow, pos2, vec2, Align, Color32, CornerRadius, FontId, Id, Key, Layout, Margin, Modifiers, Rect, RichText,
    Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder,
};

/// Title bar height at 100% bars zoom (estimated: 38 px at the default 112%).
pub const HEADER_H: f32 = 42.0;
pub const RADIUS: u8 = 16;

pub enum Act {
    Select(u64, bool),
    Close(u64),
    OpenTab(u64),
    Send(u64),
    MoveStart(u64),
    MoveEnd(u64),
    Changed,
    SetProject(u64, Option<String>),
    Focus(u64),
    Rename(u64),
    ShowOnCanvas(u64),
    /// A connection is being drawn from this chat's handle.
    LinkStart(u64),
    /// Remove this chat's connections.
    Disconnect(u64),
    /// Send the box's text in this many minutes.
    SendLater(u64, u32),
    /// Talk to another AI from now on.
    SetProvider(u64, String),
    /// The agent asked before acting: the option picked, or None to deny.
    Permission(u64, Option<String>),
    /// Computer use on or off for this chat (Claude only).
    SetComputerUse(u64, bool),
    /// A new chat that starts from this one.
    Branch(u64),
    /// Run the terminal card's command line.
    RunTerm(u64),
    OpenUrl(u64),
}

pub struct CardCtx<'a> {
    pub pal: Palette,
    pub selected: bool,
    pub far: bool,
    pub in_tab: bool,
    pub in_focus: bool,
    pub time: f64,
    pub projects: &'a [String],
    /// Every agent's name and colour, so a message from another agent wears that agent's colour.
    pub mate_colors: &'a [(String, Color32)],
    pub renaming: &'a mut Option<(u64, String)>,
    /// The pointer is over this card (it lifts).
    pub hovered: bool,
    /// Status pulses on (look: motionPulses).
    pub pulses: bool,
    /// The mascot moves (look: motionMascot).
    pub mascot_moves: bool,
    /// Chat text size (look: chatText).
    pub text_scale: f32,
    /// This chat has connections (its handle shows filled).
    pub linked: bool,
    /// A message waits to be sent, in this many seconds.
    pub scheduled_in: Option<f64>,
    /// The mascot: shown, its style and size.
    pub mascot_on: bool,
    pub mascot_style: crate::model::MascotStyle,
    pub mascot_scale: f32,
    /// Cards, menus and panels motion (new messages fade in).
    pub menus_motion: bool,
}

pub fn status_color(pal: &Palette, st: RunState, time: f64) -> Color32 {
    match st {
        RunState::Idle => pal.faint.gamma_multiply(0.6),
        RunState::Working => {
            let t = ((time * 2.6).sin() * 0.5 + 0.5) as f32;
            pal.accent_text.gamma_multiply(0.55 + 0.45 * t)
        }
        RunState::Done => pal.muted,
        RunState::Failed => pal.danger,
    }
}

/// The mascot that lives on the assistant's chat (styles and moods in motion.rs).
pub fn mascot(p: &egui::Painter, c: egui::Pos2, r: f32, pal: &Palette, time: f64, style: crate::model::MascotStyle, mood: crate::motion::Mood) {
    crate::motion::mascot(p, c, r, pal, time, style, mood);
}

pub fn card_ui(ui: &mut Ui, node: &mut Node, rect: Rect, cx: &mut CardCtx) -> Vec<Act> {
    let mut acts = vec![];
    let pal = cx.pal;
    let id = node.id;
    let r = CornerRadius::same(RADIUS);
    let z = node.zoom * cx.text_scale;
    let bz = crate::model::bars_zoom(node.zoom);
    let mtime = if cx.mascot_moves { cx.time } else { 0.0 };

    // Frame, shadow and outline. A card lifts as the pointer comes over it, when it is selected and when
    // it is picked up: a deeper, wider key shadow over a tight ambient one, eased over the slow duration.
    let hdr_id = ui.scope_id().with(("hdr", id, cx.in_tab));
    let resize_id = ui.scope_id().with(("resize", id));
    let dragging = ui.ctx().dragged_id().is_some_and(|d| d == hdr_id || d == resize_id);
    let lift_to = if dragging {
        1.6
    } else if cx.hovered || cx.selected {
        1.0
    } else {
        0.0
    };
    let lift = crate::motion::eased_toward(ui.ctx(), ui.scope_id().with(("lift", id, cx.in_tab)), lift_to, cx.time, crate::motion::SLOW, cx.menus_motion);
    if !cx.in_tab && !is_outline(&pal) {
        // A wide, dark key shadow under a tight ambient one: the card floats off the canvas.
        let (key_a, amb_a) = if pal.dark { (120.0, 70.0) } else { (40.0, 26.0) };
        let key = Shadow {
            offset: [0, (10.0 + 8.0 * lift) as i8],
            blur: (30.0 + 20.0 * lift) as u8,
            spread: 0,
            color: Color32::from_black_alpha((key_a + 30.0 * lift) as u8),
        };
        let ambient = Shadow {
            offset: [0, (2.0 + 2.0 * lift) as i8],
            blur: (10.0 + 6.0 * lift) as u8,
            spread: 0,
            color: Color32::from_black_alpha((amb_a + 10.0 * lift) as u8),
        };
        ui.painter().add(key.as_shape(rect, r));
        ui.painter().add(ambient.as_shape(rect, r));
    }
    ui.painter().rect_filled(rect, r, card_fill(&pal, cx.in_tab));
    if !cx.in_tab && pal.dark {
        // A one-pixel highlight along the top edge: the card catches the light a little.
        ui.painter().line_segment([pos2(rect.min.x + 12.0, rect.min.y + 1.0), pos2(rect.max.x - 12.0, rect.min.y + 1.0)], Stroke::new(1.0, Color32::from_white_alpha(14)));
    }
    let outline = if cx.selected { Stroke::new(1.6, pal.accent_text) } else { Stroke::new(1.0, pal.card_line) };
    if !cx.in_tab {
        // A selected card breathes: a soft accent glow round it, slowly in and out.
        if cx.selected {
            let breath = if cx.pulses { 0.5 + 0.5 * ((cx.time * 2.2).sin() as f32) } else { 0.6 };
            for (k, a) in [(3.0f32, 0.22f32), (6.0, 0.11), (10.0, 0.05)] {
                ui.painter().rect_stroke(rect.expand(k), CornerRadius::same(RADIUS + k as u8), Stroke::new(2.0, pal.accent_text.gamma_multiply(a * (0.5 + 0.5 * breath))), StrokeKind::Outside);
            }
        }
        ui.painter().rect_stroke(rect, r, outline, StrokeKind::Inside);
    }

    // Far away: only the name, big, and the whole card drags.
    if cx.far && !cx.in_tab {
        let resp = ui.interact(rect, Id::new(("far", id)), Sense::click_and_drag());
        drag_acts(&resp, node, &mut acts);
        if resp.clicked() {
            acts.push(Act::Select(id, ui.input(|i| i.modifiers.shift)));
        }
        if resp.double_clicked() {
            acts.push(Act::ShowOnCanvas(id));
        }
        let col = if matches!(node.kind, Kind::Chat | Kind::Terminal) { status_color(&pal, node.state, cx.time) } else { pal.muted };
        ui.painter().circle_filled(rect.center() - vec2(0.0, 44.0), 14.0, col);
        ui.painter().text(rect.center() + vec2(0.0, 12.0), egui::Align2::CENTER_CENTER, &node.title, FontId::proportional(48.0), pal.text);
        return acts;
    }

    // Header.
    let header = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER_H * bz));
    let hresp = ui.interact(header, hdr_id, Sense::click_and_drag());
    if !cx.in_tab && !cx.in_focus {
        drag_acts(&hresp, node, &mut acts);
    }
    if hresp.clicked() {
        acts.push(Act::Select(id, ui.input(|i| i.modifiers.shift)));
    }
    if hresp.double_clicked() {
        acts.push(Act::Rename(id));
    }
    if !cx.in_tab {
        // The header strip: a whisper of a shade off the card, over the card's own rounded top corners.
        let top = CornerRadius { nw: RADIUS, ne: RADIUS, sw: 0, se: 0 };
        ui.painter().rect_filled(header, top, mix_c(card_fill(&pal, false), pal.text, if pal.dark { 0.02 } else { 0.025 }));
    }
    ui.painter().line_segment([pos2(rect.min.x + 1.0, header.max.y), pos2(rect.max.x - 1.0, header.max.y)], Stroke::new(1.0, pal.line_soft));
    let mut hx = header.min.x + 14.0;
    if node.kind == Kind::Chat {
        // The avatar: the assistant wears the mascot (the Drift ball by default); every other chat a round
        // disc in its AI's colour. A status dot sits on its corner; the pulse halo rings it while it works.
        let mood = if node.permission.is_some() {
            crate::motion::Mood::Waiting
        } else if node.state == RunState::Working {
            crate::motion::Mood::Working
        } else {
            crate::motion::Mood::Idle
        };
        let main_mascot = id == MAIN_ID && cx.mascot_on;
        let d = (if main_mascot { 26.0 * cx.mascot_scale } else { 26.0 }) * bz;
        let c = pos2(hx + d / 2.0, header.center().y);
        let busy = node.state == RunState::Working || node.permission.is_some();
        if cx.pulses && busy {
            crate::motion::pulse_halo(ui.painter(), c + vec2(d * 0.34, d * 0.34), d * 0.13, pal.accent, cx.time, node.permission.is_some());
        }
        let kind = if main_mascot { AvatarKind::Mascot(cx.mascot_style, mood) } else { AvatarKind::Tinted(agent_color(node)) };
        kit::paint_avatar(ui.painter(), &pal, c, d, kind, mtime);
        if node.state != RunState::Idle || node.permission.is_some() {
            kit::paint_badge(ui.painter(), c, d, status_color(&pal, node.state, cx.time), header_bg(&pal));
        }
        hx += d + 10.0;
    } else {
        let icon = match node.kind {
            Kind::Terminal => Icon::Terminal,
            Kind::Web => Icon::Globe,
            _ => Icon::Note,
        };
        let col = if node.kind == Kind::Terminal && node.state == RunState::Working { status_color(&pal, node.state, cx.time) } else { pal.muted };
        let d = 26.0 * bz;
        let c = pos2(hx + d / 2.0, header.center().y);
        ui.painter().circle_filled(c, d / 2.0, with_a(pal.text, if pal.dark { 0.07 } else { 0.06 }));
        icons::draw(ui.painter(), icon, c, 14.0 * bz, col);
        hx += d + 10.0;
    }
    let buttons_w = if node.permanent { 64.0 } else { 92.0 };
    let title_rect = Rect::from_min_max(pos2(hx, header.min.y), pos2(header.max.x - buttons_w, header.max.y));
    let renaming_this = matches!(cx.renaming, Some((rid, _)) if *rid == id);
    let mut hui = ui.new_child(UiBuilder::new().max_rect(title_rect).layout(Layout::left_to_right(Align::Center)));
    if renaming_this {
        if let Some((_, buf)) = cx.renaming.as_mut() {
            let te = hui.add(TextEdit::singleline(buf).desired_width(title_rect.width() - 8.0).font(FontId::proportional(12.0 * bz)));
            if !te.has_focus() && !te.lost_focus() {
                te.request_focus();
            }
            let enter = hui.input(|i| i.key_pressed(Key::Enter));
            if te.lost_focus() || enter {
                let t = buf.trim().to_string();
                if !t.is_empty() {
                    node.title = t;
                }
                *cx.renaming = None;
                acts.push(Act::Changed);
            }
        }
    } else {
        let mut sub = String::new();
        if let Some(p) = &node.project {
            sub = format!("  · {p}");
        }
        hui.spacing_mut().item_spacing.x = 8.0;
        hui.add(egui::Label::new(RichText::new(&node.title).font(kit::semi(13.5 * bz)).color(pal.text)).truncate().selectable(false));
        if node.kind == Kind::Chat {
            // Which AI, as a pill in that AI's colour.
            let name = crate::providers::def(&node.provider).name;
            let label = if node.model.trim().is_empty() { name.to_string() } else { format!("{name} · {}", node.model.trim()) };
            let col = crate::motion::provider_color(&node.provider);
            let ink = mix_c(col, pal.text, if pal.dark { 0.1 } else { 0.4 });
            let size = 10.5 * bz;
            let w = (kit::text_width(hui.painter(), &label, kit::font(size)) + 14.0).min(hui.available_width().max(0.0));
            if w > 24.0 {
                let (r, _) = hui.allocate_exact_size(vec2(w, 20.0 * bz), Sense::hover());
                kit::paint_chip(hui.painter(), r.left_center(), &label, col, ink, size, r.width(), pal.dark);
            }
            // Computer use is on: a small monitor, in the accent colour, so it's clear this agent can act on the screen.
            if node.computer_use && crate::providers::def(&node.provider).engine == crate::providers::Engine::Claude {
                let (r, resp) = hui.allocate_exact_size(vec2(18.0 * bz, 16.0 * bz), Sense::hover());
                paint_monitor(hui.painter(), r, pal.accent);
                resp.on_hover_text("Computer use is on: this agent can see your screen and use your mouse and keyboard. Press Esc to stop it.");
            }
        }
        if !sub.is_empty() {
            hui.add(egui::Label::new(RichText::new(sub).size(10.8 * bz).color(pal.faint)).truncate().selectable(false));
        }
    }
    let btn_rect = Rect::from_min_max(pos2(header.max.x - buttons_w, header.min.y), header.max - vec2(8.0, 0.0));
    let mut bui = ui.new_child(UiBuilder::new().max_rect(btn_rect).layout(Layout::right_to_left(Align::Center)));
    bui.spacing_mut().item_spacing.x = 2.0;
    if !node.permanent && !cx.in_tab {
        if header_btn(&mut bui, Icon::Close, 24.0 * bz, pal.faint, pal.selected, "Delete (Ctrl+Z brings it back)").clicked() {
            acts.push(Act::Close(id));
        }
    }
    let more = header_btn(&mut bui, Icon::More, 24.0 * bz, pal.faint, pal.selected, "");
    if !cx.in_tab {
        if header_btn(&mut bui, Icon::Expand, 24.0 * bz, pal.faint, pal.selected, "Open as a tab").clicked() {
            acts.push(Act::OpenTab(id));
        }
    }
    egui::Popup::menu(&more).show(|ui| {
        ui.set_min_width(180.0);
        if ui.button("Rename").clicked() {
            acts.push(Act::Rename(id));
            ui.close();
        }
        if cx.in_tab {
            if ui.button("Show on the canvas").clicked() {
                acts.push(Act::ShowOnCanvas(id));
                ui.close();
            }
        } else if ui.button("Open as a tab").clicked() {
            acts.push(Act::OpenTab(id));
            ui.close();
        }
        if !cx.in_focus && ui.button("Focus on this").clicked() {
            acts.push(Act::Focus(id));
            ui.close();
        }
        if node.kind == Kind::Chat {
            ui.separator();
            ui.label(RichText::new("AI").size(11.5).color(pal.faint));
            ui.menu_button(crate::providers::def(&node.provider).name, |ui| {
                for p in crate::providers::PROVIDERS {
                    if ui.selectable_label(node.provider == p.id, p.name).clicked() {
                        acts.push(Act::SetProvider(id, p.id.to_string()));
                        ui.close();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Model").size(11.5).color(pal.faint));
                let r = ui.add(TextEdit::singleline(&mut node.model).desired_width(120.0).hint_text("its default"));
                if r.changed() {
                    acts.push(Act::Changed);
                }
            });
            // What this chat does when it's connected to others (its part of the shared chat).
            ui.horizontal(|ui| {
                ui.label(RichText::new("Role").size(11.5).color(pal.faint));
                let r = ui.add(TextEdit::singleline(&mut node.role).desired_width(120.0).hint_text("e.g. reviewer"));
                if r.changed() {
                    acts.push(Act::Changed);
                }
            });
            // Computer use: Claude only (it is given the tools through MCP; the other AIs can't be).
            let claude = crate::providers::def(&node.provider).engine == crate::providers::Engine::Claude;
            let mut cu = node.computer_use && claude;
            let r = ui
                .add_enabled(claude, egui::Checkbox::new(&mut cu, "Computer use"))
                .on_hover_text("Let this agent see your screen and use your mouse and keyboard. A glowing border shows while it works; Esc stops it.")
                .on_disabled_hover_text("Claude only");
            if r.changed() {
                acts.push(Act::SetComputerUse(id, cu));
            }
            if !node.messages.is_empty() && ui.button("Branch this chat").on_hover_text("A new chat that starts from this conversation").clicked() {
                acts.push(Act::Branch(id));
                ui.close();
            }
            ui.menu_button("Send later", |ui| {
                ui.label(RichText::new("Sends what's in the box").size(11.0).color(pal.faint));
                for (label, mins) in [("In 1 minute", 1u32), ("In 5 minutes", 5), ("In 15 minutes", 15), ("In 1 hour", 60), ("In 3 hours", 180)] {
                    if ui.add_enabled(!node.draft.trim().is_empty(), egui::Button::new(label)).clicked() {
                        acts.push(Act::SendLater(id, mins));
                        ui.close();
                    }
                }
            });
            if cx.linked && ui.button("Disconnect from other chats").clicked() {
                acts.push(Act::Disconnect(id));
                ui.close();
            }
        }
        if node.kind == Kind::Terminal {
            ui.separator();
            if ui.button("Clear output").clicked() {
                node.output.clear();
                acts.push(Act::Changed);
                ui.close();
            }
        }
        ui.separator();
        ui.label(RichText::new("Project").size(11.5).color(pal.faint));
        if ui.selectable_label(node.project.is_none(), "Home (no project)").clicked() {
            acts.push(Act::SetProject(id, None));
            ui.close();
        }
        for p in cx.projects {
            if ui.selectable_label(node.project.as_deref() == Some(p.as_str()), p).clicked() {
                acts.push(Act::SetProject(id, Some(p.clone())));
                ui.close();
            }
        }
        if !node.permanent {
            ui.separator();
            if ui.button(RichText::new("Delete").color(pal.danger)).clicked() {
                acts.push(Act::Close(id));
                ui.close();
            }
        }
    });

    // Body.
    let body = Rect::from_min_max(pos2(rect.min.x, header.max.y + 1.0), rect.max);
    match node.kind {
        Kind::Chat => chat_body(ui, node, body, cx, &mut acts),
        Kind::Note => {
            let inner = body.shrink2(vec2(16.0, 12.0));
            let mut nui = ui.new_child(UiBuilder::new().max_rect(inner));
            egui::ScrollArea::vertical().id_salt(("note", id, cx.in_tab)).auto_shrink([false, false]).show(&mut nui, |ui| {
                let te = TextEdit::multiline(&mut node.text)
                    .id(Id::new(("note-text", id)))
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY)
                    .desired_rows(((inner.height() / 18.0) as usize).max(3))
                    .font(FontId::proportional(12.5 * z))
                    .text_color(pal.text)
                    .hint_text("Write something…");
                if ui.add(te).changed() {
                    acts.push(Act::Changed);
                }
            });
        }
        Kind::Terminal => terminal_body(ui, node, body, cx, &mut acts),
        Kind::Web => web_body(ui, node, body, cx, &mut acts),
    }

    // The connection handle: drag from it to another chat so this one's answers go there.
    if node.kind == Kind::Chat && !cx.in_tab {
        let c = pos2(rect.max.x, rect.center().y);
        let hr = Rect::from_center_size(c, vec2(22.0, 22.0));
        let resp = ui.interact(hr, Id::new(("port", id, cx.in_focus)), Sense::drag()).on_hover_text("Drag to another chat to connect them");
        let col = crate::motion::provider_color(&node.provider);
        let show = cx.hovered || cx.linked || resp.hovered() || resp.dragged();
        if show {
            let rr = if resp.hovered() || resp.dragged() { 7.5 } else { 6.0 };
            ui.painter().circle_filled(c, rr, pal.app);
            ui.painter().circle_stroke(c, rr, Stroke::new(2.0, col));
            if cx.linked || resp.hovered() {
                ui.painter().circle_filled(c, rr - 3.0, col);
            }
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if resp.drag_started() {
            acts.push(Act::LinkStart(id));
        }
    }

    // Resize handle.
    if !cx.in_tab && !cx.in_focus {
        let h = Rect::from_min_max(rect.max - vec2(16.0, 16.0), rect.max);
        let resp = ui.interact(h, resize_id, Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
        }
        let c = if resp.hovered() { pal.muted } else { pal.faint.gamma_multiply(0.5) };
        for k in [5.0, 9.0] {
            ui.painter().line_segment([pos2(rect.max.x - 4.0, rect.max.y - k), pos2(rect.max.x - k, rect.max.y - 4.0)], Stroke::new(1.2, c));
        }
        if resp.drag_started() {
            acts.push(Act::MoveStart(id));
        }
        if resp.dragged() {
            let d = resp.drag_delta();
            node.w = (node.w + d.x).max(260.0);
            node.h = (node.h + d.y).max(160.0);
        }
        if resp.drag_stopped() {
            acts.push(Act::MoveEnd(id));
        }
    }
    acts
}

/// A terminal card: its folder, what ran and printed, and a command line (Enter runs it). Not a full
/// console: it runs one command at a time and shows its output.
fn terminal_body(ui: &mut Ui, node: &mut Node, body: Rect, cx: &mut CardCtx, acts: &mut Vec<Act>) {
    let pal = cx.pal;
    let id = node.id;
    let z = node.zoom;
    let mono = FontId::monospace(11.0 * z);
    let inner = body.shrink2(vec2(12.0, 8.0));
    let folder_r = Rect::from_min_size(inner.min, vec2(inner.width(), 22.0));
    let line_r = Rect::from_min_max(pos2(inner.min.x, inner.max.y - 30.0), inner.max);
    let out_r = Rect::from_min_max(pos2(inner.min.x, folder_r.max.y + 4.0), pos2(inner.max.x, line_r.min.y - 6.0));
    let mut fui = ui.new_child(UiBuilder::new().max_rect(folder_r).layout(Layout::left_to_right(Align::Center)));
    fui.label(RichText::new("in").size(10.5).color(pal.faint));
    if fui.add(TextEdit::singleline(&mut node.cwd).desired_width(folder_r.width() - 24.0).font(FontId::monospace(10.5)).hint_text("a folder (your home if empty)")).changed() {
        acts.push(Act::Changed);
    }
    ui.painter().rect_filled(out_r, CornerRadius::same(8), if pal.dark { Color32::from_rgb(0x12, 0x13, 0x15) } else { pal.raised });
    let mut oui = ui.new_child(UiBuilder::new().max_rect(out_r.shrink(8.0)));
    egui::ScrollArea::both().id_salt(("term-out", id, cx.in_tab)).stick_to_bottom(true).auto_shrink([false, false]).show(&mut oui, |ui| {
        let text = if node.output.is_empty() { "Type a command below and press Enter.".to_string() } else { node.output.clone() };
        ui.add(egui::Label::new(RichText::new(text).font(mono.clone()).color(if node.output.is_empty() { pal.faint } else { pal.text })).extend());
    });
    let te_id = Id::new(("draft", id));
    let focused = ui.memory(|m| m.has_focus(te_id));
    if focused && node.state != RunState::Working && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
        acts.push(Act::RunTerm(id));
    }
    ui.painter().rect(line_r, CornerRadius::same(8), pal.raised, Stroke::new(1.0, if focused { pal.accent_text.gamma_multiply(0.6) } else { pal.line }), StrokeKind::Inside);
    let mut lui = ui.new_child(UiBuilder::new().max_rect(line_r.shrink2(vec2(8.0, 5.0))).layout(Layout::left_to_right(Align::Center)));
    lui.label(RichText::new(if node.state == RunState::Working { "…" } else { ">" }).font(mono.clone()).color(pal.accent_text));
    lui.add(TextEdit::singleline(&mut node.draft).id(te_id).frame(egui::Frame::NONE).desired_width(f32::INFINITY).font(mono).hint_text("dir, git status, npm run build…"));
}

/// A web card: the address and a way to open it. It doesn't show the page itself:
/// egui can't embed a browser, so this one opens it in yours.
fn web_body(ui: &mut Ui, node: &mut Node, body: Rect, cx: &mut CardCtx, acts: &mut Vec<Act>) {
    let pal = cx.pal;
    let z = node.zoom;
    let inner = body.shrink2(vec2(16.0, 12.0));
    let mut wui = ui.new_child(UiBuilder::new().max_rect(inner));
    wui.spacing_mut().item_spacing.y = 10.0;
    if wui.add(TextEdit::singleline(&mut node.url).desired_width(f32::INFINITY).font(FontId::proportional(12.0 * z)).hint_text("https://…")).changed() {
        acts.push(Act::Changed);
    }
    let host = node.url.trim().trim_start_matches("https://").trim_start_matches("http://").split('/').next().unwrap_or("").to_string();
    wui.add_space(6.0);
    wui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
        icons::draw(ui.painter(), Icon::Globe, r.center(), 34.0, pal.muted);
        ui.label(RichText::new(if host.is_empty() { "No address yet" } else { &host }).size(16.0 * z).strong().color(pal.text));
        let ok = node.url.trim().starts_with("http://") || node.url.trim().starts_with("https://");
        if ui.add_enabled(ok, egui::Button::new(RichText::new("Open in your browser").color(pal.on_accent)).fill(pal.accent)).clicked() {
            acts.push(Act::OpenUrl(node.id));
        }
    });
}

/// A speaker's colour from the name a relayed message carries ("Codex", "Claude"...): the AI's colour
/// when the name starts with one, else a soft grey.
/// A chat's own colour: the one picked in the agent editor, else its AI's. Every avatar of the chat (card,
/// sidebar, Agents view) is the Drift ball in this colour, so the same chat looks the same everywhere.
pub fn agent_color(n: &Node) -> Color32 {
    n.color.map(|c| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)).unwrap_or_else(|| crate::motion::provider_color(&n.provider))
}

/// A chat's model colour: the colour of the AI it talks to (Claude orange, Codex, Gemini...). Agents' message
/// boxes are tinted with it, so who wrote what reads at a glance.
pub fn model_color(n: &Node) -> Color32 {
    crate::motion::provider_color(&n.provider)
}

/// An agent's message box: a soft bubble on the left, tinted with its model colour. Its top-left corner is
/// tight, pointing at the avatar beside it.
pub fn agent_bubble(ui: &mut Ui, pal: &Palette, tint: Color32, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(tint.gamma_multiply(if pal.dark { 0.16 } else { 0.10 }))
        .stroke(Stroke::new(1.0, tint.gamma_multiply(0.38)))
        .corner_radius(CornerRadius { nw: 4, ne: 16, sw: 16, se: 16 })
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, add);
}

/// A message sent to this chat: a soft accent bubble on the right. A message another agent sent (`via`, its
/// name and model colour) has its own box: tinted with the sender's model colour, with a small "via Name" line
/// above it, as OpenBot shows a teammate's message.
pub fn sent_bubble(ui: &mut Ui, pal: &Palette, text: &str, size: f32, maxw: f32, via: Option<(&str, Color32)>) {
    let tint = via.map(|(_, c)| c).unwrap_or(pal.accent);
    let (fill, edge, corner) = if via.is_some() {
        (tint.gamma_multiply(if pal.dark { 0.20 } else { 0.12 }), tint.gamma_multiply(0.45), CornerRadius { nw: 16, ne: 4, sw: 16, se: 16 })
    } else {
        (tint.gamma_multiply(if pal.dark { 0.26 } else { 0.13 }), tint.gamma_multiply(0.30), CornerRadius::same(16))
    };
    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
        ui.vertical(|ui| {
            ui.with_layout(Layout::top_down(Align::Max), |ui| {
                // The "via" line sits just above its bubble, whatever spacing the list around it uses.
                ui.spacing_mut().item_spacing.y = 3.0;
                if let Some((who, col)) = via {
                    let mut job = egui::text::LayoutJob::default();
                    let fmt = |font: FontId, color: Color32| egui::TextFormat { font_id: font, color, ..Default::default() };
                    job.append("via ", 0.0, fmt(FontId::proportional(size * 0.85), pal.faint));
                    job.append(who, 0.0, fmt(kit::semi(size * 0.85), col));
                    ui.label(job);
                }
                egui::Frame::new()
                    .fill(fill)
                    .stroke(Stroke::new(1.0, edge))
                    .corner_radius(corner)
                    .inner_margin(Margin::symmetric(14, 9))
                    .show(ui, |ui| {
                        ui.set_max_width(maxw);
                        rich_text(ui, text, size, pal.text, pal);
                    });
            });
        });
    });
}

pub fn node_color_for(name: &str) -> Color32 {
    let lower = name.to_lowercase();
    for p in crate::providers::PROVIDERS {
        if lower.starts_with(&p.name.to_lowercase()) {
            return crate::motion::provider_color(p.id);
        }
    }
    Color32::from_rgb(0xa4, 0xa6, 0xaa)
}

fn drag_acts(resp: &egui::Response, node: &mut Node, acts: &mut Vec<Act>) {
    if resp.drag_started() {
        acts.push(Act::MoveStart(node.id));
    }
    if resp.dragged() {
        let d = resp.drag_delta();
        node.x += d.x;
        node.y += d.y;
    }
    if resp.drag_stopped() {
        acts.push(Act::MoveEnd(node.id));
    }
}

/// `a` moved `t` of the way to `b`, opaque (for tints of the palette's own colours).
fn mix_c(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// The card's fill. A Solid card on the default dark theme was the canvas colour, so it couldn't be told
/// apart from the canvas: it lifts a step toward the text colour instead. Glass and Outline keep theirs.
fn card_fill(pal: &Palette, in_tab: bool) -> Color32 {
    if in_tab {
        return pal.app;
    }
    if pal.card == pal.app && !is_outline(pal) {
        if pal.dark {
            mix_c(pal.app, pal.text, 0.075)
        } else {
            pal.raised
        }
    } else {
        pal.card
    }
}

/// Outline cards (theme.rs's Outline style): the canvas colour inside a stronger outline, no shadow. On the
/// dark theme the canvas and the app colour are the same, so the outline colour is what tells them apart.
fn is_outline(pal: &Palette) -> bool {
    pal.card == pal.canvas && pal.card_line != pal.line
}

/// A card header's icon button: a round soft fill on hover.
/// A tiny monitor (screen and stand), drawn by hand: the "computer use is on" mark in a chat's header.
fn paint_monitor(p: &egui::Painter, r: Rect, col: Color32) {
    let c = r.center();
    let w = r.width().min(r.height() * 1.25);
    let screen = Rect::from_center_size(c - vec2(0.0, r.height() * 0.08), vec2(w * 0.9, r.height() * 0.66));
    p.rect(screen, CornerRadius::same(2), col.gamma_multiply(0.22), Stroke::new(1.4, col), StrokeKind::Inside);
    let foot_y = screen.bottom() + r.height() * 0.2;
    p.line_segment([pos2(c.x, screen.bottom()), pos2(c.x, foot_y)], Stroke::new(1.4, col));
    p.line_segment([pos2(c.x - w * 0.22, foot_y), pos2(c.x + w * 0.22, foot_y)], Stroke::new(1.4, col));
}

fn header_btn(ui: &mut Ui, icon: Icon, size: f32, col: Color32, hover: Color32, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    if resp.hovered() {
        ui.painter().circle_filled(rect.center(), size * 0.5, hover);
    }
    icons::draw(ui.painter(), icon, rect.center(), size * 0.58, col);
    resp
}

/// A message's text: paragraphs as they are, and ``` fenced blocks as monospace on a tinted rounded panel.
pub fn rich_text(ui: &mut Ui, text: &str, size: f32, color: Color32, pal: &Palette) {
    let mut plain: Vec<&str> = vec![];
    let mut code: Option<Vec<&str>> = None;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            match code.take() {
                Some(lines) => code_panel(ui, &lines, size, pal),
                None => {
                    flush_plain(ui, &mut plain, size, color);
                    code = Some(vec![]);
                }
            }
        } else if let Some(lines) = code.as_mut() {
            lines.push(line);
        } else {
            plain.push(line);
        }
    }
    // A fence that never closes still shows its code.
    if let Some(lines) = code {
        code_panel(ui, &lines, size, pal);
    }
    flush_plain(ui, &mut plain, size, color);
}

fn flush_plain(ui: &mut Ui, plain: &mut Vec<&str>, size: f32, color: Color32) {
    let t = plain.join("\n").trim().to_string();
    plain.clear();
    if !t.is_empty() {
        ui.add(egui::Label::new(markdown_job(&t, size, color)).wrap());
    }
}

/// A one-line preview of a message with its markdown marks taken out (bold, italic and code).
pub fn preview_text(s: &str) -> String {
    s.replace("**", "").replace('*', "").replace('`', "")
}

/// Basic inline markdown for a plain paragraph: **bold**, *italic*, `code`, and "- " or "* " bullet lines.
/// Anything else shows as written. Unclosed markers are left as the text they are.
pub fn markdown_job(text: &str, size: f32, color: Color32) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};
    let mut job = LayoutJob::default();
    let push = |job: &mut LayoutJob, buf: &mut String, bold: bool, italic: bool, code: bool| {
        if buf.is_empty() {
            return;
        }
        let font = if code {
            FontId::monospace(size * 0.92)
        } else if bold {
            kit::semi(size)
        } else {
            FontId::proportional(size)
        };
        job.append(buf, 0.0, TextFormat { font_id: font, color, italics: italic && !code, ..Default::default() });
        buf.clear();
    };
    for (n, line) in text.lines().enumerate() {
        // A marker that never closes ends with its line: each line starts unstyled.
        let (mut bold, mut italic, mut code) = (false, false, false);
        if n > 0 {
            job.append("\n", 0.0, TextFormat { font_id: FontId::proportional(size), color, ..Default::default() });
        }
        let trimmed = line.trim_start();
        let body = match trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            Some(rest) => {
                job.append("•  ", 0.0, TextFormat { font_id: FontId::proportional(size), color, ..Default::default() });
                rest
            }
            None => line,
        };
        let chars: Vec<char> = body.chars().collect();
        let mut buf = String::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            let next = chars.get(i + 1).copied();
            if c == '`' {
                push(&mut job, &mut buf, bold, italic, code);
                code = !code;
                i += 1;
            } else if code {
                buf.push(c);
                i += 1;
            } else if c == '*' && next == Some('*') {
                push(&mut job, &mut buf, bold, italic, code);
                bold = !bold;
                i += 2;
            } else if c == '*' && (italic || next.is_some_and(|n| n != ' ')) {
                push(&mut job, &mut buf, bold, italic, code);
                italic = !italic;
                i += 1;
            } else {
                buf.push(c);
                i += 1;
            }
        }
        push(&mut job, &mut buf, bold, italic, code);
    }
    job
}

fn code_panel(ui: &mut Ui, lines: &[&str], size: f32, pal: &Palette) {
    let fill = if pal.dark { mix_c(pal.app, Color32::BLACK, 0.35) } else { mix_c(pal.app, pal.text, 0.05) };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, pal.line_soft))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(lines.join("\n")).font(FontId::monospace(size * 0.92)).color(pal.text)).wrap());
        });
    ui.add_space(2.0);
}

/// An assistant's message: a small avatar on the left and its message box beside it (see agent_bubble).
fn assistant_row(ui: &mut Ui, pal: &Palette, kind: AvatarKind, t: f64, text_w: f32, add: impl FnOnce(&mut Ui)) {
    const D: f32 = 24.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (ar, _) = ui.allocate_exact_size(vec2(D, D), Sense::hover());
        kit::paint_avatar(ui.painter(), pal, ar.center(), D, kind, t);
        ui.vertical(|ui| {
            ui.set_max_width((text_w - D - 8.0).max(60.0));
            add(ui);
        });
    });
}

/// The actions the composer's + offers: branch the chat, or send what is typed later.
fn composer_menu(ui: &mut Ui, node: &Node, id: u64, acts: &mut Vec<Act>) {
    ui.set_min_width(190.0);
    let has_text = !node.draft.trim().is_empty();
    if ui.add_enabled(!node.messages.is_empty(), egui::Button::new("Branch this chat")).on_hover_text("A new chat that starts from this conversation").clicked() {
        acts.push(Act::Branch(id));
        ui.close();
    }
    ui.menu_button("Send later", |ui| {
        ui.label(RichText::new(if has_text { "Sends what's in the box" } else { "Type a message first" }).size(11.0));
        for (label, mins) in [("In 1 minute", 1u32), ("In 5 minutes", 5), ("In 15 minutes", 15), ("In 1 hour", 60), ("In 3 hours", 180)] {
            if ui.add_enabled(has_text, egui::Button::new(label)).clicked() {
                acts.push(Act::SendLater(id, mins));
                ui.close();
            }
        }
    });
}

fn chat_body(ui: &mut Ui, node: &mut Node, body: Rect, cx: &mut CardCtx, acts: &mut Vec<Act>) {
    let pal = cx.pal;
    let id = node.id;
    let z = node.zoom * cx.text_scale;
    let bz = crate::model::bars_zoom(node.zoom);
    let mtime = if cx.mascot_moves { cx.time } else { 0.0 };

    // The composer first: a pill that grows with what is typed (up to six lines), so the list above it knows its room.
    let (margin, gap) = (12.0, 8.0);
    let btn = 30.0 * bz;
    let pad_x = 9.0;
    let text_w = (body.width() - margin * 2.0 - pad_x * 2.0 - btn * 2.0 - 16.0).max(40.0);
    let font = FontId::proportional(12.5 * bz);
    let one_line = ui.painter().layout("A".into(), font.clone(), pal.text, text_w).size().y;
    let sample = if node.draft.is_empty() {
        "A".to_string()
    } else if node.draft.ends_with('\n') {
        format!("{}A", node.draft)
    } else {
        node.draft.clone()
    };
    let text_h = ui.painter().layout(sample, font.clone(), pal.text, text_w).size().y.clamp(one_line, one_line * 6.0);
    let pill_h = (text_h + 22.0).max(btn + 14.0);
    let composer_full = pill_h + gap + margin;
    // The agent asking before it acts: its question and choices sit over the pill.
    let ask_h = if node.permission.is_some() { 78.0 * bz } else { 0.0 };
    if let Some((title, options)) = node.permission.clone() {
        let r = Rect::from_min_max(pos2(body.min.x + 12.0, body.max.y - composer_full - ask_h + 4.0), pos2(body.max.x - 12.0, body.max.y - composer_full + 2.0));
        ui.painter().rect(r, CornerRadius::same(12), pal.accent.gamma_multiply(0.12), Stroke::new(1.0, pal.accent_text.gamma_multiply(0.5)), StrokeKind::Inside);
        let mut pui = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(10.0, 6.0))));
        pui.add(egui::Label::new(RichText::new(format!("Allow? {title}")).size(11.5 * bz).color(pal.text)).truncate());
        pui.horizontal_wrapped(|ui| {
            for (oid, label) in &options {
                let allow = !label.to_lowercase().contains("reject") && !label.to_lowercase().contains("deny");
                let b = if allow { egui::Button::new(RichText::new(label).size(11.0 * bz).color(pal.on_accent)).fill(pal.accent) } else { egui::Button::new(RichText::new(label).size(11.0 * bz)) };
                if ui.add(b).clicked() {
                    acts.push(Act::Permission(id, Some(oid.clone())));
                }
            }
            if ui.add(egui::Button::new(RichText::new("Deny").size(11.0 * bz))).clicked() {
                acts.push(Act::Permission(id, None));
            }
        });
    }
    let list_bottom = composer_full + ask_h;
    let list = Rect::from_min_max(body.min + vec2(18.0, 10.0), pos2(body.max.x - 12.0, body.max.y - list_bottom));
    let main_mascot = id == MAIN_ID && cx.mascot_on;
    let mood = if node.permission.is_some() {
        crate::motion::Mood::Waiting
    } else if node.state == RunState::Working {
        crate::motion::Mood::Working
    } else {
        crate::motion::Mood::Idle
    };
    let (style, provider_col) = (cx.mascot_style, agent_color(node));
    let tint = model_color(node);
    fn avatar<'a>(_title: &'a str, main_mascot: bool, style: crate::model::MascotStyle, mood: crate::motion::Mood, col: Color32) -> AvatarKind<'a> {
        if main_mascot {
            AvatarKind::Mascot(style, mood)
        } else {
            AvatarKind::Tinted(col)
        }
    }
    let mut lui = ui.new_child(UiBuilder::new().max_rect(list));
    egui::ScrollArea::vertical()
        .id_salt(("chat", id, cx.in_tab))
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(&mut lui, |ui| {
            let col_w = list.width() - 10.0;
            ui.set_width(col_w);
            ui.spacing_mut().item_spacing.y = 14.0;
            ui.add_space(4.0);
            if node.messages.is_empty() && node.state != RunState::Working {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    let (ar, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                    kit::paint_avatar(ui.painter(), &pal, ar.center(), 44.0, avatar(&node.title, main_mascot, style, mood, provider_col), mtime);
                    ui.add_space(4.0);
                    ui.label(RichText::new("A new chat").font(kit::semi(15.0)).color(pal.text));
                    ui.label(RichText::new("It has its own folder and remembers this conversation.").size(12.5).color(pal.faint));
                });
            }
            let maxw = col_w * 0.82;
            // The newest message comes in: a fade and a short rise (the slow duration, an ease-out curve).
            let count = node.messages.len();
            let seen_key = Id::new(("msg-seen", id, cx.in_tab));
            let (seen, at) = match ui.data(|d| d.get_temp::<(usize, f64)>(seen_key)) {
                Some(v) => v,
                None => {
                    ui.data_mut(|d| d.insert_temp(seen_key, (count, 0.0)));
                    (count, 0.0)
                }
            };
            let new_message = seen != count && count > seen;
            let at = if seen != count {
                ui.data_mut(|d| d.insert_temp(seen_key, (count, cx.time)));
                if count > seen {
                    cx.time
                } else {
                    0.0
                }
            } else {
                at
            };
            let fade = crate::motion::progress(cx.time, at, crate::motion::SLOW, cx.menus_motion);
            if fade < 1.0 {
                ui.ctx().request_repaint();
            }
            for (mi, m) in node.messages.iter().enumerate() {
                let anim = mi + 1 == count && fade < 1.0;
                if anim {
                    ui.add_space((1.0 - crate::motion::power3_out(fade)) * 14.0);
                }
                ui.scope(|ui| {
                    if anim {
                        ui.set_opacity(crate::motion::power2_out(fade));
                    }
                    match m.role {
                        Role::User => {
                            // A message to this chat: a bubble on the right. One another agent sent says "via Name".
                            let via = m.from.as_deref().filter(|f| *f != crate::talk::YOU).map(|from| {
                                let col = cx.mate_colors.iter().find(|(name, _)| name == from).map(|(_, c)| *c).unwrap_or_else(|| node_color_for(from));
                                (from, col)
                            });
                            sent_bubble(ui, &pal, &m.text, 12.0 * z, maxw, via);
                        }
                        Role::Assistant => {
                            assistant_row(ui, &pal, avatar(&node.title, main_mascot, style, mood, provider_col), mtime, col_w, |ui| {
                                agent_bubble(ui, &pal, tint, |ui| rich_text(ui, &m.text, 12.0 * z, pal.text, &pal));
                            });
                        }
                        Role::Notice => {
                            // A small grey note, centred.
                            ui.vertical_centered(|ui| {
                                ui.add(egui::Label::new(RichText::new(&m.text).size(10.8 * z).color(pal.faint)).wrap());
                            });
                        }
                    }
                });
            }
            if let Some(secs) = cx.scheduled_in {
                let when = if secs < 60.0 { format!("{} s", secs.max(0.0).round()) } else { format!("{} min", (secs / 60.0).ceil()) };
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(format!("A message will send in {when}.")).size(10.8 * z).color(pal.accent_text));
                });
            }
            if node.state == RunState::Working {
                assistant_row(ui, &pal, avatar(&node.title, main_mascot, style, mood, provider_col), mtime, col_w, |ui| agent_bubble(ui, &pal, tint, |ui| {
                    if !node.stream.trim().is_empty() {
                        // The words as they arrive, and a soft caret where the next ones land.
                        let wrap = (col_w - 24.0 - 8.0 - 12.0 - 26.0).max(60.0);
                        let galley = ui.painter().layout(node.stream.trim().to_string(), FontId::proportional(12.0 * z), pal.text, wrap);
                        let (rr, _) = ui.allocate_exact_size(galley.size() + vec2(10.0, 0.0), Sense::hover());
                        ui.painter().galley(rr.min, galley.clone(), pal.text);
                        if let Some(last) = galley.rows.last() {
                            let lr = last.rect();
                            let pulse = if cx.pulses { 0.55 + 0.45 * (cx.time * 5.0).sin() as f32 } else { 1.0 };
                            let h = (lr.height() * 0.78).max(8.0);
                            let caret = Rect::from_min_size(pos2(rr.min.x + lr.max.x + 3.0, rr.min.y + lr.center().y - h / 2.0), vec2(2.5, h));
                            ui.painter().rect_filled(caret, CornerRadius::same(2), pal.accent_text.gamma_multiply(pulse));
                        }
                    } else {
                        // Before the first word: three dots that rise and fall in turn.
                        let (rr, _) = ui.allocate_exact_size(vec2(38.0, 20.0), Sense::hover());
                        for k in 0..3 {
                            let ph = (cx.time * 6.0 - k as f64 * 0.9).sin() as f32 * 0.5 + 0.5;
                            ui.painter().circle_filled(pos2(rr.min.x + 7.0 + k as f32 * 11.0, rr.center().y - 3.0 * ph), 2.6, pal.muted.gamma_multiply(0.45 + 0.55 * ph));
                        }
                    }
                }));
            }
            ui.add_space(6.0);
            if new_message {
                // A new message glides the list to the end (eased, not a jump).
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            }
        });

    // The composer pill: + on the left, the text, a round send button on the right.
    let boxr = Rect::from_min_max(pos2(body.min.x + margin, body.max.y - margin - pill_h), pos2(body.max.x - margin, body.max.y - margin));
    let te_id = Id::new(("draft", id));
    let focused = ui.memory(|m| m.has_focus(te_id));
    let focus_k = crate::theme::kit::anim(ui.ctx(), Id::unique(("composer-focus", id, cx.in_tab)), focused, 0.15);
    let fill = if pal.dark { mix_c(card_fill(&pal, cx.in_tab), pal.text, 0.055) } else { pal.field };
    kit::paint_composer(ui.painter(), &pal, boxr, fill, focus_k);
    if focused && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
        acts.push(Act::Send(id));
    }
    let cy = boxr.max.y - 7.0 - btn / 2.0;
    let plus_r = Rect::from_center_size(pos2(boxr.min.x + pad_x + btn / 2.0, cy), vec2(btn, btn));
    let send_r = Rect::from_center_size(pos2(boxr.max.x - pad_x - btn / 2.0, cy), vec2(btn, btn));
    let text_r = Rect::from_min_max(pos2(plus_r.max.x + 8.0, boxr.min.y + ((pill_h - text_h) / 2.0).max(8.0)), pos2(send_r.min.x - 8.0, boxr.max.y - 6.0));
    let mut pui = ui.new_child(UiBuilder::new().max_rect(plus_r));
    let plus = kit::round_button(&mut pui, &pal, ("plus", id, cx.in_tab), Icon::Plus, btn, kit::Round::Quiet, true, "More");
    egui::Popup::menu(&plus).show(|ui| composer_menu(ui, node, id, acts));
    let mut tui = ui.new_child(UiBuilder::new().max_rect(text_r));
    let hint = if id == MAIN_ID { "Ask anything…" } else { "Message this chat…" };
    let te = TextEdit::multiline(&mut node.draft)
        .id(te_id)
        .frame(egui::Frame::NONE)
        .desired_width(text_r.width())
        .desired_rows(1)
        .font(font)
        .hint_text(RichText::new(hint).color(pal.faint));
    egui::ScrollArea::vertical().id_salt(("draft-scroll", id, cx.in_tab)).max_height(text_h).show(&mut tui, |ui| {
        ui.add(te);
    });
    let can_send = !node.draft.trim().is_empty() && node.state != RunState::Working;
    let mut sui = ui.new_child(UiBuilder::new().max_rect(send_r));
    if kit::round_button(&mut sui, &pal, ("send", id, cx.in_tab), Icon::Send, btn, kit::Round::Accent, can_send, "").clicked() && can_send {
        acts.push(Act::Send(id));
    }
}

/// `c` with its alpha set to `a` (0..1).
fn with_a(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// What a card's header strip is painted over (for the cut-out ring round a status dot).
fn header_bg(pal: &Palette) -> Color32 {
    mix_c(card_fill(pal, false), pal.text, if pal.dark { 0.02 } else { 0.025 })
}

#[cfg(test)]
mod tests {
    use super::markdown_job;
    use egui::Color32;

    #[test]
    fn markdown_closes_italic_before_a_space() {
        // "*sweet* tropical" must show no stray asterisks.
        let job = markdown_job("a *sweet* fruit and **bold** and `code`", 14.0, Color32::WHITE);
        assert_eq!(job.text, "a sweet fruit and bold and code");
        let job = markdown_job("2 * 3 = 6", 14.0, Color32::WHITE);
        assert_eq!(job.text, "2 * 3 = 6");
    }
}
