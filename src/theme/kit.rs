// Drift's widget kit: the text styles and controls the chrome is built from (segmented buttons, switches,
// sliders, buttons, key chips, setting rows, the animated modal). Everything reads the Palette, so it
// follows every skin in light and dark, and every animation is skipped when Motion is "Reduced".
use super::{mix, radius, space, ty, with_alpha, Palette};
use crate::icons::{self, Icon};
use egui::emath::TSTransform;
use egui::{
    pos2, vec2, Align, Align2, Area, Color32, Context, CornerRadius, FontFamily, FontId, Frame, Id, Layout, Margin, Order, Painter,
    Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, Ordering};

// ---------- motion

static MOTION: AtomicBool = AtomicBool::new(true);

/// Set once per frame from the Motion setting (`look.moves(look.motion_menus)`).
pub fn set_motion(on: bool) {
    MOTION.store(on, Ordering::Relaxed);
}

pub fn motion() -> bool {
    MOTION.load(Ordering::Relaxed)
}

/// An animation's length in seconds: 0 (instant) when motion is off.
pub fn dur(secs: f32) -> f32 {
    if motion() {
        secs
    } else {
        0.0
    }
}

/// 0..1 that eases toward `on` over `secs`.
pub fn anim(ctx: &Context, id: Id, on: bool, secs: f32) -> f32 {
    ctx.animate_bool_with_time(id, on, dur(secs))
}

// ---------- type

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, semibold())
}

pub fn title(pal: &Palette, s: impl Into<String>) -> RichText {
    RichText::new(s).font(semi(ty::TITLE)).color(pal.text)
}

pub fn heading(pal: &Palette, s: impl Into<String>) -> RichText {
    RichText::new(s).font(semi(ty::HEADING)).color(pal.text)
}

pub fn body(pal: &Palette, s: impl Into<String>) -> RichText {
    RichText::new(s).font(font(ty::BODY)).color(pal.text)
}

pub fn small(pal: &Palette, s: impl Into<String>) -> RichText {
    RichText::new(s).font(font(ty::SMALL)).color(pal.muted)
}

pub fn caption(pal: &Palette, s: impl Into<String>) -> RichText {
    RichText::new(s).font(font(ty::CAPTION)).color(pal.faint)
}

pub fn text_width(p: &Painter, s: &str, f: FontId) -> f32 {
    p.layout_no_wrap(s.to_string(), f, Color32::WHITE).size().x
}

// ---------- colour

