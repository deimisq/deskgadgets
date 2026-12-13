#![windows_subsystem = "windows"]
mod caps;
mod engine;
mod manager;
mod package;
mod render;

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
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_ENGINE: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
const WM_JOB: u32 = WM_APP + 3;
const WM_RERENDER: u32 = WM_APP + 4;
const WM_MOUSELEAVE: u32 = 0x02A3;

const DEFAULT_REGISTRY: &str = "https://raw.githubusercontent.com/deimisq/deskgadgets/main/registry/index.json";
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

/// First-party gadgets, installed on first run (built by build.ps1).
const BUNDLED: &[&[u8]] = &[
    include_bytes!("../bundled/clock.wasm"),
    include_bytes!("../bundled/system.wasm"),
    include_bytes!("../bundled/logitech.wasm"),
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
}

#[derive(Serialize, Deserialize, Clone)]
struct GadgetCfg {
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default = "yes")]
    topmost: bool,
    monitor: Option<String>,
    x: Option<i32>,
    y: Option<i32>,
}
fn yes() -> bool { true }
impl Default for GadgetCfg {
    fn default() -> Self { GadgetCfg { enabled: true, topmost: true, monitor: None, x: None, y: None } }
}

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("DeskGadgets")
}
fn gadgets_dir() -> PathBuf { data_dir().join("gadgets") }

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
            .unwrap_or(Config { registry_url: None, seeded: false, gadgets: BTreeMap::new() })
    }
    fn save(&self) {
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(data_dir().join("config.json"), serde_json::to_vec_pretty(self).unwrap_or_default());
    }
    fn registry(&self) -> String {
        // v0.1 saved the placeholder OWNER url: ignore it
        self.registry_url.clone().filter(|u| !u.contains("/OWNER/")).unwrap_or(DEFAULT_REGISTRY.into())
    }
    fn g(&mut self, id: &str) -> &mut GadgetCfg { self.gadgets.entry(id.to_string()).or_default() }
}

struct Win {
    hwnd: HWND,
    id: String,
    width: f32,
    ui: Value,
    placed: bool,
    surf: render::Surface,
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
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

/// Runs `f` on the app state. Returns None when called re-entrantly (a modal loop
/// dispatching messages while the state is borrowed), so handlers must tolerate that.
fn app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

enum Job {
    Gallery(Result<Vec<Entry>, String>),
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
        std::thread::spawn(move || engine::run(rx, ob, || post_main(WM_ENGINE)));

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
        };
        tray(&a, NIM_ADD);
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
            CreateWindowExW(ex, w!("DeskGadget"), &HSTRING::from(&m.name), WS_POPUP, 0, 0, 1, 1, None, None, None, None)
        }) else { continue };
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, if topmost { 0 } else { 1 }) };
        a.wins.push(Win { hwnd, id: m.id.clone(), width: m.width, ui: Value::Null, placed: false, surf: Default::default() });
    }
    let _ = a.tx.send(engine::Cmd::Load(enabled.iter().map(|i| i.path.clone()).collect()));
}

