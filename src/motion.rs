// Motion: timing and curves, the status pulse,
// and Drift's own animated backgrounds.
use crate::model::{Background, MascotStyle};
use crate::theme::Palette;
use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

/// What the mascot is up to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Idle,
    /// Its chat is working: a quicker bounce, eyes glancing side to side.
    Working,
    /// Its chat waits on you: a little hop.
    Waiting,
}

/// The light every mascot style is shaded by: from the top left and a little in front (not normalised yet).
const LIGHT: [f32; 3] = [-0.46, -0.62, 0.64];
/// A rim light from the lower right, shown only on the edges.
const RIM: [f32; 3] = [0.55, 0.7, 0.3];

fn unit(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    [v[0] / l, v[1] / l, v[2] / l]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// How a surface takes the light: `amb` lifts the shadow side, `diff` is the lit side, `spec` and `shine` give a
/// highlight (a small `shine` is broad, a large one glossy), and `rim` a light along the lower-right edge.
#[derive(Clone, Copy)]
struct Shade {
    amb: f32,
    diff: f32,
    spec: f32,
    shine: f32,
    rim: f32,
}

/// The colour of a surface point whose normal is `n` (unit length, z towards the viewer).
fn shade_col(base: Color32, n: [f32; 3], s: Shade) -> Color32 {
    let l = unit(LIGHT);
    let k = s.amb + s.diff * dot(n, l).max(0.0);
    let mut c = if k < 1.0 {
        base.lerp_to_gamma(Color32::BLACK, (1.0 - k) * 0.9)
    } else {
        base.lerp_to_gamma(Color32::WHITE, ((k - 1.0) * 0.55).min(1.0))
    };
    let h = unit([l[0], l[1], l[2] + 1.0]);
    let sp = dot(n, h).max(0.0).powf(s.shine) * s.spec;
    c = c.lerp_to_gamma(Color32::WHITE, sp.min(1.0));
    let edge = (1.0 - n[2]).max(0.0);
    let rim = dot(n, unit(RIM)).max(0.0).powi(3) * edge * s.rim;
    c.lerp_to_gamma(Color32::WHITE, rim.min(0.6))
}

/// A disc or ellipse as a mesh, each vertex coloured from the sphere normal under it. egui has no gradient
/// fill, so this is how a shape gets real shading. `rings` and `segs` are its level of detail.
fn sphere_mesh(p: &Painter, c: Pos2, rx: f32, ry: f32, rings: usize, segs: usize, col: impl Fn([f32; 3]) -> Color32) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(c, col([0.0, 0.0, 1.0]));
    for ring in 1..=rings {
        let f = ring as f32 / rings as f32;
        for s in 0..segs {
            let a = s as f32 / segs as f32 * std::f32::consts::TAU;
            let (x, y) = (a.cos() * f, a.sin() * f);
            let z = (1.0 - x * x - y * y).max(0.0).sqrt();
            m.colored_vertex(c + vec2(x * rx, y * ry), col([x, y, z]));
        }
    }
    let segs = segs as u32;
    for s in 0..segs {
        m.add_triangle(0, 1 + s, 1 + (s + 1) % segs);
    }
    for ring in 1..rings as u32 {
        let inner = 1 + (ring - 1) * segs;
        let outer = 1 + ring * segs;
        for s in 0..segs {
            let s2 = (s + 1) % segs;
            m.add_triangle(inner + s, outer + s, outer + s2);
            m.add_triangle(inner + s, outer + s2, inner + s2);
        }
    }
    p.add(Shape::mesh(m));
}

/// A lit disc or ellipse with the given surface.
fn lit_disc(p: &Painter, c: Pos2, rx: f32, ry: f32, base: Color32, s: Shade, detail: bool) {
    let (rings, segs) = if detail { (4, 36) } else { (2, 16) };
    sphere_mesh(p, c, rx, ry, rings, segs, |n| shade_col(base, n, s));
}

fn ellipse_pts(c: Pos2, rx: f32, ry: f32, n: usize) -> Vec<Pos2> {
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            c + vec2(a.cos() * rx, a.sin() * ry)
        })
        .collect()
}

/// A thin anti-aliased outline, drawn over a mesh edge so the edge is crisp.
fn outline(p: &Painter, c: Pos2, rx: f32, ry: f32, col: Color32) {
    p.add(Shape::closed_line(ellipse_pts(c, rx, ry, 40), Stroke::new(1.0, col)));
}

/// A flat ellipse (for the shadows).
fn flat_ellipse(c: Pos2, rx: f32, ry: f32, col: Color32) -> Shape {
    Shape::convex_polygon(ellipse_pts(c, rx, ry, 32), col, Stroke::NONE)
}

/// A fan from a centre to a ring of points: each triangle is a radial gradient from `cc` to `rc`.
fn fan(p: &Painter, centre: Pos2, cc: Color32, ring: &[Pos2], rc: Color32) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(centre, cc);
    for &q in ring {
        m.colored_vertex(q, rc);
    }
    let n = ring.len() as u32;
    for i in 0..n {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(Shape::mesh(m));
}

