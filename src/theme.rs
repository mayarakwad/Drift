// Colours, plus Drift's design system:
// spacing, radii, type scale, elevation, interaction colours, and the widgets built on them (kit).
use egui::Color32;
use serde::{Deserialize, Serialize};

pub mod kit;

/// Spacing scale (points). Use these, not loose numbers, in the chrome.
#[allow(dead_code)]
pub mod space {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
}

/// Corner radii (points): 8 for small controls, 12 for rows and inputs, 16 for cards and panels, and
/// fully round for pills and avatars (`pill`).
#[allow(dead_code)]
pub mod radius {
    pub const XS: f32 = 4.0;
    /// Small controls: buttons, chips, key caps, icon buttons.
    pub const SM: f32 = 8.0;
    /// Rows and inputs.
    pub const MD: f32 = 12.0;
    /// Cards and panels.
    pub const LG: f32 = 16.0;
    /// Modals and the biggest surfaces.
    pub const XL: f32 = 20.0;

    /// A corner radius of `r` points (rounded to whole points, as egui stores them).
    pub fn of(r: f32) -> egui::CornerRadius {
        egui::CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
    }

    /// Fully round for a rectangle: half its shorter side. Pills, round buttons and avatars.
    pub fn pill(rect: egui::Rect) -> egui::CornerRadius {
        of(rect.width().min(rect.height()) / 2.0)
    }
}

