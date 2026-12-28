//! Calm UI: grey first, one accent, and colour only where it means something.
//! The values come from the Calm UI `starter.css` and follow Windows' light or dark setting.

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Rect, Response,
    Shadow, Stroke, StrokeKind, TextStyle, Theme, ThemePreference, Ui, pos2, style::ScrollAnimation, vec2,
};
use crate::saved::{Look, Settings};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

pub const XS: f32 = 12.0;
pub const MD: f32 = 14.0;
pub const LG: f32 = 16.0;
pub const XL: f32 = 18.0;

pub const CONTROL: f32 = 40.0;
pub const CONTROL_SMALL: f32 = 32.0;
pub const RADIUS: u8 = 10;
pub const RADIUS_SMALL: u8 = 8;

/// An accent colour: words and icons, then filled buttons, in the light theme. The dark theme uses one for both.
pub struct Accent {
    pub name: &'static str,
    word: Color32,
    pub fill: Color32,
    dark: Color32,
}

const fn accent(name: &'static str, word: [u8; 3], fill: [u8; 3], dark: [u8; 3]) -> Accent {
    const fn rgb([r, g, b]: [u8; 3]) -> Color32 {
        Color32::from_rgb(r, g, b)
    }
    Accent { name, word: rgb(word), fill: rgb(fill), dark: rgb(dark) }
}

pub const ACCENTS: [Accent; 4] = [
    accent("Orange", [0x9A, 0x34, 0x12], [0xC2, 0x41, 0x0C], [0xFB, 0x92, 0x3C]),
    accent("Pink", [0x9D, 0x17, 0x4D], [0xBE, 0x18, 0x5D], [0xF4, 0x72, 0xB6]),
    accent("Blue", [0x1D, 0x4E, 0xD8], [0x25, 0x63, 0xEB], [0x7D, 0xB4, 0xFF]),
    accent("Purple", [0x6D, 0x28, 0xD9], [0x7C, 0x3A, 0xED], [0xB7, 0x9C, 0xFF]),
];

/// The chosen one of `ACCENTS`.
static ACCENT: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy)]
pub struct Colours {
    pub side: Color32,
    pub bg: Color32,
    elevated: Color32,
    pub inset: Color32,
    field: Color32,
    field_line: Color32,
    pub switch_off: Color32,
    pub interactive: Color32,
    pub hover: Color32,
    press: Color32,
    border: Color32,
    divider: Color32,
    pub text: Color32,
    pub text_2: Color32,
    text_3: Color32,
    pub accent: Color32,
    pub accent_bg: Color32,
    /// Behind the selected folder.
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
}

const fn grey(value: u8) -> Color32 {
    Color32::from_gray(value)
}

/// See-through white.
const fn white(alpha: u8) -> Color32 {
    Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}

const LIGHT: Colours = Colours {
    side: grey(0xED),
    bg: grey(0xF7),
    elevated: grey(0xFF),
    inset: Color32::from_black_alpha(10),
    field: grey(0xF7),
    field_line: grey(0x8A),
    switch_off: grey(0x8A),
    interactive: Color32::from_black_alpha(20),
    hover: Color32::from_black_alpha(13),
    press: Color32::from_black_alpha(23),
    border: Color32::from_black_alpha(26),
    divider: grey(0xE8),
    text: grey(0x17),
    text_2: grey(0x50),
    text_3: grey(0x5E),
    // `with_accent` fills these in.
    accent: Color32::PLACEHOLDER,
    accent_bg: Color32::PLACEHOLDER,
    accent_soft: Color32::PLACEHOLDER,
    on_accent: Color32::WHITE,
    ok: Color32::from_rgb(0x1F, 0x6B, 0x42),
    warn: Color32::from_rgb(0x76, 0x50, 0x10),
    danger: Color32::from_rgb(0xAE, 0x2A, 0x20),
    danger_soft: Color32::from_rgb(0xFB, 0xEE, 0xEC),
};

