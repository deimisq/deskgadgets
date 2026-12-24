//! Runs gadgets (sandboxed WebAssembly, interpreted by wasmi) on a background thread.
//! Gadget ABI — imports from module "host":
//!   call(method_ptr, method_len, args_ptr, args_len) -> result_len   // JSON in, JSON out
//!   take(dst_ptr)                                                     // copies the last result
//!   ui(ptr, len)                                                      // submits the UI tree (JSON)
//! export: update()  — called every `interval_ms`, and right away after a click or a settings change.
//! Per-gadget methods of `call` (no permission needed): `ui.action` (next click, or null),
//! `settings.get` (the values of the manifest's `settings`), `storage.get` / `storage.set` (one JSON value, kept on disk).
//! `http.get` (permission `http:<host>`) reads a web address, see `http.rs`.
//! `notify.show` (permission `notify`) shows a Windows notification signed with the gadget's name.
use crate::caps::Caps;
use crate::http::Http;
use crate::package::{self, Manifest};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wasmi::{Caller, Config, Engine, Extern, Linker, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc};

const FUEL_PER_UPDATE: u64 = 200_000_000; // stops runaway loops
const MAX_MEMORY: usize = 64 << 20;
const MAX_UI_BYTES: usize = 1 << 20;
const MAX_STORAGE_BYTES: usize = 64 << 10;
const MAX_PENDING_ACTIONS: usize = 16;
/// A gadget may notify at most once in this time, so a buggy one cannot flood the screen.
const NOTIFY_EVERY: Duration = Duration::from_secs(30);

pub enum Cmd {
    /// Package paths with their current settings values.
    Load(Vec<(PathBuf, Value)>),
    Pause(bool),
    RefreshAll,
    /// A click on an element with `action` in that gadget's window.
    Action(String, String),
    Settings(String, Value),
    /// That gadget has new data waiting: update it now.
    Wake(String),
}

pub struct Output {
    pub id: String,
    pub ui: Value,
}

pub type Outbox = Arc<Mutex<Vec<Output>>>;

struct Data {
    perms: Vec<String>,
    caps: Rc<RefCell<Caps>>,
    pending: Vec<u8>,
    ui: Option<Vec<u8>>,
    limits: StoreLimits,
    actions: VecDeque<String>,
    settings: Value,
    storage: PathBuf,
    name: String,
    last_notify: Option<Instant>,
    id: String,
    http: Http,
    tx: Sender<Cmd>,
}

struct Gadget {
    id: String,
    interval: Duration,
    due: Instant,
    store: Store<Data>,
    update: TypedFunc<(), ()>,
    broken: bool,
}