/// Type scale (points): 12 / 13 / 14 / 16 / 20, plus a 28 display size for the setup wizard.
/// Weights: regular for reading and metadata; semibold for names, headings and titles.
#[allow(dead_code)]
pub mod ty {
    /// The display size (the setup wizard's pages). Semibold.
    pub const TITLE: f32 = 28.0;
    /// A panel's or modal's title. Semibold.
    pub const LEAD: f32 = 20.0;
    /// A section's heading. Semibold.
    pub const HEADING: f32 = 16.0;
    /// Reading text and row names.
    pub const BODY: f32 = 14.0;
    /// Secondary text and controls.
    pub const SMALL: f32 = 13.0;
    /// Metadata: times, hints, key caps.
    pub const CAPTION: f32 = 12.0;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Accent {
    #[default]
    Blue,
    Iris,
    Ocean,
    Grove,
    Ember,
    Rose,
}

impl Accent {
    pub const ALL: [Accent; 6] = [Accent::Blue, Accent::Iris, Accent::Ocean, Accent::Grove, Accent::Ember, Accent::Rose];
    pub fn name(self) -> &'static str {
        match self {
            Accent::Blue => "Blue",
            Accent::Iris => "Iris",
            Accent::Ocean => "Ocean",
            Accent::Grove => "Grove",
            Accent::Ember => "Ember",
            Accent::Rose => "Rose",
        }
    }
    /// (fill dark, text dark, fill light)
    fn values(self) -> (u32, u32, u32) {
        match self {
            Accent::Blue => (0x3446f0, 0xc3caff, 0x3446f0),
            Accent::Iris => (0x6c47e8, 0xd6caff, 0x6236e0),
            Accent::Ocean => (0x0f6f8c, 0xa7e2f2, 0x0b6681),
            Accent::Grove => (0x1a7350, 0xade6c8, 0x166a49),
            Accent::Ember => (0xb8461a, 0xffcdb1, 0xad3f12),
            Accent::Rose => (0xc0275e, 0xffc3d7, 0xb4245a),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum GridStyle {
    #[default]
    Dots,
    Lines,
    None,
}

pub fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// How cards are drawn (Drift's own designs).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum CardStyle {
    #[default]
    Solid,
    /// See-through, so the background shows behind.
    Glass,
    /// Just an outline on the canvas colour.
    Outline,
}

impl CardStyle {
    pub const ALL: [CardStyle; 3] = [CardStyle::Solid, CardStyle::Glass, CardStyle::Outline];
    pub fn name(self) -> &'static str {
        match self {
            CardStyle::Solid => "Solid",
            CardStyle::Glass => "Glass",
            CardStyle::Outline => "Outline",
        }
    }
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// An overlay colour (with alpha) laid over an opaque one.
fn over(fg: Color32, bg: Color32) -> Color32 {
    let [r, g, b, a] = fg.to_srgba_unmultiplied();
    let k = a as f32 / 255.0;
    let m = |f: u8, b: u8| (f as f32 * k + b as f32 * (1.0 - k)).round() as u8;
    Color32::from_rgb(m(r, bg.r()), m(g, bg.g()), m(b, bg.b()))
}

/// `fg`, moved toward `toward` only as far as it takes to reach `min` contrast on every background.
fn lift(fg: Color32, toward: Color32, bgs: &[Color32], min: f32) -> Color32 {
    let mut t = 0.0;
    while t <= 1.0 {
        let c = mix(fg, toward, t);
        if bgs.iter().all(|b| kit::contrast(c, *b) >= min) {
            return c;
        }
        t += 0.04;
    }
    toward
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(m(ar, br), m(ag, bg), m(ab, bb), m(aa, ba))
}

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub chrome: Color32,
    pub canvas: Color32,
    pub app: Color32,
    pub raised: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub selected: Color32,
    pub line: Color32,
    pub line_soft: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub success: Color32,
    pub grid: Color32,
    pub dark: bool,
    /// A card's fill (the app surface, see-through for Glass, the canvas for Outline).
    pub card: Color32,
    /// A card's outline when not selected.
    pub card_line: Color32,
    /// Interaction colours, derived from the look (so they follow every skin, light and dark):
    /// a hovered row, a pressed one, a selected one's tint, the keyboard-focus ring, the modal backdrop,
    /// a slider/switch track, and an input field's well.
    pub hover: Color32,
    pub press: Color32,
    pub accent_soft: Color32,
    pub ring: Color32,
    pub scrim: Color32,
    pub track: Color32,
    pub field: Color32,
}

impl Palette {
    /// The look with a skin (one of the skins in skins.rs, or "classic") and a card style on top.
    /// A skin that has no colours for this mode leaves Classic's.
    pub fn themed(mode: ThemeMode, accent: Accent, skin: &str, card: CardStyle) -> Self {
        let mut p = Palette::new(mode, accent);
        if let Some(def) = crate::skins::SKINS.iter().find(|s| s.id == skin) {
            let colors = if p.dark { def.dark } else { def.light };
            if let Some(sc) = colors {
                let c = sc.c;
                p.chrome = hex(c[0]);
                p.canvas = hex(c[1]);
                p.app = hex(c[2]);
                p.raised = hex(c[3]);
                p.text = hex(c[4]);
                p.muted = hex(c[5]);
                p.faint = hex(c[6]);
                p.accent = hex(c[7]);
                p.accent_text = hex(c[8]);
                p.on_accent = hex(c[9]);
                p.danger = hex(c[10]);
                p.selected = mix(p.raised, p.text, 0.10);
                p.line = match sc.line {
                    Some(l) if hex(l) != p.app => hex(l),
                    _ => with_alpha(p.text, if p.dark { 0.075 } else { 0.10 }),
                };
                p.line_soft = with_alpha(p.text, if p.dark { 0.04 } else { 0.055 });
                p.grid = with_alpha(p.text, 0.14);
                // A skin whose raised surface is its app surface: lift it a touch so panels still read.
                if p.raised == p.app {
                    p.raised = mix(p.app, p.text, 0.05);
                }
            }
        }
        p.card = p.app;
        p.card_line = p.line;
        match card {
            CardStyle::Solid => {}
            CardStyle::Glass => {
                p.card = with_alpha(p.app, 0.72);
                p.card_line = with_alpha(p.text, 0.16);
            }
            CardStyle::Outline => {
                p.card = p.canvas;
                p.card_line = with_alpha(p.text, 0.22);
            }
        }
        p.finish();
        p
    }

