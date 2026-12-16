// Заголовки окон в режиме «стол» (на любом niri): над каждым плавающим окном — полоса во всю
// ширину, как в DE: значок, название, свернуть / развернуть / закрыть. Тащишь — едет окно,
// двойной клик — развернуть, ПКМ — меню окна. В правом нижнем углу — ручка размера: при
// prefer-no-csd у окон нет своих рамок, а niri тянет размер только по Mod+ПКМ. Части, закрытые
// окнами выше, не рисуются и не ловят клики (порядок — по времени фокуса: на столе фокус только
// по щелчку, а щелчок окно и поднимает, см. keys::kdl).

use crate::app::{App, SKind, State, TITLE_H};
use crate::font::PX;
use crate::gfx::{BoxStyle, R};
use crate::icons;
use crate::niri::Win;
use crate::theme::CLEAR;
use crate::ui::{Act, Cur, Tone, Ui};
use serde_json::json;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer};
use smithay_client_toolkit::shell::WaylandSurface;
use std::time::Instant;

/// высота невидимой полоски у верхнего края развёрнутого окна, которая выдвигает заголовок
pub const MAX_EDGE_H: i32 = 3;
/// задержка после ухода курсора, прежде чем заголовок развёрнутого окна начнёт плавно уезжать
const MAX_LEAVE_MS: u128 = 260;

#[derive(Clone, Debug)]
pub struct MaxTitleState {
    pub win: u64,
    pub out: String,
    /// цель: true — выдвинут, false — спрятан
    pub want: bool,
    /// 0.0 (спрятан) .. 1.0 (полностью виден)
    pub prog: f32,
    pub at: Instant,
    /// когда курсор встал на верхнюю полоску (ждём MAX_ENTER_MS перед выдвижением)
    pub hover_at: Option<Instant>,
    /// когда курсор ушёл с заголовка
    pub leave: Option<Instant>,
}

impl MaxTitleState {
    /// шаг анимации: возвращает (сдвиг oy, прозрачность, идёт ли анимация, полностью ли спрятан)
    pub fn step(&mut self, now: Instant, anim: bool, speed: f32) -> (i32, f32, bool, bool) {
        let target = if self.want { 1.0 } else { 0.0 };
        if !anim {
            self.prog = target;
            self.at = now;
        } else {
            let dt = now.saturating_duration_since(self.at).as_secs_f32().min(0.05);
            self.at = now;
            let dur = (if self.want { 0.19 } else { 0.16 }) * speed.max(0.1);
            let step = (dt / dur).max(0.0);
            if self.prog < target {
                self.prog = (self.prog + step).min(target);
            } else if self.prog > target {
                self.prog = (self.prog - step).max(target);
            }
        }
        let ease = max_title_ease(self.prog);
        let oy = -((1.0 - ease) * TITLE_H as f32).round() as i32;
        let opacity = (0.25 + 0.75 * ease).clamp(0.0, 1.0);
        let moving = (self.prog - target).abs() > 0.001;
        let hidden = !self.want && self.prog <= 0.001;
        (oy, opacity, moving, hidden)
    }
}

/// плавная кривая (ease-out cubic), монотонная — при развороте на полпути нет скачка
pub fn max_title_ease(p: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    1.0 - (1.0 - p).powi(3)
}

/// плавающие окна видимых столов, снизу вверх
fn stack(st: &State, out: &str) -> Vec<Win> {
    let Some(ws) = st.niri.active_ws(out) else { return vec![] };
    let mut v: Vec<Win> = st.niri.wins.iter().filter(|w| w.ws == Some(ws.id) && w.floating && !st.niri.is_min(w) && w.layout.pos.is_some()).cloned().collect();
    v.sort_by(|a, b| a.focused.cmp(&b.focused).then(a.ts.partial_cmp(&b.ts).unwrap_or(std::cmp::Ordering::Equal)));
    v
}

fn tile(w: &Win) -> R {
    let (x, y) = w.layout.pos.unwrap_or((0.0, 0.0));
    R::new(x.round() as i32, y.round() as i32, w.layout.size.0.round() as i32, w.layout.size.1.round() as i32)
}