fn render_win(a: &mut App, i: usize) {
    let w = &mut a.wins[i];
    if w.ui.is_null() {
        return;
    }
    let scale = unsafe { GetDpiForWindow(w.hwnd) }.max(96) as f32 / 96.0;
    if let Err(e) = a.r.render(&mut w.surf, w.hwnd, &w.ui, w.width, scale) {
        log(&format!("render '{}': {e}", w.id));
        let _ = a.r.render(&mut w.surf, w.hwnd, &engine::error_ui(&e.message()), w.width, scale);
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
        render_win(a, i);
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
        Mon {
            name: String::from_utf16_lossy(&mi.szDevice[..n]),
            rc: mi.monitorInfo.rcMonitor,
            work: mi.monitorInfo.rcWork,
            primary: mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        }
    })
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
    let Some(m) = mons.iter().find(|m| Some(&m.name) == gc.monitor.as_ref()).or(mons.iter().find(|m| m.primary)).or(mons.first()) else { return };
    let r = rect(a.wins[i].hwnd);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let x = gc.x.map(|x| m.rc.left + x).unwrap_or(m.work.right - w - 24);
    let y = gc.y.map(|y| m.rc.top + y).unwrap_or_else(|| {
        // below the other auto-placed gadgets on this monitor
        let bottom = a.wins.iter().enumerate()
            .filter(|(j, o)| *j != i && o.placed && a.cfg.gadgets.get(&o.id).is_none_or(|g| g.y.is_none() && g.monitor.as_ref().is_none_or(|n| *n == m.name)))
            .map(|(_, o)| rect(o.hwnd).bottom)
            .max();
        bottom.map(|b| b + 14).unwrap_or(m.work.top + 24)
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
    g.monitor = Some(m.name);
    g.x = Some(r.left - m.rc.left);
    g.y = Some(r.top - m.rc.top);
    a.cfg.save();
}

fn set_topmost(hwnd: HWND, on: bool) {
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, if on { 0 } else { 1 });
        let _ = SetWindowPos(hwnd, Some(if on { HWND_TOPMOST } else { HWND_BOTTOM }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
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
                        Some(v) => format!("{} — {}  (actualizar v{v} → v{})", e.name, e.author, e.version),
                        None => format!("{} — {}  v{}", e.name, e.author, e.version),
                    };
                    add(gal, CMD_GALLERY + k as u32, &label, false, true);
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
        add(m, CMD_SHOW_ALL, if a.hidden { "Mostrar gadgets" } else { "Ocultar gadgets" }, false, true);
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
                let on = app(|a| { let g = a.cfg.g(&id); g.topmost = !g.topmost; let on = g.topmost; a.cfg.save(); on });
                if let Some(on) = on { set_topmost(h, on) }
            }
        },
        CMD_HIDE_GADGET => if let Some(id) = target.and_then(id_of) {
            app(|a| { a.cfg.g(&id).enabled = false; a.cfg.save(); reload(a) });
        },
        c if (CMD_MONITOR..CMD_MONITOR + 100).contains(&c) => if let Some(h) = target {
            let name = monitors().into_iter().nth((c - CMD_MONITOR) as usize).map(|m| m.name);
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
                app(|a| { a.cfg.gadgets.remove(&id); a.cfg.save(); reload(a) });
            }
        }
        c if (CMD_GALLERY..CMD_GALLERY + 1000).contains(&c) => {
            let entry = app(|a| match &a.gallery { Gallery::Ready(e) => e.get((c - CMD_GALLERY) as usize).cloned(), _ => None }).flatten();
            if let Some(e) = entry {
                spawn_job(move || { let r = package::fetch(&e); Job::Fetched(e, r) });
            }
        }
        CMD_GALLERY_LOAD => {
            let url = app(|a| { a.gallery = Gallery::Loading; a.cfg.registry() });
            if let Some(url) = url {
                spawn_job(move || Job::Gallery(package::gallery(&url)));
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
        CMD_ABOUT => unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(manager::repo_url()), None, None, SW_SHOWNORMAL); },
        CMD_RESET => if let Some(h) = target {
            app(|a| {
                let Some(i) = a.wins.iter().position(|w| w.hwnd == h) else { return };
                let id = a.wins[i].id.clone();
                let g = a.cfg.g(&id);
                (g.x, g.y) = (None, None);
                a.cfg.save();
                place(a, i);
            });
        },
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
        .map(|p| format!("  •  {}", caps::PERMISSIONS.iter().find(|(k, _)| k == p).map(|(_, d)| *d).unwrap_or(p)))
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
            Job::Gallery(r) => { app(|a| { a.gallery = match r { Ok(e) => Gallery::Ready(e), Err(e) => Gallery::Failed(e) }; manager::refresh(a) }); }
            Job::Fetched(_, Ok(bytes)) => install_flow(&bytes),
            Job::Fetched(e, Err(err)) => msg(&format!("No se pudo descargar «{}»: {err}", e.name)),
        }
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
        WM_JOB => { on_jobs(); LRESULT(0) }
        WM_TRAY => {
            match lp.0 as u32 & 0xFFFF {
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(None),
                WM_LBUTTONUP => { app(manager::open); }
                _ => {}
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

unsafe extern "system" fn gadget_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_NCHITTEST => LRESULT(HTCAPTION as isize), // drag from anywhere
            WM_NCLBUTTONDBLCLK => LRESULT(0),
            WM_NCRBUTTONUP => { show_menu(Some(h)); LRESULT(0) }
            WM_EXITSIZEMOVE => { app(|a| save_pos(a, h)); LRESULT(0) }
            WM_WINDOWPOSCHANGING => {
                // desktop mode: stay below every other window
                if GetWindowLongPtrW(h, GWLP_USERDATA) == 1 {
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