    /// Fill in the interaction colours from the surface, text and accent colours.
    fn finish(&mut self) {
        let dark = self.dark;
        self.hover = with_alpha(self.text, if dark { 0.055 } else { 0.05 });
        self.press = with_alpha(self.text, if dark { 0.10 } else { 0.09 });
        self.accent_soft = with_alpha(self.accent, if dark { 0.30 } else { 0.13 });
        self.ring = with_alpha(self.accent_text, 0.80);
        self.scrim = Color32::from_rgba_unmultiplied(8, 9, 12, if dark { 150 } else { 100 });
        self.track = with_alpha(self.text, if dark { 0.15 } else { 0.14 });
        self.field = if dark { mix(self.raised, Color32::BLACK, 0.22) } else { mix(self.raised, self.text, 0.045) };
        // A floor for secondary text (4.5:1) and captions/hints (3:1) on every surface the chrome draws on,
        // for skins whose own values fall short; skins that already clear it are left exactly as they are.
        let surfaces = [self.chrome, self.canvas, self.raised, self.field];
        self.muted = lift(self.muted, self.text, &surfaces, 4.5);
        self.faint = lift(self.faint, self.muted, &surfaces, 3.0);
        // The selected-row tint: as strong as it can be while the text on it stays readable.
        let mut a = if dark { 0.30 } else { 0.13 };
        while a > 0.06 {
            let tint = over(with_alpha(self.accent, a), self.raised);
            if kit::contrast(self.text, tint) >= 4.5 && kit::contrast(self.accent_text, tint) >= 3.0 {
                break;
            }
            a -= 0.02;
        }
        self.accent_soft = with_alpha(self.accent, a);
    }

    /// Elevation: 1 = resting chip or control, 2 = menu, toast or floating toolbar, 3 = modal panel.
    /// Soft: a wide, low-contrast shadow, with the faint 1 px line (`line`) doing the edge work.
    pub fn shadow(&self, level: u8) -> egui::epaint::Shadow {
        let (offset, blur, a) = match (level, self.dark) {
            (0, _) => return egui::epaint::Shadow::NONE,
            (1, true) => (1, 6, 70),
            (1, false) => (1, 6, 20),
            (2, true) => (8, 24, 110),
            (2, false) => (8, 24, 34),
            (_, true) => (20, 56, 150),
            (_, false) => (20, 56, 56),
        };
        egui::epaint::Shadow { offset: [0, offset], blur, spread: 0, color: Color32::from_black_alpha(a) }
    }

    /// A surface at an elevation: 0 = the chrome or canvas, 1 = a raised panel (slightly lighter than the
    /// background in dark mode, white-ish in light), 2 = a floating surface (menu, pill, popover). Derived
    /// from the palette, so every skin gets its own.
    pub fn surface(&self, level: u8) -> Color32 {
        match level {
            0 => self.chrome,
            1 => self.raised,
            _ => {
                if self.dark {
                    mix(self.raised, self.text, 0.045)
                } else {
                    mix(self.raised, Color32::WHITE, 0.6)
                }
            }
        }
    }

    /// Part way from one look to another (a cross-fade when the look changes).
    pub fn lerp(&self, to: &Palette, t: f32) -> Palette {
        let t = t.clamp(0.0, 1.0);
        Palette {
            chrome: mix(self.chrome, to.chrome, t),
            canvas: mix(self.canvas, to.canvas, t),
            app: mix(self.app, to.app, t),
            raised: mix(self.raised, to.raised, t),
            text: mix(self.text, to.text, t),
            muted: mix(self.muted, to.muted, t),
            faint: mix(self.faint, to.faint, t),
            selected: mix(self.selected, to.selected, t),
            line: mix(self.line, to.line, t),
            line_soft: mix(self.line_soft, to.line_soft, t),
            accent: mix(self.accent, to.accent, t),
            accent_text: mix(self.accent_text, to.accent_text, t),
            on_accent: mix(self.on_accent, to.on_accent, t),
            danger: mix(self.danger, to.danger, t),
            success: mix(self.success, to.success, t),
            grid: mix(self.grid, to.grid, t),
            dark: if t < 0.5 { self.dark } else { to.dark },
            card: mix(self.card, to.card, t),
            card_line: mix(self.card_line, to.card_line, t),
            hover: mix(self.hover, to.hover, t),
            press: mix(self.press, to.press, t),
            accent_soft: mix(self.accent_soft, to.accent_soft, t),
            ring: mix(self.ring, to.ring, t),
            scrim: mix(self.scrim, to.scrim, t),
            track: mix(self.track, to.track, t),
            field: mix(self.field, to.field, t),
        }
    }