/// куски полосы (в её координатах), не закрытые окнами выше
fn visible(bar: R, above: &[R]) -> Vec<R> {
    if bar.empty() {
        return vec![];
    }
    let mut parts = vec![bar];
    for a in above {
        let mut next = vec![];
        for p in parts {
            let i = p.inter(a);
            if i.empty() {
                next.push(p);
                continue;
            }
            // полоса низкая: делим только по горизонтали, по вертикали — сверху/снизу
            if i.x > p.x {
                next.push(R::new(p.x, p.y, i.x - p.x, p.h));
            }
            if i.right() < p.right() {
                next.push(R::new(i.right(), p.y, p.right() - i.right(), p.h));
            }
            if i.y > p.y {
                next.push(R::new(i.x, p.y, i.w, i.y - p.y));
            }
            if i.bottom() < p.bottom() {
                next.push(R::new(i.x, i.bottom(), i.w, p.bottom() - i.bottom()));
            }
        }
        parts = next.into_iter().filter(|r| !r.empty()).collect();
    }
    parts
}

pub fn draw(ui: &mut Ui, st: &State, id: u64, w: i32, h: i32) {
    let t = ui.t;
    let Some(win) = st.niri.win(id) else { return };
    let r = R::new(0, 0, w, h);
    let focused = win.focused;
    // пиксельная плашка с фаской; активное — акцентная кромка снизу
    ui.cv.pxbox(r, &BoxStyle::new(if focused { t.panel } else { t.bg.lerp(t.panel, 0.5) }, if focused { t.red } else { t.border }).bevel(true));
    if focused {
        ui.cv.fill(R::new(2, h - 3, w - 4, 1), t.ember.fade(0.7));
    }
    ui.zone(r, Act::TDrag(id), Cur::Default);
    let mut x = 6;
    // ручка: точки 2×3
    for i in 0..6 {
        ui.cv.fill(R::new(x + (i % 2) * 4, h / 2 - 5 + (i / 2) * 4, 2, 2), if focused { t.red } else { t.dim });
    }
    x += 14;
    let icon = icons::icon_for(&st.apps, &win.app_id);
    ui.app_icon(&icon, x, (h - 16) / 2, 16, if focused { 1.0 } else { 0.6 });
    x += 22;
    let bw = 24;
    let btns = 3 * (bw + 2);
    let title = if win.title.is_empty() { win.app_id.clone() } else { win.title.clone() };
    ui.text_in(PX, R::new(x, 0, w - x - btns - 10, h - 1), &title, if focused { t.text_hi } else { t.text_dim });
    let mut bx = w - btns - 2;
    for (icon, act, tone) in [("min", Act::TMin(id), Tone::Ghost), ("max", Act::TMax(id), Tone::Ghost), ("close", Act::TClose(id), Tone::Danger)] {
        let br = R::new(bx, 3, bw, h - 6);
        let hov = ui.hover(br);
        if tone == Tone::Danger && hov {
            ui.cv.pxbox(br, &BoxStyle::new(t.blood, t.ember).bevel(true));
            ui.cv.icon_in(icon, br, 2, t.text_hi);
            ui.zone(br, act, Cur::Pointer);
        } else {
            ui.button(br, "", icon, Tone::Ghost, false, true, act);
        }
        bx += bw + 2;
    }
    // закрытые чужими окнами места — прозрачные
    if let Some(s) = st.titles.get(&id) {
        for c in &s.covered {
            ui.cv.set(*c, CLEAR);
        }
    }
}

/// ручка размера: квадрат на углу окна, GRIP_IN пикселей внутри, остальное снаружи
const GRIP: i32 = 14;
const GRIP_IN: i32 = 5;
/// меньше этого окно ручкой не сжать
const MIN_W: i32 = 160;
const MIN_H: i32 = 90;

fn grip_of(tr: R) -> R {
    R::new(tr.right() - GRIP_IN, tr.bottom() - GRIP_IN, GRIP, GRIP)
}

