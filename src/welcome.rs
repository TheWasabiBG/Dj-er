//! The welcome shown on the first start: a record in a folder, then confetti and a message.

use crate::theme::*;
use eframe::egui::{
    Button, Color32, CursorIcon, FontId, Id, LayerId, Order, Pos2, Rect, RichText, Role, Sense, Shape, Stroke, Theme, Ui,
    UiBuilder, Vec2, WidgetInfo, emath::easing, lerp, pos2, vec2,
};
use std::f32::consts::TAU;

const TITLE: &str = "Welcome to Djer";
const MESSAGE: &str = "Search, listen and download your music.";
const FROM: &str = "This app was made for Vito.";
/// How fast a record turns: 33 1/3 times a minute, in radians a second.
const SPEED: f32 = TAU * 33.333 / 60.0;
/// How long the scene takes to fade into the app, in seconds.
const FADE: f32 = 0.6;

// The colours of the app icon, whichever accent is chosen.
const FOLDER_BACK: Color32 = Color32::from_rgb(0x8A, 0x2F, 0x0F);
const FOLDER_FRONT: Color32 = Color32::from_rgb(0xEA, 0x58, 0x0C);
const LABEL: Color32 = Color32::from_rgb(0xFD, 0xBA, 0x74);

const PAPER: [Color32; 6] = [
    Color32::from_rgb(0xFB, 0x92, 0x3C),
    Color32::from_rgb(0xFD, 0xD3, 0x4D),
    Color32::from_rgb(0xE5, 0x48, 0x4D),
    Color32::from_rgb(0x3F, 0xB9, 0x7A),
    Color32::from_rgb(0xF5, 0xF0, 0xE8),
    Color32::from_rgb(0x5A, 0xA9, 0xF5),
];

/// The times, in egui's seconds, at which each part started.
pub struct Welcome {
    shown: f64,
    /// The click on "Welcome".
    opened: Option<f64>,
    /// The click on "Start".
    left: Option<f64>,
    /// How far the record has turned, and how fast it turns now.
    turned: f32,
    speed: f32,
    /// Where the hand holds the record, as an angle.
    held: Option<f32>,
    confetti: Vec<Piece>,
    /// Where the window was on the screen, when, and how fast it moved.
    window: Option<(Pos2, f64)>,
    window_speed: Vec2,
}

impl Welcome {
    pub fn new(now: f64) -> Self {
        Self { shown: now, opened: None, left: None, turned: 0.0, speed: SPEED, held: None, confetti: Vec::new(), window: None, window_speed: Vec2::ZERO }
    }

    /// Whether the app is to be drawn below the scene, because the scene is fading out.
    pub fn leaving(&self) -> bool {
        self.left.is_some()
    }

    /// Returns true when the scene is over.
    pub fn show(&mut self, ui: &mut Ui) -> bool {
        let still = time(ui, 1.0) == 0.0;
        let now = ui.input(|i| i.time);
        // Without animations everything is at its end from the start.
        let since = |start: Option<f64>| start.map(|start| if still { 1000.0 } else { (now - start) as f32 });
        let shown = since(Some(self.shown)).unwrap_or_default();
        let opened = since(self.opened);
        let left = since(self.left);
        if left.is_some_and(|t| t >= FADE) {
            return true;
        }
        if !still {
            ui.ctx().request_repaint();
        }

        let window = ui.ctx().content_rect();
        let layer = LayerId::new(Order::Foreground, Id::unique("welcome"));
        let mut builder = UiBuilder::new().id_salt("welcome").max_rect(window);
        if left.is_some() {
            builder = builder.layer_id(layer);
        }
        let ui = &mut ui.new_child(builder);
        // Always dark, so that the confetti shows.
        ui.set_style(ui.ctx().style_of(Theme::Dark));
        ui.set_opacity(1.0 - left.map_or(0.0, |t| easing::cubic_in_out(t / FADE)));
        ui.painter().rect_filled(window, 0.0, colours(ui).bg);

        let turn = if still { 0.0 } else { shown };
        let centre = window.center();
        // The record comes up with a little spring, and then keeps floating.
        let up = opened.map_or(0.0, |t| easing::back_out((t / 0.7).min(1.0)));
        let float = if still { 0.0 } else { 3.0 * (turn * 1.6).sin() };
        let arrive = easing::cubic_out((shown / 0.6).min(1.0));
        let art = centre + vec2(0.0, -50.0 + 24.0 * (1.0 - arrive));
        folder_back(ui, art);
        let middle = art + vec2(0.0, -20.0 - 57.0 * up + float);
        if self.opened.is_some() && self.left.is_none() {
            self.scratch(ui, middle);
        }
        if self.held.is_none() {
            // Gets back to its own speed after a push.
            let step = ui.input(|i| i.stable_dt).min(0.1);
            self.speed += (SPEED - self.speed) * if still { 1.0 } else { (step * 4.0).min(1.0) };
            self.turned += if still { 0.0 } else { self.speed * step };
        }
        record(ui, middle, self.turned);
        folder_front(ui, art, up);

        let mut clicked = false;
        match opened {
            None => {
                words(ui, centre + vec2(0.0, 36.0), "Djer", strong(32.0), colours(ui).text, shown - 0.2);
                let t = shown - 0.5;
                if t > 0.0 {
                    let place = Rect::from_center_size(centre + vec2(0.0, 100.0), vec2(144.0, 48.0));
                    if !still {
                        pulse(ui, place, t);
                    }
                    if button(ui, place, "Welcome", t) {
                        self.opened = Some(now);
                        if !still {
                            self.confetti = burst(window, art + vec2(0.0, -40.0));
                        }
                    }
                }
            }
            Some(t) => {
                self.shake(ui, window, now);
                words(ui, centre + vec2(0.0, 40.0), TITLE, strong(32.0), colours(ui).text, t - 0.4);
                words(ui, centre + vec2(0.0, 80.0), MESSAGE, normal(LG), colours(ui).text_2, t - 0.9);
                words(ui, centre + vec2(0.0, 108.0), FROM, medium(LG), colours(ui).accent, t - 1.8);
                if t > 2.4 {
                    let place = Rect::from_center_size(centre + vec2(0.0, 160.0), vec2(144.0, 48.0));
                    clicked = button(ui, place, "Start", t - 2.4);
                }
            }
        }
        if clicked && self.left.is_none() {
            self.left = Some(now);
        }
        false
    }