const DARK: Colours = Colours {
    side: grey(0x0E),
    bg: grey(0x13),
    elevated: grey(0x24),
    inset: white(10),
    field: grey(0x14),
    field_line: grey(0x78),
    switch_off: grey(0x5A),
    interactive: white(23),
    hover: white(13),
    press: white(23),
    border: white(23),
    divider: white(18),
    text: grey(0xEB),
    text_2: grey(0xA8),
    text_3: grey(0x97),
    accent: Color32::PLACEHOLDER,
    accent_bg: Color32::PLACEHOLDER,
    accent_soft: Color32::PLACEHOLDER,
    on_accent: grey(0x14),
    ok: Color32::from_rgb(0x8C, 0xC4, 0xA0),
    warn: Color32::from_rgb(0xD3, 0xB6, 0x7F),
    danger: Color32::from_rgb(0xE5, 0x9B, 0x93),
    danger_soft: Color32::from_rgb(0x2A, 0x21, 0x20),
};

pub fn colours(ui: &Ui) -> Colours {
    with_accent(ui.visuals().dark_mode)
}

fn with_accent(dark: bool) -> Colours {
    let accent = &ACCENTS[ACCENT.load(Relaxed)];
    let (word, fill) = if dark { (accent.dark, accent.dark) } else { (accent.word, accent.fill) };
    let base = if dark { DARK } else { LIGHT };
    Colours { accent: word, accent_bg: fill, accent_soft: fill.gamma_multiply(0.16), ..base }
}

pub fn normal(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// The two-pixel ring around whatever has keyboard focus. Also scrolls it into view.
pub fn focus_ring(ui: &Ui, response: &Response, radius: u8) {
    if response.has_focus() {
        ui.painter().rect_stroke(response.rect, radius, Stroke::new(2.0, colours(ui).accent), StrokeKind::Outside);
    }
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
}

/// Makes the buttons drawn with this `Ui` accent-coloured.
pub fn make_primary(ui: &mut Ui) {
    let c = colours(ui);
    let widgets = &mut ui.visuals_mut().widgets;
    widgets.inactive.weak_bg_fill = c.accent_bg;
    widgets.hovered.weak_bg_fill = c.accent_bg.blend(c.hover);
    widgets.active.weak_bg_fill = c.accent_bg.blend(c.press);
}

/// Makes the buttons drawn with this `Ui` plain until the pointer is on them.
pub fn make_ghost(ui: &mut Ui) {
    ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
}

/// Makes text boxes and dropdowns drawn with this `Ui` look the same: a field with an outline.
pub fn make_field(ui: &mut Ui, invalid: bool) {
    let c = colours(ui);
    let line = Stroke::new(1.0, if invalid { c.danger } else { c.field_line });
    let widgets = &mut ui.visuals_mut().widgets;
    for widget in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
        widget.weak_bg_fill = c.field;
        widget.bg_stroke = line;
        widget.expansion = 0.0;
    }
    widgets.hovered.weak_bg_fill = c.field.blend(c.hover);
}

pub fn paint_tick(ui: &Ui, centre: egui::Pos2, colour: Color32) {
    let points = [vec2(-4.5, 0.5), vec2(-1.5, 3.5), vec2(4.5, -3.0)].map(|offset| centre + offset);
    ui.painter().line(points.into(), Stroke::new(1.8, colour));
}

pub fn paint_alert(ui: &Ui, centre: egui::Pos2, colour: Color32) {
    ui.painter().circle_stroke(centre, 6.5, Stroke::new(1.5, colour));
    ui.painter().line_segment([centre - vec2(0.0, 3.5), centre + vec2(0.0, 0.8)], Stroke::new(1.6, colour));
    ui.painter().circle_filled(centre + vec2(0.0, 3.3), 1.0, colour);
}

pub fn paint_cross(ui: &Ui, centre: egui::Pos2, colour: Color32) {
    let r = Rect::from_center_size(centre, vec2(9.0, 9.0));
    ui.painter().line_segment([r.left_top(), r.right_bottom()], Stroke::new(1.6, colour));
    ui.painter().line_segment([r.right_top(), r.left_bottom()], Stroke::new(1.6, colour));
}

pub fn paint_minimise(ui: &Ui, centre: egui::Pos2, colour: Color32) {
    ui.painter().line_segment([centre - vec2(5.0, 0.0), centre + vec2(5.0, 0.0)], Stroke::new(1.6, colour));
}

