// Computer use, the overlay: a transparent, click-through, always-on-top window over every screen with glowing
// edge lights, the agent's own cursor and a "<name> is using your computer · Esc to stop" pill. See cu_state.rs.
// Owner: Worker 3.
//
// What it reads from CuState: agent, active, cursor, label, last_at, clicks, stopped, done, and action: a new
// action pulses the lights (through last_at), and during a Drag the cursor sticks to the real pointer instead of
// gliding. It never writes to it.
// The window is excluded from screen capture (SetWindowDisplayAffinity), so the server's own screenshots never
// show the overlay, and it lets every click through (WS_EX_TRANSPARENT), so it never gets in the way.
use crate::cu_state::{new_shared, CuAction, CuState, Shared};
use egui::epaint::{Mesh, PathShape};
use egui::text::{LayoutJob, TextFormat};
use egui::{pos2, vec2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, ViewportCommand};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

// ---------------------------------------------------------------------------------------------------------
// Win32: hand-written declarations (user32 is already linked).

mod win {
    use std::ffi::c_void;

    pub type Hwnd = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default, PartialEq, Debug)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }

    extern "system" {
        fn GetSystemMetrics(index: i32) -> i32;
        fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
        fn SetWindowDisplayAffinity(hwnd: Hwnd, affinity: u32) -> i32;
        fn GetWindowDisplayAffinity(hwnd: Hwnd, affinity: *mut u32) -> i32;
        fn SetWindowPos(hwnd: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
        fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
        fn SetWindowLongPtrW(hwnd: Hwnd, index: i32, value: isize) -> isize;
        fn WindowFromPoint(point: Point) -> Hwnd;
        fn SetLayeredWindowAttributes(hwnd: Hwnd, key: u32, alpha: u8, flags: u32) -> i32;
        fn GetLayeredWindowAttributes(hwnd: Hwnd, key: *mut u32, alpha: *mut u8, flags: *mut u32) -> i32;
    }

    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOOLWINDOW: isize = 0x80;
    const WS_EX_NOACTIVATE: isize = 0x0800_0000;
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;
    const SWP_NOSIZE: u32 = 0x1;
    const SWP_NOMOVE: u32 = 0x2;
    const SWP_NOZORDER: u32 = 0x4;
    const SWP_NOACTIVATE: u32 = 0x10;
    const SWP_FRAMECHANGED: u32 = 0x20;

    /// The whole virtual desktop (every monitor) in physical pixels: x, y, width, height.
    pub fn virtual_rect() -> (i32, i32, i32, i32) {
        // SM_XVIRTUALSCREEN 76, SM_YVIRTUALSCREEN 77, SM_CXVIRTUALSCREEN 78, SM_CYVIRTUALSCREEN 79
        let (x, y, w, h) = unsafe { (GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79)) };
        if w > 0 && h > 0 {
            (x, y, w, h)
        } else {
            // SM_CXSCREEN 0, SM_CYSCREEN 1
            unsafe { (0, 0, GetSystemMetrics(0).max(1), GetSystemMetrics(1).max(1)) }
        }
    }

    pub fn find(title: &str) -> Option<Hwnd> {
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let h = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) };
        if h.is_null() {
            None
        } else {
            Some(h)
        }
    }

    /// Once per window: out of screenshots and screen recordings, never takes focus, not in Alt+Tab.
    pub fn prepare(hwnd: Hwnd) {
        unsafe {
            // DRIFT_CU_CAPTURABLE=1 (testing only) leaves the window visible to screen capture, as a control.
            if std::env::var_os("DRIFT_CU_CAPTURABLE").is_none() {
                SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW);
            SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        }
    }

    /// Re-add the styles of `prepare` if something (winit) reset them.
    pub fn keep_styles(hwnd: Hwnd) {
        unsafe {
            // A layered window (what click-through makes it) shows nothing until its opacity is set once.
            let (mut key, mut alpha, mut flags) = (0u32, 0u8, 0u32);
            if GetLayeredWindowAttributes(hwnd, &mut key, &mut alpha, &mut flags) == 0 {
                SetLayeredWindowAttributes(hwnd, 0, 255, 2); // LWA_ALPHA
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let want = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
            if ex & want != want {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | want);
                SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            }
        }
    }

    pub fn rect_of(hwnd: Hwnd) -> Rect {
        let mut r = Rect::default();
        unsafe { GetWindowRect(hwnd, &mut r) };
        r
    }

    /// Put the window exactly over `(x, y, w, h)` and on top of everything (other always-on-top windows too).
    pub fn place(hwnd: Hwnd, (x, y, w, h): (i32, i32, i32, i32)) {
        let topmost = -1isize as Hwnd; // HWND_TOPMOST
        unsafe { SetWindowPos(hwnd, topmost, x, y, w, h, SWP_NOACTIVATE) };
    }

    pub fn raise(hwnd: Hwnd) {
        let topmost = -1isize as Hwnd;
        unsafe { SetWindowPos(hwnd, topmost, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }

    /// A one-line report for `DRIFT_CU_CHECK=1`: capture exclusion, click-through and who is under the screen centre.
    pub fn report(hwnd: Hwnd, centre: (i32, i32)) -> String {
        unsafe {
            let mut affinity = 0u32;
            GetWindowDisplayAffinity(hwnd, &mut affinity);
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let under = WindowFromPoint(Point { x: centre.0, y: centre.1 });
            format!(
                "cu-overlay: display affinity {:#x} (0x11 = hidden from capture), WS_EX_TRANSPARENT {}, WS_EX_LAYERED {}, WS_EX_NOACTIVATE {}, WS_EX_TOPMOST {}, window under the screen centre is the overlay: {}",
                affinity,
                ex & 0x20 != 0,
                ex & 0x8_0000 != 0,
                ex & WS_EX_NOACTIVATE != 0,
                ex & 0x8 != 0,
                under == hwnd
            )
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Small pure helpers (tested below).

/// Move `cur` toward `target`, frame-rate independent: after `1/rate` seconds about 63% of the way is covered.
pub fn ease_toward(cur: f32, target: f32, dt: f32, rate: f32) -> f32 {
    cur + (target - cur) * (1.0 - (-rate * dt.max(0.0)).exp())
}

/// Where the drawn cursor is this frame. It glides toward the point the agent is aiming at, but during a drag it
/// sits right on the real pointer (computer.rs updates the point at every step), so the two never drift apart.
pub fn cursor_step(cur: Pos2, goal: Pos2, dt: f32, action: CuAction) -> Pos2 {
    if action == CuAction::Drag {
        goal
    } else {
        pos2(ease_toward(cur.x, goal.x, dt, 9.0), ease_toward(cur.y, goal.y, dt, 9.0))
    }
}

/// 0 → 1, fast at first and settling softly (ripples).
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// The edge-light palette: blue → violet → cyan → back to blue. `t` wraps around (period 1). RGB in 0..255.
pub fn glow_color(t: f32) -> [f32; 3] {
    const STOPS: [[f32; 3]; 3] = [[62.0, 126.0, 255.0], [152.0, 98.0, 255.0], [44.0, 212.0, 238.0]];
    let u = t.rem_euclid(1.0) * 3.0;
    let i = (u.floor() as usize).min(2);
    let f = u - u.floor();
    let f = f * f * (3.0 - 2.0 * f);
    let (a, b) = (STOPS[i], STOPS[(i + 1) % 3]);
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f]
}

/// How long the "stopped" pill stays after Esc before the overlay fades away and closes.
const STOP_SHOW: f64 = 1.8;
/// After this many idle seconds the lights calm down (the agent is thinking, not acting).
const CALM_AFTER: f64 = 5.0;

/// What the overlay should be doing right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// 1 = fully shown, 0 = gone.
    pub show: f32,
    /// The lights are calm (no action for a while).
    pub calm: bool,
    /// Close the window once it has faded out.
    pub close: bool,
}

pub fn target(active: bool, stopped: bool, done: bool, idle: f64, stopped_for: f64) -> Target {
    if done {
        Target { show: 0.0, calm: false, close: true }
    } else if stopped {
        if stopped_for < STOP_SHOW {
            Target { show: 1.0, calm: false, close: false }
        } else {
            Target { show: 0.0, calm: false, close: true }
        }
    } else if !active {
        Target { show: 0.0, calm: false, close: false }
    } else {
        Target { show: 1.0, calm: idle > CALM_AFTER, close: false }
    }
}

/// A physical desktop pixel → egui points inside the overlay window (`origin` = the virtual desktop's top-left).
pub fn to_local(p: (f32, f32), origin: (i32, i32), ppp: f32) -> Pos2 {
    pos2((p.0 - origin.0 as f32) / ppp, (p.1 - origin.1 as f32) / ppp)
}

fn rgba(rgb: [f32; 3], a: f32) -> Color32 {
    let a = a.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied((rgb[0] * a) as u8, (rgb[1] * a) as u8, (rgb[2] * a) as u8, (a * 255.0) as u8)
}

fn fade(c: Color32, a: f32) -> Color32 {
    let a = a.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (c.a() as f32 * a) as u8)
}

// ---------------------------------------------------------------------------------------------------------
// Drawing.

/// Rings of the edge light, from the screen edge inward: (inset in points, strength). A bright hairline, a close
/// glow, then a long soft falloff: thin and elegant, never a thick border.
const RINGS: [(f32, f32); 6] = [(0.0, 1.0), (2.0, 0.92), (7.0, 0.6), (18.0, 0.3), (40.0, 0.12), (72.0, 0.0)];

/// The light along all four edges: one gradient mesh whose colour flows around the screen.
fn glow_mesh(screen: Rect, t: f64, intensity: f32) -> Mesh {
    const N: usize = 40; // samples per side
    let total = 4 * N;
    let limit = screen.width().min(screen.height()) * 0.45;
    let mut mesh = Mesh::default();
    for (inset, strength) in RINGS {
        let d = inset.min(limit);
        let c = [
            pos2(screen.left() + d, screen.top() + d),
            pos2(screen.right() - d, screen.top() + d),
            pos2(screen.right() - d, screen.bottom() - d),
            pos2(screen.left() + d, screen.bottom() - d),
        ];
        for i in 0..total {
            let (side, j) = (i / N, (i % N) as f32 / N as f32);
            let p = c[side].lerp(c[(side + 1) % 4], j);
            let s = i as f32 / total as f32;
            let rgb = glow_color(s + (t * 0.045) as f32);
            // Brighter patches travel around the screen, so it looks alive and not like a flat border.
            let wave = 0.74 + 0.26 * ((s * 3.0 - (t * 0.22) as f32) * std::f32::consts::TAU).sin();
            mesh.colored_vertex(p, rgba(rgb, strength * intensity * wave));
        }
    }
    for ring in 0..RINGS.len() - 1 {
        for i in 0..total {
            let i2 = (i + 1) % total;
            let (a, b) = ((ring * total + i) as u32, (ring * total + i2) as u32);
            let (c, d) = (((ring + 1) * total + i2) as u32, ((ring + 1) * total + i) as u32);
            mesh.add_triangle(a, b, c);
            mesh.add_triangle(a, c, d);
        }
    }
    mesh
}

/// The classic arrow, tip at (0, 0), in points before scaling. Concave: filled as triangles (ARROW_TRIS).
const ARROW: [[f32; 2]; 7] = [[0.0, 0.0], [0.0, 16.0], [4.2, 12.6], [7.2, 19.2], [10.0, 17.9], [7.0, 11.4], [11.8, 11.4]];
const ARROW_TRIS: [[u32; 3]; 5] = [[0, 1, 2], [0, 2, 5], [0, 5, 6], [2, 3, 4], [2, 4, 5]];

/// The agent's cursor: black arrow, white outline, soft blue halo; tilted like the reference.
fn draw_cursor(p: &Painter, tip: Pos2, a: f32, t: f64) {
    let tilt = (-22.0f32).to_radians();
    let (sin, cos) = tilt.sin_cos();
    let scale = 1.85;
    let map = |v: [f32; 2]| pos2(tip.x + (v[0] * cos - v[1] * sin) * scale, tip.y + (v[0] * sin + v[1] * cos) * scale);
    // The halo: a radial fan, blue in the middle of the arrow and fading to nothing.
    let centre = map([4.6, 9.0]);
    let breath = 1.0 + 0.06 * (t * 2.4).sin() as f32;
    let radius = 44.0 * breath;
    let blue = [88.0, 150.0, 255.0];
    let mut halo = Mesh::default();
    halo.colored_vertex(centre, rgba(blue, 0.62 * a));
    let seg = 36u32;
    for i in 0..seg {
        let ang = i as f32 / seg as f32 * std::f32::consts::TAU;
        halo.colored_vertex(centre + vec2(ang.cos(), ang.sin()) * radius, rgba(blue, 0.0));
    }
    for i in 0..seg {
        halo.add_triangle(0, 1 + i, 1 + (i + 1) % seg);
    }
    p.add(Shape::mesh(halo));
    // A tighter, brighter core under the arrow.
    p.circle_filled(centre, 13.0, rgba([120.0, 170.0, 255.0], 0.2 * a));
    let pts: Vec<Pos2> = ARROW.iter().map(|v| map(*v)).collect();
    p.add(Shape::Path(PathShape::closed_line(pts.clone(), Stroke::new(4.2, fade(Color32::WHITE, a)))));
    let mut fill = Mesh::default();
    for q in &pts {
        fill.colored_vertex(*q, fade(Color32::from_rgb(10, 10, 14), a));
    }
    for tri in ARROW_TRIS {
        fill.add_triangle(tri[0], tri[1], tri[2]);
    }
    p.add(Shape::mesh(fill));
}

const RIPPLE_SECS: f64 = 0.7;

/// A click ripple: a ring that opens and fades, with a faint disc inside.
fn draw_ripple(p: &Painter, at: Pos2, age: f64, a: f32) {
    let k = ease_out_cubic((age / RIPPLE_SECS) as f32);
    let left = 1.0 - k;
    let r = 9.0 + 44.0 * k;
    p.circle_filled(at, r * 0.8, rgba([90.0, 150.0, 255.0], 0.22 * left * a));
    p.circle_stroke(at, r, Stroke::new(1.5 + 2.8 * left, rgba([130.0, 185.0, 255.0], left.sqrt() * a)));
    p.circle_stroke(at, r * 0.62, Stroke::new(1.0 + 1.6 * left, rgba([60.0, 220.0, 240.0], 0.8 * left * a)));
}

/// The glass pill at the top centre.
fn draw_pill(p: &Painter, screen: Rect, s: &CuState, a: f32, t: f64) {
    let agent = if s.agent.trim().is_empty() { "Your agent" } else { s.agent.trim() };
    let (head_tail, accent) = if s.stopped {
        (" was stopped \u{b7} you are back in control", [255.0, 176.0, 64.0])
    } else {
        (" is using your computer \u{b7} Esc to stop", glow_color((t * 0.045) as f32))
    };
    let white = Color32::from_rgb(244, 246, 252);
    let soft = Color32::from_rgb(176, 184, 206);
    let mut head = LayoutJob::default();
    head.append(agent, 0.0, TextFormat { font_id: FontId::proportional(17.0), color: fade(white, a), ..Default::default() });
    head.append(head_tail, 0.0, TextFormat { font_id: FontId::proportional(17.0), color: fade(soft, a), ..Default::default() });
    let head = p.layout_job(head);
    let sub_text = if s.stopped { String::new() } else { s.label.trim().to_string() };
    let sub = (!sub_text.is_empty()).then(|| p.layout_no_wrap(sub_text, FontId::proportional(14.0), fade(Color32::from_rgb(140, 150, 178), a)));
    let text_w = head.size().x.max(sub.as_ref().map_or(0.0, |g| g.size().x));
    let text_h = head.size().y + sub.as_ref().map_or(0.0, |g| g.size().y + 2.0);
    let (pad_x, pad_y, dot_w) = (24.0, 13.0, 26.0);
    let size = vec2(pad_x * 2.0 + dot_w + text_w, pad_y * 2.0 + text_h);
    let rect = Rect::from_min_size(pos2(screen.center().x - size.x / 2.0, screen.top() + 28.0), size);
    let radius = (size.y / 2.0).min(26.0);
    // Soft shadow, glass body, hairline border and a faint top highlight.
    for (grow, alpha) in [(14.0, 10), (8.0, 16), (3.0, 26)] {
        p.rect_filled(rect.expand(grow), radius + grow, fade(Color32::from_rgba_unmultiplied(4, 6, 16, alpha), a));
    }
    p.rect_filled(rect, radius, fade(Color32::from_rgba_unmultiplied(18, 20, 34, 214), a));
    p.rect_stroke(rect, radius, Stroke::new(1.0, rgba([200.0, 215.0, 255.0], 0.20 * a)), StrokeKind::Inside);
    p.line_segment(
        [rect.left_top() + vec2(radius * 0.7, 1.5), rect.right_top() + vec2(-radius * 0.7, 1.5)],
        Stroke::new(1.0, fade(Color32::from_white_alpha(34), a)),
    );
    // The status dot, breathing.
    let dot = pos2(rect.left() + pad_x + 5.0, rect.center().y);
    let pulse = 0.5 + 0.5 * (t * 3.0).sin() as f32;
    p.circle_filled(dot, 5.0 + 5.0 * pulse, rgba(accent, 0.20 * (1.0 - pulse * 0.6) * a));
    p.circle_filled(dot, 4.2, rgba(accent, a));
    let x = rect.left() + pad_x + dot_w;
    let mut y = rect.top() + pad_y;
    let head_h = head.size().y;
    p.galley(pos2(x, y), head, Color32::WHITE);
    y += head_h + 2.0;
    if let Some(sub) = sub {
        p.galley(pos2(x, y), sub, Color32::WHITE);
    }
}

// ---------------------------------------------------------------------------------------------------------
// The window.

/// Demo-only extras: a fake desktop behind the glass for the saved picture, and the picture itself.
struct Demo {
    shot: Option<PathBuf>,
    /// Set by the script when the picture should be taken.
    take: Arc<AtomicBool>,
    requested: bool,
}

struct Overlay {
    state: Shared,
    title: String,
    hwnd: Option<win::Hwnd>,
    prepared: bool,
    ready: bool,
    placed_at: f64,
    raised_at: f64,
    checked: bool,
    // Animation.
    show: f32,
    calm: f32,
    pulse: f32,
    cursor: Option<Pos2>,
    seen_last_at: f64,
    seen_clicks: u64,
    ripples: Vec<(f64, Pos2)>,
    stopped_since: Option<f64>,
    closing: bool,
    demo: Option<Demo>,
}

impl Overlay {
    fn new(state: Shared, title: String, demo: Option<Demo>) -> Self {
        let (clicks, last_at) = {
            let s = lock(&state);
            (s.clicks, s.last_at)
        };
        Overlay {
            state,
            title,
            hwnd: None,
            prepared: false,
            ready: false,
            placed_at: -10.0,
            raised_at: 0.0,
            checked: false,
            show: 0.0,
            calm: 0.0,
            pulse: 0.0,
            cursor: None,
            seen_last_at: last_at,
            seen_clicks: clicks,
            ripples: Vec::new(),
            stopped_since: None,
            closing: false,
            demo,
        }
    }

    /// Find our window, hide it from capture, and keep it exactly over the whole virtual desktop.
    fn attach(&mut self, t: f64, ppp: f32, content: Rect) {
        if self.hwnd.is_none() {
            self.hwnd = win::find(&self.title);
        }
        let Some(h) = self.hwnd else {
            // Could not find our own window (should not happen): draw anyway rather than show nothing.
            self.ready = t > 1.5;
            return;
        };
        if !self.prepared {
            win::prepare(h);
            self.prepared = true;
        }
        win::keep_styles(h); // winit rewrites the window styles now and then
        let want = win::virtual_rect();
        let r = win::rect_of(h);
        let at_place = r == win::Rect { left: want.0, top: want.1, right: want.0 + want.2, bottom: want.1 + want.3 };
        let drawn_w = (content.width() * ppp).round() as i32;
        let drawn_h = (content.height() * ppp).round() as i32;
        let sized = (drawn_w - want.2).abs() <= 2 && (drawn_h - want.3).abs() <= 2;
        if !at_place && t - self.placed_at > 0.25 {
            win::place(h, want);
            self.placed_at = t;
        }
        self.ready = at_place && sized;
        // Other always-on-top windows can appear later: claim the top again now and then.
        if t - self.raised_at > 2.0 {
            win::raise(h);
            self.raised_at = t;
        }
        if self.ready && !self.checked && t > 2.5 && std::env::var_os("DRIFT_CU_CHECK").is_some() {
            self.checked = true;
            eprintln!("{} | size {}x{} at {},{} | ppp {}", win::report(h, (want.0 + want.2 / 2, want.1 + want.3 / 2)), want.2, want.3, want.0, want.1, ppp);
        }
    }

    fn step(&mut self, ctx: &egui::Context, t: f64, dt: f32, s: &CuState, origin: (i32, i32), ppp: f32) {
        let now = crate::model::now_secs();
        let idle = if s.last_at > 0.0 { (now - s.last_at).max(0.0) } else { 0.0 };
        if s.stopped && self.stopped_since.is_none() {
            self.stopped_since = Some(t);
        }
        let stopped_for = self.stopped_since.map_or(0.0, |t0| t - t0);
        let tg = target(s.active, s.stopped, s.done, idle, stopped_for);
        let rate = if tg.show > self.show { 4.5 } else { 6.0 };
        self.show = ease_toward(self.show, tg.show, dt, rate);
        self.calm = ease_toward(self.calm, if tg.calm { 1.0 } else { 0.0 }, dt, 1.6);
        // Every new action pulses the lights.
        if s.last_at != self.seen_last_at {
            self.seen_last_at = s.last_at;
            self.pulse = 1.0;
        }
        self.pulse = ease_toward(self.pulse, 0.0, dt, 2.2);
        // The cursor glides to where the agent will click; the first point just appears there. During a drag it
        // follows the real pointer exactly.
        if let Some(c) = s.cursor {
            let goal = to_local(c, origin, ppp);
            self.cursor = Some(match self.cursor {
                None => goal,
                Some(cur) => cursor_step(cur, goal, dt, s.action),
            });
        }
        if s.clicks > self.seen_clicks {
            if let (Some(c), true) = (s.cursor, s.clicks - self.seen_clicks <= 3) {
                self.ripples.push((t, to_local(c, origin, ppp)));
            }
            self.seen_clicks = s.clicks;
        }
        self.ripples.retain(|(t0, _)| t - t0 < RIPPLE_SECS);
        if tg.close && self.show < 0.01 && !self.closing {
            self.closing = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn paint(&self, ui: &egui::Ui, t: f64, s: &CuState) {
        let screen = ui.ctx().content_rect();
        let p = ui.painter().clone();
        let a = self.show;
        if let Some(demo) = &self.demo {
            if demo.shot.is_some() {
                paint_fake_desktop(&p, screen);
            }
        }
        if a < 0.004 || !self.ready {
            return;
        }
        let level = (1.0 - 0.45 * self.calm) * (0.92 + 0.08 * (t * 1.7).sin() as f32);
        let intensity = (a * level + self.pulse * 0.32 * a).clamp(0.0, 1.15);
        p.add(Shape::mesh(glow_mesh(screen, t, intensity)));
        for (t0, at) in &self.ripples {
            draw_ripple(&p, *at, t - t0, a);
        }
        if let Some(c) = self.cursor {
            draw_cursor(&p, c, a, t);
        }
        draw_pill(&p, screen, s, a, t);
    }
}

fn lock(state: &Shared) -> std::sync::MutexGuard<'_, CuState> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

impl eframe::App for Overlay {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let (t, dt, ppp) = ctx.input(|i| (i.time, i.unstable_dt.clamp(0.0, 0.1), i.pixels_per_point));
        let content = ctx.content_rect();
        self.attach(t, ppp, content);
        let origin = {
            let v = win::virtual_rect();
            (v.0, v.1)
        };
        let s = lock(&self.state).clone();
        self.step(&ctx, t, dt, &s, origin, ppp);
        self.paint(ui, t, &s);
        // The demo's picture: taken once, when the script says the moment is right.
        if let Some(demo) = &mut self.demo {
            if !demo.requested && demo.take.load(Ordering::Relaxed) {
                demo.requested = true;
                if let Some(path) = demo.shot.clone() {
                    ctx.request_screenshot(move |img| save_picture(&img, &path));
                }
            }
        }
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
}

fn save_picture(img: &egui::ColorImage, path: &PathBuf) {
    let (w, h) = (img.width() as u32, img.height() as u32);
    // The demo paints an opaque backdrop, so premultiplied and plain colours are the same here.
    match image::save_buffer(path, img.as_raw(), w, h, image::ColorType::Rgba8) {
        Ok(()) => eprintln!("cu-overlay: saved {}", path.display()),
        Err(e) => eprintln!("cu-overlay: could not save {}: {e}", path.display()),
    }
}

const DEMO_P1: (f32, f32) = (0.36, 0.42);
const DEMO_P2: (f32, f32) = (0.64, 0.62);

/// A made-up dark desktop with one window, drawn only behind the demo's saved picture (the transparent overlay
/// cannot be photographed on its own, and a screen capture is blocked by design).
fn paint_fake_desktop(p: &Painter, screen: Rect) {
    let (w, h) = (screen.width(), screen.height());
    let mut bg = Mesh::default();
    bg.colored_vertex(screen.left_top(), Color32::from_rgb(14, 18, 30));
    bg.colored_vertex(screen.right_top(), Color32::from_rgb(22, 24, 44));
    bg.colored_vertex(screen.right_bottom(), Color32::from_rgb(18, 28, 46));
    bg.colored_vertex(screen.left_bottom(), Color32::from_rgb(10, 14, 24));
    bg.add_triangle(0, 1, 2);
    bg.add_triangle(0, 2, 3);
    p.add(Shape::mesh(bg));
    let win = Rect::from_min_max(pos2(screen.left() + w * 0.17, screen.top() + h * 0.2), pos2(screen.left() + w * 0.83, screen.top() + h * 0.86));
    p.rect_filled(win.translate(vec2(0.0, 10.0)).expand(6.0), 16.0, Color32::from_black_alpha(60));
    p.rect_filled(win, 12.0, Color32::from_rgb(33, 37, 56));
    p.rect_stroke(win, 12.0, Stroke::new(1.0, Color32::from_white_alpha(22)), StrokeKind::Inside);
    let bar = Rect::from_min_size(win.min, vec2(win.width(), 38.0));
    p.rect_filled(bar, 12.0, Color32::from_rgb(40, 45, 68));
    for (i, c) in [(255u8, 96u8, 92u8), (255, 189, 68), (0, 202, 78)].iter().enumerate() {
        p.circle_filled(bar.left_center() + vec2(20.0 + i as f32 * 20.0, 0.0), 6.0, Color32::from_rgb(c.0, c.1, c.2));
    }
    // Skeleton content: lines of text, a search box where the demo clicks first, a button where it clicks second.
    for (i, len) in [0.5f32, 0.38, 0.56, 0.3, 0.46].iter().enumerate() {
        let y = win.top() + 70.0 + i as f32 * 30.0;
        p.rect_filled(Rect::from_min_size(pos2(win.left() + 40.0, y), vec2(win.width() * len, 10.0)), 5.0, Color32::from_white_alpha(20));
    }
    let search = Rect::from_center_size(pos2(screen.left() + w * DEMO_P1.0, screen.top() + h * DEMO_P1.1), vec2(w * 0.24, 38.0));
    p.rect_filled(search, 10.0, Color32::from_rgb(24, 27, 42));
    p.rect_stroke(search, 10.0, Stroke::new(1.0, Color32::from_white_alpha(40)), StrokeKind::Inside);
    let btn = Rect::from_center_size(pos2(screen.left() + w * DEMO_P2.0, screen.top() + h * DEMO_P2.1), vec2(120.0, 40.0));
    p.rect_filled(btn, 10.0, Color32::from_rgb(52, 104, 220));
}

fn viewport(title: &str) -> egui::ViewportBuilder {
    let (x, y, w, h) = win::virtual_rect();
    egui::ViewportBuilder::default()
        .with_title(title)
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_mouse_passthrough(true)
        .with_taskbar(false)
        .with_active(false)
        .with_resizable(false)
        // Placed exactly (in physical pixels) by Overlay::attach once the window exists.
        .with_position([x as f32, y as f32])
        .with_inner_size([w as f32, h as f32])
}

fn run_with(state: Shared, demo: Option<Demo>) -> eframe::Result<()> {
    let title = format!("Drift computer use overlay {}", std::process::id());
    let options = eframe::NativeOptions { viewport: viewport(&title), ..Default::default() };
    let t = title.clone();
    eframe::run_native(&title, options, Box::new(move |_cc| Ok(Box::new(Overlay::new(state, t, demo)))))
}

/// Shows the overlay for `state` on the calling (main) thread until `state.done`, then returns.
pub fn run(state: Shared) -> eframe::Result<()> {
    run_with(state, None)
}

/// `drift.exe --cu-overlay-demo [png]`: the overlay with a scripted agent (moves, clicks, typing) for a few
/// seconds, so it can be seen and checked without any AI. With a path, saves a picture of it there.
pub fn demo(shot: Option<PathBuf>) -> eframe::Result<()> {
    let state = new_shared("Claude");
    let take = Arc::new(AtomicBool::new(false));
    let (st, tk) = (state.clone(), take.clone());
    std::thread::spawn(move || demo_script(&st, &tk));
    run_with(state, Some(Demo { shot, take, requested: false }))
}

/// The scripted "agent": about six seconds of looking, moving, clicking twice and typing.
fn demo_script(state: &Shared, take: &AtomicBool) {
    let (vx, vy, vw, vh) = win::virtual_rect();
    let at = |f: (f32, f32)| (vx as f32 + f.0 * vw as f32, vy as f32 + f.1 * vh as f32);
    let act = |action: CuAction, label: &str, cursor: Option<(f32, f32)>, click: bool| {
        let mut s = lock(state);
        s.active = true;
        s.action = action;
        s.label = label.to_string();
        if cursor.is_some() {
            s.cursor = cursor;
        }
        if click {
            s.clicks += 1;
        }
        s.last_at = crate::model::now_secs();
    };
    let wait = |ms: u64| std::thread::sleep(Duration::from_millis(ms));
    wait(500);
    act(CuAction::Screenshot, "Looking at the screen", None, false);
    wait(900);
    act(CuAction::Move, "Moving to the search box", Some(at(DEMO_P1)), false);
    wait(1000);
    act(CuAction::Click, "Clicking the search box", Some(at(DEMO_P1)), true);
    wait(800);
    act(CuAction::Move, "Moving to Search", Some(at(DEMO_P2)), false);
    wait(900);
    act(CuAction::Click, "Clicking Search", Some(at(DEMO_P2)), true);
    wait(250);
    take.store(true, Ordering::Relaxed);
    wait(500);
    act(CuAction::Type, "Typing \u{201c}quarterly report\u{201d}", None, false);
    wait(1000);
    lock(state).done = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_glides_without_overshoot() {
        let mut x = 0.0;
        let mut last = 0.0;
        for _ in 0..120 {
            x = ease_toward(x, 100.0, 1.0 / 60.0, 9.0);
            assert!(x >= last && x <= 100.0, "monotone and never past the target");
            last = x;
        }
        assert!(x > 99.0, "arrives within about two seconds");
        // A long frame cannot overshoot either, and zero time does nothing.
        assert!(ease_toward(0.0, 10.0, 5.0, 9.0) <= 10.0);
        assert_eq!(ease_toward(3.0, 10.0, 0.0, 9.0), 3.0);
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!(ease_out_cubic(0.5) > 0.5);
    }

    #[test]
    fn cursor_glides_normally_and_sticks_to_the_pointer_while_dragging() {
        let (cur, goal) = (pos2(0.0, 0.0), pos2(100.0, 50.0));
        // A click or move: one frame covers part of the way, never all of it.
        for action in [CuAction::Move, CuAction::Click, CuAction::Type] {
            let p = cursor_step(cur, goal, 1.0 / 60.0, action);
            assert!(p.x > 0.0 && p.x < 100.0 && p.y > 0.0 && p.y < 50.0, "{action:?}");
        }
        // A drag: exactly on the point, whatever the frame time.
        assert_eq!(cursor_step(cur, goal, 1.0 / 60.0, CuAction::Drag), goal);
        assert_eq!(cursor_step(cur, goal, 0.0, CuAction::Drag), goal);
    }

    #[test]
    fn glow_colour_wraps_and_stays_in_range() {
        assert_eq!(glow_color(0.0), glow_color(1.0));
        assert_eq!(glow_color(0.25), glow_color(1.25));
        for i in 0..200 {
            let c = glow_color(i as f32 / 37.0);
            assert!(c.iter().all(|v| (0.0..=255.0).contains(v)));
        }
        // Blue at the start, violet a third in, cyan two thirds in.
        let (a, b, c) = (glow_color(0.0), glow_color(1.0 / 3.0), glow_color(2.0 / 3.0));
        assert!(a[2] > a[0] && b[0] > b[1] && c[1] > c[0]);
    }

    #[test]
    fn overlay_shows_while_active_and_closes_on_done_or_stop() {
        // Nothing acted yet: nothing to see, and no reason to close.
        assert_eq!(target(false, false, false, 0.0, 0.0), Target { show: 0.0, calm: false, close: false });
        // Acting: shown; calm only after a few idle seconds.
        assert_eq!(target(true, false, false, 1.0, 0.0), Target { show: 1.0, calm: false, close: false });
        assert!(target(true, false, false, 9.0, 0.0).calm);
        // Done: fade out and close.
        assert_eq!(target(true, false, true, 0.0, 0.0), Target { show: 0.0, calm: false, close: true });
        // Esc: the pill says so for a moment, then it goes.
        assert_eq!(target(true, true, false, 0.0, 0.5).show, 1.0);
        assert!(!target(true, true, false, 0.0, 0.5).close);
        assert!(target(true, true, false, 0.0, 3.0).close);
    }

    #[test]
    fn desktop_pixels_map_to_overlay_points() {
        // A second monitor to the left (negative origin) and a 150% display.
        let p = to_local((-1500.0, 300.0), (-1920, 0), 1.5);
        assert_eq!((p.x, p.y), (280.0, 200.0));
        let p = to_local((100.0, 50.0), (0, 0), 1.0);
        assert_eq!((p.x, p.y), (100.0, 50.0));
    }

    #[test]
    fn glow_mesh_is_well_formed() {
        let m = glow_mesh(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 500.0)), 3.0, 1.0);
        assert_eq!(m.vertices.len(), 6 * 160);
        assert!(m.indices.iter().all(|i| (*i as usize) < m.vertices.len()));
        // The outermost ring is the brightest, the innermost is fully clear.
        assert!(m.vertices[0].color.a() > 150);
        assert_eq!(m.vertices[5 * 160].color.a(), 0);
    }
}
