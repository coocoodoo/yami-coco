// Обработчики протоколов Wayland для шелла: кадры, мониторы, layer-поверхности, замок сеанса,
// seat, клавиатура и мышь, а также расширения (дробный масштаб, viewporter, размытие фона,
// простой, перехват сочетаний).

use crate::app::*;
use crate::ui::Act;

use smithay_client_toolkit::{
    compositor::CompositorHandler,
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer, delegate_registry, delegate_seat, delegate_touch,
    delegate_session_lock, delegate_shm,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerHandler},
        touch::TouchHandler,
        Capability, SeatHandler, SeatState,
    },
    session_lock::{SessionLock, SessionLockHandler, SessionLockSurface, SessionLockSurfaceConfigure},
    shell::wlr_layer::{LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
    shm::{Shm, ShmHandler},
};
use wayland_client::{
    protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_surface, wl_touch},
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols::ext::background_effect::v1::client::{ext_background_effect_manager_v1, ext_background_effect_surface_v1};
use wayland_protocols::ext::idle_notify::v1::client::{ext_idle_notification_v1, ext_idle_notifier_v1};
use wayland_protocols::wp::fractional_scale::v1::client::{wp_fractional_scale_manager_v1 as frac_mgr, wp_fractional_scale_v1 as frac};
use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::client::{zwp_keyboard_shortcuts_inhibit_manager_v1 as ksi_mgr, zwp_keyboard_shortcuts_inhibitor_v1 as ksi};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};

// ── обработчики Wayland ─────────────────────────────────────────────────────
impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, _: u32) {
        let Some(sid) = self.surf_of(surface) else { return };
        if sid >= LOCK_BASE {
            self.mark(sid);
            return;
        }
        if let Some(s) = self.surfs.get_mut(&sid) {
            s.frame_pending = false;
            if s.release_pool {
                // обои отрисованы и показаны — память буфера больше не нужна
                s.release_pool = false;
                s.pool = None;
                return;
            }
            if s.anim {
                s.dirty = true;
            }
        }
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.ensure_output_surfaces();
        if self.wlr.mgr.is_some() {
            self.wlr_sync();
        }
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.ensure_output_surfaces();
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.ensure_output_surfaces();
        if self.wlr.mgr.is_some() {
            self.wlr_sync();
        }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        let found = self.surfs.iter().find(|(_, s)| &s.layer == layer).map(|(i, s)| (*i, s.kind.clone()));
        if let Some((id, kind)) = found {
            // при закрытии поверхности композитором (hotplug монитора) синхронизируем состояние UI
            match kind {
                SKind::Modal => self.close_modal(),
                SKind::Popup => self.close_popup(),
                SKind::Menu => self.close_menu(),
                SKind::EditBar => self.set_editing(false),
                _ => self.destroy(id),
            }
        }
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface, c: LayerSurfaceConfigure, _: u32) {
        if let Some(s) = self.surfs.values_mut().find(|s| &s.layer == layer) {
            let (w, h) = c.new_size;
            if w > 0 {
                s.w = w as i32;
            }
            if h > 0 {
                s.h = h as i32;
            }
            s.configured = true;
            s.dirty = true;
            s.frame_pending = false;
            // после configure нужен коммит, даже если картинка та же
            s.drawn = 0;
            if s.kind == SKind::Dim && !s.closing && s.h > 0 && self.st.modal == Some(Modal::Launcher) && crate::launcher::has_osk() {
                let available = s.h;
                self.fit_launcher(available);
            }
        }
    }
}

