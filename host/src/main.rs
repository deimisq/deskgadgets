#![windows_subsystem = "windows"]
mod caps;
mod engine;
mod http;
mod manager;
mod package;
mod prompt;
mod render;
mod toast;
mod update;

use package::{Entry, Installed, Manifest};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, RegisterHotKey, TrackMouseEvent, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_MENU};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_ENGINE: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
const WM_JOB: u32 = WM_APP + 3;
const WM_RERENDER: u32 = WM_APP + 4;
const WM_TOAST_CLICK: u32 = WM_APP + 5;
const WM_MOUSELEAVE: u32 = 0x02A3;

const DEFAULT_REGISTRY: &str = "https://raw.githubusercontent.com/deimisq/deskgadgets/main/registry/index.json";
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

/// First-party gadgets, installed on first run (built by build.ps1).
const BUNDLED: &[&[u8]] = &[
    include_bytes!("../bundled/clock.wasm"),
    include_bytes!("../bundled/system.wasm"),
    include_bytes!("../bundled/logitech.wasm"),
    include_bytes!("../bundled/media.wasm"),
];

// menu command ids
const CMD_TOPMOST: u32 = 10;
const CMD_HIDE_GADGET: u32 = 11;
const CMD_INSTALL_FILE: u32 = 12;
const CMD_AUTOSTART: u32 = 13;
const CMD_EXIT: u32 = 14;
const CMD_GALLERY_LOAD: u32 = 15;
const CMD_REFRESH: u32 = 16;
const CMD_SHOW_ALL: u32 = 17;
const CMD_OPEN_FOLDER: u32 = 18;
const CMD_OPEN_MANAGER: u32 = 19;
const CMD_RESET: u32 = 20;
const CMD_ABOUT: u32 = 21;
const CMD_ARRANGE: u32 = 22;
const CMD_LOCK_ALL: u32 = 23;
const CMD_SNAP: u32 = 24;
const CMD_LOCK: u32 = 25;
const CMD_UPDATE_CHECK: u32 = 26;
const CMD_UPDATE_INSTALL: u32 = 27;
const CMD_UPDATE_AUTO: u32 = 28;
const CMD_FULLSCREEN: u32 = 29;
const CMD_GUIDE: u32 = 30;
const TIMER_UPDATE: usize = 1;
const TIMER_FIRST_CHECK: usize = 2;
const TIMER_FULLSCREEN: usize = 3;
const HOTKEY_HIDE: i32 = 1; // Ctrl+Alt+G
const UPDATE_EVERY_MS: u32 = 6 * 3600 * 1000;
const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;
const CMD_GAP: u32 = 5000; // + gap in DIPs
const GAPS: [i32; 4] = [8, 12, 16, 24];
const MIN_WIDTH: f32 = 160.0;
const MAX_WIDTH: f32 = 900.0;
const CMD_TOGGLE: u32 = 1000;
const CMD_UNINSTALL: u32 = 2000;
const CMD_GALLERY: u32 = 3000;
const CMD_MONITOR: u32 = 4000;

static MAIN: AtomicIsize = AtomicIsize::new(0);

#[derive(Serialize, Deserialize)]
struct Config {
    /// Only set when the user points the gallery somewhere else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    registry_url: Option<String>,
    #[serde(default)]
    seeded: bool,
    #[serde(default)]
    gadgets: BTreeMap<String, GadgetCfg>,
    #[serde(default)]
    lock_all: bool,
    /// Snap to other gadgets and screen edges while dragging/resizing.
    #[serde(default = "yes")]
    snap: bool,
    /// Space between docked gadgets and from screen edges, in DIPs.
    #[serde(default = "default_gap")]
    gap: i32,
    /// Look for new app and gadget versions every few hours.
    #[serde(default = "yes")]
    auto_update: bool,
    /// Hide the gadgets of a monitor while a game or video is full screen on it.
    #[serde(default = "yes")]
    hide_fullscreen: bool,
}
fn default_gap() -> i32 { 12 }

#[derive(Serialize, Deserialize, Clone)]
struct GadgetCfg {
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default = "yes")]
    topmost: bool,
    monitor: Option<String>,
    x: Option<i32>,
    y: Option<i32>,
    #[serde(default)]
    locked: bool,
    /// User-chosen width / minimum height in DIPs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    height: Option<f32>,
    /// Values of the gadget's own options (its manifest `settings`).
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    settings: serde_json::Map<String, Value>,
}
fn yes() -> bool { true }
impl Default for GadgetCfg {
    fn default() -> Self { GadgetCfg { enabled: true, topmost: true, monitor: None, x: None, y: None, locked: false, width: None, height: None, settings: Default::default() } }
}

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("DeskGadgets")
}
fn gadgets_dir() -> PathBuf { data_dir().join("gadgets") }
/// `storage.set` values, one `<id>.json` per gadget.
fn storage_dir() -> PathBuf { data_dir().join("data") }

/// Appends to %APPDATA%\DeskGadgets\log.txt (useful when developing gadgets).
fn log(msg: &str) {
    use std::io::Write;
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join("log.txt")) {
        let _ = writeln!(f, "{msg}");
    }
}

impl Config {
    fn load() -> Self {
        std::fs::read(data_dir().join("config.json")).ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Config { registry_url: None, seeded: false, gadgets: BTreeMap::new(), lock_all: false, snap: true, gap: default_gap(), auto_update: true, hide_fullscreen: true })
    }
    fn save(&self) {
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(data_dir().join("config.json"), serde_json::to_vec_pretty(self).unwrap_or_default());
    }
    fn registry(&self) -> String {
        // v0.1 saved the placeholder OWNER url: ignore it
        self.registry_url.clone().filter(|u| !u.contains("/OWNER/")).unwrap_or(DEFAULT_REGISTRY.into())
    }
    fn locked(&self, id: &str) -> bool { self.lock_all || self.gadgets.get(id).is_some_and(|g| g.locked) }
    fn g(&mut self, id: &str) -> &mut GadgetCfg { self.gadgets.entry(id.to_string()).or_default() }
}

struct Win {
    hwnd: HWND,
    id: String,
    width: f32,
    ui: Value,
    placed: bool,
    /// Hidden because something is full screen on its monitor.
    covered: bool,
    surf: render::Surface,
}

enum Update {
    Idle,
    Checking,
    UpToDate,
    Downloading(String),
    Ready(String, PathBuf),
    Failed(String),
}

/// What clicking the last Windows notification does.
#[derive(Clone, Copy)]
enum Notice {
    AppUpdate,
    GadgetUpdates,
}

enum Gallery {
    NotLoaded,
    Loading,
    Ready(Vec<Entry>),
    Failed(String),
}

struct App {
    main: HWND,
    r: render::Renderer,
    cfg: Config,
    wins: Vec<Win>,
    installed: Vec<Installed>,
    tx: Sender<engine::Cmd>,
    outbox: engine::Outbox,
    hidden: bool,
    gallery: Gallery,
    taskbar_created: u32,
    icon: HICON,
    mgr: Option<manager::Mgr>,
    update: Update,
    notice: Option<Notice>,
    /// Gadget updates already notified this session ("id@version").
    notified: Vec<String>,
    /// The last toast: kept alive so its click handler stays registered.
    toast: Option<windows::UI::Notifications::ToastNotification>,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

/// Runs `f` on the app state. Returns None when called re-entrantly (a modal loop
/// dispatching messages while the state is borrowed), so handlers must tolerate that.
fn app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

enum Job {
    /// `true` when it comes from the periodic check (notify gadget updates).
    Gallery(bool, Result<Vec<Entry>, String>),
    UpdateChecked(Result<Option<update::Release>, String>),
    UpdateDownloaded(String, Result<PathBuf, String>),
    Fetched(Entry, Result<Vec<u8>, String>),
}
static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());

