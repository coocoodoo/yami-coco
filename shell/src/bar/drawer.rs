// The drawer folds only earlier modules in its own bar group.
use super::{col, row, vert, Act, BoxStyle, Cur, State, Ui, H, R};
use crate::gfx::C;
use std::time::Instant;

pub(super) const HANDLE: i32 = 26;
const SLIDE: f32 = 0.36;
const EMIT: f32 = 0.29;
const LIFE: f32 = 0.30;

pub(crate) struct Slide {
    started: Instant,
    from: f32,
    duration: f32,
}

impl State {
    pub(crate) fn toggle_bar_drawer(&mut self) {
        let now = Instant::now();
        // Sample the current position before reversing, including mid-slide taps.
        let from = Frame::at(self, now).open;
        self.set.bar_drawer_closed = !self.set.bar_drawer_closed;
        self.bar_slide = self.set.anim().then(|| Slide { started: now, from, duration: SLIDE * (from - target(self)).abs().sqrt().max(0.25) });
    }
}

fn target(st: &State) -> f32 {
    if st.set.bar_drawer_closed {
        0.0
    } else {
        1.0
    }
}

pub(super) struct Frame {
    open: f32,
    age: Option<f32>,
    moving: bool,
}

impl Frame {
    pub(super) fn new(st: &State) -> Self {
        Self::at(st, Instant::now())
    }

    fn at(st: &State, now: Instant) -> Self {
        let mut frame = Self { open: target(st), age: None, moving: false };
        if let Some(s) = &st.bar_slide {
            let age = now.duration_since(s.started).as_secs_f32() / st.set.anim_speed.max(0.1);
            if st.set.anim() && age < EMIT + LIFE {
                let t = (age / s.duration).min(1.0);
                frame.open = s.from + (frame.open - s.from) * t * t * (3.0 - 2.0 * t);
                frame.moving = t < 1.0;
                frame.age = Some(age);
            }
        }
        frame
    }

    // Both slices include the inert handle slot. This keeps the normal bar spacing
    // and separator rules on each side, even when a tray or sensor disappears.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn group(&self, ui: &mut Ui, st: &State, out: &str, list: &[String], pos: i32, dir: i32, draw: bool, tasks: i32) -> i32 {
        let vertical = vert(&st.set);
        let run = |ui: &mut Ui, items: &[String], origin: i32, direction: i32, paint: bool| {
            let layout = if vertical { col } else { row };
            if direction < 0 {
                layout(ui, st, out, &mut items.iter().rev(), origin, direction, paint, tasks)
            } else {
                layout(ui, st, out, &mut items.iter(), origin, direction, paint, tasks)
            }
        };
        let Some(i) = list.iter().position(|m| m == "drawer") else {
            return run(ui, list, pos, dir, draw);
        };
        let (before, after) = (&list[..=i], &list[i..]);
        let full = if self.open > 0.0 { run(ui, before, 0, 1, false) - HANDLE } else { 0 };
        let visible = (full as f32 * self.open).round() as i32;
        // The suffix (including the clock in the standard layout) stays anchored.
        let (edge, outer) = if dir < 0 {
            let edge = run(ui, after, pos, -1, draw);
            (edge, edge - visible)
        } else {
            let edge = pos + visible;
            (edge, run(ui, after, edge, 1, draw))
        };
        if draw {
            if visible > 0 {
                let start = edge - visible;
                ui.cv.push_clip(axis(vertical, start, 0, visible, H));
                let zones = ui.zones.len();
                run(ui, before, start, 1, true);
                if self.moving {
                    ui.zones.truncate(zones);
                }
                ui.cv.pop_clip();
            }
            self.handle(ui, edge, vertical);
            self.sparks(ui, edge, vertical);
        }
        outer
    }

    fn handle(&self, ui: &mut Ui, edge: i32, vertical: bool) {
        ui.anim |= self.age.is_some();
        let hit = axis(vertical, edge, 0, HANDLE, H);
        let cy = (H - 1) / 2;
        let face = axis(vertical, edge + 1, cy - 11, HANDLE - 2, 22);
        let hover = ui.hover(hit);
        let t = ui.t;
        let heat = self.age.map_or(0.0, |a| (1.0 - a / (EMIT + LIFE)).powi(2));
        let copper = C::hex(0xff8a35);
        let fill = if hover { t.surface_hi } else { t.surface };
        let rim = if hover { t.text_dim } else { t.border };
        ui.cv.pxbox(face, &BoxStyle::new(fill.lerp(copper, heat * 0.24), rim.lerp(copper, heat)));
        let ink = if hover { t.text_hi } else { t.text };
        let ink = ink.lerp(C::hex(0xffedb2), heat);
        // Pixel chevron flips through a vertical line at the halfway point.
        for i in -3_i32..=3 {
            let dx = ((3 - 2 * i.abs()) as f32 * (2.0 * self.open - 1.0)).round() as i32;
            ui.cv.fill(axis(vertical, edge + HANDLE / 2 + dx - 2, cy + i * 2 - 1, 4, 2), ink);
        }
        ui.zone(hit, Act::ToggleBarDrawer, Cur::Pointer);
    }

    // A short jet at the seam. Staggered, counter-rotating paths, with a hot core,
    // an orange afterglow and a cooling trail sampled at earlier points on each path.
    fn sparks(&self, ui: &mut Ui, x: i32, vertical: bool) {
        let Some(age) = self.age else { return };
        let y = (H - 1) / 2;
        ui.cv.push_clip(axis(vertical, 0, 1, x + 2, H - 2));
        for i in 0..38 {
            let seed = |k: i32| ((i * k + 17) % 41) as f32 / 41.0;
            let u = (age - EMIT * i as f32 / 37.0) / (LIFE * (0.56 + 0.44 * seed(23)));
            if !(0.0..1.0).contains(&u) {
                continue;
            }
            let spin = if i % 2 == 0 { 1.0 } else { -1.0 };
            let reach = 34.0 + 94.0 * seed(13);
            let radius = 4.0 + 10.0 * seed(31);
            let hot = C::hex(0xfff8c4).lerp(C::hex(0xff9b25), 2.4 * u).lerp(C::hex(0xeb3909), (u - 0.4) * 1.8);
            let fade = 1.0 - u * u;
            for j in (0..=6).rev() {
                let p = u - j as f32 * 0.012;
                if p < 0.0 {
                    continue;
                }
                let angle = seed(19) * std::f32::consts::TAU + spin * p * (5.0 + 4.0 * seed(7));
                let (sin, cos) = angle.sin_cos();
                let r = radius * (0.2 + 0.8 * p.sqrt());
                let px = x - (reach * p * (1.65 - 0.65 * p) + r * cos).round() as i32;
                let py = y + (r * sin + 3.0 * p * p).round() as i32;
                let ember = C::hex(0xff580c);
                if j == 0 {
                    ui.cv.fill(axis(vertical, px - 2, py - 2, 5, 5), ember.alpha(0.09 * fade));
                    ui.cv.fill(axis(vertical, px - 1, py - 1, 3, 3), ember.alpha(0.31 * fade));
                }
                let k = j as f32 / 7.0;
                let size = if j == 0 && i % 4 == 0 && u < 0.52 { 2 } else { 1 };
                ui.cv.fill(axis(vertical, px, py, size, size), hot.lerp(ember, k).alpha(fade * (1.0 - k)));
            }
        }
        ui.cv.pop_clip();
    }
}

fn axis(vertical: bool, along: i32, across: i32, length: i32, thickness: i32) -> R {
    if vertical {
        R::new(across, along, thickness, length)
    } else {
        R::new(along, across, length, thickness)
    }
}