/// A rectangle with a vertical gradient.
fn grad_rect(p: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(rect.left_top(), top);
    m.colored_vertex(rect.right_top(), top);
    m.colored_vertex(rect.right_bottom(), bottom);
    m.colored_vertex(rect.left_bottom(), bottom);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

/// The shadow on the ground under a mascot: four faint ellipses, one inside the other. It is smaller and fainter
/// the higher the mascot bobs (`lift`, 0 on the ground). `ground` is where the ground is, in radii below the centre.
fn contact_shadow(p: &Painter, c: Pos2, r: f32, lift: f32, strength: f32, ground: f32) {
    let g = c + vec2(0.0, r * ground);
    let k = 1.0 - 0.35 * lift;
    let a = (0.14 * strength * k * (1.0 - 0.5 * lift)).clamp(0.0, 1.0);
    for i in 0..4 {
        let f = 1.0 - i as f32 * 0.2;
        p.add(flat_ellipse(g, r * 0.95 * k * f, r * 0.2 * k * f, Color32::from_black_alpha((a * 255.0) as u8)));
    }
}

/// One eye: a glossy capsule (a gradient from top to bottom, with a catchlight), or a flat square for Pixel.
/// `gloss` off gives the matte look (Clay).
fn eye(p: &Painter, c: Pos2, w: f32, h: f32, col: Color32, square: bool, gloss: bool) {
    if square {
        p.rect_filled(Rect::from_center_size(c, vec2(w, h)), 0.0, col);
        if gloss {
            p.rect_filled(Rect::from_min_size(c + vec2(-w * 0.5, -h * 0.5), vec2(w * 0.3, h * 0.18)), 0.0, Color32::from_white_alpha(70));
        }
        return;
    }
    if !gloss {
        p.rect_filled(Rect::from_center_size(c, vec2(w, h)), w * 0.5, col);
        return;
    }
    let top = col.lerp_to_gamma(Color32::WHITE, 0.2);
    let bot = col.lerp_to_gamma(Color32::BLACK, 0.3);
    let ring = ellipse_pts(c, w * 0.5, h * 0.5, 14);
    let mut m = egui::Mesh::default();
    m.colored_vertex(c, col);
    for (i, q) in ring.iter().enumerate() {
        let a = i as f32 / 14.0 * std::f32::consts::TAU;
        m.colored_vertex(*q, top.lerp_to_gamma(bot, (a.sin() + 1.0) * 0.5));
    }
    for i in 0..14u32 {
        m.add_triangle(0, 1 + i, 1 + (i + 1) % 14);
    }
    p.add(Shape::mesh(m));
    if h > w * 1.2 {
        p.circle_filled(c + vec2(-w * 0.18, -h * 0.22), w * 0.16, Color32::from_white_alpha(210));
    }
}

/// The mascot that lives on the assistant's chat, in one of nine styles (drawn by
/// Drift). `t` is 0 when the mascot's motion is off. Every style is shaded by the same light (LIGHT) and
/// stands on a contact shadow; at small sizes (r < 8) the fine detail is left out.
pub fn mascot(p: &Painter, c0: Pos2, r: f32, pal: &Palette, t: f64, style: MascotStyle, mood: Mood) {
    let tf = t as f32;
    let (bob, squash) = match mood {
        Mood::Idle => ((tf * 1.7).sin() * r * 0.06, 1.0 + (tf * 1.7).cos() * 0.02),
        Mood::Working => ((tf * 7.0).sin().abs() * -r * 0.16, 1.0 + (tf * 7.0).cos() * 0.05),
        Mood::Waiting => {
            let hop = ((tf * 3.0) % 1.0) as f32;
            (-(hop * std::f32::consts::PI).sin() * r * 0.25, 1.0)
        }
    };
    let c = c0 + vec2(0.0, bob);
    // How far it has bobbed up: its shadow shrinks and fades with that.
    let lift = ((c0.y - c.y) / r).clamp(0.0, 0.4);
    let detail = r >= 8.0;
    let blink = t > 0.0 && (t % 4.2) > 4.05;
    let look = if mood == Mood::Working { (tf * 1.3).sin() * r * 0.12 } else { 0.0 };
    let eye_col = pal.on_accent;
    let body = pal.accent;
    let rx = r * squash.recip().sqrt();
    let ry = r * squash;
    let eyes = |p: &Painter, c: Pos2, col: Color32, square: bool, gloss: bool| {
        let h = if blink { r * 0.05 } else { r * 0.3 };
        for dx in [-r * 0.32, r * 0.32] {
            eye(p, c + vec2(dx + look, -r * 0.02), r * 0.17, h, col, square, gloss && detail);
        }
    };
    let ink_outline = Color32::from_black_alpha(110);
    match style {
        MascotStyle::Drift => {
            // The logo itself (assets/drift-ball.png), a little wider than the other styles' circle so it
            // reads at the same size. It squashes like the others, and its eyes shut for the blink.
            contact_shadow(p, c, r, lift, 0.9, 1.2);
            let side = r * 2.2;
            let rect = Rect::from_center_size(c, vec2(side * squash.recip().sqrt(), side * squash));
            crate::icons::brand_ball_rect(p, rect, blink);
        }
        MascotStyle::Classic => {
            // A glossy soft sphere.
            contact_shadow(p, c, r, lift, 1.0, 1.06);
            lit_disc(p, c, rx, ry, body, Shade { amb: 0.42, diff: 0.8, spec: 0.7, shine: 34.0, rim: 0.35 }, detail);
            if detail {
                outline(p, c, rx, ry, ink_outline);
            }
            eyes(p, c, eye_col, false, true);
        }
        MascotStyle::Crystal => {
            // A faceted gem: each facet is lit by the angle it faces.
            contact_shadow(p, c, r, lift, 0.9, 1.18);
            let top = c + vec2(0.0, -r * 1.15);
            let right = c + vec2(r * 0.95, 0.0);
            let bottom = c + vec2(0.0, r * 1.15);
            let left = c + vec2(-r * 0.95, 0.0);
            let facets: [([Pos2; 2], [f32; 2]); 4] = [([top, left], [-0.6, -0.8]), ([top, right], [0.6, -0.8]), ([right, bottom], [0.6, 0.8]), ([bottom, left], [-0.6, 0.8])];
            let facet_shade = Shade { amb: 0.5, diff: 0.7, spec: 0.9, shine: 16.0, rim: 0.0 };
            for (edge, dir) in facets {
                let n = unit([dir[0] * 0.6, dir[1] * 0.6, 0.55]);
                let col = shade_col(body, n, facet_shade);
                p.add(Shape::convex_polygon(vec![edge[0], edge[1], c], col, Stroke::NONE));
            }
            if detail {
                // Bright edges along the top, a dark one along the bottom, and a keyline all round.
                p.line_segment([top, left], Stroke::new(1.0, Color32::from_white_alpha(140)));
                p.line_segment([top, right], Stroke::new(1.0, Color32::from_white_alpha(90)));
                p.line_segment([bottom, right], Stroke::new(1.0, Color32::from_black_alpha(70)));
                p.line_segment([bottom, left], Stroke::new(1.0, Color32::from_black_alpha(70)));
                p.add(Shape::closed_line(vec![top, right, bottom, left], Stroke::new(1.0, ink_outline)));
            }
            let sparkle = ((tf * 2.0).sin() * 0.5 + 0.5) * 0.8;
            p.circle_filled(c + vec2(r * 0.5, -r * 0.6), r * 0.1, Color32::from_white_alpha((sparkle * 200.0) as u8));
            eyes(p, c, eye_col, false, true);
        }
        MascotStyle::Pixel => {
            // Voxels: each block has a lighter top, a darker right side and a darker bottom, like extruded cubes.
            contact_shadow(p, c, r, lift, 0.9, 1.05);
            let s = r * 0.42;
            let shape = ["01110", "11111", "11111", "11111", "01110"];
            let lit_top = body.lerp_to_gamma(Color32::WHITE, 0.4);
            let low = body.lerp_to_gamma(Color32::BLACK, 0.35);
            let side = body.lerp_to_gamma(Color32::BLACK, 0.2);
            for (y, row) in shape.iter().enumerate() {
                for (x, ch) in row.chars().enumerate() {
                    if ch != '1' {
                        continue;
                    }
                    let mn = c + vec2((x as f32 - 2.5) * s, (y as f32 - 2.5) * s);
                    let cell = Rect::from_min_size(mn, vec2(s, s));
                    p.rect_filled(cell, 0.0, body);
                    if detail {
                        p.rect_filled(Rect::from_min_size(mn, vec2(s, s * 0.24)), 0.0, lit_top);
                        p.rect_filled(Rect::from_min_max(pos2(cell.min.x, cell.max.y - s * 0.16), cell.max), 0.0, low);
                        p.rect_filled(Rect::from_min_max(pos2(cell.max.x - s * 0.2, cell.min.y + s * 0.24), pos2(cell.max.x, cell.max.y - s * 0.16)), 0.0, side);
                    }
                }
            }
            eyes(p, c, eye_col, true, true);
        }
        MascotStyle::Ink => {
            // An embossed stroke: a darker copy sunk under it, the ink, and a light edge on its top left.
            contact_shadow(p, c, r, lift, 0.5, 1.16);
            let n = 28;
            let w = (r * 0.16).max(1.2);
            let ring = |o: egui::Vec2| -> Vec<Pos2> {
                (0..n)
                    .map(|i| {
                        let a = i as f32 / n as f32 * std::f32::consts::TAU;
                        let wob = 1.0 + 0.05 * (a * 3.0 + tf * 2.0).sin();
                        c + o + vec2(a.cos(), a.sin()) * r * wob
                    })
                    .collect()
            };
            p.add(Shape::closed_line(ring(vec2(r * 0.07, r * 0.09)), Stroke::new(w, Color32::from_black_alpha(120))));
            p.add(Shape::closed_line(ring(egui::Vec2::ZERO), Stroke::new(w, pal.accent_text)));
            let light = if detail { 110 } else { 0 };
            p.add(Shape::closed_line(ring(vec2(-w * 0.25, -w * 0.3)), Stroke::new(w * 0.35, Color32::from_white_alpha(light))));
            eyes(p, c, pal.accent_text, false, true);
        }
        MascotStyle::Cloud => {
            // Puffs, each with its own gradient, on a soft shadow.
            contact_shadow(p, c, r, lift, 0.8, 0.98);
            let soft = pal.accent_text;
            grad_rect(p, Rect::from_min_max(c + vec2(-r * 0.6, 0.0), c + vec2(r * 0.6, r * 0.8)), soft.lerp_to_gamma(Color32::WHITE, 0.12), soft.lerp_to_gamma(Color32::BLACK, 0.22));
            let matte = Shade { amb: 0.6, diff: 0.5, spec: 0.25, shine: 14.0, rim: 0.25 };
            for (dx, dy, pr) in [(-0.55f32, 0.2f32, 0.6f32), (0.55, 0.2, 0.6), (0.0, -0.1, 0.8)] {
                lit_disc(p, c + vec2(dx * r, dy * r), pr * r, pr * r, soft, matte, detail);
            }
            eyes(p, c + vec2(0.0, r * 0.15), pal.chrome, false, true);
        }
        MascotStyle::Slime => {
            // Translucent jelly: a strong specular, a lighter core deep inside, and a shiny drip.
            let wob = (tf * 3.0).sin() * 0.06;
            let (sx, sy) = (r * (1.05 + wob), r * (0.9 - wob));
            contact_shadow(p, c, r, lift, 0.8, 0.98);
            lit_disc(p, c + vec2(0.0, r * 0.1), sx, sy, body, Shade { amb: 0.5, diff: 0.6, spec: 1.0, shine: 48.0, rim: 0.5 }, detail);
            lit_disc(p, c + vec2(-r * 0.12, r * 0.02), sx * 0.5, sy * 0.45, body.lerp_to_gamma(Color32::WHITE, 0.35), Shade { amb: 0.6, diff: 0.35, spec: 0.4, shine: 20.0, rim: 0.0 }, detail);
            let drip = (tf * 0.8) % 1.0;
            let dc = c + vec2(r * 0.45, r * (0.85 + drip * 0.5));
            let shrink = 1.0 - drip * 0.5;
            lit_disc(p, dc, r * 0.13 * shrink, r * 0.2 * shrink, body, Shade { amb: 0.5, diff: 0.6, spec: 1.0, shine: 48.0, rim: 0.5 }, detail);
            eyes(p, c, eye_col, false, true);
        }
        MascotStyle::Flame => {
            // A hot white-yellow core, then orange, then a red edge, with a faint glow.
            contact_shadow(p, c, r, lift, 0.6, 1.0);
            let n = 18;
            let flame: Vec<Pos2> = (0..n)
                .map(|i| {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                    let flick = 1.0 + 0.12 * (tf * 9.0 + i as f32 * 1.7).sin();
                    let top = if a.sin() < -0.5 { 1.0 + (-a.sin() - 0.5) * 1.1 } else { 1.0 };
                    c + vec2(a.cos() * r * 0.9, a.sin() * r * top * flick)
                })
                .collect();
            let glow = ellipse_pts(c, r * 1.4, r * 1.4, 20);
            fan(p, c, Color32::from_rgba_unmultiplied(0xf0, 0x8a, 0x3c, 70), &glow, Color32::from_rgba_unmultiplied(0xf0, 0x8a, 0x3c, 0));
            fan(p, c + vec2(0.0, r * 0.1), Color32::from_rgb(0xf6, 0x9a, 0x44), &flame, Color32::from_rgb(0xd0, 0x3c, 0x24));
            let core_c = c + vec2(0.0, r * 0.25);
            let core = ellipse_pts(core_c, r * 0.55, r * 0.55, 16);
            fan(p, core_c, Color32::from_rgb(0xff, 0xf6, 0xd0), &core, Color32::from_rgb(0xf8, 0xc4, 0x5a));
            eyes(p, c + vec2(0.0, r * 0.1), Color32::from_rgb(0x40, 0x22, 0x10), false, true);
        }
        MascotStyle::Holo => {
            // Iridescent: the hue shifts across the sphere, with a glassy highlight and drifting scan lines.
            contact_shadow(p, c, r, lift, 0.8, 1.08);
            let hue0 = (tf * 0.15).rem_euclid(1.0);
            let (rings, segs) = if detail { (4, 36) } else { (2, 16) };
            sphere_mesh(p, c, rx, ry, rings, segs, |n| {
                let hue = (hue0 + n[0] * 0.22 + n[1] * 0.14 + n[2] * 0.08).rem_euclid(1.0);
                let base: Color32 = egui::ecolor::Hsva::new(hue, 0.5, 0.95, 1.0).into();
                shade_col(base, n, Shade { amb: 0.5, diff: 0.6, spec: 0.9, shine: 30.0, rim: 0.4 })
            });
            if detail {
                outline(p, c, rx, ry, ink_outline);
                for k in 0..3 {
                    let y = c.y - r * 0.5 + k as f32 * r * 0.5 + ((tf * 2.0) % 1.0) * r * 0.5;
                    if y < c.y + r * 0.8 {
                        p.line_segment([pos2(c.x - r * 0.7, y), pos2(c.x + r * 0.7, y)], Stroke::new(1.0, Color32::from_white_alpha(35)));
                    }
                }
                p.circle_filled(c + vec2(-r * 0.36, -r * 0.5), r * 0.32, Color32::from_white_alpha(28));
                p.circle_filled(c + vec2(-r * 0.42, -r * 0.46), r * 0.14, Color32::from_white_alpha(120));
            }
            eyes(p, c, Color32::from_rgb(0x1d, 0x1e, 0x21), false, true);
        }
        MascotStyle::Clay => {
            // Matte: a broad soft gradient with no sharp highlight, and a dark contact shadow where it sits.
            // Squat, in a dusty warmer take on the colour, with a thumbprint pressed into its side, so it reads as
            // modelling clay next to Classic's glossy sphere.
            contact_shadow(p, c, r, lift, 1.4, 1.12);
            let clay = body.lerp_to_gamma(Color32::from_rgb(0xc9, 0xb8, 0xa6), 0.35);
            let cc = c + vec2(0.0, r * 0.08);
            lit_disc(p, cc, rx * 1.1, ry * 0.88, clay, Shade { amb: 0.52, diff: 0.6, spec: 0.0, shine: 1.0, rim: 0.0 }, detail);
            if detail {
                // The thumbprint: a shallow dent, darker at its top where the light can't reach, lighter at its lip.
                let d = cc + vec2(r * 0.42, r * 0.36);
                let blob = |c: Pos2, rx: f32, ry: f32, col: Color32| Shape::convex_polygon(ellipse_pts(c, rx, ry, 20), col, Stroke::NONE);
                p.add(blob(d, r * 0.2, r * 0.13, clay.lerp_to_gamma(Color32::BLACK, 0.22)));
                p.add(blob(d + vec2(0.0, r * 0.03), r * 0.16, r * 0.09, clay.lerp_to_gamma(Color32::BLACK, 0.08)));
                p.add(blob(d + vec2(0.0, r * 0.11), r * 0.17, r * 0.035, clay.lerp_to_gamma(Color32::WHITE, 0.18)));
            }
            eyes(p, cc, eye_col, false, false);
        }
    }
}

/// Screenshot only (--shot-view mascots): every style at card size (about 64 px) and at sidebar size (about 20 px),
/// drawn on the current look.
pub fn shot_grid(ui: &mut egui::Ui, pal: &Palette, t: f64) {
    let rect = ui.max_rect();
    let p = ui.painter().clone();
    p.rect_filled(rect, 0.0, pal.app);
    let step = (rect.width() - 100.0) / (MascotStyle::ALL.len() as f32 - 1.0);
    for (i, style) in MascotStyle::ALL.iter().enumerate() {
        let x = rect.min.x + 50.0 + i as f32 * step;
        mascot(&p, pos2(x, rect.min.y + 110.0), 29.0, pal, t, *style, Mood::Idle);
        mascot(&p, pos2(x, rect.min.y + 250.0), 9.1, pal, t, *style, Mood::Idle);
        p.text(pos2(x, rect.min.y + 330.0), egui::Align2::CENTER_CENTER, style.name(), egui::FontId::proportional(12.0), pal.muted);
    }
}

/// A click on the empty canvas: a ring that grows and fades (0.5 s).
pub fn ripple(p: &Painter, c: Pos2, age: f64, col: Color32) {
    let t = (age / 0.5) as f32;
    if t >= 1.0 {
        return;
    }
    let e = glide(t);
    p.circle_stroke(c, 6.0 + 46.0 * e, Stroke::new(2.0 * (1.0 - t) + 0.5, col.gamma_multiply(0.6 * (1.0 - t))));
    p.circle_filled(c, 4.0 * (1.0 - t), col.gamma_multiply(0.5 * (1.0 - t)));
}

/// Two chats just connected: a burst of sparks where the line arrives (0.7 s).
pub fn sparks(p: &Painter, c: Pos2, age: f64, a: Color32, b: Color32) {
    let t = (age / 0.7) as f32;
    if t >= 1.0 {
        return;
    }
    let e = glide(t);
    for i in 0..14 {
        let ang = i as f32 / 14.0 * std::f32::consts::TAU + hash(i) * 0.4;
        let dist = 8.0 + 38.0 * e * (0.7 + 0.3 * hash(i + 40));
        let q = c + vec2(ang.cos(), ang.sin()) * dist;
        let col = if i % 2 == 0 { a } else { b };
        p.circle_filled(q, 2.6 * (1.0 - t) + 0.4, col.gamma_multiply(1.0 - t));
    }
    p.circle_stroke(c, 10.0 + 20.0 * e, Stroke::new(1.5, a.gamma_multiply(0.5 * (1.0 - t))));
}

/// The fast, base, slow and pulse durations (seconds).
pub const FAST: f64 = 0.12;
pub const BASE: f64 = 0.15;
pub const SLOW: f64 = 0.26;
pub const PULSE: f64 = 1.6;
/// The time constant of a tile's glide (95% there in about three).
pub const GLIDE_TAU: f32 = 0.075;

/// A cubic-bezier(x1, y1, x2, y2) easing, solved for x by Newton steps then bisection.
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let bx = |s: f32| 3.0 * (1.0 - s) * (1.0 - s) * s * x1 + 3.0 * (1.0 - s) * s * s * x2 + s * s * s;
    let by = |s: f32| 3.0 * (1.0 - s) * (1.0 - s) * s * y1 + 3.0 * (1.0 - s) * s * s * y2 + s * s * s;
    let dbx = |s: f32| 3.0 * (1.0 - s) * (1.0 - s) * x1 + 6.0 * (1.0 - s) * s * (x2 - x1) + 3.0 * s * s * (1.0 - x2);
    let mut s = t;
    for _ in 0..6 {
        let d = dbx(s);
        if d.abs() < 1e-5 {
            break;
        }
        s = (s - (bx(s) - t) / d).clamp(0.0, 1.0);
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..20 {
        if (bx(s) - t).abs() < 1e-4 {
            break;
        }
        if bx(s) < t {
            lo = s;
        } else {
            hi = s;
        }
        s = (lo + hi) / 2.0;
    }
    by(s)
}

/// The glide curve: cubic-bezier(0.32, 0.72, 0, 1).
pub fn glide(t: f32) -> f32 {
    bezier(0.32, 0.72, 0.0, 1.0, t)
}

/// ease-in-out (the pulse's curve).
pub fn ease_in_out(t: f32) -> f32 {
    bezier(0.42, 0.0, 0.58, 1.0, t)
}

/// 0>1 over `dur` seconds from `start`, glided; 1 when motion is off.
pub fn progress(now: f64, start: f64, dur: f64, on: bool) -> f32 {
    if !on || start <= 0.0 {
        return 1.0;
    }
    glide(((now - start) / dur) as f32)
}

/// A value that eases toward `target` from wherever it is now (a hover lift, a press). It restarts its
/// glide when the target changes, settles exactly on the target, and jumps straight there when motion is
/// off. It asks for a repaint only while it is still moving, so an idle canvas stays idle.
pub fn eased_toward(ctx: &egui::Context, id: egui::Id, target: f32, now: f64, dur: f64, on: bool) -> f32 {
    if !on {
        ctx.data_mut(|d| d.insert_temp(id, (target, target, now)));
        return target;
    }
    let (mut from, mut to, mut t0): (f32, f32, f64) = ctx.data_mut(|d| d.get_temp(id)).unwrap_or((target, target, now));
    let mut cur = from + (to - from) * glide((((now - t0) / dur) as f32).clamp(0.0, 1.0));
    if (to - target).abs() > 1e-4 {
        from = cur;
        to = target;
        t0 = now;
        cur = from;
    }
    ctx.data_mut(|d| d.insert_temp(id, (from, to, t0)));
    if now - t0 >= dur {
        return to;
    }
    ctx.request_repaint();
    cur
}

// ---------- GSAP's common eases and Motion-style springs (Drift's own motion kit)

/// GSAP `power2.out`: fast start, soft landing.
pub fn power2_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t)
}