impl SessionLockHandler for App {
    // niri подтвердил: экран заперт на всех мониторах — нить сна может отпускать сон
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.sleep_locked();
    }
    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.sleep_locked();
        self.lock = None;
        self.drop_lock_surfs();
        self.st.locked = false;
        self.st.lock_field.wipe();
        crate::lock::flag(false);
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: SessionLockSurface, c: SessionLockSurfaceConfigure, _: u32) {
        if let Some(l) = self.lock_surfs.iter_mut().find(|l| l.s.wl_surface() == surface.wl_surface()) {
            l.w = c.new_size.0 as i32;
            l.h = c.new_size.1 as i32;
            l.dirty = true;
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {
        self.setup_idle();
    }
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Keyboard && self.keyboard.is_none() {
            let h = self.handle.clone();
            self.keyboard = self
                .seat
                .get_keyboard_with_repeat(qh, &seat, None, h, Box::new(|app: &mut App, _, e| app.on_key(&e)))
                .ok();
        }
        if cap == Capability::Pointer && self.pointer.is_none() {
            if let Ok(p) = self.seat.get_pointer(qh, &seat) {
                if let Some(m) = &self.cursor_mgr {
                    self.cursor_dev = Some(m.get_shape_device(&p, qh));
                }
                self.pointer = Some(p);
            }
        }
        if cap == Capability::Touch && self.touch.is_none() {
            self.touch = self.seat.get_touch(qh, &seat).ok();
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Keyboard {
            if let Some(k) = self.keyboard.take() {
                k.release();
            }
        }
        if cap == Capability::Pointer {
            if let Some(cd) = self.cursor_dev.take() {
                cd.destroy();
            }
            if let Some(p) = self.pointer.take() {
                p.release();
            }
            if self.touch_pt.is_none() {
                self.ptr = None;
                self.press = None;
                self.mdrag = None;
                self.tdrag = None;
                self.st.seek = None;
            }
        }
        if cap == Capability::Touch {
            if let Some(t) = self.touch.take() {
                t.release();
            }
            self.cancel_touch();
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {
        for n in self.idle_notes.drain(..) {
            n.destroy();
        }
        self.setup_idle();
    }
}

impl KeyboardHandler for App {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, surface: &wl_surface::WlSurface, _: u32, _: &[u32], _: &[Keysym]) {
        self.kb_surf = self.surf_of(surface);
    }
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, surface: &wl_surface::WlSurface, _: u32) {
        let sid = self.surf_of(surface);
        if self.kb_surf == sid {
            self.kb_surf = None;
        }
        if let Some(sid) = sid {
            if let Some(SKind::Widget(_)) = self.surf_kind(sid) {
                self.st.field_focus = None;
                self.mark(sid);
            }
        }
    }
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, e: KeyEvent) {
        self.on_key(&e);
    }
    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, e: KeyEvent) {
        self.on_key(&e);
    }
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: KeyEvent) {}
    fn update_modifiers(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, m: Modifiers, _: RawModifiers, _: u32) {
        self.mods = m;
    }
}