fn post_main(msg: u32) {
    let h = HWND(MAIN.load(Ordering::Relaxed) as _);
    let _ = unsafe { PostMessageW(Some(h), msg, WPARAM(0), LPARAM(0)) };
}

fn spawn_job(f: impl FnOnce() -> Job + Send + 'static) {
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }; // URLDownloadToFile needs COM
        let j = f();
        JOBS.lock().unwrap().push(j);
        post_main(WM_JOB);
    });
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _single = CreateMutexW(None, true, w!("DeskGadgets.SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        // icon resource 1 (host/app.rc); falls back to the generic one
        let app_icon = LoadIconW(Some(hinst), PCWSTR(1 as _)).or_else(|_| LoadIconW(None, IDI_APPLICATION)).unwrap_or_default();
        let tray_icon = LoadImageW(Some(hinst), PCWSTR(1 as _), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0)).unwrap_or(app_icon);
        let classes: [(PCWSTR, WNDPROC); 3] = [
            (w!("DeskGadgetsMain"), Some(main_proc)),
            (w!("DeskGadget"), Some(gadget_proc)),
            (w!("DeskGadgetsManager"), Some(manager_proc)),
        ];
        for (name, proc_) in classes {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: proc_, hInstance: hinst, lpszClassName: name, hCursor: cursor, hIcon: app_icon, ..Default::default() });
        }
        let main = CreateWindowExW(WS_EX_TOOLWINDOW, w!("DeskGadgetsMain"), w!("DeskGadgets"), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst), None)
            .expect("main window");
        MAIN.store(main.0 as isize, Ordering::Relaxed);

        let mut cfg = Config::load();
        let first_run = !cfg.seeded;
        if !cfg.seeded {
            for b in BUNDLED {
                let _ = package::install(&gadgets_dir(), b);
            }
            cfg.seeded = true;
            cfg.save();
        }

        let (tx, rx) = channel();
        let outbox: engine::Outbox = Arc::new(Mutex::new(Vec::new()));
        let ob = outbox.clone();
        let tx2 = tx.clone();
        std::thread::spawn(move || engine::run(tx2, rx, ob, storage_dir(), || post_main(WM_ENGINE)));

        let r = render::Renderer::new().expect("Direct2D");
        let a = App {
            main,
            r,
            cfg,
            wins: Vec::new(),
            installed: Vec::new(),
            tx,
            outbox,
            hidden: false,
            gallery: Gallery::NotLoaded,
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            icon: tray_icon,
            mgr: None,
            update: Update::Idle,
            notice: None,
            notified: Vec::new(),
            toast: None,
        };
        tray(&a, NIM_ADD);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); // toasts are WinRT
        toast::register();
        update::clean();
        // first check a minute after start (not to slow down login), then every 6 h
        SetTimer(Some(main), TIMER_FIRST_CHECK, 60_000, None);
        SetTimer(Some(main), TIMER_UPDATE, UPDATE_EVERY_MS, None);
        SetTimer(Some(main), TIMER_FULLSCREEN, 1000, None);
        if RegisterHotKey(Some(main), HOTKEY_HIDE, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'G' as u32).is_err() {
            log("Ctrl+Alt+G ya lo usa otra app: el atajo para ocultar gadgets no está disponible");
        }
        APP.with(|s| *s.borrow_mut() = Some(a));
        app(reload);
        if first_run {
            app(manager::open); // show people where everything is
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        app(|a| tray(a, NIM_DELETE));
        // drop the state here: left to the thread-local destructor, exit took ~7 s
        drop(APP.with(|s| s.borrow_mut().take()));
    }
}

fn tray(a: &App, op: NOTIFY_ICON_MESSAGE) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: a.main,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: a.icon,
        ..Default::default()
    };
    for (d, s) in nid.szTip.iter_mut().zip("DeskGadgets".encode_utf16()) {
        *d = s;
    }
    let _ = unsafe { Shell_NotifyIconW(op, &nid) };
}

fn settings_of(a: &App, m: &package::Manifest) -> Value {
    m.settings_values(&a.cfg.gadgets.get(&m.id).map(|g| g.settings.clone()).unwrap_or_default())
}

/// Saves one of a gadget's options (from the gadget center) and hands the new values to the gadget.
fn set_setting(a: &mut App, id: &str, key: &str, v: Value) {
    let Some(m) = a.installed.iter().find(|i| i.manifest.id == id).map(|i| i.manifest.clone()) else { return };
    let Some(st) = m.settings.iter().find(|s| s.key == key) else { return };
    let mut v = st.value(Some(&v)); // only valid values are kept
    if st.kind == "secret" {
        // never written in clear: if Windows cannot encrypt it, it is not saved
        v = v.as_str().filter(|s| !s.is_empty()).and_then(package::protect).unwrap_or_default().into();
    }
    a.cfg.g(id).settings.insert(key.into(), v);
    a.cfg.save();
    let _ = a.tx.send(engine::Cmd::Settings(id.into(), settings_of(a, &m)));
}

/// Syncs gadget windows with installed + enabled packages and (re)loads them in the engine.
fn reload(a: &mut App) {
    a.installed = package::list(&gadgets_dir());
    let enabled: Vec<&Installed> = a.installed.iter()
        .filter(|i| a.cfg.gadgets.get(&i.manifest.id).is_none_or(|g| g.enabled))
        .collect();
    a.wins.retain(|w| {
        let keep = enabled.iter().any(|i| i.manifest.id == w.id);
        if !keep {
            let _ = unsafe { DestroyWindow(w.hwnd) };
        }
        keep
    });
    for i in &enabled {
        let m = &i.manifest;
        if let Some(w) = a.wins.iter_mut().find(|w| w.id == m.id) {
            w.width = m.width;
            continue;
        }
        let topmost = a.cfg.gadgets.get(&m.id).is_none_or(|g| g.topmost);
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | if topmost { WS_EX_TOPMOST } else { Default::default() };
        let Ok(hwnd) = (unsafe {
            CreateWindowExW(ex, w!("DeskGadget"), &HSTRING::from(&m.name), WS_POPUP | WS_THICKFRAME, 0, 0, 1, 1, None, None, None, None)
        }) else { continue };
        a.wins.push(Win { hwnd, id: m.id.clone(), width: m.width, ui: Value::Null, placed: false, covered: false, surf: Default::default() });
    }
    let load = enabled.iter().map(|i| (i.path.clone(), settings_of(a, &i.manifest))).collect();
    let _ = a.tx.send(engine::Cmd::Load(load));
    apply_flags(a);
}

// Per-window flags in GWLP_USERDATA, readable without borrowing the app state
// (needed in WM_NCHITTEST / WM_WINDOWPOSCHANGING, which can arrive re-entrantly).
const FLAG_BOTTOM: isize = 1;
const FLAG_LOCKED: isize = 2;

fn apply_flags(a: &App) {
    for w in &a.wins {
        let g = a.cfg.gadgets.get(&w.id).cloned().unwrap_or_default();
        let f = if g.topmost { 0 } else { FLAG_BOTTOM } | if a.cfg.locked(&w.id) { FLAG_LOCKED } else { 0 };
        unsafe { SetWindowLongPtrW(w.hwnd, GWLP_USERDATA, f) };
    }
}