/// GSAP `power3.out`.
pub fn power3_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// GSAP `power2.inOut`.
pub fn power2_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        2.0 * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
    }
}

/// GSAP `back.out(s)`: overshoots the target a little, then settles (s = 1.70158 is GSAP's default).
pub fn back_out_s(t: f32, s: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    t * t * ((s + 1.0) * t + s) + 1.0
}

/// GSAP `back.out(1.7)`.
pub fn back_out(t: f32) -> f32 {
    back_out_s(t, 1.70158)
}

/// GSAP `expo.out`: a very fast start that eases to rest.
pub fn expo_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 {
        1.0
    } else {
        1.0 - 2f32.powf(-10.0 * t)
    }
}

/// The delay between rows of a staggered entrance (seconds).
pub const STAGGER: f64 = 0.025;

/// Progress 0..1 of item `i` in a staggered entrance that began at `start`: each item waits `i * STAGGER`
/// seconds and then runs for `dur`. 1 when motion is off or the entrance has not been started (start <= 0).
pub fn stagger(now: f64, start: f64, i: usize, dur: f64, on: bool) -> f32 {
    if !on || start <= 0.0 {
        return 1.0;
    }
    (((now - start) - i as f64 * STAGGER) / dur).clamp(0.0, 1.0) as f32
}