fn lin(v: u8) -> f32 {
    let s = v as f32 / 255.0;
    if s <= 0.03928 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG relative luminance of an (opaque) colour.
pub fn luminance(c: Color32) -> f32 {
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// WCAG contrast ratio, 1 (none) to 21 (black on white).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// Text on a fill: the look's own colour when it reads (4:1), else white or near-black, whichever reads better.
pub fn on_color(bg: Color32, preferred: Color32) -> Color32 {
    if contrast(preferred, bg) >= 4.0 {
        return preferred;
    }
    let dark = Color32::from_rgb(0x10, 0x11, 0x14);
    if contrast(Color32::WHITE, bg) >= contrast(dark, bg) {
        Color32::WHITE
    } else {
        dark
    }
}

/// The lifted surface a selected segment or a raised chip sits on.
fn lifted(pal: &Palette) -> Color32 {
    if pal.dark {
        mix(pal.raised, pal.text, 0.13)
    } else {
        pal.raised
    }
}

fn pointer(r: Response) -> Response {
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn focus_ring(p: &Painter, pal: &Palette, rect: Rect, rounding: f32) {
    p.rect_stroke(rect.expand(2.0), rounding + 2.0, Stroke::new(2.0, pal.ring), StrokeKind::Outside);
}

// ---------- key chips

/// Paint key chips right-aligned at `right`, vertically centred on `cy`; returns the left edge used.
pub fn paint_kbds(p: &Painter, pal: &Palette, right: f32, cy: f32, keys: &[&str]) -> f32 {
    let mut x = right;
    for key in keys.iter().rev() {
        let g = p.layout_no_wrap(key.to_string(), semi(10.5), pal.muted);
        let w = (g.size().x + 10.0).max(19.0);
        let r = Rect::from_min_size(pos2(x - w, cy - 9.0), vec2(w, 18.0));
        p.rect(r, 5.0, with_alpha(pal.text, if pal.dark { 0.07 } else { 0.05 }), Stroke::new(1.0, pal.line), StrokeKind::Inside);
        p.galley(r.center() - g.size() / 2.0, g, pal.muted);
        x -= w + 4.0;
    }
    x + 4.0
}

/// How wide `paint_kbds` would be.
pub fn kbds_width(p: &Painter, keys: &[&str]) -> f32 {
    keys.iter().map(|k| (text_width(p, k, semi(10.5)) + 10.0).max(19.0) + 4.0).sum::<f32>() - 4.0
}

/// "Ctrl+Shift+N" -> ["Ctrl", "Shift", "N"] ("Ctrl+," -> ["Ctrl", ","]).
pub fn split_keys(s: &str) -> Vec<&str> {
    s.split('+').map(|k| k.trim()).filter(|k| !k.is_empty()).collect()
}

/// An inline row of key chips.
pub fn kbds(ui: &mut Ui, pal: &Palette, keys: &[&str]) {
    let w = kbds_width(ui.painter(), keys);
    let (r, _) = ui.allocate_exact_size(vec2(w, 18.0), Sense::hover());
    paint_kbds(ui.painter(), pal, r.max.x, r.center().y, keys);
}

// ---------- controls

/// A segmented control with a sliding highlight. Returns true when the value changed.
pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, pal: &Palette, salt: impl std::hash::Hash + std::fmt::Debug, value: &mut T, opts: &[(T, &str)]) -> bool {
    let id = ui.scope_id().with(("segmented", salt));
    let (h, pad) = (28.0, 3.0);
    let f = font(ty::SMALL + 0.5);
    let widths: Vec<f32> = opts.iter().map(|(_, l)| (text_width(ui.painter(), l, f.clone()) + 26.0).max(54.0)).collect();
    let total = widths.iter().sum::<f32>() + pad * 2.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, h), Sense::hover());
    let p = ui.painter().clone();
    p.rect(rect, radius::of(radius::MD - 1.0), pal.field, Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
    let mut xs = Vec::with_capacity(opts.len());
    let mut x = rect.min.x + pad;
    for w in &widths {
        xs.push(x);
        x += w;
    }
    if let Some(i) = opts.iter().position(|(v, _)| v == value) {
        // The highlight glides on a critically damped spring (no wobble, quick to settle).
        let k = 700.0;
        let (m, d) = (motion(), crate::motion::critical_damping(k));
        let ax = crate::motion::spring(ui.ctx(), id.with("x"), xs[i], k, d, m);
        let aw = crate::motion::spring(ui.ctx(), id.with("w"), widths[i], k, d, m);
        let pill = Rect::from_min_size(pos2(ax, rect.min.y + pad), vec2(aw.max(8.0), h - pad * 2.0));
        let pr = radius::of(radius::SM);
        if !pal.dark {
            p.add(pal.shadow(1).as_shape(pill, pr));
        }
        p.rect(pill, pr, lifted(pal), Stroke::new(1.0, if pal.dark { with_alpha(pal.text, 0.06) } else { pal.line }), StrokeKind::Inside);
    }
    let mut changed = false;
    for (i, (v, label)) in opts.iter().enumerate() {
        let r = Rect::from_min_size(pos2(xs[i], rect.min.y + pad), vec2(widths[i], h - pad * 2.0));
        let resp = pointer(ui.interact(r, id.with(i), Sense::click()));
        let on = v == value;
        let hov = anim(ui.ctx(), id.with(("h", i)), resp.hovered(), 0.12);
        let col = mix(pal.muted, pal.text, if on { 1.0 } else { hov });
        p.text(r.center(), Align2::CENTER_CENTER, label, f.clone(), col);
        if resp.has_focus() {
            focus_ring(&p, pal, r, radius::SM);
        }
        if resp.clicked() && !on {
            *value = *v;
            changed = true;
        }
    }
    changed
}

/// A switch.
pub fn toggle(ui: &mut Ui, pal: &Palette, salt: impl std::hash::Hash + std::fmt::Debug, on: &mut bool) -> bool {
    let id = ui.scope_id().with(("toggle", salt));
    let (rect, _) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::hover());
    let resp = pointer(ui.interact(rect, id, Sense::click()));
    let k = anim(ui.ctx(), id.with("k"), *on, 0.16);
    let hov = anim(ui.ctx(), id.with("h"), resp.hovered(), 0.12);
    let p = ui.painter();
    let off = mix(pal.track, with_alpha(pal.text, if pal.dark { 0.22 } else { 0.2 }), hov);
    p.rect_filled(rect, 10.0, mix(off, pal.accent, k));
    let cx = egui::lerp(rect.min.x + 10.0..=rect.max.x - 10.0, k);
    let knob = mix(pal.muted, Color32::WHITE, k);
    p.circle_filled(pos2(cx, rect.center().y + 0.8), 7.6, Color32::from_black_alpha(50));
    p.circle_filled(pos2(cx, rect.center().y), 7.2 + 0.5 * hov, knob);
    if resp.has_focus() {
        focus_ring(p, pal, rect, 10.0);
    }
    if resp.clicked() {
        *on = !*on;
        return true;
    }
    false
}

/// A checkbox with a label.
pub fn checkbox(ui: &mut Ui, pal: &Palette, salt: impl std::hash::Hash + std::fmt::Debug, on: &mut bool, label: &str) -> bool {
    let id = ui.scope_id().with(("checkbox", salt));
    let lw = text_width(ui.painter(), label, font(ty::BODY));
    let (rect, _) = ui.allocate_exact_size(vec2(18.0 + 10.0 + lw, 22.0), Sense::hover());
    let resp = pointer(ui.interact(rect, id, Sense::click()));
    let k = anim(ui.ctx(), id.with("k"), *on, 0.14);
    let hov = anim(ui.ctx(), id.with("h"), resp.hovered(), 0.12);
    let b = Rect::from_center_size(pos2(rect.min.x + 9.0, rect.center().y), vec2(18.0, 18.0));
    let p = ui.painter();
    p.rect_filled(b, 5.0, mix(mix(pal.field, with_alpha(pal.text, 0.12), hov), pal.accent, k));
    p.rect_stroke(b, 5.0, Stroke::new(1.0, mix(pal.line, pal.accent, k)), StrokeKind::Inside);
    if k > 0.02 {
        icons::draw(p, Icon::Check, b.center(), 12.0 * (0.6 + 0.4 * k), on_color(pal.accent, pal.on_accent).gamma_multiply(k));
    }
    p.text(pos2(b.max.x + 10.0, rect.center().y), Align2::LEFT_CENTER, label, font(ty::BODY), pal.text);
    if resp.has_focus() {
        focus_ring(p, pal, b, 5.0);
    }
    if resp.clicked() {
        *on = !*on;
        return true;
    }
    false
}