    /// Moves and draws the confetti. When the window is shaken, the confetti stays behind and is thrown about.
    fn shake(&mut self, ui: &Ui, window: Rect, now: f64) {
        let Some(place) = ui.input(|i| i.viewport().outer_rect).map(|rect| rect.min) else { return };
        let (before, then) = self.window.replace((place, now)).unwrap_or((place, now));
        let step = (now - then) as f32;
        if step > 0.0 {
            // Evened out, because Windows doesn't report the place once for every frame.
            let change = ((place - before) / step - self.window_speed) * (step * 30.0).min(1.0);
            self.window_speed += change;
            for (index, piece) in self.confetti.iter_mut().enumerate() {
                piece.fly(index as u32, window, change, step.min(0.05));
            }
        }
        for (index, piece) in self.confetti.iter().enumerate() {
            piece.draw(ui, index as u32);
        }
    }

    /// Lets the hand turn the record.
    fn scratch(&mut self, ui: &Ui, middle: Pos2) {
        let area = Rect::from_center_size(middle, Vec2::splat(104.0));
        let hand = ui.interact(area, Id::unique("record"), Sense::drag());
        hand.widget_info(|| WidgetInfo::labeled(Role::Slider, true, "Record"));
        let holds = hand.is_pointer_button_down_on() || hand.dragged();
        let at = ui.input(|i| i.pointer.latest_pos()).filter(|_| holds).map(|at| (at - middle).angle());
        if let (Some(before), Some(at)) = (self.held, at) {
            // The short way around, also past the left side, where the angle jumps.
            let moved = (at - before + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0;
            self.turned += moved;
            let step = ui.input(|i| i.stable_dt).max(0.001);
            // Evened out, because the mouse doesn't report its place once for every frame.
            self.speed += (moved / step - self.speed) * (step * 40.0).min(1.0);
        }
        self.held = at;
        if holds {
            ui.ctx().request_repaint();
        }
        hand.on_hover_cursor(CursorIcon::Grab);
    }
}

/// A main button that fades in over the first moments of `t`.
fn button(ui: &mut Ui, place: Rect, text: &str, t: f32) -> bool {
    let shown = easing::cubic_out((t / 0.3).min(1.0));
    let ui = &mut ui.new_child(UiBuilder::new().id_salt(text).max_rect(place.translate(vec2(0.0, 8.0 * (1.0 - shown)))));
    ui.multiply_opacity(shown);
    make_primary(ui);
    let label = RichText::new(text).font(strong(LG)).color(colours(ui).on_accent);
    let button = ui.put(ui.max_rect(), Button::new(label).min_size(place.size()));
    focus_ring(ui, &button, RADIUS);
    button.clicked()
}

/// A ring that leaves the button every two seconds.
fn pulse(ui: &Ui, button: Rect, t: f32) {
    let t = (t % 2.0) / 1.2;
    if t < 1.0 {
        let grow = 14.0 * easing::cubic_out(t);
        let colour = colours(ui).accent.gamma_multiply(0.6 * (1.0 - t));
        ui.painter().rect_stroke(button.expand(grow), RADIUS as f32 + grow, Stroke::new(2.0, colour), eframe::egui::StrokeKind::Middle);
    }
}

/// One centred line whose words come up one after the other.
fn words(ui: &Ui, centre: Pos2, text: &str, font: FontId, colour: Color32, t: f32) {
    let line = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), colour);
    let area = Rect::from_center_size(centre, line.size());
    let space = ui.painter().layout_no_wrap(" ".to_owned(), font.clone(), colour).size().x;
    let label = ui.interact(area, ui.scope_id().with(text), Sense::hover());
    label.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    let mut x = area.left();
    for (index, word) in text.split(' ').enumerate() {
        let shown = easing::cubic_out(((t - 0.06 * index as f32) / 0.4).clamp(0.0, 1.0));
        let word = ui.painter().layout_no_wrap(word.to_owned(), font.clone(), colour.gamma_multiply(shown));
        let width = word.size().x;
        ui.painter().galley(pos2(x, area.top() + 12.0 * (1.0 - shown)), word, colour);
        x += width + space;
    }
}