/// `data_dir`: where each gadget's `storage.set` value is kept, as `<id>.json`.
pub fn run(tx: Sender<Cmd>, rx: Receiver<Cmd>, outbox: Outbox, data_dir: PathBuf, notify: impl Fn()) {
    // media.* uses WinRT, which needs COM on this thread
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
    let mut cfg = Config::default();
    cfg.consume_fuel(true);
    let engine = Engine::new(&cfg);
    let caps = Rc::new(RefCell::new(Caps::default()));
    let mut gadgets: Vec<Gadget> = Vec::new();
    let mut paused = false;
    loop {
        let wait = if paused || gadgets.is_empty() {
            Duration::from_secs(3600)
        } else {
            gadgets.iter().filter(|g| !g.broken).map(|g| g.due).min()
                .map(|d| d.saturating_duration_since(Instant::now())).unwrap_or(Duration::from_secs(3600))
        };
        match rx.recv_timeout(wait) {
            Ok(Cmd::Load(paths)) => {
                gadgets.clear();
                for (p, settings) in paths {
                    match load(&engine, &p, caps.clone(), settings, &data_dir, &tx) {
                        Ok(g) => gadgets.push(g),
                        Err((id, e)) => outbox.lock().unwrap().push(Output { id, ui: error_ui(&e) }),
                    }
                }
                notify();
            }
            Ok(Cmd::Pause(p)) => paused = p,
            Ok(Cmd::RefreshAll) => gadgets.iter_mut().for_each(|g| g.due = Instant::now()),
            Ok(Cmd::Action(id, action)) => if let Some(g) = gadgets.iter_mut().find(|g| g.id == id) {
                let q = &mut g.store.data_mut().actions;
                if q.len() < MAX_PENDING_ACTIONS {
                    q.push_back(action);
                }
                g.due = Instant::now();
            },
            Ok(Cmd::Settings(id, v)) => if let Some(g) = gadgets.iter_mut().find(|g| g.id == id) {
                g.store.data_mut().settings = v;
                g.due = Instant::now();
            },
            Ok(Cmd::Wake(id)) => if let Some(g) = gadgets.iter_mut().find(|g| g.id == id) {
                g.due = Instant::now();
            },
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if paused {
            continue;
        }
        let mut any = false;
        for g in gadgets.iter_mut().filter(|g| !g.broken && g.due <= Instant::now()) {
            let ui = tick(g);
            g.due = Instant::now() + g.interval;
            outbox.lock().unwrap().push(Output { id: g.id.clone(), ui });
            any = true;
        }
        if any {
            notify();
        }
    }
}

fn tick(g: &mut Gadget) -> Value {
    let _ = g.store.set_fuel(FUEL_PER_UPDATE);
    g.store.data_mut().ui = None;
    if let Err(e) = g.update.call(&mut g.store, ()) {
        g.broken = true; // a trapped instance may be in a bad state: stop calling it
        return error_ui(&format!("El gadget falló: {e}"));
    }
    match g.store.data_mut().ui.take().map(|b| serde_json::from_slice::<Value>(&b)) {
        Some(Ok(v)) => v,
        Some(Err(e)) => error_ui(&format!("UI inválida: {e}")),
        None => error_ui("El gadget no devolvió nada"),
    }
}

pub fn error_ui(msg: &str) -> Value {
    json!({"t":"col","gap":4,"children":[
        {"t":"text","v":"\u{E7BA}  Error","color":"bad","weight":600},
        {"t":"text","v":msg,"color":"dim","size":12,"wrap":true}]})
}

fn load(engine: &Engine, path: &PathBuf, caps: Rc<RefCell<Caps>>, settings: Value, data_dir: &Path, tx: &Sender<Cmd>) -> Result<Gadget, (String, String)> {
    let fallback_id = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let bytes = std::fs::read(path).map_err(|e| (fallback_id.clone(), e.to_string()))?;
    let m: Manifest = package::manifest(&bytes).map_err(|e| (fallback_id.clone(), e))?;
    let id = m.id.clone();
    let err = |e: String| (id.clone(), e);

    let module = Module::new(engine, &bytes[..]).map_err(|e| err(format!("wasm inválido: {e}")))?;
    let data = Data {
        perms: m.permissions.clone(),
        caps,
        pending: Vec::new(),
        ui: None,
        limits: StoreLimitsBuilder::new().memory_size(MAX_MEMORY).build(),
        actions: VecDeque::new(),
        settings,
        storage: data_dir.join(format!("{id}.json")), // id is validated: [a-z0-9_-]
        name: m.name.clone(),
        last_notify: None,
        id: id.clone(),
        http: Http::default(),
        tx: tx.clone(),
    };
    let mut store = Store::new(engine, data);
    store.limiter(|d| &mut d.limits);
    let _ = store.set_fuel(FUEL_PER_UPDATE);

    let mut linker = Linker::<Data>::new(engine);
    linker.func_wrap("host", "call", |mut c: Caller<'_, Data>, mp: u32, ml: u32, ap: u32, al: u32| -> u32 {
        let method = read(&mut c, mp, ml).map(|b| String::from_utf8_lossy(&b).to_string()).unwrap_or_default();
        let args = read(&mut c, ap, al).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
        let d = c.data_mut();
        let result = match method.as_str() {
            "ui.action" => d.actions.pop_front().map(Value::String).unwrap_or(Value::Null),
            "settings.get" => d.settings.clone(),
            "storage.get" => std::fs::read(&d.storage).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null),
            "storage.set" => storage_set(&d.storage, &args["value"]),
            "notify.show" => notify(d, &args),
            "http.get" => {
                let (tx, id) = (d.tx.clone(), d.id.clone());
                d.http.get(&args, &d.perms, move || { let _ = tx.send(Cmd::Wake(id)); })
            }
            _ => d.caps.borrow_mut().call(&method, &args, &d.perms),
        };
        d.pending = result.to_string().into_bytes();
        d.pending.len() as u32
    }).map_err(|e| err(e.to_string()))?;
    linker.func_wrap("host", "take", |mut c: Caller<'_, Data>, dst: u32| {
        let pending = std::mem::take(&mut c.data_mut().pending);
        if let Some(mem) = c.get_export("memory").and_then(Extern::into_memory) {
            let _ = mem.write(&mut c, dst as usize, &pending);
        }
    }).map_err(|e| err(e.to_string()))?;
    linker.func_wrap("host", "ui", |mut c: Caller<'_, Data>, p: u32, l: u32| {
        if (l as usize) <= MAX_UI_BYTES {
            c.data_mut().ui = read(&mut c, p, l);
        }
    }).map_err(|e| err(e.to_string()))?;

    let instance = linker.instantiate_and_start(&mut store, &module).map_err(|e| err(format!("no se pudo iniciar: {e}")))?;
    let update = instance.get_typed_func::<(), ()>(&store, "update").map_err(|_| err("falta la función 'update'".into()))?;
    Ok(Gadget { id, interval: Duration::from_millis(m.interval_ms), due: Instant::now(), store, update, broken: false })
}