/// A slider with a visible track, a filled part, a knob and a value readout.
pub fn slider(ui: &mut Ui, pal: &Palette, salt: impl std::hash::Hash + std::fmt::Debug, value: &mut f32, range: RangeInclusive<f32>, step: f32, fmt: &dyn Fn(f32) -> String) -> bool {
    let id = ui.scope_id().with(("slider", salt));
    let (lo, hi) = (*range.start(), *range.end());
    let (track_w, label_w, pad) = (150.0, 46.0, 9.0);
    let (rect, _) = ui.allocate_exact_size(vec2(track_w + 10.0 + label_w, 24.0), Sense::hover());
    let tr = Rect::from_min_size(rect.min, vec2(track_w, 24.0));
    let resp = pointer(ui.interact(tr, id, Sense::click_and_drag()));
    let mut changed = false;
    let snap = |v: f32| {
        let v = if step > 0.0 { lo + ((v - lo) / step).round() * step } else { v };
        v.clamp(lo, hi)
    };
    if let Some(pos) = resp.interact_pointer_pos() {
        if resp.dragged() || resp.drag_started() || resp.clicked() {
            let t = ((pos.x - tr.min.x - pad) / (track_w - pad * 2.0)).clamp(0.0, 1.0);
            let v = snap(lo + t * (hi - lo));
            if (v - *value).abs() > 1e-6 {
                *value = v;
                changed = true;
            }
        }
    }
    if resp.has_focus() {
        let (l, r) = ui.input(|i| (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight)));
        let s = if step > 0.0 { step } else { (hi - lo) / 20.0 };
        if l || r {
            *value = snap(*value + if r { s } else { -s });
            changed = true;
        }
    }
    let frac = if hi > lo { ((*value - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.0 };
    let active = resp.hovered() || resp.dragged();
    let h = anim(ui.ctx(), id.with("h"), active, 0.12);
    let p = ui.painter();
    let y = tr.center().y;
    let (x0, x1) = (tr.min.x + pad, tr.max.x - pad);
    let kx = egui::lerp(x0..=x1, frac);
    p.rect_filled(Rect::from_min_max(pos2(x0 - 2.0, y - 2.0), pos2(x1 + 2.0, y + 2.0)), 2.0, pal.track);
    p.rect_filled(Rect::from_min_max(pos2(x0 - 2.0, y - 2.0), pos2(kx, y + 2.0)), 2.0, pal.accent);
    if h > 0.0 {
        p.circle_filled(pos2(kx, y), 7.0 + 6.0 * h, with_alpha(pal.accent, 0.22 * h));
    }
    p.circle_filled(pos2(kx, y + 1.0), 8.0, Color32::from_black_alpha(if pal.dark { 90 } else { 40 }));
    p.circle_filled(pos2(kx, y), 7.5, if pal.dark { pal.text } else { Color32::WHITE });
    p.circle_stroke(pos2(kx, y), 7.5, Stroke::new(1.0, mix(pal.line, pal.accent, 0.6 * h)));
    p.text(pos2(rect.max.x, rect.center().y), Align2::RIGHT_CENTER, fmt(*value), font(ty::SMALL), pal.muted);
    if resp.has_focus() {
        focus_ring(p, pal, Rect::from_center_size(pos2(kx, y), vec2(15.0, 15.0)), 8.0);
    }
    changed
}

/// A number with minus and plus buttons.
pub fn stepper(ui: &mut Ui, pal: &Palette, salt: impl std::hash::Hash + std::fmt::Debug, v: &mut u32, lo: u32, hi: u32) -> bool {
    let id = ui.scope_id().with(("stepper", salt));
    let (rect, _) = ui.allocate_exact_size(vec2(100.0, 28.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect(rect, 8.0, pal.field, Stroke::new(1.0, pal.line_soft), StrokeKind::Inside);
    let mut changed = false;
    for (i, (icon, d)) in [(Icon::Minus, -1i32), (Icon::Plus, 1)].into_iter().enumerate() {
        let r = if i == 0 { Rect::from_min_size(rect.min, vec2(30.0, 28.0)) } else { Rect::from_min_size(pos2(rect.max.x - 30.0, rect.min.y), vec2(30.0, 28.0)) };
        let resp = pointer(ui.interact(r, id.with(i), Sense::click()));
        let h = anim(ui.ctx(), id.with(("h", i)), resp.hovered(), 0.12);
        if h > 0.0 {
            p.rect_filled(r.shrink(3.0), 6.0, with_alpha(pal.text, 0.08 * h));
        }
        icons::draw(&p, icon, r.center(), 13.0, mix(pal.muted, pal.text, h));
        if resp.clicked() {
            let n = (*v as i32 + d).clamp(lo as i32, hi as i32) as u32;
            if n != *v {
                *v = n;
                changed = true;
            }
        }
    }
    p.text(rect.center(), Align2::CENTER_CENTER, v.to_string(), semi(ty::BODY), pal.text);
    changed
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

pub fn button(ui: &mut Ui, pal: &Palette, label: &str, kind: Btn) -> Response {
    button_sized(ui, pal, label, kind, 0.0)
}

/// A button 32 high: filled accent, outlined, quiet, or danger. Hover and press ease in; keyboard focus shows a ring.
pub fn button_sized(ui: &mut Ui, pal: &Palette, label: &str, kind: Btn, min_w: f32) -> Response {
    // The Ui's own auto id counts every widget added before this one, so two buttons with the same label
    // (the Run now of each workflow row, every Save/Cancel) never share an id, wherever they sit.
    let id = ui.auto_id_with(("button", label));
    let f = semi(13.0);
    let w = (text_width(ui.painter(), label, f.clone()) + 30.0).max(min_w);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 32.0), Sense::hover());
    let resp = pointer(ui.interact(rect, id, Sense::click()));
    let h = crate::motion::hover(ui.ctx(), id.with("h"), resp.hovered(), motion());
    let down = crate::motion::press(ui.ctx(), id.with("d"), resp.is_pointer_button_down_on(), motion());
    let p = ui.painter();
    // A press dips the button to 96% on a stiff spring and lets it back without wobble.
    let r = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.04 * down));
    let (fill, stroke, text) = match kind {
        Btn::Primary => {
            let base = mix(mix(pal.accent, Color32::WHITE, 0.14 * h), Color32::BLACK, 0.16 * down);
            (base, Stroke::new(1.0, with_alpha(Color32::WHITE, 0.14)), on_color(pal.accent, pal.on_accent))
        }
        Btn::Secondary => {
            let base = mix(pal.raised, pal.text, if pal.dark { 0.06 + 0.05 * h + 0.04 * down } else { 0.0 });
            let base = if pal.dark { base } else { mix(pal.raised, pal.text, 0.035 * h + 0.04 * down) };
            (base, Stroke::new(1.0, mix(pal.line, with_alpha(pal.text, 0.2), h)), pal.text)
        }
        Btn::Ghost => (pal.press.gamma_multiply(h), Stroke::NONE, mix(pal.muted, pal.text, h)),
        Btn::Danger => (with_alpha(pal.danger, 0.12 + 0.12 * h), Stroke::new(1.0, with_alpha(pal.danger, 0.35)), pal.danger),
    };
    let rr = radius::of(radius::SM);
    if kind == Btn::Primary {
        p.add(pal.shadow(1).as_shape(r, rr));
    }
    p.rect(r, rr, fill, stroke, StrokeKind::Inside);
    p.text(r.center(), Align2::CENTER_CENTER, label, f, text);
    if resp.has_focus() {
        focus_ring(p, pal, rect, radius::SM);
    }
    resp
}

