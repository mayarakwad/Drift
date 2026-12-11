// The Workflows page's start screen, shown while there are no workflows: a hero ("Set up the steps once.
// Let it run.") with a ghost pipeline drawn very faintly behind it, and a wide New workflow button.
//
// It plays once each time the page opens: the hero fades in and "run" writes itself in, then the five nodes
// (Trigger, Agent, LLM, Image, Output) come in one after another, each with the connector that leads to it
// drawn along its length. After that a blue run highlight loops: a node lights up, a dot travels to the next
// one, which lights up in turn. The build-up never replays; only the highlight loops, and between loops
// nothing moves, so nothing repaints.
//
// Every colour is a mix of the palette's page and text colours (and its accent), so it works on any skin,
// in light and dark. With Reduced motion the finished picture is shown still.
use crate::icons::{self, Icon};
use crate::theme::kit;
use crate::theme::Palette;
use egui::{pos2, vec2, Align2, Color32, FontFamily, FontId, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};
use std::sync::OnceLock;
use std::time::Duration;

// ---------- timing (seconds since the page opened)

/// The hero fades in over this long; "run" writes itself in from `RUN_FROM` for `RUN_LEN`.
const HERO_FADE: f32 = 0.7;
const RUN_FROM: f32 = 0.2;
const RUN_LEN: f32 = 0.7;
/// When each node begins to appear, in the order they come in: Trigger, Agent, LLM, Image, Output.
const APPEAR_AT: [f32; 5] = [1.2, 1.8, 2.4, 3.0, 3.6];
/// How long a node takes to fade in and slide up (and its incoming connector to draw).
const APPEAR_LEN: f32 = 0.7;
/// The run highlight starts once everything is in, and repeats every `LOOP` seconds.
const HIGHLIGHT_FROM: f32 = 4.5;
const LOOP: f32 = 8.4;
/// Within a loop the highlight is over (everything dark again) after this long.
const ACTIVE_LEN: f32 = 6.3;

const TRIGGER: usize = 0;
const AGENT: usize = 1;
const LLM: usize = 2;
const IMAGE: usize = 3;
const OUTPUT: usize = 4;

/// A connector: from, to, straight (else a smooth S-curve).
const EDGES: [(usize, usize, bool); 5] = [(TRIGGER, AGENT, false), (AGENT, LLM, true), (AGENT, IMAGE, false), (LLM, OUTPUT, false), (IMAGE, OUTPUT, false)];

/// Inside a loop: when each node lights up and for how long it holds, and when the dot runs along each connector.
const LIGHT: [(f32, f32); 5] = [(0.0, 0.9), (1.3, 0.9), (2.5, 1.0), (2.5, 1.0), (3.8, 1.4)];
const DOT: [(f32, f32); 5] = [(0.5, 0.8), (1.7, 0.8), (1.7, 0.8), (3.0, 0.8), (3.0, 0.8)];
const LIGHT_RISE: f32 = 0.3;
const LIGHT_FALL: f32 = 0.7;

