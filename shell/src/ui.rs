// Действия панелей шелла. Сам немедленный UI (кнопки, поля, зоны) — общий, в yami-px:
// им же рисуют файловый менеджер и диалоги.

pub use yami_px::ui::{Cur, Field, Tone};

pub type Ui<'a, 'b> = yami_px::ui::Ui<'a, 'b, Act>;
pub type Zone = yami_px::ui::Zone<Act>;

// Theme.red is the actual accent, including custom colors. Only saturated
// reds within 15 degrees of pure red need the contrasting yellow warning.
pub(crate) fn volume_warning(volume: f64, muted: bool, t: &crate::theme::Theme) -> Option<crate::gfx::C> {
    if muted || (volume * 100.0).round() <= 100.0 {
        return None;
    }
    let (r, g, b) = t.red.rgbf();
    let chroma = r - g.min(b);
    let red_accent = r > g.max(b) && chroma >= 0.4 * r && 4.0 * (g - b).abs() <= chroma;
    Some(crate::gfx::C::hex(match (red_accent, t.light) {
        (true, false) => 0xffdf35,
        (true, true) => 0x866900,
        (false, false) => 0xff5353,
        (false, true) => 0xbd2028,
    }))
}

pub(crate) fn output_slider(ui: &mut Ui, r: crate::gfx::R, a: &crate::audio::AudioState, segments: i32) {
    let saved = ui.t;
    if let Some(warning) = volume_warning(a.volume, a.muted, &saved) {
        ui.t.red = warning;
        ui.t.ember = warning;
    }
    let v = if a.muted { "тишина".to_string() } else { format!("{:.0}%", a.volume * 100.0) };
    ui.slider(r, "громкость", crate::audio::output_fraction(a.volume), &v, segments, Act::VolSlider);
    ui.t = saved;
}