// ---------- layout: sections, groups, setting rows

/// A section title with an optional one-line description.
pub fn section(ui: &mut Ui, pal: &Palette, title_text: &str, desc: &str, first: bool) {
    if !first {
        ui.add_space(space::XL);
    }
    ui.label(heading(pal, title_text));
    if !desc.is_empty() {
        ui.add_space(2.0);
        ui.label(small(pal, desc));
    }
    ui.add_space(space::MD);
}

/// The surface behind a group of setting rows.
fn group_fill(pal: &Palette) -> Color32 {
    mix(pal.raised, pal.text, if pal.dark { 0.032 } else { 0.018 })
}

pub struct Rows {
    first: bool,
    min_h: f32,
}

/// A rounded group; rows inside are separated by hairlines.
pub fn group<R>(ui: &mut Ui, pal: &Palette, add: impl FnOnce(&mut Ui, &mut Rows) -> R) -> R {
    group_compact(ui, pal, 50.0, add)
}

/// A group whose rows are at least `min_h` high (shorter for plain lists).
pub fn group_compact<R>(ui: &mut Ui, pal: &Palette, min_h: f32, add: impl FnOnce(&mut Ui, &mut Rows) -> R) -> R {
    Frame::new()
        .fill(group_fill(pal))
        .stroke(Stroke::new(1.0, pal.line))
        .corner_radius(CornerRadius::same(radius::LG as u8))
        .inner_margin(Margin::symmetric(16, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut rows = Rows { first: true, min_h };
            add(ui, &mut rows)
        })
        .inner
}

