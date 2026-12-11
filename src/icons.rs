// Small line icons drawn with the painter (no fonts needed).
use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Close,
    Expand,
    More,
    Plus,
    Minus,
    Send,
    Search,
    Gear,
    Sidebar,
    Chat,
    Note,
    Focus,
    Fit,
    Home,
    Bin,
    Undo,
    Redo,
    Help,
    Terminal,
    Globe,
    Many,
    Link,
    Check,
    ChevronRight,
    ChevronDown,
    Appearance,
    Motion,
    Ai,
    Download,
    Info,
    /// The canvas: a frame with a card and a dot grid.
    Canvas,
    /// The agents: a friendly robot head.
    Agents,
    /// A funnel for filtering lists.
    Filter,
    /// Linked steps: a workflow.
    Workflow,
    /// A folder: a project.
    Folder,
}

pub fn draw(p: &Painter, icon: Icon, c: Pos2, s: f32, col: Color32) {
    let st = Stroke::new(1.4, col);
    let h = s / 2.0;
    match icon {
        Icon::Close => {
            let d = h * 0.6;
            p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], st);
            p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], st);
        }
        Icon::Plus => {
            let d = h * 0.7;
            p.line_segment([c + vec2(-d, 0.0), c + vec2(d, 0.0)], st);
            p.line_segment([c + vec2(0.0, -d), c + vec2(0.0, d)], st);
        }
        Icon::Minus => {
            let d = h * 0.7;
            p.line_segment([c + vec2(-d, 0.0), c + vec2(d, 0.0)], st);
        }
        Icon::More => {
            for dx in [-h * 0.6, 0.0, h * 0.6] {
                p.circle_filled(c + vec2(dx, 0.0), 1.4, col);
            }
        }
        Icon::Expand => {
            let d = h * 0.65;
            p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], st);
            p.line_segment([c + vec2(d * 0.1, -d), c + vec2(d, -d)], st);
            p.line_segment([c + vec2(d, -d), c + vec2(d, -d * 0.1)], st);
            p.line_segment([c + vec2(-d, d * 0.1), c + vec2(-d, d)], st);
            p.line_segment([c + vec2(-d, d), c + vec2(-d * 0.1, d)], st);
        }
        Icon::Send => {
            let d = h * 0.6;
            p.line_segment([c + vec2(0.0, d), c + vec2(0.0, -d)], Stroke::new(1.8, col));
            p.line_segment([c + vec2(-d * 0.8, -d * 0.1), c + vec2(0.0, -d)], Stroke::new(1.8, col));
            p.line_segment([c + vec2(d * 0.8, -d * 0.1), c + vec2(0.0, -d)], Stroke::new(1.8, col));
        }
        Icon::Search => {
            p.circle_stroke(c + vec2(-h * 0.15, -h * 0.15), h * 0.45, st);
            p.line_segment([c + vec2(h * 0.2, h * 0.2), c + vec2(h * 0.65, h * 0.65)], st);
        }
        Icon::Gear => {
            // A toothed ring with a hole: eight teeth.
            let (ro, ri) = (h * 0.8, h * 0.6);
            let mut pts = Vec::with_capacity(32);
            for i in 0..8 {
                let a0 = i as f32 * std::f32::consts::TAU / 8.0;
                for (r, da) in [(ri, -0.34f32), (ro, -0.2), (ro, 0.2), (ri, 0.34)] {
                    let a = a0 + da;
                    pts.push(c + vec2(a.cos(), a.sin()) * r);
                }
            }
            p.add(egui::Shape::closed_line(pts, st));
            p.circle_stroke(c, h * 0.27, st);
        }
        Icon::Sidebar => {
            let r = Rect::from_center_size(c, vec2(s * 0.8, s * 0.66));
            p.rect_stroke(r, 2.0, st, egui::StrokeKind::Middle);
            p.line_segment([pos2(r.min.x + r.width() * 0.36, r.min.y), pos2(r.min.x + r.width() * 0.36, r.max.y)], st);
        }
        Icon::Chat => {
            let r = Rect::from_center_size(c - vec2(0.0, h * 0.1), vec2(s * 0.75, s * 0.55));
            p.rect_stroke(r, 3.0, st, egui::StrokeKind::Middle);
            p.line_segment([pos2(r.min.x + 3.0, r.max.y), pos2(r.min.x + 2.0, r.max.y + h * 0.35)], st);
        }
        Icon::Note => {
            let r = Rect::from_center_size(c, vec2(s * 0.6, s * 0.75));
            p.rect_stroke(r, 2.0, st, egui::StrokeKind::Middle);
            for i in 0..3 {
                let y = r.min.y + r.height() * (0.3 + i as f32 * 0.2);
                p.line_segment([pos2(r.min.x + 2.5, y), pos2(r.max.x - 2.5, y)], Stroke::new(1.0, col));
            }
        }
        Icon::Focus => {
            let g = s * 0.08;
            let q = h * 0.7;
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let mn = c + vec2(if dx < 0.0 { -q } else { g }, if dy < 0.0 { -q } else { g });
                let r = Rect::from_min_size(mn, vec2(q - g, q - g));
                p.rect_stroke(r, 1.5, st, egui::StrokeKind::Middle);
            }
        }
        Icon::Fit => {
            let d = h * 0.7;
            let e = h * 0.35;
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let k = c + vec2(d * sx, d * sy);
                p.line_segment([k, k - vec2(e * sx, 0.0)], st);
                p.line_segment([k, k - vec2(0.0, e * sy)], st);
            }
        }
        Icon::Home => {
            let d = h * 0.65;
            p.line_segment([c + vec2(-d, -d * 0.1), c + vec2(0.0, -d)], st);
            p.line_segment([c + vec2(d, -d * 0.1), c + vec2(0.0, -d)], st);
            let r = Rect::from_min_max(c + vec2(-d * 0.7, -d * 0.2), c + vec2(d * 0.7, d));
            p.rect_stroke(r, 1.0, st, egui::StrokeKind::Middle);
        }
        Icon::Bin => {
            let d = h * 0.6;
            p.line_segment([c + vec2(-d, -d * 0.6), c + vec2(d, -d * 0.6)], st);
            let r = Rect::from_min_max(c + vec2(-d * 0.7, -d * 0.6), c + vec2(d * 0.7, d));
            p.rect_stroke(r, 1.5, st, egui::StrokeKind::Middle);
            p.line_segment([c + vec2(-d * 0.3, -d * 0.6), c + vec2(-d * 0.3, -d)], st);
            p.line_segment([c + vec2(d * 0.3, -d * 0.6), c + vec2(d * 0.3, -d)], st);
        }
        Icon::Undo | Icon::Redo => {
            let flip = if icon == Icon::Redo { -1.0 } else { 1.0 };
            let r = h * 0.5;
            let centre = c + vec2(0.0, h * 0.15);
            let pts: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = std::f32::consts::PI * (1.0 + i as f32 / 12.0);
                    centre + vec2(-a.cos() * r * flip, a.sin() * r)
                })
                .collect();
            for w in pts.windows(2) {
                p.line_segment([w[0], w[1]], st);
            }
            let tip = pts[0];
            p.line_segment([tip, tip + vec2(r * 0.55 * flip, -r * 0.1)], st);
            p.line_segment([tip, tip + vec2(r * 0.1 * flip, -r * 0.6)], st);
        }
        Icon::Terminal => {
            let r = Rect::from_center_size(c, vec2(s * 0.8, s * 0.64));
            p.rect_stroke(r, 2.0, st, egui::StrokeKind::Middle);
            let a = r.min + vec2(r.width() * 0.2, r.height() * 0.3);
            p.line_segment([a, a + vec2(h * 0.25, h * 0.18)], st);
            p.line_segment([a + vec2(h * 0.25, h * 0.18), a + vec2(0.0, h * 0.36)], st);
            p.line_segment([a + vec2(h * 0.4, h * 0.4), a + vec2(h * 0.75, h * 0.4)], st);
        }
        Icon::Globe => {
            p.circle_stroke(c, h * 0.62, st);
            p.line_segment([c - vec2(h * 0.62, 0.0), c + vec2(h * 0.62, 0.0)], st);
            p.line_segment([c - vec2(0.0, h * 0.62), c + vec2(0.0, h * 0.62)], st);
            let e = Rect::from_center_size(c, vec2(h * 0.6, h * 1.24));
            p.rect_stroke(e, h * 0.3, Stroke::new(1.0, col), egui::StrokeKind::Middle);
        }
        Icon::Link => {
            // Three dots joined: chats connected.
            let a = c + vec2(-h * 0.6, h * 0.35);
            let b = c + vec2(0.0, -h * 0.45);
            let d = c + vec2(h * 0.6, h * 0.35);
            p.line_segment([a, b], st);
            p.line_segment([b, d], st);
            p.line_segment([d, a], st);
            for q in [a, b, d] {
                p.circle_filled(q, 2.2, col);
            }
        }
        Icon::Many => {
            for (i, dy) in [-0.35f32, 0.0, 0.35].iter().enumerate() {
                let y = c.y + dy * h * 1.4;
                p.circle_filled(pos2(c.x - h * 0.55, y), 1.6, col);
                let len = [0.9, 0.7, 0.8][i];
                p.line_segment([pos2(c.x - h * 0.3, y), pos2(c.x - h * 0.3 + h * len, y)], st);
            }
        }
        Icon::Check => {
            let d = h * 0.55;
            let w = Stroke::new(1.9, col);
            p.line_segment([c + vec2(-d * 0.95, d * 0.05), c + vec2(-d * 0.3, d * 0.7)], w);
            p.line_segment([c + vec2(-d * 0.3, d * 0.7), c + vec2(d * 1.0, -d * 0.65)], w);
        }
        Icon::ChevronRight | Icon::ChevronDown => {
            let q = h * 0.32;
            let pts = if icon == Icon::ChevronRight {
                [c + vec2(-q * 0.6, -q * 1.3), c + vec2(q * 0.8, 0.0), c + vec2(-q * 0.6, q * 1.3)]
            } else {
                [c + vec2(-q * 1.3, -q * 0.6), c + vec2(0.0, q * 0.8), c + vec2(q * 1.3, -q * 0.6)]
            };
            p.line_segment([pts[0], pts[1]], st);
            p.line_segment([pts[1], pts[2]], st);
        }
        Icon::Appearance => {
            // A circle, half filled: light and dark.
            let r = h * 0.68;
            p.circle_stroke(c, r, st);
            let half: Vec<Pos2> = (0..=12).map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 12.0;
                c + vec2(a.cos(), a.sin()) * r * 0.96
            }).collect();
            p.add(egui::Shape::convex_polygon(half, col, Stroke::NONE));
        }
        Icon::Motion => {
            // A wave.
            let pts: Vec<Pos2> = (0..=16).map(|i| {
                let t = i as f32 / 16.0;
                c + vec2((t - 0.5) * h * 1.6, (t * std::f32::consts::TAU * 1.0).sin() * h * 0.38)
            }).collect();
            p.add(egui::Shape::line(pts, st));
            p.circle_filled(c + vec2(h * 0.8, 0.0), 1.4, col);
        }
        Icon::Ai => {
            // A four-point sparkle, and a small one.
            let r = h * 0.78;
            let k = r * 0.26;
            let pts = vec![c + vec2(0.0, -r), c + vec2(k, -k), c + vec2(r, 0.0), c + vec2(k, k), c + vec2(0.0, r), c + vec2(-k, k), c + vec2(-r, 0.0), c + vec2(-k, -k)];
            p.add(egui::Shape::closed_line(pts, st));
        }
        Icon::Download => {
            let d = h * 0.62;
            p.line_segment([c + vec2(0.0, -d), c + vec2(0.0, d * 0.35)], st);
            p.line_segment([c + vec2(-d * 0.55, -d * 0.2), c + vec2(0.0, d * 0.35)], st);
            p.line_segment([c + vec2(d * 0.55, -d * 0.2), c + vec2(0.0, d * 0.35)], st);
            p.line_segment([c + vec2(-d, d * 0.95), c + vec2(d, d * 0.95)], st);
        }
        Icon::Info => {
            p.circle_stroke(c, h * 0.68, st);
            p.circle_filled(c + vec2(0.0, -h * 0.28), 1.1, col);
            p.line_segment([c + vec2(0.0, -h * 0.04), c + vec2(0.0, h * 0.36)], st);
        }
        Icon::Canvas => {
            // A rounded frame with a card inside and a dot at each free corner.
            let r = Rect::from_center_size(c, vec2(s * 0.84, s * 0.7));
            p.rect_stroke(r, 3.0, st, egui::StrokeKind::Middle);
            let card = Rect::from_min_size(r.min + vec2(r.width() * 0.2, r.height() * 0.26), vec2(r.width() * 0.34, r.height() * 0.3));
            p.rect_stroke(card, 1.5, st, egui::StrokeKind::Middle);
            p.circle_filled(r.min + vec2(r.width() * 0.76, r.height() * 0.3), 1.2, col);
            p.circle_filled(r.min + vec2(r.width() * 0.76, r.height() * 0.68), 1.2, col);
            p.circle_filled(r.min + vec2(r.width() * 0.26, r.height() * 0.76), 1.2, col);
        }
        Icon::Agents => {
            // A rounded head with two eyes, an antenna and ear nubs.
            let r = Rect::from_center_size(c + vec2(0.0, h * 0.12), vec2(s * 0.66, s * 0.5));
            p.rect_stroke(r, 5.0, st, egui::StrokeKind::Middle);
            p.circle_filled(r.center() + vec2(-r.width() * 0.2, 0.0), 1.5, col);
            p.circle_filled(r.center() + vec2(r.width() * 0.2, 0.0), 1.5, col);
            p.line_segment([pos2(r.center().x, r.min.y), pos2(r.center().x, r.min.y - h * 0.34)], st);
            p.circle_filled(pos2(r.center().x, r.min.y - h * 0.42), 1.3, col);
            p.line_segment([pos2(r.min.x, r.center().y), pos2(r.min.x - h * 0.2, r.center().y)], st);
            p.line_segment([pos2(r.max.x, r.center().y), pos2(r.max.x + h * 0.2, r.center().y)], st);
        }
        Icon::Filter => {
            // Three sliders' worth of lines, shortening: the filter/sort glyph.
            for (i, w) in [0.72f32, 0.5, 0.28].into_iter().enumerate() {
                let y = c.y + (i as f32 - 1.0) * h * 0.5;
                p.line_segment([pos2(c.x - h * w, y), pos2(c.x + h * w, y)], st);
            }
        }
        Icon::Workflow => {
            // Three linked nodes: a step, then two that follow it.
            let (a, b, d) = (c + vec2(-h * 0.6, -h * 0.5), c + vec2(h * 0.6, -h * 0.5), c + vec2(0.0, h * 0.6));
            p.line_segment([a, b], st);
            p.line_segment([a, d], st);
            for q in [a, b, d] {
                p.circle_stroke(q, h * 0.22, st);
            }
        }
        Icon::Folder => {
            // A folder tab and body: a project.
            let body = Rect::from_min_max(c + vec2(-h * 0.8, -h * 0.4), c + vec2(h * 0.8, h * 0.6));
            p.rect_stroke(body, 3.0, st, egui::StrokeKind::Middle);
            p.line_segment([pos2(body.min.x, body.min.y), pos2(c.x - h * 0.2, body.min.y)], st);
        }
        Icon::Help => {
            p.circle_stroke(c, h * 0.62, st);
            p.circle_filled(c + vec2(0.0, h * 0.34), 1.1, col);
            let q = h * 0.2;
            p.line_segment([c + vec2(0.0, h * 0.12), c + vec2(0.0, 0.0)], st);
            p.line_segment([c + vec2(0.0, 0.0), c + vec2(q, -q * 0.6)], st);
            p.line_segment([c + vec2(q, -q * 0.6), c + vec2(q * 0.2, -q * 1.9)], st);
            p.line_segment([c + vec2(q * 0.2, -q * 1.9), c + vec2(-q * 1.1, -q * 1.4)], st);
        }
    }
}