impl PointerHandler for App {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        for e in events {
            self.on_pointer(e);
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

impl Dispatch<wayland_client::protocol::wl_callback::WlCallback, (u32, i32, i32)> for App {
    fn event(app: &mut Self, _: &wayland_client::protocol::wl_callback::WlCallback, e: wayland_client::protocol::wl_callback::Event, d: &(u32, i32, i32), _: &Connection, _: &QueueHandle<Self>) {
        if let wayland_client::protocol::wl_callback::Event::Done { .. } = e {
            if let Some(s) = app.surfs.get_mut(&d.0) {
                s.applied = (d.1, d.2);
            }
        }
    }
}

impl Dispatch<ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1, ()> for App {
    fn event(_: &mut Self, _: &ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1, _: ext_background_effect_manager_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1, ()> for App {
    fn event(_: &mut Self, _: &ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1, _: ext_background_effect_surface_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<frac_mgr::WpFractionalScaleManagerV1, ()> for App {
    fn event(_: &mut Self, _: &frac_mgr::WpFractionalScaleManagerV1, _: frac_mgr::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
/// масштаб вывода под поверхностью: id поверхности (LOCK_BASE+i — экран блокировки)
impl Dispatch<frac::WpFractionalScaleV1, u32> for App {
    fn event(app: &mut Self, _: &frac::WpFractionalScaleV1, e: frac::Event, id: &u32, _: &Connection, _: &QueueHandle<Self>) {
        let frac::Event::PreferredScale { scale } = e else { return };
        if scale == 0 {
            return;
        }
        let v = scale as f64 / 120.0;
        if *id >= LOCK_BASE {
            if let Some(l) = app.lock_surfs.get_mut((*id - LOCK_BASE) as usize) {
                if l.scale != v {
                    l.scale = v;
                    l.dirty = true;
                }
            }
        } else if let Some(s) = app.surfs.get_mut(id) {
            if s.scale != v {
                s.scale = v;
                s.dirty = true;
            }
        }
    }
}

impl Dispatch<ksi_mgr::ZwpKeyboardShortcutsInhibitManagerV1, ()> for App {
    fn event(_: &mut Self, _: &ksi_mgr::ZwpKeyboardShortcutsInhibitManagerV1, _: ksi_mgr::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ksi::ZwpKeyboardShortcutsInhibitorV1, ()> for App {
    fn event(_: &mut Self, _: &ksi::ZwpKeyboardShortcutsInhibitorV1, _: ksi::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<wp_viewporter::WpViewporter, ()> for App {
    fn event(_: &mut Self, _: &wp_viewporter::WpViewporter, _: wp_viewporter::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wp_viewport::WpViewport, ()> for App {
    fn event(_: &mut Self, _: &wp_viewport::WpViewport, _: wp_viewport::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ext_idle_notifier_v1::ExtIdleNotifierV1, ()> for App {
    fn event(_: &mut Self, _: &ext_idle_notifier_v1::ExtIdleNotifierV1, _: ext_idle_notifier_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<ext_idle_notification_v1::ExtIdleNotificationV1, u8> for App {
    fn event(app: &mut Self, _: &ext_idle_notification_v1::ExtIdleNotificationV1, e: ext_idle_notification_v1::Event, kind: &u8, _: &Connection, _: &QueueHandle<Self>) {
        match e {
            ext_idle_notification_v1::Event::Idled if *kind == 0 => app.lock_now(),
            ext_idle_notification_v1::Event::Idled => app.st.niri.act(serde_json::json!({"PowerOffMonitors": {}})),
            // niri будит мониторы от ввода сам, Hyprland и sway — нет (niri.rs это действие ему не шлёт)
            ext_idle_notification_v1::Event::Resumed if *kind == 1 => app.st.niri.act(serde_json::json!({"PowerOnMonitors": {}})),
            _ => {}
        }
    }
}

delegate_compositor!(App);
delegate_output!(App);
delegate_shm!(App);
delegate_seat!(App);
delegate_keyboard!(App);

#[derive(Clone, Copy)]
pub(crate) struct TouchPoint {
    id: i32,
    sid: u32,
    x: f64,
    y: f64,
    started: u32,
    gesture: Gesture,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Gesture {
    Tap,
    Drag,
    Scroll(ScrollTarget, f64),
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ScrollTarget {
    Launcher,
    Settings,
    Sidebar,
    Keys,
    Walls,
}

fn lock_key(act: &Act) -> bool {
    matches!(act, Act::LockKey(_) | Act::LockSpecial(_) | Act::LockOskToggle | Act::LockField)
}

// После выхода за порог жест фиксируется до отпускания. Возврат пальца
// на ту же кнопку не должен превратить прокрутку или смахивание в клик.
fn gesture_for(act: &Act, modal: Option<Modal>, dx: f64, dy: f64, elapsed: u32, y0: f64) -> Gesture {
    if dx.hypot(dy) <= if lock_key(act) { 28.0 } else { 12.0 } {
        return Gesture::Tap;
    }
    let vertical = dy.abs() > dx.abs();
    match act {
        // Удержание перед переносом позволяет тянуть значок прямо вниз к доку.
        Act::LRun(_) if elapsed >= 350 && modal == Some(Modal::Launcher) => Gesture::Drag,
        Act::LRun(_) | Act::LPin(_) | Act::LDel(_) if vertical && modal == Some(Modal::Launcher) => {
            Gesture::Scroll(ScrollTarget::Launcher, y0)
        }
        Act::LRun(_) => Gesture::Cancel,
        Act::SSlider(..) if vertical && modal == Some(Modal::Settings) => Gesture::Scroll(ScrollTarget::Settings, y0),
        _ if act.is_drag() => Gesture::Drag,
        _ if !vertical => Gesture::Cancel,
        Act::WallPick(_) | Act::WallsScroll if modal == Some(Modal::Walls) => Gesture::Scroll(ScrollTarget::Walls, y0),
        _ if modal == Some(Modal::Settings) => {
            let target = match act {
                Act::SSideScroll | Act::STab(_) => ScrollTarget::Sidebar,
                Act::KeyScroll | Act::KeyRec(_) | Act::KeyReset(_) | Act::KeyDel(_) => ScrollTarget::Keys,
                _ => ScrollTarget::Settings,
            };
            Gesture::Scroll(target, y0)
        }
        _ => Gesture::Cancel,
    }
}

fn scroll_steps(target: ScrollTarget, anchor: &mut f64, y: f64) -> i32 {
    let step = match target {
        ScrollTarget::Launcher => crate::launcher::ROW as f64,
        ScrollTarget::Settings | ScrollTarget::Sidebar => 48.0,
        ScrollTarget::Keys => 30.0,
        ScrollTarget::Walls => 100.0,
    };
    let d = (((*anchor - y) / step) as i32).clamp(-256, 256);
    *anchor -= d as f64 * step;
    d
}

impl App {
    // Поверхность может исчезнуть раньше up (закрытие окна, смена блокировки).
    // В таком случае не оставляем захват, мешающий следующему касанию или мыши.
    pub(crate) fn active_touch(&mut self) -> Option<TouchPoint> {
        let t = self.touch_pt?;
        let live = if t.sid >= LOCK_BASE {
            self.st.locked && self.lock_surfs.get((t.sid - LOCK_BASE) as usize).is_some()
        } else {
            !self.st.locked && self.surfs.get(&t.sid).is_some_and(|s| !s.closing)
        };
        if !live {
            self.cancel_touch();
            return None;
        }
        Some(t)
    }

    fn touch_scroll(&mut self, sid: u32, target: ScrollTarget, d: i32) {
        if d == 0 || self.surf_kind(sid) != Some(SKind::Modal) {
            return;
        }
        match (self.st.modal, target) {
            (Some(Modal::Launcher), ScrollTarget::Launcher) => {
                let l = &mut self.st.launcher;
                let rows = l.rows().max(1);
                let max = l.items.len().saturating_sub(rows);
                l.scroll = l.scroll.saturating_add_signed(d as isize).min(max);
                l.cur = l.cur.clamp(l.scroll, (l.scroll + rows - 1).min(l.items.len().saturating_sub(1)));
                self.mark(sid);
            }
            (Some(Modal::Settings), ScrollTarget::Sidebar) => self.settings_side_scroll(d),
            (Some(Modal::Settings), ScrollTarget::Keys) => self.keys_wheel(d),
            (Some(Modal::Settings), ScrollTarget::Settings) => {
                self.settings_scroll(d);
            }
            (Some(Modal::Walls), ScrollTarget::Walls) => self.walls_scroll(d),
            _ => {}
        }
    }

    fn cancel_touch(&mut self) {
        let Some(t) = self.touch_pt.take() else { return };
        self.press = None;
        self.ptr = None;
        self.mdrag = None;
        self.tdrag = None;
        self.st.seek = None;
        self.st.bar_ed.drag = None;
        self.st.disp.drag = None;
        self.launcher_drag_cancel();
        if self.st.snap_cross != (false, false) {
            self.st.snap_cross = (false, false);
            self.dirty(&SKind::EditGrid);
        }
        if matches!(self.surf_kind(t.sid), Some(SKind::Dock | SKind::DockEdge)) {
            self.dock_hover(false);
        }
        self.mark(t.sid);
    }
}

impl TouchHandler for App {
    fn down(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: u32,
        time: u32,
        surface: wl_surface::WlSurface,
        id: i32,
        position: (f64, f64),
    ) {
        if self.active_touch().is_some() || self.press.is_some() {
            return;
        }
        let Some(sid) = self.surf_of(&surface) else { return };
        let (x, y) = position;
        self.touch_pt = Some(TouchPoint { id, sid, x, y, started: time, gesture: Gesture::Tap });
        let kind = self.surf_kind(sid);
        if matches!(kind, Some(SKind::Dock | SKind::DockEdge)) {
            self.dock_hover(true);
            if kind == Some(SKind::DockEdge) {
                return;
            }
        }
        self.ptr = Some((sid, x, y));
        let (sx, sy) = self.surfs.get(&sid).map(|s| s.applied).unwrap_or((0, 0));
        if let Some(z) = self.zone_at(sid, x, y) {
            let start = (sx, sy);
            self.press = Some(Press {
                sid,
                act: z.act.clone(),
                button: 0x110,
                x,
                y,
                zone: z.r,
                ax: x + sx as f64,
                ay: y + sy as f64,
                moved: false,
                start,
                origin: (sx, sy),
            });
            if z.act.is_drag() && !matches!(z.act, Act::LRun(_) | Act::SSlider(..)) {
                self.on_drag(x, y);
            }
        } else {
            match self.surf_kind(sid) {
                Some(SKind::Dim) if self.st.menu.is_some() => self.close_menu(),
                Some(SKind::Dim) if self.st.modal == Some(Modal::Walls) => self.walls_back(),
                Some(SKind::Dim) if self.st.welcome.is_some() => self.welcome_ask(),
                Some(SKind::Dim) => self.close_modal(),
                Some(SKind::Catcher) => {
                    self.close_popup();
                    self.close_menu();
                }
                _ => {}
            }
        }
        self.mark(sid);
    }

    fn up(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        _: u32,
        _: u32,
        id: i32,
    ) {
        let Some(TouchPoint { sid, x, y, gesture, .. }) = self.active_touch().filter(|t| t.id == id) else { return };
        self.touch_pt = None;
        if matches!(self.surf_kind(sid), Some(SKind::Dock | SKind::DockEdge)) {
            self.dock_hover(false);
        }
        // Вертикальный жест на ползунке прокручивает страницу, не меняя значение.
        if gesture == Gesture::Tap && self.press.as_ref().is_some_and(|p| {
            p.sid == sid && matches!(p.act, Act::SSlider(..)) && p.zone.contains(x, y)
        }) {
            self.on_drag(x, y);
        }
        let p = self.press.take().filter(|p| p.sid == sid);
        self.ptr = None;
        self.mark(sid);
        if matches!(gesture, Gesture::Scroll(..) | Gesture::Cancel) {
            return;
        }
        if let Some(p) = p {
            if p.act.is_drag() {
                self.on_drag_end(&p);
                if p.moved || gesture == Gesture::Drag {
                    return;
                }
            }
            let z = self.zone_at(sid, x, y);
            let same_zone = z.map(|z| z.act == p.act).unwrap_or(false);
            if same_zone || lock_key(&p.act) {
                self.on_click(p.act, 0x110, sid, p.zone, false);
            }
        }
    }

    fn motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_touch::WlTouch,
        time: u32,
        id: i32,
        position: (f64, f64),
    ) {
        let Some(mut t) = self.active_touch().filter(|t| t.id == id) else { return };
        let sid = t.sid;
        let Some(p) = self.press.as_ref().filter(|p| p.sid == sid) else { return };
        let (x, y) = position;
        t.x = x;
        t.y = y;
        if t.gesture == Gesture::Tap {
            let modal = if self.surf_kind(sid) == Some(SKind::Modal) { self.st.modal } else { None };
            // В док можно переносить только приложения, другие строки всегда листаем.
            let held = match p.act {
                Act::LRun(i) if self.st.launcher.items.get(i).is_some_and(|it| matches!(it.kind, crate::launcher::Kind::App(_))) => {
                    time.wrapping_sub(t.started)
                }
                _ => 0,
            };
            t.gesture = gesture_for(&p.act, modal, x - p.x, y - p.y, held, p.y);
            if matches!(t.gesture, Gesture::Scroll(..) | Gesture::Cancel) {
                self.ptr = None;
                self.mark(sid);
            }
        }
        match &mut t.gesture {
            Gesture::Scroll(target, anchor) => {
                let d = scroll_steps(*target, anchor, y);
                self.touch_scroll(sid, *target, d);
            }
            Gesture::Drag => {
                self.ptr = Some((sid, x, y));
                self.on_drag(x, y);
                self.mark(sid);
            }
            _ => {}
        }
        self.touch_pt = Some(t);
    }

    fn shape(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch, _: i32, _: f64, _: f64) {}
    fn orientation(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch, _: i32, _: f64) {}

    fn cancel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_touch::WlTouch) {
        self.cancel_touch();
    }
}

delegate_pointer!(App);
delegate_touch!(App);
delegate_layer!(App);
delegate_session_lock!(App);
delegate_registry!(App);

#[cfg(test)]
mod touch_tests {
    use super::*;

    #[test]
    fn swipe_rows_but_hold_before_dragging_to_the_bottom_dock() {
        let launcher = Some(Modal::Launcher);
        for act in [Act::LRun(0), Act::LPin(0), Act::LDel(0)] {
            assert_eq!(gesture_for(&act, launcher, 3.0, -32.0, 70, 120.0),
                       Gesture::Scroll(ScrollTarget::Launcher, 120.0));
        }
        assert_eq!(gesture_for(&Act::LRun(0), launcher, 0.0, 21.0, 400, 120.0), Gesture::Drag);
        assert_eq!(gesture_for(&Act::LRun(0), launcher, 3.0, 4.0, 400, 120.0), Gesture::Tap);
        assert_eq!(gesture_for(&Act::LDel(0), launcher, 31.0, 1.0, 400, 120.0), Gesture::Cancel);
    }

    #[test]
    fn swipe_cancels_buttons_and_preserves_lock_keyboard_tolerance() {
        for act in [Act::LWipe, Act::PowerDo(1), Act::CloseModal] {
            assert_eq!(gesture_for(&act, None, 1.0, 25.0, 100, 0.0), Gesture::Cancel);
        }
        assert_eq!(gesture_for(&Act::LockField, None, 1.0, 25.0, 100, 0.0), Gesture::Tap);
        assert_eq!(gesture_for(&Act::LockField, None, 1.0, 29.0, 100, 0.0), Gesture::Cancel);
    }

    #[test]
    fn vertical_swipe_does_not_edit_settings() {
        let settings = Some(Modal::Settings);
        let slider = Act::SSlider("tint", 0.0, 2.0, 20);
        assert_eq!(gesture_for(&slider, settings, 1.0, -24.0, 80, 100.0),
                   Gesture::Scroll(ScrollTarget::Settings, 100.0));
        assert_eq!(gesture_for(&slider, settings, 24.0, 1.0, 80, 100.0), Gesture::Drag);
        assert_eq!(gesture_for(&Act::KeyDel(0), settings, 1.0, 24.0, 80, 100.0),
                   Gesture::Scroll(ScrollTarget::Keys, 100.0));
    }

    #[test]
    fn scrolling_accumulates_partial_rows_and_reverses() {
        let mut anchor = 150.0;
        let row = crate::launcher::ROW as f64;
        let target = ScrollTarget::Launcher;
        assert_eq!(scroll_steps(target, &mut anchor, 150.0 - 0.5 * row), 0);
        assert_eq!(scroll_steps(target, &mut anchor, 150.0 - 1.5 * row), 1);
        assert_eq!(scroll_steps(target, &mut anchor, 150.0 - 3.0 * row), 2);
        assert_eq!(scroll_steps(target, &mut anchor, 150.0), -3);
    }
}