/// The damping that makes a spring of this stiffness critically damped (no overshoot, fastest settle).
pub fn critical_damping(stiffness: f32) -> f32 {
    2.0 * stiffness.sqrt()
}

/// A value on a spring (Motion's `spring`): it is pulled toward a target with `stiffness` and slowed with
/// `damping`. With `damping == critical_damping(stiffness)` it never overshoots; with less it springs past
/// the target and settles. Integrated in small fixed steps, so it is stable at any frame rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
}

impl Spring {
    pub fn at(value: f32) -> Self {
        Spring { value, velocity: 0.0 }
    }

    /// Advance by `dt` seconds toward `target`.
    pub fn step(&mut self, target: f32, stiffness: f32, damping: f32, dt: f32) {
        let mut left = dt.clamp(0.0, 0.1);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            let accel = -stiffness * (self.value - target) - damping * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
            left -= h;
        }
    }

    pub fn settled(&self, target: f32) -> bool {
        (self.value - target).abs() < 5e-4 && self.velocity.abs() < 5e-3
    }
}

/// A spring kept by the context under `id`: call it every frame with the target. It asks for a repaint only
/// while it is moving, and jumps straight to the target when motion is off.
pub fn spring(ctx: &egui::Context, id: egui::Id, target: f32, stiffness: f32, damping: f32, on: bool) -> f32 {
    if !on {
        ctx.data_mut(|d| d.insert_temp(id, Spring::at(target)));
        return target;
    }
    let mut s: Spring = ctx.data_mut(|d| d.get_temp(id)).unwrap_or(Spring::at(target));
    if s.settled(target) {
        s = Spring::at(target);
    } else {
        let dt = ctx.input(|i| i.stable_dt);
        s.step(target, stiffness, damping, dt);
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, s));
    s.value
}