/// A folder whose front leans forward as `open` goes from 0 to 1. A record, if it holds one, rises out of it.
pub fn paint_folder(ui: &Ui, rect: Rect, open: f32, colour: Color32, record: Option<Color32>) {
    let back = colour.lerp_to_gamma(colours(ui).side, 0.5 * open.clamp(0.0, 1.0));
    ui.painter().rect_filled(Rect::from_min_size(rect.min - vec2(0.0, 2.0), vec2(8.0, 6.0)), 1.5, back);
    ui.painter().rect_filled(Rect::from_min_max(rect.min, rect.max - vec2(2.0 * open, 0.0)), 2.0, back);

    if let Some(record) = record {
        // Hidden behind the front while the folder is closed.
        let centre = pos2(rect.center().x, rect.center().y + 0.5 - 6.5 * open);
        ui.painter().circle_filled(centre, 5.5, record);
        ui.painter().circle_filled(centre, 1.8, colour);
    }

    let (lean, top) = (4.0 * open, rect.top() + 4.0 * open);
    let front = [
        pos2(rect.left() + lean, top),
        pos2(rect.right() + 0.5 * lean, top),
        pos2(rect.right() - 0.5 * lean, rect.bottom()),
        pos2(rect.left(), rect.bottom()),
    ];
    // Each corner is cut into two points, which looks round at this size.
    let points = (0..4).flat_map(|i| {
        let (corner, before, after) = (front[i], front[(i + 3) % 4], front[(i + 1) % 4]);
        [corner + (before - corner).normalized() * 1.2, corner + (after - corner).normalized() * 1.2]
    });
    ui.painter().add(egui::Shape::convex_polygon(points.collect(), colour, Stroke::NONE));
}

pub fn paint_open_folder(ui: &Ui, centre: egui::Pos2, colour: Color32) {
    paint_folder(ui, Rect::from_center_size(centre + vec2(0.0, 1.0), vec2(15.0, 11.0)), 1.0, colour, None);
}

pub fn paint_pencil(ui: &Ui, centre: egui::Pos2, colour: Color32) {
    let points = [vec2(-5.5, 5.5), vec2(-4.6, 2.0), vec2(2.8, -5.4), vec2(5.4, -2.8), vec2(-2.0, 4.6)];
    let points = points.map(|offset| centre + offset).into();
    ui.painter().add(egui::Shape::closed_line(points, Stroke::new(1.5, colour)));
}

pub fn paint_bin(ui: &Ui, centre: egui::Pos2, colour: Color32) {
    let line = |points: &[(f32, f32)]| {
        let points = points.iter().map(|(x, y)| centre + vec2(*x, *y)).collect();
        ui.painter().line(points, Stroke::new(1.5, colour));
    };
    line(&[(-6.0, -3.5), (6.0, -3.5)]);
    line(&[(-2.0, -3.5), (-2.0, -5.8), (2.0, -5.8), (2.0, -3.5)]);
    line(&[(-4.4, -3.5), (-3.6, 6.0), (3.6, 6.0), (4.4, -3.5)]);
}

pub fn paint_play(ui: &Ui, centre: egui::Pos2, colour: Color32) {
    let points = [vec2(-3.5, -5.5), vec2(6.0, 0.0), vec2(-3.5, 5.5)].map(|offset| centre + offset);
    ui.painter().add(egui::Shape::convex_polygon(points.into(), colour, Stroke::NONE));
}

pub fn paint_pause(ui: &Ui, centre: egui::Pos2, colour: Color32) {
    for x in [-3.5, 3.5] {
        ui.painter().rect_filled(Rect::from_center_size(centre + vec2(x, 0.0), vec2(3.5, 12.0)), 1.0, colour);
    }
}

/// Two triangles that point the way it skips.
pub fn paint_forward(ui: &Ui, centre: egui::Pos2, colour: Color32) {
    skip(ui, centre, colour, 1.0);
}

pub fn paint_back(ui: &Ui, centre: egui::Pos2, colour: Color32) {
    skip(ui, centre, colour, -1.0);
}

fn skip(ui: &Ui, centre: egui::Pos2, colour: Color32, way: f32) {
    for x in [-7.0, 0.5] {
        let points = [vec2(x * way, -5.0), vec2((x + 7.0) * way, 0.0), vec2(x * way, 5.0)].map(|offset| centre + offset);
        ui.painter().add(egui::Shape::convex_polygon(points.into(), colour, Stroke::NONE));
    }
}