fn scale_of(h: HWND) -> f32 { unsafe { GetDpiForWindow(h) }.max(96) as f32 / 96.0 }

/// Edges the dragged/resized gadget can dock to: other gadgets and the work area, at `gap`.
struct Snap { others: Vec<RECT>, work: RECT, gap: i32, th: i32 }

fn snap_info(a: &App, h: HWND, r: &RECT) -> Option<Snap> {
    if !a.cfg.snap || unsafe { GetKeyState(VK_MENU.0 as i32) } < 0 {
        return None; // Alt held: move freely
    }
    let s = scale_of(h);
    let work = mon_info(unsafe { MonitorFromRect(r, MONITOR_DEFAULTTONEAREST) })?.work;
    let others = a.wins.iter()
        .filter(|w| w.hwnd != h && w.placed && unsafe { IsWindowVisible(w.hwnd) }.as_bool())
        .map(|w| rect(w.hwnd)).collect();
    Some(Snap { others, work, gap: (a.cfg.gap as f32 * s).round() as i32, th: (16.0 * s) as i32 })
}

fn nearest(v: i32, cands: &[i32], th: i32) -> Option<i32> {
    cands.iter().copied().filter(|c| (c - v).abs() <= th).min_by_key(|c| (c - v).abs())
}

fn overlaps(a0: i32, a1: i32, b0: i32, b1: i32, th: i32) -> bool { a0 < b1 + th && a1 > b0 - th }

/// WM_MOVING: dock next to other gadgets (at `gap`), align with their edges, keep `gap` from screen edges.
fn snap_move(a: &App, h: HWND, r: &mut RECT) {
    if let Some(s) = snap_info(a, h, r) {
        snap_rect(r, &s);
    }
}

fn snap_rect(r: &mut RECT, s: &Snap) {
    let (w, ht) = (r.right - r.left, r.bottom - r.top);
    let mut xs = vec![s.work.left + s.gap, s.work.right - s.gap - w];
    let mut ys = vec![s.work.top + s.gap, s.work.bottom - s.gap - ht];
    for o in &s.others {
        if overlaps(r.top, r.bottom, o.top, o.bottom, s.th) {
            xs.extend([o.right + s.gap, o.left - s.gap - w]);
        }
        if overlaps(r.left, r.right, o.left, o.right, s.th) {
            ys.extend([o.bottom + s.gap, o.top - s.gap - ht]);
        }
        xs.extend([o.left, o.right - w]);
        ys.extend([o.top, o.bottom - ht]);
    }
    if let Some(x) = nearest(r.left, &xs, s.th) {
        (r.left, r.right) = (x, x + w);
    }
    if let Some(y) = nearest(r.top, &ys, s.th) {
        (r.top, r.bottom) = (y, y + ht);
    }
}

/// WM_SIZING: snap the moving edges, store the new size and redraw at it.
fn on_sizing(a: &mut App, h: HWND, edge: u32, r: &mut RECT) {
    let Some(i) = a.wins.iter().position(|w| w.hwnd == h) else { return };
    let (left, right, bottom) = (matches!(edge, WMSZ_LEFT | WMSZ_BOTTOMLEFT), matches!(edge, WMSZ_RIGHT | WMSZ_BOTTOMRIGHT), matches!(edge, WMSZ_BOTTOM | WMSZ_BOTTOMLEFT | WMSZ_BOTTOMRIGHT));
    if let Some(s) = snap_info(a, h, r) {
        let r0 = *r; // compare against the rect before snapping
        let near_v = |o: &RECT| overlaps(r0.top, r0.bottom, o.top, o.bottom, s.th);
        let near_h = |o: &RECT| overlaps(r0.left, r0.right, o.left, o.right, s.th);
        if left {
            let mut c = vec![s.work.left + s.gap];
            s.others.iter().for_each(|o| { c.push(o.left); if near_v(o) { c.push(o.right + s.gap) } });
            if let Some(v) = nearest(r.left, &c, s.th) { r.left = v }
        }
        if right {
            let mut c = vec![s.work.right - s.gap];
            s.others.iter().for_each(|o| { c.push(o.right); if near_v(o) { c.push(o.left - s.gap) } });
            if let Some(v) = nearest(r.right, &c, s.th) { r.right = v }
        }
        if bottom {
            let mut c = vec![s.work.bottom - s.gap];
            s.others.iter().for_each(|o| { c.push(o.bottom); if near_h(o) { c.push(o.top - s.gap) } });
            if let Some(v) = nearest(r.bottom, &c, s.th) { r.bottom = v }
        }
    }
    let sc = scale_of(h);
    let id = a.wins[i].id.clone();
    let g = a.cfg.g(&id);
    if left || right {
        g.width = Some(((r.right - r.left) as f32 / sc).clamp(MIN_WIDTH, MAX_WIDTH));
    }
    if bottom {
        g.height = Some((r.bottom - r.top) as f32 / sc);
    }
    let pw = (g.width.unwrap_or(a.wins[i].width) * sc).ceil() as i32;
    if left {
        r.left = r.right - pw;
    } else {
        r.right = r.left + pw;
    }
    a.wins[i].surf.move_to = Some(POINT { x: r.left, y: r.top });
    render_win(a, i);
    r.bottom = r.top + a.wins[i].surf.size().1; // content may need more height than asked
}

/// Stacks auto-placed (no saved position), unlocked gadgets in a column per monitor, keeping their order.
fn restack(a: &mut App) {
    let mut idx: Vec<usize> = (0..a.wins.len())
        .filter(|&i| a.wins[i].placed && !a.cfg.locked(&a.wins[i].id) && a.cfg.gadgets.get(&a.wins[i].id).is_none_or(|g| g.y.is_none()))
        .collect();
    idx.sort_by_key(|&i| rect(a.wins[i].hwnd).top);
    for &i in &idx {
        a.wins[i].placed = false;
    }
    for &i in &idx {
        place(a, i);
        a.wins[i].placed = true;
    }
}

/// "Organizar": forget saved positions of unlocked gadgets (they stay on their monitor) and stack them.
fn arrange(a: &mut App) {
    for i in 0..a.wins.len() {
        let id = a.wins[i].id.clone();
        if a.cfg.locked(&id) || !a.wins[i].placed {
            continue;
        }
        let mon = mon_info(unsafe { MonitorFromWindow(a.wins[i].hwnd, MONITOR_DEFAULTTONEAREST) }).map(|m| m.id);
        let g = a.cfg.g(&id);
        (g.monitor, g.x, g.y) = (mon, None, None);
    }
    a.cfg.save();
    restack(a);
}

fn render_win(a: &mut App, i: usize) {
    let w = &mut a.wins[i];
    if w.ui.is_null() {
        return;
    }
    let g = a.cfg.gadgets.get(&w.id);
    let width = g.and_then(|g| g.width).unwrap_or(w.width);
    w.surf.min_h = g.and_then(|g| g.height).unwrap_or(0.0);
    let scale = scale_of(w.hwnd);
    if let Err(e) = a.r.render(&mut w.surf, w.hwnd, &w.ui, width, scale) {
        log(&format!("render '{}': {e}", w.id));
        let _ = a.r.render(&mut w.surf, w.hwnd, &engine::error_ui(&e.message()), width, scale);
    }
}