impl Rows {
    fn separator(&mut self, ui: &Ui, pal: &Palette) {
        if !self.first {
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.min.y, Stroke::new(1.0, pal.line_soft));
        }
        self.first = false;
    }

    /// A label (and an optional description) on the left, the control on the right.
    pub fn row(&mut self, ui: &mut Ui, pal: &Palette, title_text: &str, desc: &str, add: impl FnOnce(&mut Ui)) {
        self.separator(ui, pal);
        let w = ui.available_width();
        let label_w = (w * 0.5).clamp(150.0, 320.0);
        let tg = ui.painter().layout_no_wrap(title_text.to_string(), font(ty::BODY), pal.text);
        let dg = (!desc.is_empty()).then(|| ui.painter().layout(desc.to_string(), font(ty::SMALL), pal.muted, label_w));
        let text_h = tg.size().y + dg.as_ref().map(|g| g.size().y + 2.0).unwrap_or(0.0);
        let h = (text_h + 26.0).max(self.min_h);
        let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let top = rect.center().y - text_h / 2.0;
        let th = tg.size().y;
        ui.painter().galley(pos2(rect.min.x, top), tg, pal.text);
        if let Some(g) = dg {
            ui.painter().galley(pos2(rect.min.x, top + th + 2.0), g, pal.muted);
        }
        let cr = Rect::from_min_max(pos2(rect.min.x + label_w + 12.0, rect.min.y), rect.max);
        let mut cui = ui.new_child(UiBuilder::new().max_rect(cr).layout(Layout::right_to_left(Align::Center)));
        cui.spacing_mut().item_spacing.x = 8.0;
        add(&mut cui);
    }

    /// A label on top and full-width content below it.
    pub fn block(&mut self, ui: &mut Ui, pal: &Palette, title_text: &str, desc: &str, add: impl FnOnce(&mut Ui)) {
        self.separator(ui, pal);
        ui.add_space(14.0);
        ui.label(body(pal, title_text));
        if !desc.is_empty() {
            ui.add_space(1.0);
            ui.label(small(pal, desc));
        }
        ui.add_space(10.0);
        add(ui);
        ui.add_space(14.0);
    }
}

// ---------- modal

/// Style a modal's contents: input wells, outlines and the focus ring come from the palette.
pub fn style_modal(ui: &mut Ui, pal: &Palette) {
    let v = ui.visuals_mut();
    v.text_edit_bg_color = Some(pal.field);
    v.extreme_bg_color = pal.field;
    v.widgets.inactive.bg_fill = pal.field;
    v.widgets.inactive.weak_bg_fill = pal.field;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, pal.line);
    v.widgets.hovered.bg_fill = mix(pal.field, pal.text, 0.06);
    v.widgets.hovered.weak_bg_fill = mix(pal.field, pal.text, 0.06);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, with_alpha(pal.text, 0.22));
    v.widgets.active.bg_fill = mix(pal.field, pal.text, 0.10);
    v.widgets.active.weak_bg_fill = mix(pal.field, pal.text, 0.10);
    v.widgets.open.bg_fill = pal.field;
    v.widgets.open.weak_bg_fill = pal.field;
    v.selection.stroke = Stroke::new(1.5, pal.ring);
    ui.spacing_mut().interact_size.y = 28.0;
    ui.spacing_mut().button_padding = vec2(10.0, 5.0);
}

/// A dimmed backdrop and a centred (or top-anchored) panel that fades and scales in as `k` goes 0 -> 1
/// (and back out as it returns to 0). `add` gets the panel's UI and its full rectangle.
/// Returns true when the backdrop was clicked.
pub fn modal(ctx: &Context, pal: &Palette, id: &'static str, k: f32, size: Vec2, top: Option<f32>, add: impl FnOnce(&mut Ui, Rect)) -> bool {
    let screen = ctx.content_rect();
    let mut clicked = false;
    Area::new(Id::unique((id, "scrim"))).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
        let r = ui.allocate_rect(screen, Sense::click());
        ui.painter().rect_filled(screen, 0.0, pal.scrim.gamma_multiply(k));
        clicked = r.clicked();
    });
    let size = vec2(size.x.min(screen.width() - 24.0), size.y.min(screen.height() - 24.0));
    let pos = match top {
        Some(t) => pos2(screen.center().x - size.x / 2.0, screen.min.y + t.min((screen.height() - size.y - 12.0).max(12.0))),
        None => screen.center() - size / 2.0,
    };
    let shown = Area::new(Id::unique((id, "panel"))).fixed_pos(pos).order(Order::Foreground).constrain(false).show(ctx, |ui| {
        ui.set_opacity(k);
        Frame::new()
            .fill(pal.raised)
            .stroke(Stroke::new(1.0, pal.line))
            .corner_radius(CornerRadius::same(radius::XL as u8))
            .shadow(pal.shadow(3))
            .show(ui, |ui| {
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                style_modal(ui, pal);
                add(ui, rect);
            });
    });
    // Scale about the panel's centre (96% -> 100%) while it rises 12 px into place (GSAP power3.out).
    let s = 0.96 + 0.04 * k;
    let rise = (1.0 - crate::motion::power3_out(k)) * 12.0;
    let c = shown.response.rect.center();
    ctx.set_transform_layer(shown.response.layer_id, TSTransform::new(c.to_vec2() * (1.0 - s) + vec2(0.0, rise), s));
    clicked
}

// ---------- reusable widgets: avatar, list row, tabs, round button, search pill, composer, chip
// (the building blocks of the icon rail, the list panel and the chat cards; stage 2's Agents view uses them too)