    pub fn new(mode: ThemeMode, accent: Accent) -> Self {
        let mut p = Self::base(mode, accent);
        p.card = p.app;
        p.card_line = p.line;
        p.finish();
        p
    }

    fn base(mode: ThemeMode, accent: Accent) -> Self {
        let (fill_d, text_d, fill_l) = accent.values();
        match mode {
            ThemeMode::Dark => Palette {
                chrome: hex(0x161719),
                canvas: hex(0x1c1d20),
                app: hex(0x1c1d20),
                raised: hex(0x25262a),
                text: hex(0xf3f3f1),
                muted: hex(0xa4a6aa),
                faint: hex(0x8b8e94),
                selected: hex(0x2f3035),
                // The line is text at 7.5%, the soft line at 4%.
                line: Color32::from_rgba_unmultiplied(243, 243, 241, 19),
                line_soft: Color32::from_rgba_unmultiplied(243, 243, 241, 10),
                accent: hex(fill_d),
                accent_text: hex(text_d),
                on_accent: hex(0xf3f3f1),
                danger: hex(0xe5645f),
                success: hex(0x86c79a),
                grid: Color32::from_rgba_unmultiplied(255, 255, 255, 34),
                dark: true,
                card: Color32::TRANSPARENT,
                card_line: Color32::TRANSPARENT,
                hover: Color32::TRANSPARENT,
                press: Color32::TRANSPARENT,
                accent_soft: Color32::TRANSPARENT,
                ring: Color32::TRANSPARENT,
                scrim: Color32::TRANSPARENT,
                track: Color32::TRANSPARENT,
                field: Color32::TRANSPARENT,
            },
            ThemeMode::Light => Palette {
                chrome: hex(0xeeeeec),
                canvas: hex(0xf5f5f3),
                app: hex(0xfdfdfc),
                raised: hex(0xffffff),
                text: hex(0x1d1e21),
                muted: hex(0x5f6166),
                faint: hex(0x6e7176),
                selected: hex(0xe9e9e6),
                line: Color32::from_rgba_unmultiplied(29, 30, 33, 26),
                // Light: line 10%, soft 5.5% of the text colour.
                line_soft: Color32::from_rgba_unmultiplied(29, 30, 33, 14),
                accent: hex(fill_l),
                accent_text: hex(fill_l),
                on_accent: Color32::WHITE,
                danger: hex(0xb93833),
                success: hex(0x2e7d4a),
                grid: Color32::from_rgba_unmultiplied(29, 30, 33, 40),
                dark: false,
                card: Color32::TRANSPARENT,
                card_line: Color32::TRANSPARENT,
                hover: Color32::TRANSPARENT,
                press: Color32::TRANSPARENT,
                accent_soft: Color32::TRANSPARENT,
                ring: Color32::TRANSPARENT,
                scrim: Color32::TRANSPARENT,
                track: Color32::TRANSPARENT,
                field: Color32::TRANSPARENT,
            },
        }
    }