fn on_engine(a: &mut App) {
    let outs: Vec<engine::Output> = std::mem::take(&mut *a.outbox.lock().unwrap());
    for o in outs {
        let Some(i) = a.wins.iter().position(|w| w.id == o.id) else { continue };
        a.wins[i].ui = o.ui;
        if a.hidden && a.wins[i].placed {
            continue; // re-rendered when shown again
        }
        let before = a.wins[i].surf.size().1;
        render_win(a, i);
        if a.wins[i].placed && before != a.wins[i].surf.size().1 {
            restack(a); // auto-placed gadgets below move with it
        }
        if !a.wins[i].placed {
            place(a, i);
            a.wins[i].placed = true;
            if !a.hidden {
                unsafe { let _ = ShowWindow(a.wins[i].hwnd, SW_SHOWNOACTIVATE); }
            }
        }
    }
}

struct Mon {
    name: String,
    /// Stable across reboots, unlike `name` (\\.\DISPLAYn is renumbered after sleep or reconnects).
    id: String,
    rc: RECT,
    work: RECT,
    primary: bool,
}

fn monitors() -> Vec<Mon> {
    unsafe extern "system" fn cb(h: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> windows::core::BOOL {
        let v = unsafe { &mut *(l.0 as *mut Vec<Mon>) };
        if let Some(m) = mon_info(h) {
            v.push(m);
        }
        true.into()
    }
    let mut v: Vec<Mon> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize)) };
    v
}

fn mon_info(h: HMONITOR) -> Option<Mon> {
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    unsafe { GetMonitorInfoW(h, &mut mi as *mut _ as *mut MONITORINFO) }.as_bool().then(|| {
        let n = mi.szDevice.iter().position(|c| *c == 0).unwrap_or(mi.szDevice.len());
        let name = String::from_utf16_lossy(&mi.szDevice[..n]);
        Mon {
            id: monitor_id(&mi.szDevice).unwrap_or_else(|| name.clone()),
            name,
            rc: mi.monitorInfo.rcMonitor,
            work: mi.monitorInfo.rcWork,
            primary: mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        }
    })
}

/// Device interface path of the monitor, e.g. `\\?\DISPLAY#XMI27B2#5&...&UID4353#{...}`.
fn monitor_id(device: &[u16]) -> Option<String> {
    let mut dd = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    unsafe { EnumDisplayDevicesW(PCWSTR(device.as_ptr()), 0, &mut dd, EDD_GET_DEVICE_INTERFACE_NAME) }.as_bool().then_some(())?;
    let n = dd.DeviceID.iter().position(|c| *c == 0).unwrap_or(dd.DeviceID.len());
    (n > 0).then(|| String::from_utf16_lossy(&dd.DeviceID[..n]))
}

impl Mon {
    /// Saved monitors are ids; configs from before 0.6.3 hold the device name.
    fn is(&self, saved: &str) -> bool { self.id == saved || self.name == saved }
}

fn rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(h, &mut r) };
    r
}

/// Puts a gadget at its saved spot (relative to its monitor) or stacks it top-right.
fn place(a: &mut App, i: usize) {
    let mons = monitors();
    let id = a.wins[i].id.clone();
    let gc = a.cfg.g(&id).clone();
    let saved = |s: &Option<String>| mons.iter().find(|m| s.as_ref().is_some_and(|s| m.is(s)));
    // a new gadget, or one saved on a monitor that is gone, goes where most of the others are
    let usual = || {
        let mut on: Vec<&Mon> = a.cfg.gadgets.iter().filter(|(k, _)| **k != id).filter_map(|(_, g)| saved(&g.monitor)).collect();
        on.sort_by_key(|m| std::cmp::Reverse(m.primary)); // ties: the primary
        on.iter().rev().max_by_key(|m| on.iter().filter(|o| o.id == m.id).count()).copied() // rev: max_by_key keeps the last
    };
    let Some(m) = saved(&gc.monitor).or_else(usual).or(mons.iter().find(|m| m.primary)).or(mons.first()) else { return };
    let r = rect(a.wins[i].hwnd);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let gap = (a.cfg.gap as f32 * scale_of(a.wins[i].hwnd)).round() as i32;
    let x = gc.x.map(|x| m.rc.left + x).unwrap_or(m.work.right - w - gap);
    let y = gc.y.map(|y| m.rc.top + y).unwrap_or_else(|| {
        // below the other auto-placed gadgets on this monitor
        let bottom = a.wins.iter().enumerate()
            .filter(|(j, o)| *j != i && o.placed && a.cfg.gadgets.get(&o.id).is_none_or(|g| g.y.is_none() && g.monitor.as_ref().is_none_or(|n| m.is(n))))
            .map(|(_, o)| rect(o.hwnd).bottom)
            .max();
        bottom.map(|b| b + gap).unwrap_or(m.work.top + gap)
    });
    let x = x.clamp(m.work.left, (m.work.right - w).max(m.work.left));
    let y = y.clamp(m.work.top, (m.work.bottom - h).max(m.work.top));
    let _ = unsafe { SetWindowPos(a.wins[i].hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
}

fn save_pos(a: &mut App, hwnd: HWND) {
    let Some(w) = a.wins.iter().find(|w| w.hwnd == hwnd) else { return };
    let Some(m) = mon_info(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }) else { return };
    let r = rect(hwnd);
    let id = w.id.clone();
    let g = a.cfg.g(&id);
    g.monitor = Some(m.id);
    g.x = Some(r.left - m.rc.left);
    g.y = Some(r.top - m.rc.top);
    a.cfg.save();
}

fn set_topmost(hwnd: HWND, on: bool) {
    unsafe {
        let _ = SetWindowPos(hwnd, Some(if on { HWND_TOPMOST } else { HWND_BOTTOM }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// The monitor where the foreground window covers the whole screen (a game, a full-screen video),
/// not counting the desktop, the taskbar or our own windows.
fn fullscreen_monitor() -> Option<HMONITOR> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        let mut class = [0u16; 32];
        let n = GetClassNameW(fg, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if pid == GetCurrentProcessId() || matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return None;
        }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONULL);
        let m = mon_info(mon)?.rc;
        let r = rect(fg);
        (r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom).then_some(mon)
    }
}

/// Hides the gadgets of the monitor with a full-screen app, and shows them again once it is gone.
fn check_fullscreen(a: &mut App) {
    let mon = if a.cfg.hide_fullscreen { fullscreen_monitor() } else { None };
    for i in 0..a.wins.len() {
        let w = &a.wins[i];
        let covered = w.placed && mon.is_some_and(|m| unsafe { MonitorFromWindow(w.hwnd, MONITOR_DEFAULTTONEAREST) } == m);
        if covered == w.covered {
            continue;
        }
        a.wins[i].covered = covered;
        if a.hidden {
            continue; // the user hid them all: stays hidden either way
        }
        if !covered {
            render_win(a, i);
        }
        unsafe { let _ = ShowWindow(a.wins[i].hwnd, if covered { SW_HIDE } else { SW_SHOWNOACTIVATE }); }
    }
}

fn set_hidden(a: &mut App, hidden: bool) {
    a.hidden = hidden;
    let _ = a.tx.send(engine::Cmd::Pause(hidden));
    for i in 0..a.wins.len() {
        if !a.wins[i].placed {
            continue;
        }
        if !hidden {
            if a.wins[i].covered {
                continue; // shown again when the full-screen app goes away
            }
            render_win(a, i);
        }
        unsafe { let _ = ShowWindow(a.wins[i].hwnd, if hidden { SW_HIDE } else { SW_SHOWNOACTIVATE }); }
    }
    if !hidden {
        let _ = a.tx.send(engine::Cmd::RefreshAll);
    }
}

// ---------- menus ----------

fn add(menu: HMENU, id: u32, text: &str, checked: bool, enabled: bool) {
    let mut f = MF_STRING;
    if checked { f |= MF_CHECKED; }
    if !enabled { f |= MF_GRAYED; }
    let _ = unsafe { AppendMenuW(menu, f, id as usize, &HSTRING::from(text)) };
}
fn sub(menu: HMENU, text: &str, s: HMENU) {
    let _ = unsafe { AppendMenuW(menu, MF_POPUP, s.0 as usize, &HSTRING::from(text)) };
}
fn sep(menu: HMENU) {
    let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) };
}