/// What an avatar shows.
#[derive(Clone, Copy)]
pub enum AvatarKind<'a> {
    /// The Drift ball itself.
    Brand,
    /// The Drift ball in an agent's colour (the same shape, the fur tinted).
    Tinted(Color32),
    /// The chat mascot in its current style and mood.
    Mascot(crate::model::MascotStyle, crate::motion::Mood),
    /// An initial on a colour: an agent or a person without a picture. (Chats wear the tinted ball now.)
    #[allow(dead_code)]
    Letter(&'a str, Color32),
    /// An icon on a soft tint of a colour.
    Glyph(Icon, Color32),
}

/// A round avatar of diameter `d` centred on `c`. `t` is the animation clock for the mascot (0 = still).
pub fn paint_avatar(p: &Painter, pal: &Palette, c: Pos2, d: f32, kind: AvatarKind, t: f64) {
    let r = d / 2.0;
    match kind {
        AvatarKind::Brand => crate::icons::brand_ball(p, c, d * 1.08),
        AvatarKind::Tinted(col) => crate::icons::brand_ball_tinted(p, c, d * 1.08, col),
        AvatarKind::Mascot(style, mood) => {
            if style == crate::model::MascotStyle::Drift {
                // The ball is round already: it is the avatar. (motion::mascot draws it 2.2 radii wide.)
                crate::motion::mascot(p, c, r / 1.1, pal, t, style, mood);
            } else {
                p.circle_filled(c, r, with_alpha(pal.accent, if pal.dark { 0.18 } else { 0.12 }));
                crate::motion::mascot(p, c, r * 0.6, pal, t, style, mood);
            }
        }
        AvatarKind::Letter(name, col) => {
            p.circle_filled(c, r, col);
            // A soft light from above, kept inside the disc.
            p.circle_filled(c - vec2(0.0, r * 0.3), r * 0.62, Color32::from_white_alpha(22));
            let ch = name.trim().chars().next().map(|ch| ch.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
            p.text(c + vec2(0.0, 0.5), Align2::CENTER_CENTER, ch, semi(d * 0.44), on_color(col, Color32::WHITE));
        }
        AvatarKind::Glyph(icon, col) => {
            p.circle_filled(c, r, with_alpha(col, if pal.dark { 0.20 } else { 0.16 }));
            icons::draw(p, icon, c, d * 0.5, col);
        }
    }
}

/// A status dot on an avatar's lower right, ringed in the colour behind it so it cuts out cleanly.
pub fn paint_badge(p: &Painter, c: Pos2, d: f32, col: Color32, behind: Color32) {
    let b = c + vec2(d * 0.34, d * 0.34);
    let r = (d * 0.13).max(3.2);
    p.circle_filled(b, r + 2.0, behind);
    p.circle_filled(b, r, col);
}

/// Everything a list row shows (the OpenBot-style conversation row).
pub struct ListRow<'a> {
    pub avatar: AvatarKind<'a>,
    pub title: &'a str,
    /// The time, or whatever small thing sits at the right of the title.
    pub meta: &'a str,
    /// One grey line under the title.
    pub preview: &'a str,
    pub selected: bool,
    /// A status dot on the avatar.
    pub badge: Option<Color32>,
    /// Unread: a bold title and an accent dot.
    pub unread: bool,
    /// 0..1 entrance progress (1 = shown): the row slides in from the left while it fades in.
    pub enter: f32,
    /// The colour behind the row (so the badge ring matches).
    pub behind: Color32,
    /// The animation clock for a mascot avatar (0 = still).
    pub t: f64,
}

pub const LIST_ROW_H: f32 = 60.0;

fn truncated(p: &Painter, pos: Pos2, text: &str, font: FontId, col: Color32, max_w: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(max_w.max(10.0));
    let g = p.layout_job(job);
    p.galley(pos2(pos.x, pos.y - g.size().y / 2.0), g, col);
}