fn ramp(t: f32, from: f32, len: f32) -> f32 {
    if len <= 0.0 {
        return if t >= from { 1.0 } else { 0.0 };
    }
    ((t - from) / len).clamp(0.0, 1.0)
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn ease_out_cubic(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// 0..1: how far node `i` is in (fade and slide), `t` seconds after the page opened.
fn appear(t: f32, i: usize) -> f32 {
    ease_out_cubic(ramp(t, APPEAR_AT[i], APPEAR_LEN))
}

/// Where the run highlight is: its clock inside the current loop, or None before it has started.
fn loop_clock(t: f32) -> Option<f32> {
    (t >= HIGHLIGHT_FROM).then(|| (t - HIGHLIGHT_FROM) % LOOP)
}

/// 0..1: how lit a node is at loop clock `c`: it rises at `on`, holds, then falls back.
fn glow(c: f32, on: f32, hold: f32) -> f32 {
    smooth(ramp(c, on, LIGHT_RISE)) * (1.0 - smooth(ramp(c, on + LIGHT_RISE + hold, LIGHT_FALL)))
}

/// How far the dot is along a connector (0..1), or None while it isn't travelling.
fn dot_at(c: f32, edge: usize) -> Option<f32> {
    let (from, len) = DOT[edge];
    (c >= from && c <= from + len).then(|| smooth((c - from) / len))
}

/// How long until the animation needs another frame: Some(0) while something moves, Some(wait) while idle
/// between loops, None once everything is still for good (never; the loop goes on) is not used.
fn next_frame(t: f32) -> Duration {
    match loop_clock(t) {
        None => Duration::ZERO,
        Some(c) if c < ACTIVE_LEN => Duration::ZERO,
        Some(c) => Duration::from_secs_f32((LOOP - c).max(0.05)),
    }
}

/// The scale of the whole picture: 1 on a roomy page, smaller on a small window.
fn page_scale(w: f32, h: f32) -> f32 {
    (w / 1400.0).min(h / 700.0).clamp(0.5, 1.15)
}

// ---------- colour

fn lerp(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8
}

/// `a` towards `b` by `t` (0..1), opaque.
fn mixc(a: Color32, b: Color32, t: f32) -> Color32 {
    Color32::from_rgb(lerp(a.r(), b.r(), t), lerp(a.g(), b.g(), t), lerp(a.b(), b.b(), t))
}

/// The page colour pulled `k` of the way to the text colour: a faint ink that is right on any look. Light
/// pages need a little more of it to read as much as dark ones.
fn ink(pal: &Palette, k: f32) -> Color32 {
    mixc(pal.app, pal.text, if pal.dark { k } else { k * 1.45 })
}

// ---------- the hand-written word

static HAND: OnceLock<Option<Vec<u8>>> = OnceLock::new();

/// The font for "run": Ink Free (a handwriting face Windows ships) or else Segoe UI Italic, read from the fonts
/// folder once. None when neither is there.
fn hand_bytes() -> Option<&'static Vec<u8>> {
    HAND.get_or_init(|| {
        let dir = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts"))?;
        ["inkfree.ttf", "segoeuii.ttf"].iter().find_map(|f| std::fs::read(dir.join(f)).ok())
    })
    .as_ref()
}

/// The family to draw "run" in: its own (installed on first use, so there is no change to the shared font
/// setup) or the semibold one when the font isn't available.
fn hand_family(ctx: &egui::Context) -> FontFamily {
    let fam = FontFamily::Name("wf-hand".into());
    if ctx.fonts(|f| f.families().contains(&fam)) {
        return fam;
    }
    if let Some(bytes) = hand_bytes() {
        ctx.add_font(egui::FontInsert::new(
            "wf-hand",
            egui::FontData::from_owned(bytes.clone()),
            vec![egui::epaint::text::InsertFontFamily { family: fam.clone(), priority: egui::epaint::text::FontPriority::Highest }],
        ));
        ctx.request_repaint(); // the font is there from the next pass
    }
    kit::semibold()
}

// ---------- the page's clock

#[derive(Clone, Copy)]
struct Clock {
    start: f64,
    pass: u64,
}

/// Seconds since this page opened. It starts again when the page was away (a pass drew another screen) or
/// when `restart` says the user just chose Workflows.
fn page_time(ctx: &egui::Context, now: f64, restart: bool) -> f32 {
    let id = Id::unique("wf-intro-clock");
    let pass = ctx.cumulative_pass_nr();
    let prev = ctx.data(|d| d.get_temp::<Clock>(id));
    let start = match prev {
        Some(c) if !restart && pass.saturating_sub(c.pass) <= 1 => c.start,
        _ => now,
    };
    ctx.data_mut(|d| d.insert_temp(id, Clock { start, pass }));
    (now - start).max(0.0) as f32
}

/// Screenshot-only (like the DRIFT_SHOT_* switches): `DRIFT_SHOT_WF_T=<seconds>` freezes the animation at that
/// time, and `DRIFT_SHOT_WF_EMPTY` shows this start screen even when there are workflows.
fn frozen() -> Option<f32> {
    std::env::var("DRIFT_SHOT_WF_T").ok()?.parse().ok()
}

pub fn forced() -> bool {
    std::env::var_os("DRIFT_SHOT_WF_EMPTY").is_some()
}

// ---------- the connectors

/// A connector's path: points along it, and the length up to each.
struct Path {
    pts: Vec<Pos2>,
    cum: Vec<f32>,
}

impl Path {
    fn new(pts: Vec<Pos2>) -> Self {
        let mut cum = vec![0.0];
        for w in pts.windows(2) {
            cum.push(cum.last().copied().unwrap_or(0.0) + w[0].distance(w[1]));
        }
        Path { pts, cum }
    }

    /// A smooth S-curve (horizontal at both ends), or a straight line.
    fn between(a: Pos2, b: Pos2, straight: bool) -> Self {
        if straight {
            return Path::new(vec![a, b]);
        }
        let c = (b.x - a.x) * 0.5;
        let (p1, p2) = (a + vec2(c, 0.0), b - vec2(c, 0.0));
        let pts = (0..=64)
            .map(|i| {
                let t = i as f32 / 64.0;
                let u = 1.0 - t;
                pos2(
                    u * u * u * a.x + 3.0 * u * u * t * p1.x + 3.0 * u * t * t * p2.x + t * t * t * b.x,
                    u * u * u * a.y + 3.0 * u * u * t * p1.y + 3.0 * u * t * t * p2.y + t * t * t * b.y,
                )
            })
            .collect();
        Path::new(pts)
    }

    fn len(&self) -> f32 {
        self.cum.last().copied().unwrap_or(0.0)
    }

    /// The point `s` along the path.
    fn at(&self, s: f32) -> Pos2 {
        let s = s.clamp(0.0, self.len());
        let i = self.cum.partition_point(|c| *c < s).clamp(1, self.pts.len() - 1);
        let (a, b) = (self.cum[i - 1], self.cum[i]);
        let k = if b > a { (s - a) / (b - a) } else { 0.0 };
        self.pts[i - 1].lerp(self.pts[i], k)
    }
}

// ---------- the nodes

struct Node {
    name: &'static str,
    icon: Icon,
    /// The card's centre, relative to the middle of the hero (at scale 1).
    at: egui::Vec2,
}

/// Where the five nodes sit, from the video: Trigger left, Agent and LLM above, Output right, Image below.
const NODES: [Node; 5] = [
    Node { name: "Trigger", icon: Icon::Workflow, at: vec2(-539.0, 14.0) },
    Node { name: "Agent", icon: Icon::Agents, at: vec2(-189.0, -253.0) },
    Node { name: "LLM", icon: Icon::Ai, at: vec2(182.0, -253.0) },
    Node { name: "Image", icon: Icon::Fit, at: vec2(182.0, 282.0) },
    Node { name: "Output", icon: Icon::Send, at: vec2(533.0, 14.0) },
];
const CARD: egui::Vec2 = vec2(250.0, 83.0);
/// The three skeleton bars in a card: left inset, top, width (as a share of the card's width), at scale 1.
const BARS: [(f32, f32); 3] = [(15.0, 0.888), (30.0, 0.728), (44.0, 0.5)];

fn card_icon(p: &Painter, icon: Icon, c: Pos2, size: f32, col: Color32) {
    match icon {
        // A lightning bolt for the trigger.
        Icon::Workflow => {
            let h = size / 2.0;
            let pts = vec![c + vec2(h * 0.15, -h), c + vec2(-h * 0.7, h * 0.15), c + vec2(-h * 0.05, h * 0.15), c + vec2(-h * 0.15, h), c + vec2(h * 0.7, -h * 0.15), c + vec2(h * 0.05, -h * 0.15)];
            p.add(egui::Shape::closed_line(pts, Stroke::new(1.3, col)));
        }
        // A picture for the image node: a frame, a sun and a hill.
        Icon::Fit => {
            let h = size / 2.0;
            let r = Rect::from_center_size(c, vec2(size * 0.9, size * 0.8));
            p.rect_stroke(r, 2.0, Stroke::new(1.3, col), StrokeKind::Inside);
            p.circle_stroke(c + vec2(-h * 0.3, -h * 0.25), h * 0.17, Stroke::new(1.1, col));
            p.add(egui::Shape::line(vec![c + vec2(-h * 0.85, h * 0.55), c + vec2(-h * 0.2, h * 0.0), c + vec2(h * 0.25, h * 0.4), c + vec2(h * 0.45, h * 0.2), c + vec2(h * 0.85, h * 0.55)], Stroke::new(1.2, col)));
        }
        other => icons::draw(p, other, c, size, col),
    }
}

/// One node: its label with icon above a card with three skeleton bars. `lit` (0..1) turns its outline blue.
fn draw_node(p: &Painter, pal: &Palette, n: &Node, card: Rect, s: f32, shown: f32, lit: f32) {
    let a = shown;
    let accent = pal.accent;
    let fill = mixc(mixc(pal.app, pal.text, if pal.dark { 0.028 } else { 0.0 }), accent, 0.06 * lit);
    let line = mixc(ink(pal, 0.075), accent, 0.75 * lit);
    let bar = mixc(ink(pal, 0.10), accent, 0.35 * lit);
    let label = mixc(ink(pal, 0.30), accent, 0.55 * lit);
    let round = 12.0 * s;
    // A soft glow around a lit card: a few rings, each fainter than the one inside.
    if lit > 0.01 {
        for (grow, k) in [(1.0, 0.30), (3.0, 0.16), (6.0, 0.07), (10.0, 0.03)] {
            p.rect_stroke(card.expand(grow * s), round + grow * s, Stroke::new(2.0 * s, accent.gamma_multiply(k * lit * a)), StrokeKind::Outside);
        }
    }
    p.rect(card, round, fill.gamma_multiply(a), Stroke::new(1.0 + 0.5 * lit, line.gamma_multiply(a)), StrokeKind::Inside);
    for (i, (top, w)) in BARS.iter().enumerate() {
        let y = card.top() + top * s;
        let x0 = card.left() + 13.0 * s;
        let r = Rect::from_min_size(pos2(x0, y - 2.0 * s), vec2(card.width() * w - 4.0 * s, 4.0 * s));
        let _ = i;
        p.rect_filled(r, 2.0 * s, bar.gamma_multiply(a));
    }
    let fs = (12.5 * s).max(10.0);
    let isz = (13.0 * s).max(10.5);
    let cy = card.top() - 16.0 * s;
    card_icon(p, n.icon, pos2(card.left() + 7.0 * s + isz * 0.1, cy), isz, label.gamma_multiply(a));
    p.text(pos2(card.left() + 7.0 * s + isz + 4.0, cy), Align2::LEFT_CENTER, n.name, kit::semi(fs), label.gamma_multiply(a));
}

/// Dashes along `path` up to length `upto`; each dash is faded by `fade(midpoint)`.
fn dashed(p: &Painter, path: &Path, upto: f32, dash: f32, gap: f32, stroke_w: f32, col: Color32, fade: &dyn Fn(Pos2) -> f32) {
    let mut s = 0.0;
    while s < upto {
        let e = (s + dash).min(upto);
        let (a, b) = (path.at(s), path.at(e));
        let k = fade(a.lerp(b, 0.5));
        if k > 0.01 {
            p.line_segment([a, b], Stroke::new(stroke_w, col.gamma_multiply(k)));
        }
        s += dash + gap;
    }
}

/// A light dot with a short tail, at `f` (0..1) along the path.
fn draw_dot(p: &Painter, pal: &Palette, path: &Path, f: f32, s: f32, fade: &dyn Fn(Pos2) -> f32) {
    let core = mixc(pal.accent, Color32::WHITE, if pal.dark { 0.55 } else { 0.0 });
    for k in (0..7).rev() {
        let back = f - k as f32 * 0.018;
        if back < 0.0 {
            continue;
        }
        let pt = path.at(path.len() * back);
        let a = (1.0 - k as f32 / 7.0).powi(2) * fade(pt);
        p.circle_filled(pt, (3.6 - k as f32 * 0.3) * s.max(0.7), core.gamma_multiply(0.55 * a));
    }
    let pt = path.at(path.len() * f);
    let a = fade(pt);
    p.circle_filled(pt, 11.0 * s.max(0.7), pal.accent.gamma_multiply(0.10 * a));
    p.circle_filled(pt, 6.5 * s.max(0.7), pal.accent.gamma_multiply(0.22 * a));
    p.circle_filled(pt, 3.4 * s.max(0.7), core.gamma_multiply(a));
}

// ---------- the page

/// Paints the whole start screen into the page rect `full` (below `top`, the header) and returns true when its
/// New workflow button was clicked. `restart` is true when the user has just chosen Workflows.
pub fn show(ui: &mut Ui, pal: &Palette, now: f64, full: Rect, top: f32, restart: bool) -> bool {
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    let animated = kit::motion();
    let still = frozen();
    let t = match (animated, still) {
        (false, _) => 99.0,
        (true, Some(v)) => v,
        (true, None) => page_time(&ctx, now, restart),
    };
    // The loop's clock (and the highlight with it) only runs when animated.
    let c = if animated { loop_clock(t).filter(|c| *c < ACTIVE_LEN) } else { None };
    if animated && still.is_none() {
        let wait = next_frame(t);
        if wait.is_zero() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(wait);
        }
    }

    let region = Rect::from_min_max(pos2(full.left(), top), full.max);
    let s = page_scale(region.width(), region.height());

    // Faint dot grid over the whole page.
    let dot = pal.grid.gamma_multiply(0.9);
    let period = 24.0;
    let mut y = full.top() + period * 0.5;
    while y < full.bottom() {
        let mut x = full.left() + period * 0.5;
        while x < full.right() {
            p.circle_filled(pos2(x, y), 1.0, dot);
            x += period;
        }
        y += period;
    }

    // The hero's block (its height is fixed; the ghost pipeline is laid out around its middle).
    let block_h = 207.0;
    let cx = region.center().x;
    let hero_top = (region.center().y - block_h / 2.0).max(region.top() + 8.0);
    let mid = pos2(cx, hero_top + block_h / 2.0);
    let hero_rect = Rect::from_center_size(mid, vec2(420.0, block_h + 30.0));

    // Connectors and nodes keep to the hero: a dash near the text fades out so the words stay clear.
    let fade_near_hero = |pt: Pos2| -> f32 {
        let d = (hero_rect.distance_to_pos(pt) - 6.0).max(0.0);
        smooth(d / 80.0)
    };

    let cards: Vec<Rect> = NODES.iter().map(|n| Rect::from_center_size(mid + n.at * s, CARD * s)).collect();
    let paths: Vec<Path> = EDGES.iter().map(|(a, b, straight)| Path::between(cards[*a].right_center(), cards[*b].left_center(), *straight)).collect();

    let dash_col = ink(pal, 0.19);
    for (i, (_, to, _)) in EDGES.iter().enumerate() {
        let drawn = ease_out_cubic(ramp(t, APPEAR_AT[*to], APPEAR_LEN * 1.1));
        if drawn > 0.0 {
            dashed(&p, &paths[i], paths[i].len() * drawn, 6.0 * s.max(0.8), 5.0 * s.max(0.8), 1.2, dash_col, &fade_near_hero);
        }
    }
    for (i, n) in NODES.iter().enumerate() {
        let shown = appear(t, i);
        if shown <= 0.0 {
            continue;
        }
        let lit = c.map_or(0.0, |c| glow(c, LIGHT[i].0, LIGHT[i].1));
        let card = cards[i].translate(vec2(0.0, (1.0 - shown) * 16.0 * s));
        draw_node(&p, pal, n, card, s, shown, lit);
    }
    if let Some(c) = c {
        for i in 0..EDGES.len() {
            if let Some(f) = dot_at(c, i) {
                draw_dot(&p, pal, &paths[i], f, s, &fade_near_hero);
            }
        }
    }

    // The hero.
    let a = smooth(ramp(t, 0.0, HERO_FADE));
    let lift = (1.0 - a) * 8.0;
    let (ink1, ink2) = (mixc(pal.text, pal.app, 0.38), pal.text);
    // The first line is as wide as the button: the font is sized to make it so (350 px).
    let probe = kit::text_width(&p, "Set up the steps once.", kit::semi(32.0));
    let size = (32.0 * 350.0 / probe.max(1.0)).clamp(26.0, 34.0);
    let big = kit::semi(size);
    p.text(pos2(cx, hero_top + 18.0 + lift), Align2::CENTER_CENTER, "Set up the steps once.", big.clone(), ink1.gamma_multiply(a));
    // "Let it " white, "run" in the blue hand, "." white: laid out as one line, centred.
    let hand = FontId::new(size * 1.3, hand_family(&ctx));
    let (w_a, w_b, w_c) = (kit::text_width(&p, "Let it ", big.clone()), kit::text_width(&p, "run", hand.clone()), kit::text_width(&p, ".", big.clone()));
    let x0 = cx - (w_a + w_b + w_c) / 2.0;
    let y2 = hero_top + 59.0 + lift;
    p.text(pos2(x0, y2), Align2::LEFT_CENTER, "Let it ", big.clone(), ink2.gamma_multiply(a));
    let run_k = smooth(ramp(t, RUN_FROM, RUN_LEN));
    if run_k > 0.0 {
        let clip = Rect::from_min_max(pos2(x0 + w_a - 2.0, y2 - 40.0), pos2(x0 + w_a + (w_b + 6.0) * run_k, y2 + 40.0));
        let q = p.with_clip_rect(clip);
        let blue = if pal.dark { mixc(pal.accent, Color32::WHITE, 0.32) } else { pal.accent };
        // Ink Free is thin: drawn three times, a hair apart, it carries the weight of the semibold line beside it.
        for d in [vec2(0.0, 0.0), vec2(0.7, 0.0), vec2(0.0, 0.6)] {
            // Ink Free's line box sits high: this drops "run" onto the baseline of "Let it".
            q.text(pos2(x0 + w_a, y2 + size * 0.30) + d, Align2::LEFT_CENTER, "run", hand.clone(), blue.gamma_multiply(a));
        }
    }
    p.text(pos2(x0 + w_a + w_b, y2), Align2::LEFT_CENTER, ".", big, ink2.gamma_multiply(a));
    let small = kit::font(15.0);
    for (i, line) in ["A trigger starts the workflow.", "Each step sends its result to the next."].iter().enumerate() {
        p.text(pos2(cx, hero_top + 108.0 + 25.0 * i as f32 + lift), Align2::CENTER_CENTER, *line, small.clone(), pal.muted.gamma_multiply(a));
    }

    // The button: light on dark pages, dark on light ones, as wide as the first line.
    let rect = Rect::from_center_size(pos2(cx, hero_top + 170.0 + 37.0 / 2.0 + lift), vec2(350.0, 37.0));
    let id = Id::unique("wf-intro-new");
    let resp = ui.interact(rect, id, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hov = crate::motion::hover(&ctx, id.with("h"), resp.hovered(), animated);
    let down = crate::motion::press(&ctx, id.with("d"), resp.is_pointer_button_down_on(), animated);
    let r = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.03 * down));
    let fill = mixc(mixc(pal.text, pal.app, 0.07 - 0.05 * hov), pal.app, 0.12 * down);
    p.rect(r, 8.0, fill.gamma_multiply(a), Stroke::NONE, StrokeKind::Inside);
    let label = kit::semi(14.0);
    let lw = kit::text_width(&p, "New workflow", label.clone());
    let gx = r.center().x - (lw + 22.0) / 2.0;
    icons::draw(&p, Icon::Plus, pos2(gx + 6.0, r.center().y), 14.0, pal.app.gamma_multiply(a));
    p.text(pos2(gx + 22.0, r.center().y), Align2::LEFT_CENTER, "New workflow", label, pal.app.gamma_multiply(a));
    if resp.has_focus() {
        kit::focus_ring(&p, pal, r, 8.0);
    }
    resp.clicked() && a > 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_and_smooth_stay_in_range_and_reach_the_ends() {
        assert_eq!(ramp(0.0, 1.0, 2.0), 0.0);
        assert_eq!(ramp(2.0, 1.0, 2.0), 0.5);
        assert_eq!(ramp(9.0, 1.0, 2.0), 1.0);
        assert_eq!(ramp(1.0, 1.0, 0.0), 1.0);
        for i in 0..=20 {
            let x = i as f32 / 20.0;
            assert!((0.0..=1.0).contains(&smooth(x)));
            assert!((0.0..=1.0).contains(&ease_out_cubic(x)));
        }
        assert_eq!((smooth(0.0), smooth(1.0)), (0.0, 1.0));
        assert!(ease_out_cubic(0.5) > 0.5, "ease-out starts fast");
    }

    #[test]
    fn nodes_come_in_one_after_another_and_are_all_in_before_the_highlight() {
        // Nothing before 1.2 s; then Trigger, Agent, LLM, Image, Output in that order.
        assert!((0..5).all(|i| appear(1.0, i) == 0.0));
        let mut last = 0.0;
        for i in 0..5 {
            assert!(APPEAR_AT[i] > last || i == 0);
            last = APPEAR_AT[i];
        }
        assert!(appear(1.5, TRIGGER) > 0.0 && appear(1.5, AGENT) == 0.0);
        assert!(appear(2.0, AGENT) > 0.0 && appear(2.0, LLM) == 0.0);
        assert!(appear(3.4, IMAGE) > 0.0 && appear(3.4, OUTPUT) == 0.0);
        // About 0.6 s apart, and the last one is fully in before the highlight begins.
        assert!(APPEAR_AT.windows(2).all(|w| (w[1] - w[0] - 0.6).abs() < 1e-4));
        assert!((0..5).all(|i| appear(HIGHLIGHT_FROM, i) == 1.0));
    }

    #[test]
    fn the_highlight_starts_late_and_loops_forever() {
        assert_eq!(loop_clock(0.0), None);
        assert_eq!(loop_clock(HIGHLIGHT_FROM - 0.01), None);
        assert_eq!(loop_clock(HIGHLIGHT_FROM), Some(0.0));
        let c = loop_clock(HIGHLIGHT_FROM + LOOP + 1.25).unwrap();
        assert!((c - 1.25).abs() < 1e-3, "the second loop repeats the first");
        // While the highlight moves the page repaints at once; between loops it sleeps until the next one.
        assert_eq!(next_frame(1.0), Duration::ZERO);
        assert_eq!(next_frame(HIGHLIGHT_FROM + 2.0), Duration::ZERO);
        let idle = next_frame(HIGHLIGHT_FROM + ACTIVE_LEN + 0.5);
        assert!(idle > Duration::from_millis(500) && idle < Duration::from_secs_f32(LOOP));
    }

    #[test]
    fn nodes_light_up_in_run_order_and_dark_again_before_the_loop_ends() {
        // Trigger first, then Agent, then LLM and Image together, then Output.
        assert!(glow(0.5, LIGHT[TRIGGER].0, LIGHT[TRIGGER].1) > 0.99);
        assert!(glow(0.5, LIGHT[AGENT].0, LIGHT[AGENT].1) == 0.0);
        assert!(glow(1.8, LIGHT[AGENT].0, LIGHT[AGENT].1) > 0.99);
        assert!(glow(1.8, LIGHT[LLM].0, LIGHT[LLM].1) == 0.0);
        assert!(glow(3.0, LIGHT[LLM].0, LIGHT[LLM].1) > 0.99 && glow(3.0, LIGHT[IMAGE].0, LIGHT[IMAGE].1) > 0.99);
        assert!(glow(4.3, LIGHT[OUTPUT].0, LIGHT[OUTPUT].1) > 0.99);
        // Earlier nodes have faded back by the time the next ones are lit.
        assert!(glow(3.0, LIGHT[TRIGGER].0, LIGHT[TRIGGER].1) == 0.0);
        for (on, hold) in LIGHT {
            assert!(on + LIGHT_RISE + hold + LIGHT_FALL <= ACTIVE_LEN + 1e-4);
            for i in 0..=100 {
                assert!((0.0..=1.0).contains(&glow(i as f32 * 0.06, on, hold)));
            }
        }
    }

    #[test]
    fn the_dot_arrives_as_the_next_node_lights_up() {
        for (i, (from, to, _)) in EDGES.iter().enumerate() {
            let (start, len) = DOT[i];
            assert_eq!(dot_at(start - 0.01, i), None);
            assert_eq!(dot_at(start + len + 0.01, i), None);
            assert!(dot_at(start + len / 2.0, i).is_some_and(|f| f > 0.0 && f < 1.0));
            // The dot leaves a node that is already lit and arrives where the next one's glow begins.
            assert!(start >= LIGHT[*from].0 + LIGHT_RISE - 1e-4, "the dot leaves a lit node");
            assert!((start + len - LIGHT[*to].0).abs() < 1e-4, "and arrives as the next lights up");
        }
    }

    #[test]
    fn the_picture_scales_down_on_small_windows_but_never_too_far() {
        assert_eq!(page_scale(2000.0, 1200.0), 1.15);
        assert_eq!(page_scale(1400.0, 700.0), 1.0);
        assert!(page_scale(1000.0, 700.0) < 1.0);
        assert_eq!(page_scale(100.0, 100.0), 0.5);
    }

    #[test]
    fn a_path_is_measured_and_walked_by_length() {
        let straight = Path::between(pos2(0.0, 0.0), pos2(100.0, 0.0), true);
        assert!((straight.len() - 100.0).abs() < 1e-3);
        assert!((straight.at(25.0).x - 25.0).abs() < 1e-3);
        assert_eq!(straight.at(500.0), pos2(100.0, 0.0));
        let curve = Path::between(pos2(0.0, 0.0), pos2(100.0, 200.0), false);
        assert!(curve.len() > straight.len() && curve.len() < 300.0);
        assert_eq!(curve.at(0.0), pos2(0.0, 0.0));
        let end = curve.at(curve.len());
        assert!((end.x - 100.0).abs() < 1e-2 && (end.y - 200.0).abs() < 1e-2);
        // Horizontal at both ends: the curve leaves and arrives flat.
        let (a, b) = (curve.at(2.0), curve.at(curve.len() - 2.0));
        assert!((a.y).abs() < 1.0 && (b.y - 200.0).abs() < 1.0);
    }

    #[test]
    fn ghost_ink_is_a_mix_of_the_page_and_the_text_on_any_look() {
        for dark in [true, false] {
            let pal = Palette::new(if dark { crate::theme::ThemeMode::Dark } else { crate::theme::ThemeMode::Light }, crate::theme::Accent::Blue);
            let faint = ink(&pal, 0.1);
            let strong = ink(&pal, 0.3);
            // Stronger ink is further from the page and nearer the text, and neither passes the text colour.
            let d = |a: Color32, b: Color32| (a.r() as i32 - b.r() as i32).abs();
            assert!(d(strong, pal.app) > d(faint, pal.app));
            assert!(d(strong, pal.app) < d(pal.text, pal.app));
        }
    }
}