fn build_menu(a: &mut App, target: Option<HWND>) -> HMENU {
    unsafe {
        let m = CreatePopupMenu().unwrap_or_default();
        add(m, CMD_OPEN_MANAGER, "Abrir DeskGadgets", false, true);
        let _ = SetMenuDefaultItem(m, CMD_OPEN_MANAGER, 0);
        sep(m);
        if let Some(w) = target.and_then(|h| a.wins.iter().find(|w| w.hwnd == h)) {
            let id = w.id.clone();
            let name = a.installed.iter().find(|i| i.manifest.id == id).map(|i| i.manifest.name.clone()).unwrap_or(id.clone());
            add(m, 0, &name, false, false);
            let gc = a.cfg.g(&id).clone();
            add(m, CMD_TOPMOST, "Siempre encima", gc.topmost, true);
            add(m, CMD_LOCK, "Bloquear posición y tamaño", a.cfg.locked(&id), !a.cfg.lock_all);
            add(m, CMD_RESET, "Restablecer posición y tamaño", false, true);
            let mons = CreatePopupMenu().unwrap_or_default();
            let current = mon_info(MonitorFromWindow(w.hwnd, MONITOR_DEFAULTTONEAREST)).map(|m| m.name);
            for (k, mo) in monitors().iter().enumerate() {
                let label = format!("Monitor {} — {}×{}{}", k + 1, mo.rc.right - mo.rc.left, mo.rc.bottom - mo.rc.top, if mo.primary { " (principal)" } else { "" });
                add(mons, CMD_MONITOR + k as u32, &label, current.as_ref() == Some(&mo.name), true);
            }
            sub(m, "Mostrar en", mons);
            add(m, CMD_HIDE_GADGET, "Quitar del escritorio", false, true);
            sep(m);
        }
        let list = CreatePopupMenu().unwrap_or_default();
        let uninstall = CreatePopupMenu().unwrap_or_default();
        for (k, i) in a.installed.iter().enumerate() {
            let on = a.cfg.gadgets.get(&i.manifest.id).is_none_or(|g| g.enabled);
            add(list, CMD_TOGGLE + k as u32, &format!("{}  ·  v{}", i.manifest.name, i.manifest.version), on, true);
            add(uninstall, CMD_UNINSTALL + k as u32, &i.manifest.name, false, true);
        }
        if a.installed.is_empty() {
            add(list, 0, "(ninguno instalado)", false, false);
        }
        sub(m, "Gadgets", list);
        add(m, CMD_LOCK_ALL, "Bloquear todos los gadgets", a.cfg.lock_all, true);
        add(m, CMD_ARRANGE, "Organizar gadgets", false, !a.cfg.lock_all);

        let gal = CreatePopupMenu().unwrap_or_default();
        match &a.gallery {
            Gallery::NotLoaded => add(gal, CMD_GALLERY_LOAD, "Cargar galería…", false, true),
            Gallery::Loading => add(gal, 0, "Cargando…", false, false),
            Gallery::Failed(e) => {
                add(gal, 0, e, false, false);
                add(gal, CMD_GALLERY_LOAD, "Reintentar", false, true);
            }
            Gallery::Ready(entries) => {
                for (k, e) in entries.iter().enumerate() {
                    let inst = a.installed.iter().find(|i| i.manifest.id == e.id).map(|i| i.manifest.version.clone());
                    let label = match inst {
                        Some(v) if v == e.version => format!("{} — {}  (instalado)", e.name, e.author),
                        _ if let Some(v) = package::needs_app(&e.min_app) => format!("{} — {}  (necesita DeskGadgets {v})", e.name, e.author),
                        Some(v) => format!("{} — {}  (actualizar v{v} → v{})", e.name, e.author, e.version),
                        None => format!("{} — {}  v{}", e.name, e.author, e.version),
                    };
                    add(gal, CMD_GALLERY + k as u32, &label, false, package::needs_app(&e.min_app).is_none());
                }
                if entries.is_empty() {
                    add(gal, 0, "(galería vacía)", false, false);
                }
                sep(gal);
                add(gal, CMD_GALLERY_LOAD, "Actualizar galería", false, true);
            }
        }
        sub(m, "Galería en línea", gal);
        add(m, CMD_INSTALL_FILE, "Instalar desde archivo…", false, true);
        sub(m, "Desinstalar", uninstall);
        add(m, CMD_OPEN_FOLDER, "Abrir carpeta de gadgets", false, true);
        sep(m);
        add(m, CMD_REFRESH, "Actualizar ahora", false, true);
        match &a.update {
            Update::Ready(v, _) => add(m, CMD_UPDATE_INSTALL, &format!("Instalar DeskGadgets {v}"), false, true),
            Update::Checking | Update::Downloading(_) => add(m, 0, "Buscando actualizaciones…", false, false),
            _ => add(m, CMD_UPDATE_CHECK, "Buscar actualizaciones", false, true),
        }
        add(m, CMD_SHOW_ALL, if a.hidden { "Mostrar gadgets\tCtrl+Alt+G" } else { "Ocultar gadgets\tCtrl+Alt+G" }, false, true);
        add(m, CMD_AUTOSTART, "Iniciar con Windows", autostart(), true);
        sep(m);
        add(m, CMD_EXIT, "Salir", false, true);
        m
    }
}

/// Shows the menu (outside any state borrow: TrackPopupMenu runs a modal loop) and runs the command.
fn show_menu(target: Option<HWND>) {
    let Some((menu, main)) = app(|a| (build_menu(a, target), a.main)) else { return };
    let cmd = unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(main);
        let c = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, p.x, p.y, Some(0), main, None).0 as u32;
        let _ = PostMessageW(Some(main), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        c
    };
    if cmd != 0 {
        command(cmd, target);
    }
}