/// A conversation row: a round avatar, a bold name, the time at the right and a one-line grey preview.
/// Rounded 12, a soft fill on hover and a firmer one when selected; hover and press ease on springs.
pub fn list_row(ui: &mut Ui, pal: &Palette, row: ListRow) -> Response {
    let w = ui.available_width();
    let (full, resp) = ui.allocate_exact_size(vec2(w, LIST_ROW_H), Sense::click());
    let resp = pointer(resp);
    let moving = motion();
    let hov = crate::motion::hover(ui.ctx(), resp.id.with("lr-h"), resp.hovered(), moving);
    let down = crate::motion::press(ui.ctx(), resp.id.with("lr-d"), resp.is_pointer_button_down_on(), moving);
    let e = crate::motion::power3_out(row.enter);
    let mut p = ui.painter().clone();
    p.multiply_opacity(e);
    let r = full.shrink2(vec2(8.0, 2.0)).translate(vec2(-14.0 * (1.0 - e), 0.0));
    let rr = radius::of(radius::MD);
    if row.selected {
        p.rect_filled(r, rr, pal.selected);
    }
    if hov > 0.0 {
        p.rect_filled(r, rr, (if resp.is_pointer_button_down_on() { pal.press } else { pal.hover }).gamma_multiply(hov));
    }
    let d = 38.0 - 1.5 * down;
    let ac = pos2(r.min.x + 12.0 + 19.0, r.center().y);
    paint_avatar(&p, pal, ac, d, row.avatar, row.t);
    if let Some(col) = row.badge {
        paint_badge(&p, ac, 38.0, col, if row.selected { pal.selected } else { row.behind });
    }
    let x = r.min.x + 12.0 + 38.0 + 12.0;
    let right = r.max.x - 12.0;
    let meta_w = if row.meta.is_empty() { 0.0 } else { text_width(&p, row.meta, font(ty::CAPTION)) + 8.0 };
    let ty_ = r.center().y - 10.0;
    let name_font = if row.unread || row.selected || true { semi(ty::BODY) } else { font(ty::BODY) };
    truncated(&p, pos2(x, ty_), row.title, name_font, pal.text, right - meta_w - x);
    if !row.meta.is_empty() {
        p.text(pos2(right, ty_), Align2::RIGHT_CENTER, row.meta, font(ty::CAPTION), if row.unread { pal.accent_text } else { pal.faint });
    }
    let dot_w = if row.unread { 16.0 } else { 0.0 };
    let prev_col = mix(pal.faint, pal.muted, if row.unread { 0.8 } else { 0.45 });
    truncated(&p, pos2(x, r.center().y + 10.0), row.preview, font(ty::SMALL), prev_col, right - dot_w - x);
    if row.unread {
        p.circle_filled(pos2(right - 4.0, r.center().y + 10.0), 4.0, pal.accent_text);
    }
    if resp.has_focus() {
        focus_ring(&p, pal, r, radius::MD);
    }
    resp
}

/// Text tabs with a sliding underline (All / Unread): the lit tab is bold, the others quiet.
/// Returns true when the pick changed.
pub fn tab_strip(ui: &mut Ui, pal: &Palette, salt: impl std::hash::Hash + std::fmt::Debug, value: &mut usize, labels: &[&str]) -> bool {
    let id = ui.scope_id().with(("tab-strip", salt));
    let (h, gap) = (30.0, 18.0);
    let widths: Vec<f32> = labels.iter().map(|l| text_width(ui.painter(), l, semi(ty::SMALL))).collect();
    let total = widths.iter().sum::<f32>() + gap * (labels.len().saturating_sub(1)) as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(total, h), Sense::hover());
    let p = ui.painter().clone();
    let mut xs = Vec::with_capacity(labels.len());
    let mut x = rect.min.x;
    for w in &widths {
        xs.push(x);
        x += w + gap;
    }
    let mut changed = false;
    for (i, label) in labels.iter().enumerate() {
        let r = Rect::from_min_size(pos2(xs[i] - 6.0, rect.min.y), vec2(widths[i] + 12.0, h));
        let resp = pointer(ui.interact(r, id.with(i), Sense::click()));
        let on = i == *value;
        let hv = crate::motion::hover(ui.ctx(), id.with(("h", i)), resp.hovered(), motion());
        let col = mix(pal.muted, pal.text, if on { 1.0 } else { hv });
        p.text(pos2(xs[i], rect.min.y + h / 2.0 - 1.0), Align2::LEFT_CENTER, label, if on { semi(ty::SMALL) } else { font(ty::SMALL) }, col);
        if resp.has_focus() {
            focus_ring(&p, pal, r, radius::SM);
        }
        if resp.clicked() && !on {
            *value = i;
            changed = true;
        }
    }
    if let Some(&i) = Some(&(*value).min(labels.len().saturating_sub(1))) {
        if !labels.is_empty() {
            let k = 600.0;
            let (m, d) = (motion(), crate::motion::critical_damping(k));
            let ax = crate::motion::spring(ui.ctx(), id.with("x"), xs[i], k, d, m);
            let aw = crate::motion::spring(ui.ctx(), id.with("w"), widths[i], k, d, m);
            p.rect_filled(Rect::from_min_size(pos2(ax, rect.max.y - 2.0), vec2(aw.max(4.0), 2.0)), 1.0, pal.text);
        }
    }
    changed
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Round {
    /// The look's text colour as the fill (the + beside the search field): high contrast.
    Inverted,
    /// The accent (the composer's send button).
    Accent,
    /// No fill until hovered.
    Quiet,
}