fn folder_back(ui: &Ui, centre: Pos2) {
    let body = Rect::from_center_size(centre, vec2(152.0, 96.0));
    ui.painter().rect_filled(Rect::from_min_size(body.min - vec2(0.0, 14.0), vec2(64.0, 40.0)), 12.0, FOLDER_BACK);
    ui.painter().rect_filled(body, 12.0, FOLDER_BACK);
}

/// Leans forward as `open` goes from 0 to 1.
fn folder_front(ui: &Ui, centre: Pos2, open: f32) {
    let body = Rect::from_center_size(centre, vec2(152.0, 96.0));
    let (top, lean) = (body.top() + 24.0 + 14.0 * open, 12.0 * open);
    let corners = [
        pos2(body.left() - lean, top),
        pos2(body.right() + lean, top),
        pos2(body.right(), body.bottom()),
        pos2(body.left(), body.bottom()),
    ];
    let mut points = Vec::new();
    for i in 0..4 {
        let (corner, before, after) = (corners[i], corners[(i + 3) % 4], corners[(i + 1) % 4]);
        let from = corner + (before - corner).normalized() * 14.0;
        let to = corner + (after - corner).normalized() * 14.0;
        // A curve from one side to the other that bends towards the corner.
        points.extend((0..=8).map(|step| {
            let t = step as f32 / 8.0;
            from.lerp(corner, t).lerp(corner.lerp(to, t), t)
        }));
    }
    ui.painter().add(Shape::convex_polygon(points, FOLDER_FRONT, Stroke::NONE));
}

fn record(ui: &Ui, centre: Pos2, turn: f32) {
    let painter = ui.painter();
    painter.circle_filled(centre, 52.0, Color32::from_gray(0x3A));
    for radius in [46.0, 40.0, 34.0, 28.0] {
        painter.circle_stroke(centre, radius, Stroke::new(1.0, Color32::from_gray(0x55)));
        // Two shines, opposite each other, that show the turning.
        for side in [0.0, TAU / 2.0] {
            let arc = (0..=10).map(|step| centre + radius * Vec2::angled(turn + side + step as f32 * 0.07)).collect();
            painter.line(arc, Stroke::new(2.0, Color32::from_gray(0x90)));
        }
    }
    painter.circle_filled(centre, 21.0, LABEL);
    let play = [vec2(-5.5, -9.0), vec2(10.0, 0.0), vec2(-5.5, 9.0)];
    let turned = play.map(|p| centre + p.x * Vec2::angled(turn) + p.y * Vec2::angled(turn + TAU / 4.0));
    painter.add(Shape::convex_polygon(turned.into(), Color32::from_gray(0x14), Stroke::NONE));
}

/// One piece of paper. What never changes about it comes from `random`.
struct Piece {
    /// Seconds until it is thrown.
    wait: f32,
    place: Pos2,
    speed: Vec2,
    /// For how long it has been turning over.
    turned: f32,
}

/// A burst out of the folder, then one from each lower corner.
fn burst(window: Rect, folder: Pos2) -> Vec<Piece> {
    let corners = window.shrink(4.0);
    let throw = |piece: u32| {
        let random = |part: u32| random(1000 + piece * 8 + part);
        let (place, delay, aim, spread) = match piece % 3 {
            0 => (folder, 0.12, vec2(0.0, -1.0), 1.1),
            1 => (corners.left_bottom(), 0.5, vec2(0.55, -1.0), 0.35),
            _ => (corners.right_bottom(), 0.5, vec2(-0.55, -1.0), 0.35),
        };
        let angle = aim.angle() + spread * (random(1) * 2.0 - 1.0);
        // The one from the folder starts higher, so it needs less.
        let speed = lerp(0.9..=2.6, random(2)) * window.height() * if piece % 3 == 0 { 0.6 } else { 1.0 };
        Piece { wait: delay + 0.15 * random(0), place, speed: Vec2::angled(angle) * speed, turned: 0.0 }
    };
    (0..330).map(throw).collect()
}