/// A quiet icon button: no frame until hovered.
pub fn button(ui: &mut Ui, icon: Icon, size: f32, col: Color32, hover_fill: Color32, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let hovered = resp.hovered();
    // The hover fill fades in and out (the fast duration); a press shrinks the button to 97%
    // and its icon a little more.
    let moving = crate::theme::kit::motion();
    let h = crate::motion::hover(ui.ctx(), resp.id.with("hover"), hovered, moving);
    let pressed = resp.is_pointer_button_down_on();
    let press = crate::motion::press(ui.ctx(), resp.id.with("press"), pressed, moving);
    let shown = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.06 * press));
    if h > 0.0 {
        ui.painter().rect_filled(shown, crate::theme::radius::of(crate::theme::radius::SM), hover_fill.gamma_multiply(h));
    }
    let c = if hovered { ui.visuals().strong_text_color() } else { col };
    draw(ui.painter(), icon, rect.center(), size * 0.58 * (1.0 - 0.1 * press), c);
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.expand(1.5), 10.0, Stroke::new(2.0, ui.visuals().selection.stroke.color), egui::StrokeKind::Outside);
    }
    if tip.is_empty() { resp } else { resp.on_hover_text(tip) }
}

// ---------- the Drift brand mark (the purple ball), from assets/