pub fn paint_clock(ui: &Ui, centre: egui::Pos2, colour: Color32) {
    ui.painter().circle_stroke(centre, 7.0, Stroke::new(1.6, colour));
    let hands = [vec2(0.0, -4.0), vec2(0.0, 0.5), vec2(3.0, 2.0)].map(|offset| centre + offset);
    ui.painter().line(hands.into(), Stroke::new(1.6, colour));
}

/// `turn` is in radians.
pub fn paint_gear(ui: &Ui, centre: egui::Pos2, turn: f32, colour: Color32) {
    for tooth in 0..8 {
        let direction = egui::Vec2::angled(turn + tooth as f32 * std::f32::consts::FRAC_PI_4);
        ui.painter().line_segment([centre + direction * 4.5, centre + direction * 7.5], Stroke::new(2.4, colour));
    }
    ui.painter().circle_stroke(centre, 4.2, Stroke::new(2.0, colour));
}

/// An animation's length in seconds: none at all when animations are off.
pub fn time(ui: &Ui, seconds: f32) -> f32 {
    if ui.style().animation_time > 0.0 { seconds } else { 0.0 }
}

/// Follows `target`, starting fast and slowing down. The first call jumps straight to it.
pub fn glide(ui: &Ui, id: Id, target: f32, seconds: f32) -> f32 {
    let now = ui.input(|i| i.time);
    let (from, to, start) = ui.data(|d| d.get_temp(id)).unwrap_or((target, target, now));
    let seconds = time(ui, seconds);
    let done = if seconds > 0.0 { ((now - start) as f32 / seconds).min(1.0) } else { 1.0 };
    let value = egui::lerp(from..=to, egui::emath::easing::cubic_out(done));
    if to != target {
        ui.data_mut(|d| d.insert_temp(id, (value, target, now)));
    } else if done >= 1.0 {
        ui.data_mut(|d| d.insert_temp(id, (to, to, start)));
    }
    if to != target || done < 1.0 {
        ui.ctx().request_repaint();
    }
    value
}

/// Goes from 0 to 1 after the first call with this id.
pub fn appear(ui: &Ui, id: Id, seconds: f32) -> f32 {
    let now = ui.input(|i| i.time);
    let start: f64 = ui.data_mut(|d| *d.get_temp_mut_or(id, now));
    let seconds = time(ui, seconds);
    if seconds <= 0.0 || now - start >= seconds.into() {
        return 1.0;
    }
    ui.ctx().request_repaint();
    egui::emath::easing::cubic_out((now - start) as f32 / seconds)
}

pub fn paint_chevron(ui: &Ui, rect: Rect) {
    let c = rect.center();
    let points = vec![pos2(c.x - 4.0, c.y - 2.0), pos2(c.x, c.y + 2.0), pos2(c.x + 4.0, c.y - 2.0)];
    ui.painter().line(points, Stroke::new(1.6, colours(ui).text_2));
}

/// Reads the Windows setting "Animation effects".
fn reduce_motion() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, value: *mut i32, flags: u32) -> i32;
    }
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    let mut animations = 1;
    // SAFETY: this action writes one BOOL to `value`, which points to a live i32.
    let read = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut animations, 0) };
    read != 0 && animations == 0
}