impl Piece {
    /// `change` is how much faster the window has become.
    fn fly(&mut self, index: u32, window: Rect, change: Vec2, step: f32) {
        const AIR: f32 = 2.6;
        const FASTEST: f32 = 3000.0;
        self.wait -= step;
        if self.wait > 0.0 {
            return;
        }
        let random = |part: u32| random(1000 + index * 8 + part);
        self.speed = (self.speed - change).clamp(Vec2::splat(-FASTEST), Vec2::splat(FASTEST));
        // The air stops its throw, and then it sinks and sways.
        let sway = 30.0 * (self.turned * 3.0 + TAU * random(4)).cos();
        let falling = vec2(sway, lerp(70.0..=150.0, random(3)));
        self.speed += (falling - self.speed) * (1.0 - (-AIR * step).exp());
        self.place += self.speed * step;
        // They lie on top of each other, so not all at the same height.
        let space = Rect::from_min_max(window.min, window.max - vec2(0.0, 24.0 * random(0))).shrink(4.0);
        if self.place.y >= space.bottom() && self.speed.y >= 0.0 {
            // Lies still, unless it came down hard.
            self.speed = if self.speed.y > 300.0 { self.speed * vec2(0.6, -0.3) } else { Vec2::ZERO };
        } else {
            self.turned += step;
            if self.place.y < space.top() {
                self.speed.y = self.speed.y.abs() * 0.3;
            }
        }
        if self.place.x < space.left() {
            self.speed.x = self.speed.x.abs() * 0.4;
        } else if self.place.x > space.right() {
            self.speed.x = -self.speed.x.abs() * 0.4;
        }
        self.place = space.clamp(self.place);
    }

    fn draw(&self, ui: &Ui, index: u32) {
        if self.wait > 0.0 {
            return;
        }
        let random = |part: u32| random(1000 + index * 8 + part);
        // Turning over in the air makes it look narrower and wider.
        let flip = (self.turned * lerp(4.0..=10.0, random(5)) + TAU * random(4)).cos();
        let along = Vec2::angled(TAU * random(6) + self.turned * lerp(-3.0..=3.0, random(7)));
        let (long, wide) = (along * lerp(4.0..=6.5, random(3)), along.rot90() * 3.2 * flip);
        let shade = if flip > 0.0 { 1.0 } else { 0.75 };
        let colour = PAPER[index as usize / 3 % PAPER.len()].lerp_to_gamma(Color32::BLACK, 1.0 - shade);
        // Always the same way round, which the edge smoothing needs.
        let wide = if flip > 0.0 { wide } else { -wide };
        let place = self.place;
        let corners = vec![place - long - wide, place + long - wide, place + long + wide, place - long + wide];
        ui.painter().add(Shape::convex_polygon(corners, colour, Stroke::NONE));
    }
}

/// The same number from 0 to 1 for the same seed, so nothing has to be remembered between frames.
fn random(seed: u32) -> f32 {
    let mut x = seed.wrapping_add(1).wrapping_mul(0x9E37_79B9);
    x = (x ^ (x >> 16)).wrapping_mul(0x85EB_CA6B);
    x = (x ^ (x >> 13)).wrapping_mul(0xC2B2_AE35);
    (x ^ (x >> 16)) as f32 / u32::MAX as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confetti_lands_and_flies_up_again_when_shaken() {
        let window = Rect::from_min_size(Pos2::ZERO, vec2(700.0, 580.0));
        let mut confetti = burst(window, window.center());
        let mut fly = |change: Vec2, steps: usize| {
            for step in 0..steps {
                let change = if step == 0 { change } else { Vec2::ZERO };
                confetti.iter_mut().enumerate().for_each(|(i, piece)| piece.fly(i as u32, window, change, 1.0 / 60.0));
            }
            assert!(confetti.iter().all(|piece| window.contains(piece.place)));
            // How many are not on the floor.
            confetti.iter().filter(|piece| piece.place.y < 550.0).count()
        };
        assert_eq!(fly(Vec2::ZERO, 80), 330);
        assert_eq!(fly(Vec2::ZERO, 15 * 60), 0);
        // The window is pulled down fast, so the paper hits the top half of it.
        assert!(fly(vec2(0.0, 1500.0), 30) == 330);
        assert_eq!(fly(Vec2::ZERO, 15 * 60), 0);
    }

    #[test]
    fn random_numbers_are_spread_out() {
        let numbers: Vec<f32> = (0..1000).map(random).collect();
        assert!(numbers.iter().all(|n| (0.0..=1.0).contains(n)));
        let average = numbers.iter().sum::<f32>() / 1000.0;
        assert!((0.45..0.55).contains(&average), "{average}");
    }
}