/// The window and taskbar icon: the 256 px ball, transparent around it.
pub fn app_icon() -> egui::IconData {
    let img = image::load_from_memory_with_format(include_bytes!("../assets/drift-icon-256.png"), image::ImageFormat::Png)
        .expect("assets/drift-icon-256.png is a PNG")
        .into_rgba8();
    egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
}

/// The brand ball's eyes: the centre of each, as fractions of the image (left, right).
pub const BALL_EYES: [(f32, f32); 2] = [(0.42, 0.25), (0.64, 0.21)];
/// Half the size of an eye's lid, as fractions of the image: a little more than the eye, so it covers it.
const BALL_LID: (f32, f32) = (0.07, 0.085);

/// The brand ball's texture, and the fur colour its eye lids are painted in (sampled from the fur below the eyes).
#[derive(Clone)]
struct BallTex {
    tex: egui::TextureHandle,
    lid: Color32,
}

/// The brand ball at `px` pixels square, made once and cached (see `brand_ball`).
fn ball_texture(ctx: &egui::Context, px: u32) -> BallTex {
    use egui::{ColorImage, TextureOptions};
    let id = egui::Id::unique(("drift-brand-ball", px));
    if let Some(b) = ctx.data(|d| d.get_temp::<BallTex>(id)) {
        return b;
    }
    let src = image::load_from_memory_with_format(include_bytes!("../assets/drift-ball.png"), image::ImageFormat::Png)
        .expect("assets/drift-ball.png is a PNG")
        .into_rgba8();
    // The lid colour: the fur just under each eye, averaged (opaque pixels only).
    let (w, h) = src.dimensions();
    let (mut sum, mut n) = ([0u64; 3], 0u64);
    for (fx, fy) in [(0.42f32, 0.36f32), (0.64, 0.31)] {
        let (cx, cy) = ((fx * w as f32) as i32, (fy * h as f32) as i32);
        for y in cy - 6..=cy + 6 {
            for x in cx - 6..=cx + 6 {
                if x < 0 || y < 0 || x as u32 >= w || y as u32 >= h {
                    continue;
                }
                let q = src.get_pixel(x as u32, y as u32);
                if q[3] == 255 {
                    for c in 0..3 {
                        sum[c] += q[c] as u64;
                    }
                    n += 1;
                }
            }
        }
    }
    let lid = if n > 0 { Color32::from_rgb((sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8) } else { Color32::from_rgb(0x70, 0x40, 0xd0) };
    // Premultiply, resample, and hand egui the premultiplied pixels.
    let mut pm = src.clone();
    for q in pm.pixels_mut() {
        let a = q[3] as u32;
        for c in 0..3 {
            q[c] = ((q[c] as u32 * a + 127) / 255) as u8;
        }
    }
    let small = image::imageops::resize(&pm, px, px, image::imageops::FilterType::Lanczos3);
    let color = ColorImage::from_rgba_premultiplied([px as usize, px as usize], small.as_raw());
    let tex = ctx.load_texture(format!("drift-brand-ball-{px}"), color, TextureOptions::LINEAR);
    let b = BallTex { tex, lid };
    ctx.data_mut(|d| d.insert_temp(id, b.clone()));
    b
}

/// The brand ball, drawn `size` points wide, centred on `center`. A texture is made for the exact pixel
/// size on screen (resampled from the 512 px source in premultiplied alpha, so the fur edge gets no dark
/// halo), which keeps it crisp at 100% and 150% scale; it is cached per size.
pub fn brand_ball(p: &Painter, center: Pos2, size: f32) {
    brand_ball_rect(p, Rect::from_center_size(center, Vec2::splat(size)), false);
}

/// The brand ball in another colour, for an agent's avatar: the same shape and shading, with the fur tinted
/// to `col` and the cream eyes left as they are. `size` is its width in points, centred on `center`.
pub fn brand_ball_tinted(p: &Painter, center: Pos2, size: f32, col: Color32) {
    use egui::{ColorImage, TextureOptions};
    let ctx = p.ctx();
    let px = ((size * ctx.pixels_per_point()).round() as u32).clamp(8, 512);
    let id = egui::Id::unique(("drift-brand-ball-tint", px, col.to_array()));
    let tex = match ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        Some(t) => t,
        None => {
            let mut src = image::load_from_memory_with_format(include_bytes!("../assets/drift-ball.png"), image::ImageFormat::Png)
                .expect("assets/drift-ball.png is a PNG")
                .into_rgba8();
            // Fur: its brightness (the shading) on the agent's colour. Cream: its brightness is kept.
            for q in src.pixels_mut() {
                let (r, g, b) = (q[0] as f32, q[1] as f32, q[2] as f32);
                let lum = (0.3 * r + 0.59 * g + 0.11 * b) / 255.0;
                let cream = ((r.min(g).min(b) - 160.0) / 50.0).clamp(0.0, 1.0);
                let shade = (lum / 0.42).clamp(0.0, 1.45);
                let tint = [col.r() as f32 * shade, col.g() as f32 * shade, col.b() as f32 * shade];
                for c in 0..3 {
                    let v = tint[c].min(255.0) * (1.0 - cream) + q[c] as f32 * cream;
                    q[c] = v.round().clamp(0.0, 255.0) as u8;
                }
            }
            // Premultiply, resample, and hand egui the premultiplied pixels (as the plain ball).
            let mut pm = src.clone();
            for q in pm.pixels_mut() {
                let a = q[3] as u32;
                for c in 0..3 {
                    q[c] = ((q[c] as u32 * a + 127) / 255) as u8;
                }
            }
            let small = image::imageops::resize(&pm, px, px, image::imageops::FilterType::Lanczos3);
            let color = ColorImage::from_rgba_premultiplied([px as usize, px as usize], small.as_raw());
            let t = ctx.load_texture(format!("drift-brand-ball-tint-{px}"), color, TextureOptions::LINEAR);
            ctx.data_mut(|d| d.insert_temp(id, t.clone()));
            t
        }
    };
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    p.image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// The brand ball stretched to fill `rect` (so it can squash), with its eyes shut when `blink`: two lids
/// in the fur colour over the eyes.
pub fn brand_ball_rect(p: &Painter, rect: Rect, blink: bool) {
    let ctx = p.ctx();
    let px = ((rect.width().max(rect.height()) * ctx.pixels_per_point()).round() as u32).clamp(8, 512);
    let ball = ball_texture(ctx, px);
    p.image(ball.tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    if blink {
        let half = vec2(BALL_LID.0 * rect.width(), BALL_LID.1 * rect.height());
        for (fx, fy) in BALL_EYES {
            let c = pos2(rect.min.x + fx * rect.width(), rect.min.y + fy * rect.height());
            p.rect_filled(Rect::from_center_size(c, half * 2.0), half.x.min(half.y) * 0.8, ball.lid);
        }
    }
}