#[test]
fn boost_warning_uses_yellow_only_with_red_accents() {
    use crate::{gfx::C, theme::{Theme, PRESETS}};
    for light in [true, false] {
        let theme = |color| Theme::new(color, 1.0, 1.0, 0.0, 1.0, light);
        let yellow = C::hex(if light { 0x866900 } else { 0xffdf35 });
        let red = C::hex(if light { 0xbd2028 } else { 0xff5353 });
        for preset in PRESETS {
            let t = theme(preset.accent);
            assert_eq!(volume_warning(1.0, false, &t), None);
            assert_eq!(volume_warning(1.5, true, &t), None);
            let expected = if preset.id == "blood" { yellow } else { red };
            assert_eq!(volume_warning(1.01, false, &t), Some(expected), "{}", preset.id);
        }
        assert_eq!(volume_warning(1.5, false, &theme(0xff0000)), Some(yellow));
        assert_eq!(volume_warning(1.5, false, &theme(0xff8000)), Some(red));
        assert_eq!(volume_warning(1.5, false, &theme(0x888888)), Some(red));
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// глушит клики (фон панели)
    Block,
    CloseModal,
    // бар
    Launcher,
    Power,
    Settings,
    Ws(u64),
    /// пустое место под стол с этим номером (кубики «всегда N», workspaces.rs)
    WsAt(u32),
    Task(u64),
    Tray(String),
    Mode,
    Kb,
    Popup(&'static str),
    // лаунчер
    LRun(usize),
    LTab(bool),
    LauncherKeyboard,
    LauncherClear,
    LPin(usize),
    LDel(usize),
    LWipe,
    // питание
    PowerDo(usize),
    // настройки
    STab(&'static str),
    /// первая настройка (welcome.rs): шаг, назад/дальше, язык, стиль, модуль, установка, niri, чужая программа
    WStep(usize),
    WBack,
    WNext,
    WLang(&'static str),
    WPlain(bool),
    WMod(usize),
    WInstall,
    WNiri(&'static str),
    WOther(usize),
    /// «все настройки» шага: номер вкладки, u8::MAX — обратно к шагу
    WMore(u8),
    /// выбор на странице мастера: что именно, см. wizpages::set
    WSet(&'static str),
    /// вопрос при закрытии мастера: 0 — продолжить, 1 — закрыть и вернуться позже, 2 — больше не показывать
    WLeave(u8),
    /// настройки → вид: набор значков / курсоров по номеру карточки (iconsets.rs)
    SIconSet(usize),
    SUiIconSet(usize),
    SCursorSet(usize),
    /// колесо над содержимым вкладки и над списком вкладок
    SScroll,
    SSideScroll,
    SPreset(usize),
    SBool(&'static str),
    /// настройки → цвет → программы: красить ли эту программу (config::THEME_APPS)
    SThemeApp(&'static str),
    /// свой шаблон, изменённый руками, — перезаписать (#27)
    STplForce(usize),
    /// свой шаблон: включить или выключить (#31, templatesOff)
    STplToggle(usize),
    /// готовый шаблон из каталога (catalog.rs) — в свои
    STplAdd(usize),
    SSlider(&'static str, f32, f32, i32),
    SCycle(&'static str),
    /// место на схеме экрана: бар (bar_pos), карточки уведомлений (notif_pos), OSD (osd_pos) — сразу значение
    SPlace(&'static str, &'static str),
    /// настройки → анимации: группа (config::ANIM_GROUPS) и что в ней менять (animtab.rs)
    SAnim(u8, u8),
    /// число в пикселях (config::NUMS): на шаг вниз (-1) или вверх (+1); колесо — тоже
    SNum(&'static str, i32),
    /// вкладка «обновления»: выбрать, куда откатиться («prev» — прошлая сборка, иначе версия)
    UpdSel(String),
    /// шторка для трансляций: опустить / поднять
    Curtain,
    /// вкладка «обои» (wall.rs)
    SWall(&'static str),
    /// выбор обоев (walls.rs): клетка, колесо над сеткой, другая папка, другой файл, назад
    WallPick(usize),
    WallsScroll,
    WallsDir,
    WallsFile,
    WallsBack,
    /// модуль бара во вкладке «бар»: тащить (сторона, индекс), новый, убрать
    SModDrag(usize, usize),
    SModNew(String),
    /// щелчок по модулю-скрипту: его команда
    Plug(String),
    NightToggle,
    ReplySend,
    SModDel(usize, usize),
    /// свои темы: применить, удалить (themetab.rs)
    STheme(usize),
    SThemeDel(usize),
    SWidgetAdd(&'static str),
    SWidgetDel(u32),
    SWidgetOpt(u32, &'static str),
    SWidgetSel(u32),
    SEdit,
    SResetPos,
    SField(&'static str),
    /// настройки → бар → столы: поле и шаг (±1), чей набор правим (workspaces.rs)
    SWs(&'static str, i32),
    SWsComp(&'static str),
    // меню
    Menu(usize),
    MenuBack,
    // всплывашки
    CalMonth(i32),
    /// ползунок яркости во всплывашке: -1 — подсветка ноутбука, N — монитор N по DDC/CI (ddc.rs)
    Bright(i32),
    /// панель управления: открыть её страницу (net bt sound bright) или вернуться (#39)
    CtlPage(&'static str),
    CtlBack,
    VolSlider,
    /// панель управления (control.rs): вертикальные ползунки громкости и яркости
    CtlVol,
    CtlBright,
    /// пустое место бара: ПКМ — панель управления
    BarBg,
    ToggleBarDrawer,
    /// запереть экран сейчас (плитка панели)
    LockNow,
    /// настройки → бар: плитка панели управления вкл-выкл
    SCtlTile(&'static str),
    VolMute,
    Sink(String),
    /// разъём выхода (выход, разъём): колонки или наушники одной карты
    SinkPort(String, String),
    /// микрофон по умолчанию (всплывашка звука, #10)
    Source(String),
    MicSlider,
    MicMute,
    AppVol(u32),
    AppMute(u32),
    /// перебросить поток программы на следующий выход звука (soundtab.rs)
    StreamSink(u32),
    MediaPlay,
    MediaNext,
    MediaPrev,
    /// перемотка по полосе позиции (тянуть; сама перемотка — при отпускании)
    MediaSeek,
    /// вид всплывашки музыки — следующий (#13)
    MediaView,
    /// шапка всплывашки музыки: другой плеер (#24)
    MediaPlayer,
    Wifi(bool),
    WifiNet(String),
    WifiRescan,
    /// сохранённый профиль сети: подключить/отключить, автоподключение, забыть (nettab.rs)
    NetConn(String, bool),
    NetAuto(String, bool),
    NetForget(String),
    BtPower(bool),
    BtDev(String),
    BtScan,
    /// забыть сопряжённое устройство (#36)
    BtForget(String),
    /// настройки → службы: забыть глобальные клавиши приложения (agents.rs)
    KeysForget(String),
    /// настройки → bluetooth: все устройства (#36)
    BtSettings,
    /// телефон (phone.rs): кнопка с командой (ring, clip, send, accept…)
    Phone(&'static str),
    /// сопрячь устройство из списка «рядом» (id)
    PhonePair(String),
    /// уведомление телефона: ключ и что сделать (reply, dismiss)
    PhoneNote(String, &'static str),
    /// отменить передачу (id)
    PhoneCancel(u64),
    /// забыть сопряжённое устройство (id)
    PhoneForget(String),
    /// переключить ключ connect.json (вкладка «телефон»)
    PhoneCfg(&'static str),
    /// команда с телефона: удалить n-ю / добавить из полей
    PhoneCmdDel(usize),
    PhoneCmdAdd,
    /// своя кнопка телефона: запустить её команду (номер в phoneCustom)
    PhoneRun(usize),
    /// вкладка «телефон»: место кнопки (0 — всплывашка, 1 — виджет; номер места) — следующая кнопка
    PhoneSlot(u8, usize),
    /// своя кнопка: добавить из полей, удалить, сменить значок (usize::MAX — у новой)
    PhoneBtnAdd,
    PhoneBtnDel(usize),
    PhoneBtnIcon(usize),
    /// резервные копии (backups.rs): сохранить, сама каждый день, сколько хранить, «вернуть» (спросить
    /// и вернуть), сохранить в файл (пусто — снять сейчас), удалить, вернуть из файла
    BakSave,
    BakAuto,
    BakKeep,
    BakSure(String),
    BakRestore(String),
    BakExport(String),
    BakDelete(String),
    BakImport,
    /// закрыть всплывашку и открыть вкладку настроек (панель управления → «настроить бар»)
    OpenTab(&'static str),
    /// остановить трансляцию PipeWire (сеанс niri)
    CastStop(u64),
    /// щелчком по окну спрятать его программу из трансляций (или вернуть)
    CastPick,
    Dnd,
    NotifClear,
    NotifDel(u32),
    #[allow(clippy::enum_variant_names)]
    NotifAct(u32, String),
    NotifClick(u32),
    SysMon,
    // заголовки окон
    TDrag(u64),
    TMin(u64),
    TMax(u64),
    TClose(u64),
    /// угол плавающего окна на «столе»: тянуть — размер
    TSize(u64),
    /// заголовок окна настроек: тянуть — окно едет
    MDrag,
    // виджеты
    WDrag(u32),
    WMenu(u32),
    EditDone,
    DockItem(usize),
    DockLauncher,
    DockTrash,
    DockPin(String, i32),
    LockField,
    LockOskToggle,
    LockKey(char),
    LockSpecial(u8),
    Prof(String),
    Disp(&'static str),
    DispSel(usize),
    DispDrag(usize),
    // клавиши (keys.rs)
    KeyCat(&'static str),
    KeyRec(String),
    KeyReset(String),
    KeyDel(usize),
    KeyAdd,
    KeyScroll,
}

impl Act {
    pub(crate) fn is_output_volume(&self) -> bool {
        matches!(self, Act::Popup("sound" | "media") | Act::VolSlider | Act::VolMute | Act::CtlVol)
    }

    pub fn is_drag(&self) -> bool {
        matches!(self, Act::SSlider(..) | Act::VolSlider | Act::CtlVol | Act::CtlBright | Act::Bright(_) | Act::MicSlider | Act::AppVol(_) | Act::MediaSeek | Act::TDrag(_) | Act::TSize(_) | Act::MDrag | Act::WDrag(_) | Act::DispDrag(_) | Act::SModDrag(..) | Act::SModNew(_) | Act::LRun(_))
    }
}

impl yami_px::ui::Action for Act {
    fn block() -> Self {
        Act::Block
    }
}