/// A round icon button of diameter `d`; hover and press ease on springs (a press dips it to 92%).
pub fn round_button(ui: &mut Ui, pal: &Palette, salt: impl std::hash::Hash + std::fmt::Debug, icon: Icon, d: f32, style: Round, enabled: bool, tip: &str) -> Response {
    let id = ui.scope_id().with(("round", salt));
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(d), Sense::hover());
    let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    let resp = if enabled { pointer(resp) } else { resp };
    let moving = motion();
    let h = crate::motion::hover(ui.ctx(), id.with("h"), resp.hovered() && enabled, moving);
    let down = crate::motion::press(ui.ctx(), id.with("d"), resp.is_pointer_button_down_on() && enabled, moving);
    let rr = d / 2.0 * (1.0 - 0.08 * down);
    let c = rect.center();
    let p = ui.painter();
    let (fill, ink) = if !enabled {
        (pal.selected, pal.faint)
    } else {
        match style {
            Round::Inverted => (mix(pal.text, pal.chrome, 0.12 - 0.12 * h), pal.chrome),
            Round::Accent => (mix(pal.accent, Color32::WHITE, 0.16 * h), on_color(pal.accent, pal.on_accent)),
            Round::Quiet => (pal.press.gamma_multiply(h), mix(pal.muted, pal.text, h)),
        }
    };
    if enabled && style != Round::Quiet && h > 0.0 {
        p.circle_stroke(c, d / 2.0 + 2.0 + 1.5 * h, Stroke::new(1.0, with_alpha(if style == Round::Accent { pal.accent_text } else { pal.text }, 0.28 * h)));
    }
    p.circle_filled(c, rr, fill);
    icons::draw(p, icon, c, d * 0.5 * (1.0 - 0.06 * down), ink);
    if resp.has_focus() {
        p.circle_stroke(c, d / 2.0 + 2.0, Stroke::new(2.0, pal.ring));
    }
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// A rounded search field that acts as a button (the sidebar's search opens the palette). `kbd` shows key caps at the right.
pub fn search_pill(ui: &mut Ui, pal: &Palette, rect: Rect, hint: &str, kbd: Option<&[&str]>) -> Response {
    let id = ui.scope_id().with(("search-pill", hint));
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::Text);
    let h = crate::motion::hover(ui.ctx(), id.with("h"), resp.hovered(), motion());
    let p = ui.painter();
    p.rect(rect, radius::pill(rect), mix(pal.chrome, pal.text, 0.05 + 0.03 * h), Stroke::new(1.0, mix(pal.line_soft, pal.line, h)), StrokeKind::Inside);
    icons::draw(p, Icon::Search, pos2(rect.min.x + 18.0, rect.center().y), 15.0, mix(pal.faint, pal.muted, h));
    p.text(pos2(rect.min.x + 34.0, rect.center().y), Align2::LEFT_CENTER, hint, font(ty::BODY), mix(pal.faint, pal.muted, h));
    if let Some(keys) = kbd {
        paint_kbds(p, pal, rect.max.x - 12.0, rect.center().y, keys);
    }
    if resp.has_focus() {
        focus_ring(p, pal, rect, rect.height() / 2.0);
    }
    resp
}

/// The pill the chat composer sits in: fully round for one line, a 20 px corner when it grows. `focus` is 0..1
/// (eased) and brings in an accent border and a soft ring.
pub fn paint_composer(p: &Painter, pal: &Palette, rect: Rect, fill: Color32, focus: f32) {
    let rr = radius::of((rect.height() / 2.0).min(radius::XL));
    if focus > 0.0 {
        p.rect_stroke(rect.expand(2.5), radius::of((rect.height() / 2.0).min(radius::XL) + 2.5), Stroke::new(2.0, pal.accent_text.gamma_multiply(0.20 * focus)), StrokeKind::Outside);
    }
    p.rect(rect, rr, fill, Stroke::new(1.0 + 0.4 * focus, mix(pal.line, pal.accent_text.gamma_multiply(0.9), focus)), StrokeKind::Inside);
}

/// A small pill label (a provider's chip): returns its width; paints nothing when it cannot fit in `max_w`.
pub fn paint_chip(p: &Painter, left_center: Pos2, text: &str, col: Color32, ink: Color32, size: f32, max_w: f32, dark: bool) -> f32 {
    let g = p.layout_no_wrap(text.to_string(), font(size), ink);
    let w = (g.size().x + 14.0).min(max_w);
    if w < 24.0 {
        return 0.0;
    }
    let r = Rect::from_min_size(pos2(left_center.x, left_center.y - (g.size().y + 6.0) / 2.0), vec2(w, g.size().y + 6.0));
    p.rect_filled(r, radius::pill(r), col.gamma_multiply(if dark { 0.18 } else { 0.14 }));
    p.with_clip_rect(r.shrink2(vec2(1.0, 0.0))).galley(pos2(r.min.x + 7.0, r.center().y - g.size().y / 2.0), g, ink);
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Accent, CardStyle, ThemeMode};

    /// Same-label buttons in one Ui (a list of rows, each with "Run now") must not share a widget id,
    /// or a click on one acts on all of them.
    #[test]
    fn buttons_with_the_same_label_get_different_ids() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let pal = Palette::themed(ThemeMode::Dark, Accent::Blue, "classic", CardStyle::Solid);
        let mut ids: Vec<egui::Id> = vec![];
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for _ in 0..3 {
                ids.push(button(ui, &pal, "Run now", Btn::Secondary).id);
                // The same again inside a row's own child Ui.
                ui.horizontal(|ui| ids.push(button(ui, &pal, "Run now", Btn::Secondary).id));
            }
        });
        out.textures_delta.clear();
        assert_eq!(ids.len(), 6);
        let mut seen = ids.clone();
        seen.sort_by_key(|i| i.value());
        seen.dedup();
        assert_eq!(seen.len(), 6, "ids collide: {ids:?}");
    }

    /// Emoji in answers (👋 ✅ 😀) have a font, so they don't show as boxes.
    #[test]
    fn chat_text_has_emoji() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        for c in ['👋', '✅', '😀', '🎉'] {
            assert!(ctx.fonts_mut(|f| f.has_glyph(&egui::FontId::proportional(14.0), c)), "no glyph for {c}");
        }
    }
}