/// The press spring Drift's buttons use: stiff and critically damped, so a press dips and returns without wobble.
pub fn press(ctx: &egui::Context, id: egui::Id, down: bool, on: bool) -> f32 {
    spring(ctx, id, if down { 1.0 } else { 0.0 }, 900.0, critical_damping(900.0), on)
}

/// A soft hover value 0..1 on a critically damped spring (smoother than a fixed-time fade when the pointer
/// goes in and out quickly).
pub fn hover(ctx: &egui::Context, id: egui::Id, hovered: bool, on: bool) -> f32 {
    spring(ctx, id, if hovered { 1.0 } else { 0.0 }, 420.0, critical_damping(420.0), on).clamp(0.0, 1.0)
}

/// The status pulse (mc-pulse): a halo that grows from 1 to 2.15 times the dot and fades from 0.55,
/// ease-in-out, every 1.6 s (1.0 s for a chat waiting on you).
pub fn pulse_halo(p: &Painter, c: Pos2, r: f32, col: Color32, now: f64, waiting: bool) {
    let period = if waiting { PULSE - 0.6 } else { PULSE };
    let t = ((now % period) / period) as f32;
    // 0%,100%: scale 1, opacity .55; 50%: scale 2.15, opacity 0.
    let k = if t < 0.5 { ease_in_out(t * 2.0) } else { ease_in_out((1.0 - t) * 2.0) };
    let scale = 1.0 + 1.15 * k;
    let alpha = 0.55 * (1.0 - k);
    p.circle_filled(c, r * scale, col.gamma_multiply(alpha));
}