fn command(cmd: u32, target: Option<HWND>) {
    let id_of = |h: HWND| app(|a| a.wins.iter().find(|w| w.hwnd == h).map(|w| w.id.clone())).flatten();
    match cmd {
        CMD_TOPMOST => if let Some(h) = target {
            if let Some(id) = id_of(h) {
                let on = app(|a| { let g = a.cfg.g(&id); g.topmost = !g.topmost; let on = g.topmost; a.cfg.save(); apply_flags(a); on });
                if let Some(on) = on { set_topmost(h, on) }
            }
        },
        CMD_HIDE_GADGET => if let Some(id) = target.and_then(id_of) {
            app(|a| { a.cfg.g(&id).enabled = false; a.cfg.save(); reload(a) });
        },
        c if (CMD_MONITOR..CMD_MONITOR + 100).contains(&c) => if let Some(h) = target {
            let name = monitors().into_iter().nth((c - CMD_MONITOR) as usize).map(|m| m.id);
            app(|a| {
                let Some(i) = a.wins.iter().position(|w| w.hwnd == h) else { return };
                let id = a.wins[i].id.clone();
                let g = a.cfg.g(&id);
                (g.monitor, g.x, g.y) = (name, None, None);
                a.cfg.save();
                place(a, i);
            });
        },
        c if (CMD_TOGGLE..CMD_TOGGLE + 1000).contains(&c) => {
            app(|a| {
                let Some(i) = a.installed.get((c - CMD_TOGGLE) as usize) else { return };
                let id = i.manifest.id.clone();
                let g = a.cfg.g(&id);
                g.enabled = !g.enabled;
                a.cfg.save();
                reload(a);
            });
        }
        c if (CMD_UNINSTALL..CMD_UNINSTALL + 1000).contains(&c) => {
            let Some((name, path, id)) = app(|a| a.installed.get((c - CMD_UNINSTALL) as usize).map(|i| (i.manifest.name.clone(), i.path.clone(), i.manifest.id.clone()))).flatten() else { return };
            if ask(&format!("¿Desinstalar el gadget «{name}»?"), "Desinstalar") {
                let _ = std::fs::remove_file(path);
                let _ = std::fs::remove_file(storage_dir().join(format!("{id}.json")));
                app(|a| { a.cfg.gadgets.remove(&id); a.cfg.save(); reload(a) });
            }
        }
        c if (CMD_GALLERY..CMD_GALLERY + 1000).contains(&c) => {
            let entry = app(|a| match &a.gallery { Gallery::Ready(e) => e.get((c - CMD_GALLERY) as usize).cloned(), _ => None }).flatten();
            if let Some(e) = entry {
                spawn_job(move || { let r = package::fetch(&e); Job::Fetched(e, r) });
            }
        }
        CMD_UPDATE_CHECK => check_updates(),
        CMD_UPDATE_INSTALL => install_update(),
        CMD_UPDATE_AUTO => { app(|a| { a.cfg.auto_update = !a.cfg.auto_update; a.cfg.save() }); }
        CMD_FULLSCREEN => { app(|a| { a.cfg.hide_fullscreen = !a.cfg.hide_fullscreen; a.cfg.save(); check_fullscreen(a) }); }
        CMD_GALLERY_LOAD => {
            let url = app(|a| { a.gallery = Gallery::Loading; a.cfg.registry() });
            if let Some(url) = url {
                spawn_job(move || Job::Gallery(false, package::gallery(&url)));
            }
        }
        CMD_INSTALL_FILE => if let Some(p) = open_file() {
            match std::fs::read(&p) {
                Ok(b) => install_flow(&b),
                Err(e) => msg(&format!("No se pudo leer el archivo: {e}")),
            }
        },
        CMD_OPEN_FOLDER => unsafe {
            let _ = std::fs::create_dir_all(gadgets_dir());
            ShellExecuteW(None, w!("open"), &HSTRING::from(gadgets_dir().as_os_str()), None, None, SW_SHOWNORMAL);
        },
        CMD_REFRESH => { app(|a| { let _ = a.tx.send(engine::Cmd::RefreshAll); }); }
        CMD_SHOW_ALL => { app(|a| { let h = !a.hidden; set_hidden(a, h) }); }
        CMD_AUTOSTART => set_autostart(!autostart()),
        CMD_EXIT => unsafe { PostQuitMessage(0) },
        CMD_OPEN_MANAGER => { app(manager::open); }
        CMD_GUIDE => unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(format!("{}/blob/main/docs/crear-gadgets.md", manager::repo_url())), None, None, SW_SHOWNORMAL); },
        CMD_ABOUT => unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(manager::repo_url()), None, None, SW_SHOWNORMAL); },
        CMD_RESET => if let Some(h) = target {
            app(|a| {
                let Some(i) = a.wins.iter().position(|w| w.hwnd == h) else { return };
                let id = a.wins[i].id.clone();
                let g = a.cfg.g(&id);
                (g.x, g.y, g.width, g.height) = (None, None, None, None);
                a.cfg.save();
                render_win(a, i);
                restack(a);
            });
        },
        CMD_LOCK => if let Some(id) = target.and_then(id_of) {
            app(|a| { let g = a.cfg.g(&id); g.locked = !g.locked; a.cfg.save(); apply_flags(a) });
        },
        CMD_LOCK_ALL => { app(|a| { a.cfg.lock_all = !a.cfg.lock_all; a.cfg.save(); apply_flags(a) }); }
        CMD_SNAP => { app(|a| { a.cfg.snap = !a.cfg.snap; a.cfg.save() }); }
        CMD_ARRANGE => { app(arrange); }
        c if (CMD_GAP..CMD_GAP + 100).contains(&c) => { app(|a| { a.cfg.gap = (c - CMD_GAP) as i32; a.cfg.save(); restack(a) }); }
        _ => {}
    }
}

/// Asks the user to approve a package (name, author, permissions) before installing it.
fn install_flow(wasm: &[u8]) {
    let m: Manifest = match package::manifest(wasm) {
        Ok(m) => m,
        Err(e) => return msg(&format!("No se puede instalar: {e}")),
    };
    let perms: Vec<String> = m.permissions.iter()
        .map(|p| format!("  •  {}", caps::describe(p).unwrap_or(p.clone())))
        .collect();
    let perms = if perms.is_empty() { "  •  Ninguno".to_string() } else { perms.join("\n") };
    let author = if m.author.is_empty() { "autor desconocido".into() } else { m.author.clone() };
    let text = format!("¿Instalar «{}» v{} de {author}?\n\n{}\n\nPermisos que pide:\n{perms}\n\nInstala solo gadgets de fuentes en las que confíes.", m.name, m.version, m.description);
    if !ask(&text, "Instalar gadget") {
        return;
    }
    match package::install(&gadgets_dir(), wasm) {
        Ok(m) => { app(|a| { a.cfg.g(&m.id).enabled = true; a.cfg.save(); reload(a) }); }
        Err(e) => msg(&format!("No se pudo instalar: {e}")),
    }
}

fn on_jobs() {
    let jobs: Vec<Job> = std::mem::take(&mut *JOBS.lock().unwrap());
    for j in jobs {
        match j {
            Job::Gallery(background, r) => { app(|a| {
                if let (true, Ok(entries)) = (background, &r) {
                    notify_gadget_updates(a, entries);
                }
                // a failed background check keeps the gallery the user may be looking at
                if !(background && r.is_err()) {
                    a.gallery = match r { Ok(e) => Gallery::Ready(e), Err(e) => Gallery::Failed(e) };
                }
                manager::refresh(a)
            }); }
            Job::UpdateChecked(Ok(Some(rel))) => {
                let v = rel.version.clone();
                app(|a| { a.update = Update::Downloading(v.clone()); manager::refresh(a) });
                spawn_job(move || { let r = update::download(&rel); Job::UpdateDownloaded(v, r) });
            }
            Job::UpdateChecked(r) => { app(|a| {
                a.update = match r { Ok(_) => Update::UpToDate, Err(e) => Update::Failed(e) };
                manager::refresh(a)
            }); }
            Job::UpdateDownloaded(v, Ok(path)) => { app(|a| {
                a.update = Update::Ready(v.clone(), path);
                notify(a, Notice::AppUpdate, &format!("DeskGadgets {v} está lista"), "Se descargó una versión nueva. Haz clic aquí para instalarla.");
                manager::refresh(a)
            }); }
            Job::UpdateDownloaded(_, Err(e)) => { app(|a| { a.update = Update::Failed(e); manager::refresh(a) }); }
            Job::Fetched(_, Ok(bytes)) => install_flow(&bytes),
            Job::Fetched(e, Err(err)) => msg(&format!("No se pudo descargar «{}»: {err}", e.name)),
        }
    }
}