    pub fn apply(&self, ctx: &egui::Context) {
        install_fonts(ctx);
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.window_shadow = self.shadow(3);
        v.popup_shadow = self.shadow(2);
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        v.panel_fill = self.chrome;
        // Floating surfaces (menus, tooltips, popovers) sit one step above the raised panels.
        v.window_fill = self.surface(2);
        v.window_stroke = egui::Stroke::new(1.0, self.line);
        v.extreme_bg_color = self.raised;
        v.faint_bg_color = self.selected;
        v.override_text_color = Some(self.text);
        v.hyperlink_color = self.accent_text;
        v.selection.bg_fill = self.accent.gamma_multiply(0.6);
        v.selection.stroke = egui::Stroke::new(1.5, self.ring);
        v.window_corner_radius = radius::of(radius::LG);
        v.menu_corner_radius = radius::of(radius::MD);
        let r = radius::of(radius::SM);
        v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, self.line);
        v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, self.text);
        // Slider rails and checkbox wells use this fill: a step off the panel colour so they show.
        v.widgets.inactive.bg_fill = self.selected;
        v.widgets.inactive.weak_bg_fill = self.raised;
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, self.line);
        v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, self.muted);
        v.widgets.inactive.corner_radius = r;
        v.widgets.hovered.bg_fill = self.selected;
        v.widgets.hovered.weak_bg_fill = self.selected;
        v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, self.line);
        v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, self.text);
        v.widgets.hovered.corner_radius = r;
        v.widgets.active.bg_fill = self.selected;
        v.widgets.active.weak_bg_fill = self.selected;
        v.widgets.active.fg_stroke = egui::Stroke::new(1.0, self.text);
        v.widgets.active.corner_radius = r;
        v.widgets.open.corner_radius = r;
        // Widgets keep their size on hover and press (the chrome's own controls animate instead).
        v.widgets.hovered.expansion = 0.0;
        v.widgets.active.expansion = 0.0;
        v.text_edit_bg_color = Some(self.raised);
        ctx.set_visuals(v);
        // Menus, tooltips and scrolling: roomier menus and rows, a slightly longer tooltip delay so they
        // don't flicker, and a short eased scroll for every programmatic scroll (the chats' auto-scroll).
        ctx.global_style_mut(|st| {
            st.spacing.menu_margin = egui::Margin::same(space::SM as i8 - 2);
            st.spacing.button_padding = egui::vec2(space::MD, space::XS + 1.0);
            st.spacing.item_spacing = egui::vec2(space::SM, space::XS + 2.0);
            st.spacing.interact_size.y = 28.0;
            st.spacing.tooltip_width = 320.0;
            st.interaction.tooltip_delay = 0.35;
            st.scroll_animation = egui::style::ScrollAnimation::new(900.0, egui::Rangef::new(0.12, 0.34));
        });
    }
}