fn notify(d: &mut Data, args: &Value) -> Value {
    if !d.perms.iter().any(|p| p == "notify") {
        return json!({ "error": "permiso 'notify' no declarado en el manifiesto" });
    }
    if d.last_notify.is_some_and(|t| t.elapsed() < NOTIFY_EVERY) {
        return json!({ "error": format!("como máximo una notificación cada {} s", NOTIFY_EVERY.as_secs()) });
    }
    let cut = |k: &str, n: usize| args[k].as_str().unwrap_or("").chars().take(n).collect::<String>();
    let (title, text) = (cut("title", 80), cut("text", 240));
    if title.is_empty() {
        return json!({ "error": "falta title" });
    }
    d.last_notify = Some(Instant::now());
    match crate::toast::show(&title, &text, &d.name, || {}) {
        Ok(_) => json!({ "ok": true }),
        Err(e) => json!({ "error": e.message() }),
    }
}

fn storage_set(path: &Path, v: &Value) -> Value {
    let bytes = v.to_string().into_bytes();
    if bytes.len() > MAX_STORAGE_BYTES {
        return json!({ "error": format!("máximo {} KB", MAX_STORAGE_BYTES >> 10) });
    }
    let tmp = path.with_extension("tmp"); // write then rename: a crash never leaves half a file
    let ok = path.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok())
        && std::fs::write(&tmp, &bytes).is_ok()
        && std::fs::rename(&tmp, path).is_ok();
    if ok { json!({ "ok": true }) } else { json!({ "error": "no se pudo guardar" }) }
}

fn read(c: &mut Caller<'_, Data>, ptr: u32, len: u32) -> Option<Vec<u8>> {
    let mem = c.get_export("memory").and_then(Extern::into_memory)?;
    let mut buf = vec![0u8; len as usize];
    mem.read(&*c, ptr as usize, &mut buf).ok()?;
    Some(buf)
}