/// Starts the update check (app release + gadget gallery) unless one is under way or ready.
fn check_updates() {
    let url = app(|a| {
        if matches!(a.update, Update::Checking | Update::Downloading(_) | Update::Ready(..)) {
            return None;
        }
        a.update = Update::Checking;
        manager::refresh(a);
        Some(a.cfg.registry())
    }).flatten();
    if let Some(url) = url {
        spawn_job(|| Job::UpdateChecked(update::check()));
        spawn_job(move || Job::Gallery(true, package::gallery(&url)));
    }
}

fn notify_gadget_updates(a: &mut App, entries: &[Entry]) {
    let fresh: Vec<&Entry> = entries.iter()
        .filter(|e| a.installed.iter().any(|i| i.manifest.id == e.id && update::newer(&e.version, &i.manifest.version)))
        .filter(|e| !a.notified.contains(&format!("{}@{}", e.id, e.version)))
        .filter(|e| package::needs_app(&e.min_app).is_none()) // offered after the app update
        .collect();
    a.notified.extend(fresh.iter().map(|e| format!("{}@{}", e.id, e.version)));
    let names: Vec<String> = fresh.iter().map(|e| format!("{} {}", e.name, e.version)).collect();
    if !names.is_empty() {
        let title = if names.len() == 1 { "Hay una actualización de gadget".to_string() } else { format!("Hay {} actualizaciones de gadgets", names.len()) };
        notify(a, Notice::GadgetUpdates, &title, &format!("{}. Haz clic aquí para actualizar.", names.join(", ")));
    }
}

/// Windows notification: a toast (its click posts WM_TOAST_CLICK), or the tray balloon
/// (click arrives as NIN_BALLOONUSERCLICK) where toasts are not available.
fn notify(a: &mut App, kind: Notice, title: &str, text: &str) {
    a.notice = Some(kind);
    match toast::show(title, text, "", || post_main(WM_TOAST_CLICK)) {
        Ok(t) => { a.toast = Some(t); return; }
        Err(e) => log(&format!("toast no disponible ({}), uso la bandeja", e.message())),
    }
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: a.main,
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_USER | NIIF_LARGE_ICON,
        hBalloonIcon: a.icon,
        ..Default::default()
    };
    for (d, s) in nid.szInfoTitle.iter_mut().zip(title.encode_utf16().take(63)) {
        *d = s;
    }
    for (d, s) in nid.szInfo.iter_mut().zip(text.encode_utf16().take(255)) {
        *d = s;
    }
    if !unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) }.as_bool() {
        log(&format!("notificación no mostrada: {title}"));
    }
}

fn on_notice_click() {
    match app(|a| a.notice.take()).flatten() {
        Some(Notice::AppUpdate) => install_update(),
        Some(Notice::GadgetUpdates) => { app(manager::open); manager::act("tab:gallery"); }
        None => {}
    }
}

fn install_update() {
    let Some(Some((v, path))) = app(|a| match &a.update { Update::Ready(v, p) => Some((v.clone(), p.clone())), _ => None }) else { return };
    if ask(&format!("¿Instalar DeskGadgets {v} ahora?\n\nDeskGadgets se cerrará y volverá a abrirse al terminar. Tus gadgets y ajustes se conservan."), "Actualizar DeskGadgets")
        && !update::install(&path)
    {
        msg("No se pudo abrir el instalador.");
    }
}

fn main_hwnd() -> HWND { HWND(MAIN.load(Ordering::Relaxed) as _) }

fn ask(text: &str, title: &str) -> bool {
    unsafe { MessageBoxW(Some(main_hwnd()), &HSTRING::from(text), &HSTRING::from(title), MB_YESNO | MB_ICONQUESTION) == IDYES }
}
fn msg(text: &str) {
    unsafe { MessageBoxW(Some(main_hwnd()), &HSTRING::from(text), w!("DeskGadgets"), MB_OK | MB_ICONWARNING) };
}

fn open_file() -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let filter: Vec<u16> = "Gadgets (*.wasm)\0*.wasm\0\0".encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: main_hwnd(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    unsafe { GetOpenFileNameW(&mut ofn) }.as_bool().then(|| {
        let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
        PathBuf::from(String::from_utf16_lossy(&buf[..n]))
    })
}

fn autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, w!("DeskGadgets"), RRF_RT_REG_SZ, None, None, None) }.is_ok()
}

fn set_autostart(on: bool) {
    unsafe {
        if on {
            let exe = format!("\"{}\"\0", std::env::current_exe().unwrap_or_default().display());
            let v: Vec<u16> = exe.encode_utf16().collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("DeskGadgets"), REG_SZ.0, Some(v.as_ptr() as _), (v.len() * 2) as u32);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("DeskGadgets"));
        }
    }
}

// ---------- window procedures ----------

fn lo_hi(l: LPARAM) -> (i32, i32) {
    ((l.0 & 0xFFFF) as i16 as i32, ((l.0 >> 16) & 0xFFFF) as i16 as i32)
}

fn mgr_hit(x: i32, y: i32) -> Option<String> {
    app(|a| a.mgr.as_ref().and_then(|m| m.surf.hit(x, y))).flatten()
}

fn mgr_hover(h: Option<String>) {
    app(|a| {
        let changed = a.mgr.as_mut().is_some_and(|m| if m.surf.hover != h { m.surf.hover = h; true } else { false });
        if changed {
            manager::refresh(a);
        }
    });
}