/// A cheap repeatable noise in 0..1.
fn hash(i: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Drift's own animated backgrounds. `shade` dims them like
/// a background shade; `t` stands still when background motion is off.
pub fn background(p: &Painter, rect: Rect, kind: Background, accent: Color32, dark: bool, shade: f32, t: f64) {
    let dim = (1.0 - (shade / 1.3).clamp(0.0, 1.0) * 0.7).clamp(0.2, 1.0);
    let t = t as f32;
    match kind {
        Background::Plain => {}
        Background::Aurora => {
            // Big soft blobs drifting slowly: layered translucent circles.
            let cols = [accent, Color32::from_rgb(0x2b, 0xb5, 0x9c), Color32::from_rgb(0x8e, 0x5b, 0xe8)];
            for (i, col) in cols.iter().enumerate() {
                let fi = i as f32;
                let cx = rect.center().x + (t * 0.05 + fi * 2.1).sin() * rect.width() * 0.32;
                let cy = rect.center().y + (t * 0.037 + fi * 1.3).cos() * rect.height() * 0.28;
                let base = rect.width().max(rect.height()) * (0.32 + 0.05 * fi);
                for k in 0..10 {
                    let r = base * (1.0 - k as f32 * 0.085);
                    let a = if dark { 0.034 } else { 0.04 } * dim;
                    p.circle_filled(pos2(cx, cy), r, col.gamma_multiply(a));
                }
            }
        }
        Background::Motes => {
            let n = 70;
            for i in 0..n {
                let sx = hash(i * 3);
                let sy = hash(i * 3 + 1);
                let sp = 0.004 + hash(i * 3 + 2) * 0.01;
                let x = rect.min.x + ((sx + (t * sp * 0.3).sin() * 0.02) % 1.0) * rect.width();
                let y = rect.min.y + (1.0 - ((sy + t * sp) % 1.0)) * rect.height();
                let tw = 0.5 + 0.5 * (t * 1.3 + i as f32).sin();
                let r = 1.0 + 1.8 * hash(i * 7);
                let base = if dark { Color32::WHITE } else { accent };
                p.circle_filled(pos2(x, y), r, base.gamma_multiply((0.10 + 0.22 * tw) * dim));
            }
        }
        Background::Rain => {
            let n = 90;
            let base = if dark { Color32::from_rgb(0xa9, 0xc4, 0xff) } else { accent };
            for i in 0..n {
                let sx = hash(i * 5);
                let sp = 0.35 + hash(i * 5 + 1) * 0.5;
                let len = 10.0 + hash(i * 5 + 2) * 22.0;
                let y = rect.min.y + ((hash(i * 5 + 3) + t * sp * 0.6) % 1.0) * (rect.height() + len) - len;
                let x = rect.min.x + sx * rect.width() + (y - rect.min.y) * 0.08;
                p.line_segment([pos2(x, y), pos2(x + len * 0.08, y + len)], Stroke::new(1.0, base.gamma_multiply(0.16 * dim)));
            }
        }
        Background::Waves => {
            // Layered sine waves rolling slowly across the lower half.
            for layer in 0..5 {
                let fl = layer as f32;
                let y0 = rect.min.y + rect.height() * (0.45 + fl * 0.1);
                let amp = 18.0 + fl * 6.0;
                let len = 260.0 + fl * 70.0;
                let speed = 0.25 + fl * 0.08;
                let pts: Vec<Pos2> = (0..=64)
                    .map(|i| {
                        let x = rect.min.x + i as f32 / 64.0 * rect.width();
                        let y = y0 + ((x / len) * std::f32::consts::TAU + t * speed + fl).sin() * amp;
                        pos2(x, y)
                    })
                    .collect();
                let col = if layer % 2 == 0 { accent } else { Color32::from_rgb(0x4f, 0xb0, 0xcc) };
                p.add(Shape::line(pts, Stroke::new(1.5, col.gamma_multiply((0.10 + fl * 0.02) * dim))));
            }
        }
        Background::Constellation => {
            let n = 46u32;
            let pts: Vec<Pos2> = (0..n)
                .map(|i| {
                    let sp = 0.006 + hash(i * 11) * 0.01;
                    let x = rect.min.x + ((hash(i * 13) + t * sp) % 1.0) * rect.width();
                    let y = rect.min.y + ((hash(i * 17) + (t * sp * 0.7 + i as f32).sin() * 0.02 + 1.0) % 1.0) * rect.height();
                    pos2(x, y)
                })
                .collect();
            let base = if dark { Color32::from_rgb(0xc3, 0xca, 0xff) } else { accent };
            let reach = 150.0;
            for i in 0..pts.len() {
                for j in (i + 1)..pts.len() {
                    let d = pts[i].distance(pts[j]);
                    if d < reach {
                        p.line_segment([pts[i], pts[j]], Stroke::new(1.0, base.gamma_multiply((1.0 - d / reach) * 0.22 * dim)));
                    }
                }
            }
            for (i, q) in pts.iter().enumerate() {
                let tw = 0.6 + 0.4 * (t * 1.7 + i as f32).sin();
                p.circle_filled(*q, 1.6 + hash(i as u32 * 7), base.gamma_multiply(0.55 * tw * dim));
            }
        }
        Background::Dusk => {
            // Horizontal bands from a deep blue to a warm glow, shifting a little.
            let top = if dark { Color32::from_rgb(0x1a, 0x1c, 0x34) } else { Color32::from_rgb(0xd9, 0xe2, 0xff) };
            let mid = if dark { Color32::from_rgb(0x4a, 0x2a, 0x4e) } else { Color32::from_rgb(0xff, 0xd9, 0xe6) };
            let low = if dark { Color32::from_rgb(0x8a, 0x4a, 0x2e) } else { Color32::from_rgb(0xff, 0xe2, 0xc2) };
            let shift = (t * 0.05).sin() * 0.06;
            let bands = 24;
            for i in 0..bands {
                let f = i as f32 / bands as f32;
                let g = (f + shift).clamp(0.0, 1.0);
                let col = if g < 0.6 { lerp(top, mid, g / 0.6) } else { lerp(mid, low, (g - 0.6) / 0.4) };
                let r = Rect::from_min_max(pos2(rect.min.x, rect.min.y + f * rect.height()), pos2(rect.max.x, rect.min.y + (f + 1.0 / bands as f32) * rect.height() + 1.0));
                p.rect_filled(r, 0.0, col.gamma_multiply(0.55 * dim));
            }
            // A low sun.
            let sun = pos2(rect.center().x + (t * 0.03).sin() * rect.width() * 0.2, rect.min.y + rect.height() * 0.78);
            for k in 0..8 {
                p.circle_filled(sun, 30.0 + k as f32 * 22.0, Color32::from_rgb(0xff, 0xb0, 0x6a).gamma_multiply(0.05 * dim));
            }
        }
    }
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// A connector between two cards: an S-curve from the right side of `a` to the left side of `b`
/// (or the other way round when b is to the left), as points.
pub fn link_curve(a: Rect, b: Rect) -> Vec<Pos2> {
    // Going back left past cards on the same row: loop underneath, bottom to bottom, so the line
    // never runs behind the cards in between (the circle of three reads as a circle).
    let same_row = (a.center().y - b.center().y).abs() < a.height().min(b.height()) * 0.6;
    if b.center().x < a.center().x && same_row {
        let p0 = pos2(a.center().x, a.max.y);
        let p3 = pos2(b.center().x, b.max.y);
        let drop = 70.0 + (p0.x - p3.x).abs() * 0.12;
        let low = a.max.y.max(b.max.y) + drop;
        let p1 = pos2(p0.x, low);
        let p2 = pos2(p3.x, low);
        return bezier_points(p0, p1, p2, p3);
    }
    let (p0, p3, dir) = if b.center().x >= a.center().x {
        (pos2(a.max.x, a.center().y), pos2(b.min.x, b.center().y), 1.0)
    } else {
        (pos2(a.min.x, a.center().y), pos2(b.max.x, b.center().y), -1.0)
    };
    let reach = ((p3.x - p0.x).abs() * 0.5).max(40.0);
    let p1 = p0 + vec2(reach * dir, 0.0);
    let p2 = p3 - vec2(reach * dir, 0.0);
    bezier_points(p0, p1, p2, p3)
}

fn bezier_points(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2) -> Vec<Pos2> {
    (0..=40)
        .map(|i| {
            let t = i as f32 / 40.0;
            let u = 1.0 - t;
            let v = p0.to_vec2() * (u * u * u) + p1.to_vec2() * (3.0 * u * u * t) + p2.to_vec2() * (3.0 * u * t * t) + p3.to_vec2() * (t * t * t);
            v.to_pos2()
        })
        .collect()
}

/// The point at `t` (0..1) along a polyline.
pub fn along(pts: &[Pos2], t: f32) -> Pos2 {
    if pts.len() < 2 {
        return pts.first().copied().unwrap_or(Pos2::ZERO);
    }
    let f = t.clamp(0.0, 1.0) * (pts.len() - 1) as f32;
    let i = (f.floor() as usize).min(pts.len() - 2);
    let k = f - i as f32;
    pts[i] + (pts[i + 1] - pts[i]) * k
}

/// Each AI's own colour on the canvas (Drift's design, for connectors and who-said-what).
pub fn provider_color(id: &str) -> Color32 {
    match id {
        "claude" => Color32::from_rgb(0xe0, 0x8a, 0x5c),
        "codex" => Color32::from_rgb(0x5f, 0xc9, 0x9b),
        "gemini" | "gemini-api" => Color32::from_rgb(0x6c, 0x9c, 0xff),
        "antigravity" => Color32::from_rgb(0x9b, 0x8c, 0xff),
        "grok" => Color32::from_rgb(0xd6, 0xd6, 0xd3),
        "copilot" => Color32::from_rgb(0xc9, 0xa2, 0xf0),
        "opencode" => Color32::from_rgb(0xf0, 0xc6, 0x74),
        "ollama" => Color32::from_rgb(0x7f, 0xcf, 0xd6),
        "openrouter" => Color32::from_rgb(0xeb, 0xa8, 0x6f),
        "openai" => Color32::from_rgb(0x86, 0xc7, 0x9a),
        _ => Color32::from_rgb(0xa4, 0xa6, 0xaa),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glide_ends() {
        assert!(glide(0.0).abs() < 1e-3);
        assert!((glide(1.0) - 1.0).abs() < 1e-3);
        // The glide curve rushes early: well past halfway at a third of the time.
        assert!(glide(0.33) > 0.6);
    }

    #[test]
    fn gsap_eases_start_at_0_and_end_at_1() {
        for f in [power2_out, power3_out, power2_in_out, back_out, expo_out] {
            assert!(f(0.0).abs() < 1e-3, "starts at 0");
            assert!((f(1.0) - 1.0).abs() < 1e-3, "ends at 1");
        }
        // back.out overshoots; power2.out never does.
        assert!((0..100).any(|i| back_out(i as f32 / 100.0) > 1.0));
        assert!((0..=100).all(|i| power2_out(i as f32 / 100.0) <= 1.0));
        assert!(expo_out(0.3) > 0.85);
    }

    #[test]
    fn stagger_waits_its_turn() {
        // Item 4 of an entrance that started at t=1 has not begun at t=1.05, and is done by t=1.5.
        assert_eq!(stagger(1.05, 1.0, 4, 0.2, true), 0.0);
        assert_eq!(stagger(1.5, 1.0, 4, 0.2, true), 1.0);
        // Off, or not started: shown at once.
        assert_eq!(stagger(1.05, 1.0, 4, 0.2, false), 1.0);
        assert_eq!(stagger(1.05, 0.0, 4, 0.2, true), 1.0);
    }

    #[test]
    fn critically_damped_spring_settles_without_overshoot() {
        let k = 400.0;
        let mut s = Spring::at(0.0);
        let mut peak = 0.0f32;
        for _ in 0..240 {
            s.step(1.0, k, critical_damping(k), 1.0 / 60.0);
            peak = peak.max(s.value);
        }
        assert!(peak <= 1.0 + 1e-3, "no overshoot, peaked at {peak}");
        assert!(s.settled(1.0), "settled at {}", s.value);
    }

    #[test]
    fn underdamped_spring_overshoots_then_settles() {
        let k = 400.0;
        let mut s = Spring::at(0.0);
        let mut peak = 0.0f32;
        for _ in 0..600 {
            s.step(1.0, k, critical_damping(k) * 0.4, 1.0 / 60.0);
            peak = peak.max(s.value);
        }
        assert!(peak > 1.02, "springs past the target, peaked at {peak}");
        assert!(s.settled(1.0));
    }
}