/// ручка: три пиксельные диагонали, как у старых окон; у активного — акцентом
pub fn draw_grip(ui: &mut Ui, st: &State, id: u64, w: i32, h: i32) {
    let t = ui.t;
    let Some(win) = st.niri.win(id) else { return };
    let hov = ui.hover(R::new(0, 0, w, h));
    let c = if hov { t.text_hi } else if win.focused { t.red } else { t.dim };
    for d in 0..3 {
        // диагональ d: точки 2×2 от нижнего края к правому
        for k in 0..=d {
            let (x, y) = (w - 4 - k * 4, h - 4 - (d - k) * 4);
            ui.cv.fill(R::new(x, y, 2, 2), c);
        }
    }
    ui.zone(R::new(0, 0, w, h), Act::TSize(id), Cur::Resize);
    if let Some(s) = st.titles.get(&id) {
        for r in &s.grip_covered {
            ui.cv.set(*r, CLEAR);
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TitleGeo {
    pub covered: Vec<R>,
    pub grip_covered: Vec<R>,
}

/// поверхность заголовка или ручки, которую надо поставить
struct Want {
    id: u64,
    out: String,
    r: R,
    vis: Vec<R>,
    cov: Vec<R>,
}

/// что из r видно над окнами выше (в координатах r) и что закрыто
fn piece(id: u64, out: &str, r: R, above: &[R]) -> Option<Want> {
    let vis = visible(r, above);
    if vis.is_empty() {
        return None;
    }
    let local = |x: &R| R::new(x.x - r.x, x.y - r.y, x.w, x.h);
    let cov = above.iter().map(|a| local(&a.inter(&r))).filter(|x| !x.empty()).collect();
    Some(Want { id, out: out.to_string(), r, vis: vis.iter().map(local).collect(), cov })
}

impl App {
    pub fn sync_titles(&mut self) {
        // заголовки ставятся по раскладке niri: у других композиторов «стол» — без них
        let on = self.st.niri.stacking && self.st.set.titlebars && !self.st.locked && !self.st.niri.overview && crate::comp::niri();
        let (mut titles, mut grips): (Vec<Want>, Vec<Want>) = (vec![], vec![]);
        if on {
            for out in self.output_names() {
                let (ow, oh) = self.output_size(&out);
                let top = self.bar_bottom(&out);
                let wins = stack(&self.st, &out);
                for (i, w) in wins.iter().enumerate() {
                    let tr = tile(w);
                    // во весь экран — без заголовка и ручки
                    if tr.w >= ow && tr.h >= oh - top {
                        continue;
                    }
                    // окно выше вместе со своим заголовком и ручкой
                    let above: Vec<R> = wins[i + 1..].iter().flat_map(|a| {
                        let ar = tile(a);
                        [ar, R::new(ar.x, ar.y - TITLE_H, ar.w, TITLE_H), grip_of(ar)]
                    }).collect();
                    let bar = R::new(tr.x, tr.y - TITLE_H, tr.w, TITLE_H);
                    if bar.bottom() >= 0 && bar.y < oh {
                        titles.extend(piece(w.id, &out, bar, &above));
                    }
                    let g = grip_of(tr);
                    if g.x < ow && g.y < oh {
                        grips.extend(piece(w.id, &out, g, &above));
                    }
                }
            }
        }
        // пока тащим — не обрезаем область ввода и не маскируем заголовок/ручку,
        // но координаты берём из фактического положения окна у niri (WindowLayoutsChanged),
        // чтобы заголовок и окно не разъезжались при перетаскивании и упоре в край экрана
        let (mut by_title, mut by_grip) = (None, None);
        match self.press.as_ref().filter(|p| p.moved).map(|p| &p.act) {
            Some(Act::TDrag(id)) => by_title = Some(*id),
            Some(Act::TSize(id)) => by_grip = Some(*id),
            _ => {}
        }
        let prev_titles: Vec<u64> = self.surfs.values().filter_map(|s| if let SKind::Title(id) = s.kind { Some(id) } else { None }).collect();
        self.place(true, titles, by_title);
        self.place(false, grips, by_grip);
        self.sync_max_title(&prev_titles);
        let live: Vec<u64> = self.surfs.values().filter_map(|s| if let SKind::Title(id) | SKind::Grip(id) = s.kind { Some(id) } else { None }).collect();
        self.st.titles.retain(|id, _| live.contains(id));
    }

    /// развёрнутое окно (до краёв рабочей области, но не fullscreen): для него в режиме «стол»
    /// включается автоскрытый заголовок, который плавно выезжает при подведении курсора
    pub(crate) fn is_maximized(&self, w: &Win, out: &str) -> bool {
        if w.fullscreen || self.st.niri.is_min(w) {
            return false;
        }
        let (ow, oh) = self.output_size(out);
        let (bt, br, bb, bl) = self.bar_reserve(out);
        let (ww, wh) = ((ow - bl - br).max(1), (oh - bt - bb).max(1));
        let (tw, th) = (w.layout.size.0.round() as i32, w.layout.size.1.round() as i32);
        // настоящее fullscreen (игра/видео) занимает весь монитор вместе с местом бара
        if (bt + br + bb + bl) > 0 && tw >= ow && th >= oh {
            return false;
        }
        tw >= ww - 4 && th >= wh - 4
    }

    pub fn sync_max_title(&mut self, prev_titles: &[u64]) {
        let on = self.st.niri.stacking && self.st.set.titlebars && !self.st.locked && !self.st.niri.overview && !self.st.game.fullscreen && crate::comp::niri();
        let target = if on {
            self.st.niri.focused_win().and_then(|w| {
                let ws = self.st.niri.ws.iter().find(|x| Some(x.id) == w.ws && x.active)?;
                let out = ws.output.clone();
                self.is_maximized(w, &out).then_some((w.id, out))
            })
        } else {
            None
        };
        match target {
            None => {
                self.st.max_title = None;
                let rm: Vec<u32> = self.surfs.iter().filter(|(_, s)| matches!(s.kind, SKind::MaxTitle(_) | SKind::MaxTitleEdge(_))).map(|(i, _)| *i).collect();
                for sid in rm {
                    self.destroy(sid);
                }
                return;
            }
            Some((win, out)) => {
                let same = self.st.max_title.as_ref().is_some_and(|m| m.win == win && m.out == out);
                if !same {
                    let just_maxed = prev_titles.contains(&win);
                    self.st.max_title = Some(MaxTitleState {
                        win,
                        out: out.clone(),
                        want: false,
                        prog: if just_maxed { 1.0 } else { 0.0 },
                        at: Instant::now(),
                        hover_at: None,
                        leave: None,
                    });
                }
            }
        }
        let Some(mt) = self.st.max_title.as_ref() else { return };
        let (win, out, show) = (mt.win, mt.out.clone(), mt.want || mt.prog > 0.001);
        let (ow, _) = self.output_size(&out);
        let (bt, br, _, bl) = self.bar_reserve(&out);
        let work_w = (ow - bl - br).max(1);
        if show {
            let rm: Vec<u32> = self
                .surfs
                .iter()
                .filter(|(_, s)| matches!(s.kind, SKind::MaxTitleEdge(_)) || matches!(s.kind, SKind::MaxTitle(id) if id != win || s.output != out))
                .map(|(i, _)| *i)
                .collect();
            for sid in rm {
                self.destroy(sid);
            }
            let existing = self.surfs.iter().find(|(_, s)| s.kind == SKind::MaxTitle(win) && s.output == out).map(|(i, _)| *i);
            match existing {
                Some(sid) => {
                    self.move_surface(sid, bl, bt);
                    if let Some(s) = self.surfs.get_mut(&sid) {
                        if s.w != work_w || s.h != TITLE_H {
                            s.layer.set_size(work_w as u32, TITLE_H as u32);
                            s.layer.commit();
                        }
                        s.dirty = true;
                    }
                }
                None => {
                    let sid = self.mk(SKind::MaxTitle(win), &out, Layer::Top, "yami-title", Anchor::TOP | Anchor::LEFT, (work_w, TITLE_H), (bt, 0, 0, bl), -1, KeyboardInteractivity::None);
                    if let Some(s) = self.surfs.get_mut(&sid) {
                        s.margin = (bl, bt);
                        s.applied = (bl, bt);
                        s.input = Some(vec![R::new(0, 0, work_w, MAX_EDGE_H)]);
                    }
                }
            }
        } else {
            let rm: Vec<u32> = self
                .surfs
                .iter()
                .filter(|(_, s)| matches!(s.kind, SKind::MaxTitle(_)) || matches!(s.kind, SKind::MaxTitleEdge(id) if id != win || s.output != out))
                .map(|(i, _)| *i)
                .collect();
            for sid in rm {
                self.destroy(sid);
            }
            let existing = self.surfs.iter().find(|(_, s)| s.kind == SKind::MaxTitleEdge(win) && s.output == out).map(|(i, _)| *i);
            match existing {
                Some(sid) => {
                    self.move_surface(sid, bl, bt);
                    if let Some(s) = self.surfs.get_mut(&sid) {
                        if s.w != work_w || s.h != MAX_EDGE_H {
                            s.layer.set_size(work_w as u32, MAX_EDGE_H as u32);
                            s.layer.commit();
                        }
                    }
                }
                None => {
                    let sid = self.mk(SKind::MaxTitleEdge(win), &out, Layer::Top, "yami-title-edge", Anchor::TOP | Anchor::LEFT, (work_w, MAX_EDGE_H), (bt, 0, 0, bl), -1, KeyboardInteractivity::None);
                    if let Some(s) = self.surfs.get_mut(&sid) {
                        s.margin = (bl, bt);
                        s.applied = (bl, bt);
                    }
                }
            }
        }
    }

    /// курсор коснулся верхнего края развёрнутого окна: запомнить момент (выдвинется после titlebar_delay)
    pub fn max_title_edge_enter(&mut self) {
        if self.st.modal.is_some() || self.st.popup.is_some() {
            return;
        }
        let delay_ms = (self.st.set.titlebar_delay.clamp(0.0, 5.0) * 1000.0).round() as u128;
        if delay_ms == 0 {
            if let Some(mt) = self.st.max_title.as_mut() {
                mt.hover_at = None;
                mt.want = true;
                mt.at = Instant::now();
                mt.leave = Some(Instant::now());
            }
            self.sync_max_title(&[]);
            return;
        }
        if let Some(mt) = self.st.max_title.as_mut() {
            if !mt.want && mt.hover_at.is_none() {
                mt.hover_at = Some(Instant::now());
            }
        }
    }

    /// курсор ушёл с верхней полоски раньше, чем прошла задержка — отменить выдвижение
    pub fn max_title_edge_leave(&mut self) {
        if let Some(mt) = self.st.max_title.as_mut() {
            mt.hover_at = None;
        }
    }

    /// курсор вошёл на выдвинутый заголовок развёрнутого окна или ушёл с него
    pub fn max_title_hover(&mut self, on: bool) {
        let Some(mt) = self.st.max_title.as_mut() else { return };
        if on {
            mt.hover_at = None;
            mt.leave = None;
            if !mt.want {
                mt.want = true;
                mt.at = Instant::now();
                self.dirty_where(|k| matches!(k, SKind::MaxTitle(_)));
            }
        } else if mt.want && mt.leave.is_none() {
            mt.leave = Some(Instant::now());
        }
    }

    /// тик: задержка наведения у края (titlebar_delay) — выдвинуть; ушёл с заголовка — плавно задвинуть обратно
    pub fn max_title_tick(&mut self) {
        let delay_ms = (self.st.set.titlebar_delay.clamp(0.0, 5.0) * 1000.0).round() as u128;
        let should_show = self.st.modal.is_none()
            && self.st.popup.is_none()
            && self.st.max_title.as_ref().and_then(|m| m.hover_at).is_some_and(|t| t.elapsed().as_millis() >= delay_ms);
        if should_show {
            if let Some(mt) = self.st.max_title.as_mut() {
                mt.hover_at = None;
                mt.want = true;
                mt.at = Instant::now();
                // если курсор успел уйти до появления MaxTitle — таймер уберёт его обратно;
                // иначе Enter на самом MaxTitle сбросит leave в None
                mt.leave = Some(Instant::now());
            }
            self.sync_max_title(&[]);
            return;
        }
        let holding = self.press.as_ref().is_some_and(|p| matches!(self.surf_kind(p.sid), Some(SKind::MaxTitle(_))));
        if holding || self.st.menu.is_some() {
            return;
        }
        let should_hide = self.st.max_title.as_ref().and_then(|m| m.leave).is_some_and(|t| t.elapsed().as_millis() >= MAX_LEAVE_MS);
        if should_hide {
            if let Some(mt) = self.st.max_title.as_mut() {
                mt.leave = None;
                mt.want = false;
                mt.at = Instant::now();
            }
            self.dirty_where(|k| matches!(k, SKind::MaxTitle(_)));
        }
    }

    /// поставить поверхности одного вида (заголовки или ручки) по списку: лишние убрать сразу
    /// (окно ушло — его украшения тоже), новые создать, остальные сдвинуть
    fn place(&mut self, is_title: bool, want: Vec<Want>, held: Option<u64>) {
        let kind: fn(u64) -> SKind = if is_title { SKind::Title } else { SKind::Grip };
        let have: Vec<(u32, u64, String)> = self
            .surfs
            .iter()
            .filter_map(|(sid, s)| match s.kind {
                SKind::Title(id) if is_title => Some((*sid, id, s.output.clone())),
                SKind::Grip(id) if !is_title => Some((*sid, id, s.output.clone())),
                _ => None,
            })
            .collect();
        for (sid, id, out) in &have {
            if !want.iter().any(|w| w.id == *id && w.out == *out) {
                self.destroy(*sid);
            }
        }
        for w in want {
            let is_held = held == Some(w.id);
            let g = self.st.titles.entry(w.id).or_default();
            if is_title {
                g.covered = if is_held { vec![] } else { w.cov };
            } else {
                g.grip_covered = if is_held { vec![] } else { w.cov };
            }
            let (r, ns) = (w.r, if is_title { "yami-title" } else { "yami-grip" });
            match have.iter().find(|h| h.1 == w.id && h.2 == w.out).map(|h| h.0) {
                None => {
                    let top = self.bar_bottom(&w.out);
                    let mut ry = r.y;
                    if is_title && ry < top && !is_held {
                        // новое или только что восстановленное плавающее окно: сдвинуть ниже, чтобы заголовок не срезало сверху
                        self.st.niri.act(json!({"MoveFloatingWindow": {"id": w.id, "x": {"AdjustFixed": 0.0}, "y": {"AdjustFixed": (top - ry) as f64}}}));
                        ry = top;
                    }
                    let sid = self.mk(kind(w.id), &w.out, Layer::Top, ns, Anchor::TOP | Anchor::LEFT, (r.w, r.h), (ry, 0, 0, r.x), -1, KeyboardInteractivity::None);
                    if let Some(s) = self.surfs.get_mut(&sid) {
                        s.margin = (r.x, ry);
                        s.applied = (r.x, ry);
                        s.input = if is_held { None } else { Some(w.vis) };
                    }
                }
                Some(sid) => {
                    self.move_surface(sid, r.x, r.y);
                    if let Some(s) = self.surfs.get_mut(&sid) {
                        // новый размер — коммитом (niri ответит configure); область ввода и картинку
                        // применит отрисовка, а кадр, равный прошлому, она и не отправит
                        if s.w != r.w {
                            s.layer.set_size(r.w as u32, r.h as u32);
                            s.layer.commit();
                        }
                        s.input = if is_held { None } else { Some(w.vis) };
                        s.dirty = true;
                    }
                }
            }
        }
    }

    /// тянем ручку: окно растёт на ту же разницу, ручка следует за реальным размером окна из niri
    pub fn grip_drag(&mut self, win: u64, sid: u32, start: (i32, i32), dx: f64, dy: f64) {
        let Some((x0, y0)) = self.st.niri.win(win).and_then(|w| w.layout.pos) else { return };
        if self.tdrag.map(|t| t.0) != Some(win) {
            if let Some(s) = self.surfs.get_mut(&sid) {
                if s.input.is_some() {
                    s.input = None;
                    s.dirty = true;
                }
            }
            if let Some(g) = self.st.titles.get_mut(&win) {
                g.grip_covered.clear();
            }
        }
        // не меньше MIN_W×MIN_H: угол не левее и не выше этого
        let dx = dx.round().max((x0.round() as i32 + MIN_W - GRIP_IN - start.0) as f64);
        let dy = dy.round().max((y0.round() as i32 + MIN_H - GRIP_IN - start.1) as f64);
        let Some((mx, my)) = self.drag_step(win, dx, dy) else { return };
        if mx != 0.0 {
            self.st.niri.act(json!({"SetWindowWidth": {"id": win, "change": {"AdjustFixed": mx as i32}}}));
        }
        if my != 0.0 {
            self.st.niri.act(json!({"SetWindowHeight": {"id": win, "change": {"AdjustFixed": my as i32}}}));
        }
    }

    /// шаг перетаскивания заголовка или ручки: сколько добавить к уже посланному niri (None — не
    /// сдвинулось ни на пиксель)
    fn drag_step(&mut self, win: u64, dx: f64, dy: f64) -> Option<(f64, f64)> {
        let sent = self.tdrag.filter(|t| t.0 == win).map(|t| t.1).unwrap_or((0.0, 0.0));
        let (mx, my) = (dx - sent.0, dy - sent.1);
        if mx == 0.0 && my == 0.0 {
            return None;
        }
        self.tdrag = Some((win, (dx, dy)));
        Some((mx, my))
    }

    /// тащим заголовок: окно едет на ту же разницу, а заголовок синхронизируется с реальным
    /// положением окна из WindowLayoutsChanged, чтобы они не разъезжались
    pub fn title_drag(&mut self, win: u64, sid: u32, start: (i32, i32), dx: f64, dy: f64) {
        // потянули за автоскрытый заголовок развёрнутого окна — вернуть в плавающее
        if self.st.niri.win(win).is_some_and(|w| !w.floating) {
            self.press = None;
            self.tdrag = None;
            self.window_op(win, "maximize");
            return;
        }
        if self.tdrag.map(|t| t.0) != Some(win) {
            if let Some(w) = self.st.niri.win(win) {
                if !w.focused {
                    self.st.niri.act(json!({"FocusWindow": {"id": win}}));
                }
            }
            if let Some(s) = self.surfs.get_mut(&sid) {
                if s.input.is_some() {
                    s.input = None;
                    s.dirty = true;
                }
            }
            if let Some(g) = self.st.titles.get_mut(&win) {
                g.covered.clear();
            }
        }
        let min_y = self.st.niri.win(win).map(|w| self.win_top(w) - TITLE_H).unwrap_or(0);
        let dx = dx.round();
        let dy = dy.round().max((min_y - start.1) as f64);
        let Some((mx, my)) = self.drag_step(win, dx, dy) else { return };
        self.st.niri.act(json!({"MoveFloatingWindow": {"id": win, "x": {"AdjustFixed": mx}, "y": {"AdjustFixed": my}}}));
    }

    pub fn title_drag_end(&mut self, win: u64) {
        if self.tdrag.map(|t| t.0) == Some(win) {
            self.tdrag = None;
        }
        // заголовок не должен уехать под бар: окно — ниже
        if let Some(w) = self.st.niri.win(win) {
            let top = self.win_top(w);
            if let Some((_, y)) = w.layout.pos {
                if (y as i32) < top {
                    self.st.niri.act(json!({"MoveFloatingWindow": {"id": win, "x": {"AdjustFixed": 0.0}, "y": {"AdjustFixed": (top - y as i32) as f64}}}));
                }
            }
        }
        self.sync_titles();
    }

    /// выше этого y заголовок окна залез бы под бар (бар может плавать с отступом)
    fn win_top(&self, w: &Win) -> i32 {
        let out = self.st.niri.ws.iter().find(|x| Some(x.id) == w.ws).map(|x| x.output.clone()).unwrap_or_else(|| self.focus_out());
        self.bar_bottom(&out) + TITLE_H
    }

    /// новое плавающее окно под самым баром — сдвинуть, чтобы заголовок поместился
    pub fn fit_title(&mut self, id: u64) {
        if !(self.st.niri.stacking && self.st.set.titlebars && crate::comp::niri()) {
            return;
        }
        if let Some(w) = self.st.niri.win(id) {
            let top = self.win_top(w);
            if let Some((_, y)) = w.layout.pos {
                if (y as i32) < top && w.floating {
                    self.st.niri.act(json!({"MoveFloatingWindow": {"id": id, "x": {"AdjustFixed": 0.0}, "y": {"AdjustFixed": (top - y as i32) as f64}}}));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn max_title_slides_smoothly_in_and_out() {
        let t0 = Instant::now();
        let mut s = MaxTitleState { win: 1, out: "DP-1".into(), want: true, prog: 0.0, at: t0, hover_at: None, leave: None };
        let (oy0, _, moving0, hidden0) = s.step(t0, true, 1.0);
        assert_eq!(oy0, -TITLE_H);
        assert!(moving0 && !hidden0);

        let mut prev_oy = oy0;
        let mut t = t0;
        for _ in 0..20 {
            t += Duration::from_millis(16);
            let (oy, op, _, hidden) = s.step(t, true, 1.0);
            assert!(oy >= prev_oy && oy <= 0);
            assert!(op >= 0.25 && op <= 1.0);
            assert!(!hidden);
            prev_oy = oy;
        }
        assert_eq!(prev_oy, 0);

        s.want = false;
        s.at = t;
        let mut reached_hidden = false;
        for _ in 0..20 {
            t += Duration::from_millis(16);
            let (oy, _, _, hidden) = s.step(t, true, 1.0);
            assert!(oy <= prev_oy && oy >= -TITLE_H);
            prev_oy = oy;
            if hidden {
                reached_hidden = true;
                break;
            }
        }
        assert!(reached_hidden);
        assert_eq!(prev_oy, -TITLE_H);
    }
}