unsafe extern "system" fn manager_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_NCHITTEST => {
                let (sx, sy) = lo_hi(lp);
                let r = rect(h);
                // clickable elements are client area; everything else drags the window
                LRESULT(if mgr_hit(sx - r.left, sy - r.top).is_some() { HTCLIENT } else { HTCAPTION } as isize)
            }
            WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => {
                SetCursor(LoadCursorW(None, IDC_HAND).ok());
                LRESULT(1)
            }
            WM_MOUSEMOVE => {
                let (x, y) = lo_hi(lp);
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                mgr_hover(mgr_hit(x, y));
                LRESULT(0)
            }
            WM_MOUSELEAVE | WM_NCMOUSEMOVE => {
                mgr_hover(None);
                DefWindowProcW(h, m, wp, lp)
            }
            WM_LBUTTONUP => {
                let (x, y) = lo_hi(lp);
                if let Some(action) = mgr_hit(x, y) {
                    manager::act(&action);
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
                app(|a| {
                    if let Some(mg) = a.mgr.as_mut() {
                        mg.surf.scroll -= delta / 120.0 * 72.0;
                    }
                    manager::refresh(a);
                });
                LRESULT(0)
            }
            WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => { app(manager::close); LRESULT(0) }
            WM_CLOSE => { app(manager::close); LRESULT(0) }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = PostMessageW(Some(h), WM_RERENDER, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_RERENDER => { app(manager::refresh); LRESULT(0) }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

unsafe extern "system" fn main_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_ENGINE => { app(on_engine); LRESULT(0) }
        // the installer/uninstaller asks the running app to quit this way
        WM_CLOSE => { unsafe { PostQuitMessage(0) }; LRESULT(0) }
        WM_JOB => { on_jobs(); LRESULT(0) }
        WM_TRAY => {
            match lp.0 as u32 & 0xFFFF {
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(None),
                WM_LBUTTONUP => { app(manager::open); }
                NIN_BALLOONUSERCLICK => on_notice_click(),
                _ => {}
            }
            LRESULT(0)
        }
        WM_TOAST_CLICK => { on_notice_click(); LRESULT(0) }
        WM_TIMER if wp.0 == TIMER_FULLSCREEN => { app(check_fullscreen); LRESULT(0) }
        WM_HOTKEY if wp.0 == HOTKEY_HIDE as usize => { command(CMD_SHOW_ALL, None); LRESULT(0) }
        WM_TIMER => {
            if wp.0 == TIMER_FIRST_CHECK {
                let _ = unsafe { KillTimer(Some(h), TIMER_FIRST_CHECK) };
            }
            if app(|a| a.cfg.auto_update) == Some(true) {
                check_updates();
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            app(|a| {
                for i in 0..a.wins.len() {
                    if a.wins[i].placed {
                        place(a, i);
                    }
                }
            });
            LRESULT(0)
        }
        _ if app(|a| a.taskbar_created == m) == Some(true) => {
            app(|a| tray(a, NIM_ADD)); // Explorer restarted
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, m, wp, lp) },
    }
}

/// Action under a point in a gadget window (client pixels). None while the app state is busy
/// (WM_NCHITTEST can arrive re-entrantly): the point then just drags.
fn gadget_hit(h: HWND, x: i32, y: i32) -> Option<String> {
    app(|a| a.wins.iter().find(|w| w.hwnd == h).and_then(|w| w.surf.hit(x, y))).flatten()
}

/// A click on a node with `"action":"open:https://..."`. Only a real click gets here: a gadget cannot open pages by itself.
fn open_link(h: HWND, url: &str) {
    let allowed = app(|a| {
        let id = a.wins.iter().find(|w| w.hwnd == h).map(|w| &w.id);
        a.installed.iter().any(|i| Some(&i.manifest.id) == id && i.manifest.permissions.iter().any(|p| p == "link"))
    });
    if allowed == Some(true) && http::split_url(url).is_some() {
        unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL) };
    }
}

fn gadget_hover(h: HWND, hover: Option<String>) {
    app(|a| if let Some(i) = a.wins.iter().position(|w| w.hwnd == h) {
        if a.wins[i].surf.hover != hover {
            a.wins[i].surf.hover = hover;
            render_win(a, i);
        }
    });
}

unsafe extern "system" fn gadget_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_NCHITTEST => {
                if GetWindowLongPtrW(h, GWLP_USERDATA) & FLAG_LOCKED != 0 {
                    return LRESULT(HTCLIENT as isize); // locked: no drag, no resize
                }
                // side and bottom edges resize; anywhere else drags
                let (x, y) = lo_hi(lp);
                let r = rect(h);
                let e = (6.0 * scale_of(h)) as i32;
                let (l, rt, b) = (x < r.left + e, x >= r.right - e, y >= r.bottom - e);
                LRESULT(match (l, rt, b) {
                    (true, _, true) => HTBOTTOMLEFT,
                    (_, true, true) => HTBOTTOMRIGHT,
                    (true, _, _) => HTLEFT,
                    (_, true, _) => HTRIGHT,
                    (_, _, true) => HTBOTTOM,
                    // clickable elements of the gadget are client area; the rest drags it
                    _ if gadget_hit(h, x - r.left, y - r.top).is_some() => HTCLIENT,
                    _ => HTCAPTION,
                } as isize)
            }
            WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let r = rect(h);
                let cur = if gadget_hit(h, p.x - r.left, p.y - r.top).is_some() { IDC_HAND } else { IDC_ARROW };
                SetCursor(LoadCursorW(None, cur).ok());
                LRESULT(1)
            }
            WM_MOUSEMOVE => {
                let (x, y) = lo_hi(lp);
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                gadget_hover(h, gadget_hit(h, x, y));
                LRESULT(0)
            }
            WM_MOUSELEAVE | WM_NCMOUSEMOVE => {
                gadget_hover(h, None);
                DefWindowProcW(h, m, wp, lp)
            }
            WM_LBUTTONUP => {
                let (x, y) = lo_hi(lp);
                if let Some(action) = gadget_hit(h, x, y) {
                    if let Some(url) = action.strip_prefix("open:") {
                        open_link(h, url);
                        return LRESULT(0);
                    }
                    app(|a| if let Some(w) = a.wins.iter().find(|w| w.hwnd == h) {
                        let _ = a.tx.send(engine::Cmd::Action(w.id.clone(), action));
                    });
                }
                LRESULT(0)
            }
            WM_NCCALCSIZE => LRESULT(0), // no frame: the whole window is drawn by us
            WM_NCLBUTTONDBLCLK => LRESULT(0),
            WM_NCRBUTTONUP | WM_RBUTTONUP => { show_menu(Some(h)); LRESULT(0) }
            WM_MOVING => {
                let r = &mut *(lp.0 as *mut RECT);
                app(|a| snap_move(a, h, r));
                LRESULT(1)
            }
            WM_SIZING => {
                let r = &mut *(lp.0 as *mut RECT);
                app(|a| on_sizing(a, h, wp.0 as u32, r));
                LRESULT(1)
            }
            WM_EXITSIZEMOVE => { app(|a| save_pos(a, h)); LRESULT(0) }
            WM_WINDOWPOSCHANGING => {
                // desktop mode: stay below every other window
                if GetWindowLongPtrW(h, GWLP_USERDATA) & FLAG_BOTTOM != 0 {
                    let p = &mut *(lp.0 as *mut WINDOWPOS);
                    p.hwndInsertAfter = HWND_BOTTOM;
                    p.flags &= !SWP_NOZORDER;
                }
                DefWindowProcW(h, m, wp, lp)
            }
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = PostMessageW(Some(h), WM_RERENDER, WPARAM(0), LPARAM(0));
                LRESULT(0)
            }
            WM_RERENDER => {
                app(|a| if let Some(i) = a.wins.iter().position(|w| w.hwnd == h) { render_win(a, i) });
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rc(l: i32, t: i32, r: i32, b: i32) -> RECT { RECT { left: l, top: t, right: r, bottom: b } }

    #[test]
    fn docks_with_gap_and_aligns() {
        let s = Snap { others: vec![rc(1000, 100, 1300, 400)], work: rc(0, 0, 1920, 1040), gap: 12, th: 16 };
        // dropped 7 px below the other gadget, 5 px off its left edge: docks under it, aligned
        let mut r = rc(1005, 407, 1305, 607);
        snap_rect(&mut r, &s);
        assert_eq!((r.left, r.top, r.right, r.bottom), (1000, 412, 1300, 612));
        // near the right screen edge: keeps `gap` from it
        let mut r = rc(1610, 700, 1910, 800);
        snap_rect(&mut r, &s);
        assert_eq!(r.right, 1920 - 12);
        // far from everything: untouched
        let mut r = rc(500, 500, 700, 600);
        snap_rect(&mut r, &s);
        assert_eq!((r.left, r.top), (500, 500));
    }
}