pub fn set_fonts(ctx: &Context) {
    // The built-in fonts stay behind Geist as the fallback for other alphabets.
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let files: [(FontFamily, &str, &'static [u8]); 4] = [
        (FontFamily::Proportional, "Geist", include_bytes!("../assets/fonts/Geist-Regular.ttf")),
        (FontFamily::Name("medium".into()), "Geist Medium", include_bytes!("../assets/fonts/Geist-Medium.ttf")),
        (FontFamily::Name("strong".into()), "Geist SemiBold", include_bytes!("../assets/fonts/Geist-SemiBold.ttf")),
        (FontFamily::Monospace, "Geist Mono", include_bytes!("../assets/fonts/GeistMono-Regular.ttf")),
    ];
    for (family, name, bytes) in files {
        fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
        fonts.families.entry(family).or_insert_with(|| fallback.clone()).insert(0, name.to_owned());
    }
    ctx.set_fonts(fonts);
}

/// Can be called again whenever the settings change.
pub fn apply(ctx: &Context, settings: &Settings) {
    ACCENT.store(settings.accent.min(ACCENTS.len() - 1), Relaxed);
    ctx.set_theme(match settings.look {
        Look::System => ThemePreference::System,
        Look::Light => ThemePreference::Light,
        Look::Dark => ThemePreference::Dark,
    });
    let still = !settings.animations || reduce_motion();
    for theme in [Theme::Light, Theme::Dark] {
        let c = with_accent(theme == Theme::Dark);
        ctx.style_mut_of(theme, |style| {
            style.text_styles.insert(TextStyle::Body, normal(MD));
            style.text_styles.insert(TextStyle::Button, medium(MD));
            style.text_styles.insert(TextStyle::Monospace, mono(MD));
            style.spacing.item_spacing = vec2(8.0, 8.0);
            style.spacing.button_padding = vec2(16.0, 0.0);
            style.spacing.interact_size.y = CONTROL;
            style.spacing.menu_margin = egui::Margin::same(8);
            style.animation_time = if still { 0.0 } else { 0.15 };
            style.scroll_animation = if still { ScrollAnimation::none() } else { ScrollAnimation::default() };

            let visuals = &mut style.visuals;
            visuals.override_text_color = Some(c.text);
            visuals.weak_text_color = Some(c.text_3);
            visuals.panel_fill = c.bg;
            visuals.window_fill = c.elevated;
            visuals.window_stroke = Stroke::new(1.0, c.border);
            visuals.popup_shadow = Shadow { offset: [0, 12], blur: 32, spread: 0, color: Color32::from_black_alpha(36) };
            visuals.window_corner_radius = CornerRadius::same(RADIUS);
            visuals.menu_corner_radius = CornerRadius::same(RADIUS);
            visuals.text_edit_bg_color = Some(c.field);
            visuals.extreme_bg_color = c.interactive;
            visuals.selection.bg_fill = c.interactive;
            visuals.selection.stroke = Stroke::new(2.0, c.accent);
            visuals.text_cursor.stroke.color = c.accent;
            visuals.disabled_alpha = 0.5;
            visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c.divider);
            let widgets = &mut visuals.widgets;
            for (widget, fill) in [
                (&mut widgets.inactive, c.interactive),
                (&mut widgets.hovered, c.interactive.blend(c.hover)),
                (&mut widgets.active, c.interactive.blend(c.press)),
                (&mut widgets.open, c.interactive),
            ] {
                widget.bg_fill = fill;
                widget.weak_bg_fill = fill;
                widget.bg_stroke = Stroke::NONE;
                widget.fg_stroke = Stroke::new(1.6, c.text);
                widget.corner_radius = CornerRadius::same(RADIUS);
                widget.expansion = 0.0;
            }
            // Pressed buttons shrink a little.
            widgets.active.expansion = -1.0;
        });
    }
}

/// Paints a tick box. `None` means some, but not all, are ticked. `filled` goes from 0 to 1 as the fill grows.
pub fn paint_checkbox(ui: &Ui, centre: egui::Pos2, state: Option<bool>, filled: f32, hovered: bool) {
    let c = colours(ui);
    let rect = Rect::from_center_size(centre, vec2(20.0, 20.0));
    if filled < 1.0 {
        ui.painter().rect_filled(rect, 6.0, if hovered { c.field.blend(c.hover) } else { c.field });
        ui.painter().rect_stroke(rect, 6.0, Stroke::new(1.0, c.field_line), StrokeKind::Inside);
    }
    if filled > 0.0 {
        let fill = Rect::from_center_size(centre, rect.size() * filled);
        ui.painter().rect_filled(fill, 6.0 * filled, if hovered { c.accent_bg.blend(c.hover) } else { c.accent_bg });
    }
    match state {
        Some(true) => paint_tick(ui, centre, c.on_accent.gamma_multiply(filled)),
        Some(false) => {}
        None => {
            let half = vec2(4.0, 0.0);
            ui.painter().line_segment([centre - half, centre + half], Stroke::new(1.8, c.on_accent));
        }
    }
}

/// The distance from the top that centres lines of text with a 4 px gap in a row.
pub fn centred_top(ui: &Ui, row: f32, fonts: &[FontId]) -> f32 {
    let text: f32 = fonts.iter().map(|font| ui.fonts_mut(|f| f.row_height(font))).sum();
    ((row - text - 4.0 * (fonts.len() - 1) as f32) / 2.0).round()
}