/// The interface font: Segoe UI (regular and semibold) from Windows' own fonts folder, ahead of egui's
/// built-in Ubuntu-Light, which stays as the fallback for any glyph Segoe lacks. Installed once.
/// `semibold` is a family of its own, because egui's `.strong()` only recolours text.
pub fn install_fonts(ctx: &egui::Context) {
    use egui::{FontData, FontDefinitions, FontFamily, Id};
    let flag = Id::unique("drift-fonts-installed");
    if ctx.data(|d| d.get_temp::<bool>(flag)).unwrap_or(false) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(flag, true));
    let dir = std::env::var_os("WINDIR").map(|w| std::path::PathBuf::from(w).join("Fonts"));
    let load = |file: &str| dir.as_ref().and_then(|d| std::fs::read(d.join(file)).ok());
    let mut defs = FontDefinitions::default();
    let base = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut semi = base.clone();
    if let Some(bytes) = load("segoeui.ttf") {
        defs.font_data.insert("segoe-ui".into(), std::sync::Arc::new(FontData::from_owned(bytes)));
        let fam = defs.families.entry(FontFamily::Proportional).or_default();
        fam.insert(0, "segoe-ui".into());
        semi.insert(0, "segoe-ui".into());
    }
    if let Some(bytes) = load("seguisb.ttf") {
        defs.font_data.insert("segoe-ui-semibold".into(), std::sync::Arc::new(FontData::from_owned(bytes)));
        semi.insert(0, "segoe-ui-semibold".into());
    }
    defs.families.insert(FontFamily::Name("semibold".into()), semi);
    ctx.set_fonts(defs);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(c: Color32) -> f32 {
        (0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32) / 255.0
    }

    #[test]
    fn every_skin_keeps_text_readable() {
        let mut ids: Vec<&str> = vec!["classic"];
        ids.extend(crate::skins::SKINS.iter().map(|k| k.id));
        for id in ids {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                for card in CardStyle::ALL {
                    let p = Palette::themed(mode, Accent::Blue, id, card);
                    let d = (lum(p.text) - lum(p.app)).abs();
                    assert!(d > 0.35, "{id} {mode:?}: text vs app contrast {d}");
                    assert!((lum(p.text) - lum(p.canvas)).abs() > 0.35, "{id} {mode:?}: text vs canvas");
                }
            }
        }
    }

    /// Every pair the chrome draws text on: reads in every skin, light and dark.
    #[test]
    fn chrome_text_pairs_keep_contrast() {
        use kit::contrast;
        let mut ids: Vec<&str> = vec!["classic"];
        ids.extend(crate::skins::SKINS.iter().map(|k| k.id));
        let mut worst: Vec<(&str, f32, String)> = vec![];
        let mut fails: Vec<String> = vec![];
        let mut note = |name: &'static str, min: f32, v: f32, who: String, worst: &mut Vec<(&'static str, f32, String)>| {
            if v < min {
                fails.push(format!("{who}: {name} contrast {v:.2} is under {min}"));
            }
            match worst.iter_mut().find(|w| w.0 == name) {
                Some(w) if w.1 <= v => {}
                Some(w) => *w = (name, v, who),
                None => worst.push((name, v, who)),
            }
        };
        for id in ids {
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                for accent in Accent::ALL {
                    let p = Palette::themed(mode, accent, id, CardStyle::Solid);
                    let who = format!("{id} {mode:?} {accent:?}");
                    // Body text and secondary text on the sidebar and on the panels.
                    note("text on chrome", 4.5, contrast(p.text, p.chrome), who.clone(), &mut worst);
                    note("text on raised", 4.5, contrast(p.text, p.raised), who.clone(), &mut worst);
                    note("muted on chrome", 4.5, contrast(p.muted, p.chrome), who.clone(), &mut worst);
                    note("muted on raised", 4.5, contrast(p.muted, p.raised), who.clone(), &mut worst);
                    note("muted on field", 4.5, contrast(p.muted, p.field), who.clone(), &mut worst);
                    note("faint on chrome", 3.0, contrast(p.faint, p.chrome), who.clone(), &mut worst);
                    note("faint on raised", 3.0, contrast(p.faint, p.raised), who.clone(), &mut worst);
                    // A hovered, a pressed and a selected row still read.
                    note("text on hover", 4.5, contrast(p.text, over(p.hover, p.chrome)), who.clone(), &mut worst);
                    note("text on press", 4.5, contrast(p.text, over(p.press, p.chrome)), who.clone(), &mut worst);
                    note("text on selected", 4.5, contrast(p.text, p.selected), who.clone(), &mut worst);
                    // Accent: its text on a selected tint, and the button label on the accent fill.
                    let tint = over(p.accent_soft, p.raised);
                    note("accent text on tint", 3.0, contrast(p.accent_text, tint), who.clone(), &mut worst);
                    note("text on tint", 4.5, contrast(p.text, tint), who.clone(), &mut worst);
                    note("button label", 4.0, contrast(kit::on_color(p.accent, p.on_accent), p.accent), who.clone(), &mut worst);
                    // Inputs: text and hints in an input well.
                    note("text on field", 4.5, contrast(p.text, p.field), who.clone(), &mut worst);
                    note("faint on field", 3.0, contrast(p.faint, p.field), who.clone(), &mut worst);
                    // The slider/switch track and the focus ring show against the panel.
                    note("ring on raised", 3.0, contrast(over(p.ring, p.raised), p.raised), who.clone(), &mut worst);
                    note("danger on raised", 4.0, contrast(p.danger, p.raised), who.clone(), &mut worst);
                }
            }
        }
        for (n, v, who) in worst {
            println!("{n}: worst {v:.2} ({who})");
        }
        assert!(fails.is_empty(), "{} failures, e.g.
{}", fails.len(), fails.iter().take(40).cloned().collect::<Vec<_>>().join("
"));
    }

    #[test]
    fn lerp_ends_match() {
        let a = Palette::themed(ThemeMode::Dark, Accent::Blue, "nord", CardStyle::Solid);
        let b = Palette::themed(ThemeMode::Light, Accent::Rose, "github", CardStyle::Glass);
        assert!(a.lerp(&b, 0.0) == a);
        assert!(a.lerp(&b, 1.0) == b);
    }
}
