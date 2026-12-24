//! "Centro de gadgets": the management window, drawn with the same renderer as the gadgets.
//! Its UI is a JSON tree like any gadget; clickable nodes carry an `action`:
//! `tab:<name>`, `close`, or `c:<menu command>[:<gadget id>]` (reuses the tray menu commands).
use crate::*;
use serde_json::{json, Value};

const WIDTH: f32 = 640.0;
const LIST_HEIGHT: f64 = 470.0;
const REPO_URL: &str = "https://github.com/deimisq/deskgadgets";

#[derive(PartialEq, Clone, Copy)]
pub enum Tab {
    Installed,
    Gallery,
    Settings,
}

pub struct Mgr {
    pub hwnd: HWND,
    pub surf: render::Surface,
    pub tab: Tab,
}

pub fn open(a: &mut App) {
    if let Some(m) = &a.mgr {
        unsafe {
            let _ = ShowWindow(m.hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(m.hwnd);
        }
        return;
    }
    let Ok(hwnd) = (unsafe {
        CreateWindowExW(WS_EX_LAYERED | WS_EX_APPWINDOW, w!("DeskGadgetsManager"), w!("DeskGadgets"),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX, 0, 0, 1, 1, None, None, None, None)
    }) else { return };
    let mut surf = render::Surface::default();
    surf.opaque = true;
    a.mgr = Some(Mgr { hwnd, surf, tab: Tab::Installed });
    refresh(a);
    // center on the monitor under the cursor
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        if let Some(m) = mon_info(MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY)) {
            let r = rect(hwnd);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let x = m.work.left + (m.work.right - m.work.left - w) / 2;
            let y = m.work.top + ((m.work.bottom - m.work.top - h) / 2).max(0);
            let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
    refresh(a); // the move may have changed the DPI
}

pub fn close(a: &mut App) {
    if let Some(m) = a.mgr.take() {
        let _ = unsafe { DestroyWindow(m.hwnd) };
    }
}

pub fn refresh(a: &mut App) {
    if a.mgr.is_none() {
        return;
    }
    let ui = build(a);
    let m = a.mgr.as_mut().unwrap();
    let scale = unsafe { GetDpiForWindow(m.hwnd) }.max(96) as f32 / 96.0;
    if let Err(e) = a.r.render(&mut m.surf, m.hwnd, &ui, WIDTH, scale) {
        log(&format!("render manager: {e}"));
    }
}

/// Runs a clicked action (outside any state borrow: commands may open dialogs).
pub fn act(action: &str) {
    let mut p = action.splitn(3, ':');
    match (p.next(), p.next(), p.next()) {
        (Some("tab"), Some(t), _) => {
            let tab = match t { "gallery" => Tab::Gallery, "settings" => Tab::Settings, _ => Tab::Installed };
            let load = app(|a| {
                if let Some(m) = a.mgr.as_mut() {
                    (m.tab, m.surf.scroll) = (tab, 0.0);
                }
                tab == Tab::Gallery && matches!(a.gallery, Gallery::NotLoaded)
            });
            if load == Some(true) {
                command(CMD_GALLERY_LOAD, None);
            }
        }
        // "set:<gadget id>:<key>=<JSON value>": one of a gadget's own options
        (Some("set"), Some(id), Some(kv)) => {
            let Some((key, v)) = kv.split_once('=') else { return };
            let Ok(v) = serde_json::from_str(v) else { return };
            app(|a| { set_setting(a, id, key, v); refresh(a) });
            return;
        }
        // "edit:<gadget id>:<key>": asks for a text, number or secret option
        (Some("edit"), Some(id), Some(key)) => {
            edit(id, key);
            return;
        }
        (Some("close"), _, _) => {
            app(close);
            return;
        }
        (Some("c"), Some(n), id) => {
            let Ok(cmd) = n.parse::<u32>() else { return };
            let target = id.and_then(|id| app(|a| a.wins.iter().find(|w| w.id == id).map(|w| w.hwnd)).flatten());
            command(cmd, target);
        }
        _ => {}
    }
    app(refresh);
}

fn edit(id: &str, key: &str) {
    let found = app(|a| {
        let m = &a.installed.iter().find(|i| i.manifest.id == id)?.manifest;
        let st = m.settings.iter().find(|s| s.key == key)?.clone();
        Some((shown(&settings_of(a, m)[key]), st, a.mgr.as_ref().map(|m| m.hwnd)))
    });
    let Some((current, st, owner)) = found.flatten() else { return };
    let secret = st.kind == "secret";
    let mut label = match (st.kind.as_str(), st.min, st.max) {
        ("secret", ..) => format!("{}. Se guarda cifrada en este equipo; déjala vacía para borrarla.", st.label),
        ("number", Some(a), Some(b)) => format!("{} (de {a} a {b})", st.label),
        _ => st.label.clone(),
    };
    let mut typed = if secret { String::new() } else { current };
    while let Some(t) = prompt::text(owner, &label, &typed, secret, package::MAX_TEXT) {
        let v = if st.kind == "number" { t.replace(',', ".").parse::<f64>().map(Value::from).unwrap_or_default() } else { Value::String(t.clone()) };
        if st.valid(&v) {
            app(|a| { set_setting(a, id, key, v); refresh(a) });
            return;
        }
        if !label.starts_with("Valor no válido") {
            label = format!("Valor no válido. {label}");
        }
        typed = t;
    }
}

/// An option's value as text: numbers without a trailing ".0".
fn shown(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        v => v.as_f64().map(|n| n.to_string()).unwrap_or_default(),
    }
}

// ---------- UI ----------

fn text(v: &str, size: f32, weight: u32, color: &str) -> Value {
    json!({"t":"text","v":v,"size":size,"weight":weight,"color":color})
}
fn wrap(v: &str, size: f32, color: &str) -> Value {
    json!({"t":"text","v":v,"size":size,"color":color,"wrap":true})
}
fn icon(g: &str, size: f32, color: &str) -> Value {
    json!({"t":"icon","v":g,"size":size,"color":color,"w":size + 14.0})
}
fn button(label: &str, style: &str, action: &str) -> Value {
    json!({"t":"button","label":label,"style":style,"action":action})
}
fn toggle(on: bool, action: &str) -> Value {
    json!({"t":"toggle","v":on,"action":action})
}
fn spacer() -> Value {
    json!({"t":"col","flex":1,"children":[]})
}
fn row(gap: f32, children: Vec<Value>) -> Value {
    json!({"t":"row","gap":gap,"children":children})
}
fn col(gap: f32, children: Vec<Value>) -> Value {
    json!({"t":"col","gap":gap,"children":children})
}
fn card(children: Vec<Value>) -> Value {
    json!({"t":"box","gap":10,"children":children})
}
fn glyph(s: &str) -> &str {
    if s.is_empty() { "\u{E74C}" } else { s }
}

fn build(a: &App) -> Value {
    let m = a.mgr.as_ref().unwrap();
    let n = a.installed.len();
    let tab = |label: &str, t: Tab, id: &str| json!({"t":"button","label":label,"style":"tab","selected":m.tab == t,"action":format!("tab:{id}")});
    let content = match m.tab {
        Tab::Installed => installed(a),
        Tab::Gallery => gallery(a),
        Tab::Settings => settings(a),
    };
    col(14.0, vec![
        row(10.0, vec![
            icon("\u{E80A}", 20.0, "accent"),
            col(1.0, vec![
                text("DeskGadgets", 18.0, 600, "fg"),
                text(&format!("Centro de gadgets  ·  v{}  ·  {n} instalado{}", env!("CARGO_PKG_VERSION"), if n == 1 { "" } else { "s" }), 11.0, 400, "faint"),
            ]),
            json!({"t":"button","icon":"\u{E8BB}","style":"ghost","action":"close"}),
        ]),
        row(4.0, vec![
            tab(&format!("Instalados  {n}"), Tab::Installed, "installed"),
            tab("Galería", Tab::Gallery, "gallery"),
            tab("Ajustes", Tab::Settings, "settings"),
        ]),
        json!({"t":"divider"}),
        json!({"t":"scroll","h":LIST_HEIGHT,"child":content}),
    ])
}

fn perms_text(perms: &[String]) -> String {
    if perms.is_empty() {
        return "Sin permisos especiales".into();
    }
    let names: Vec<String> = perms.iter()
        .map(|p| caps::describe(p).unwrap_or(p.clone()))
        .collect();
    format!("Permisos: {}", names.join(" · "))
}

fn installed(a: &App) -> Value {
    if a.installed.is_empty() {
        return col(10.0, vec![
            wrap("No tienes gadgets instalados.", 13.0, "dim"),
            button("Explorar la galería", "primary", "tab:gallery"),
        ]);
    }
    let mons = monitors();
    let cards = a.installed.iter().enumerate().map(|(k, i)| {
        let m = &i.manifest;
        let g = a.cfg.gadgets.get(&m.id).cloned().unwrap_or_default();
        let win = a.wins.iter().find(|w| w.id == m.id);
        let mut items = vec![
            row(12.0, vec![
                icon(glyph(&m.icon), 22.0, if g.enabled { "accent" } else { "faint" }),
                col(3.0, vec![
                    row(8.0, vec![
                        text(&m.name, 15.0, 600, "fg"),
                        text(&format!("v{}  ·  {}", m.version, if m.author.is_empty() { "autor desconocido" } else { &m.author }), 11.0, 400, "faint"),
                    ]),
                    wrap(&m.description, 12.0, "dim"),
                    wrap(&perms_text(&m.permissions), 11.0, "faint"),
                ]),
                json!({"t":"button","icon":"\u{E74D}","style":"danger","action":format!("c:{}", CMD_UNINSTALL + k as u32)}),
                toggle(g.enabled, &format!("c:{}", CMD_TOGGLE + k as u32)),
            ]),
        ];
        let mut controls = Vec::new();
        if let Some(w) = win {
            let current = mon_info(unsafe { MonitorFromWindow(w.hwnd, MONITOR_DEFAULTTONEAREST) }).map(|m| m.name);
            controls.push(text("Siempre encima", 12.0, 400, "dim"));
            controls.push(toggle(g.topmost, &format!("c:{CMD_TOPMOST}:{}", m.id)));
            controls.push(json!({"t":"col","w":6,"children":[]}));
            if a.cfg.lock_all {
                controls.push(text("Todos bloqueados", 12.0, 400, "faint"));
            } else {
                controls.push(text("Bloqueado", 12.0, 400, "dim"));
                controls.push(toggle(g.locked, &format!("c:{CMD_LOCK}:{}", m.id)));
            }
            if mons.len() > 1 {
                controls.push(spacer());
                for (j, mo) in mons.iter().enumerate() {
                    controls.push(json!({"t":"button","label":(j + 1).to_string(),"style":"ghost","w":30,
                        "selected": current.as_ref() == Some(&mo.name),
                        "action": format!("c:{}:{}", CMD_MONITOR + j as u32, m.id)}));
                }
            }
            if mons.len() <= 1 {
                controls.push(spacer());
            }
            controls.push(button("Restablecer", "ghost", &format!("c:{CMD_RESET}:{}", m.id)));
        } else {
            controls.push(text("Desactivado", 12.0, 400, "faint"));
            controls.push(spacer());
        }
        items.push(row(8.0, controls));
        if win.is_some() && !m.settings.is_empty() {
            let values = m.settings_values(&g.settings);
            items.push(json!({"t":"divider"}));
            for st in &m.settings {
                let v = &values[&st.key];
                let set = |v: Value| format!("set:{}:{}={v}", m.id, st.key);
                let control = match st.kind.as_str() {
                    "bool" => toggle(v == true, &set(Value::Bool(!(v == true)))),
                    "choice" => row(4.0, st.options.iter().map(|o| json!({"t":"button","label":o,"style":"ghost",
                        "selected": v == o.as_str(), "action": set(Value::String(o.clone()))})).collect()),
                    kind => {
                        let s = shown(v);
                        let s = match () {
                            _ if s.is_empty() => "Escribir…".into(),
                            _ if kind == "secret" => "••••••••".into(),
                            _ if s.chars().count() > 32 => s.chars().take(31).chain(['…']).collect(),
                            _ => s,
                        };
                        json!({"t":"button","label":s,"icon":"\u{E70F}","style":"ghost","action":format!("edit:{}:{}", m.id, st.key)})
                    }
                };
                let mut label = text(&st.label, 12.0, 400, "dim");
                label["flex"] = json!(1);
                items.push(row(8.0, vec![label, control]));
            }
        }
        card(items)
    }).collect();
    col(10.0, cards)
}

fn gallery(a: &App) -> Value {
    // the app's own update sits beside the gadgets' updates, not only in Ajustes
    col(10.0, vec![updates(a), gallery_list(a)])
}

fn gallery_list(a: &App) -> Value {
    let footer = || row(8.0, vec![
        wrap(&format!("Fuente: {}", a.cfg.registry()), 11.0, "faint"),
        button("Actualizar galería", "ghost", &format!("c:{CMD_GALLERY_LOAD}")),
    ]);
    match &a.gallery {
        Gallery::NotLoaded | Gallery::Loading => col(10.0, vec![text("Cargando la galería…", 13.0, 400, "dim")]),
        Gallery::Failed(e) => col(10.0, vec![
            text("No se pudo cargar la galería", 14.0, 600, "warn"),
            wrap(e, 12.0, "dim"),
            button("Reintentar", "primary", &format!("c:{CMD_GALLERY_LOAD}")),
        ]),
        Gallery::Ready(entries) => {
            let mut v: Vec<Value> = entries.iter().enumerate().map(|(k, e)| {
                let inst = a.installed.iter().find(|i| i.manifest.id == e.id).map(|i| i.manifest.version.clone());
                let act = format!("c:{}", CMD_GALLERY + k as u32);
                let btn = match inst {
                    Some(v) if v == e.version => json!({"t":"button","label":"Instalado","icon":"\u{E73E}","style":"disabled"}),
                    _ if package::needs_app(&e.min_app).is_some() => json!({"t":"button","label":"Actualiza la app","icon":"\u{E895}","style":"disabled"}),
                    Some(_) => button("Actualizar", "primary", &act),
                    None => json!({"t":"button","label":"Instalar","icon":"\u{E896}","style":"primary","action":act}),
                };
                card(vec![row(12.0, vec![
                    icon(glyph(&e.icon), 22.0, "accent"),
                    col(3.0, [
                        row(8.0, vec![
                            text(&e.name, 15.0, 600, "fg"),
                            text(&format!("v{}  ·  {}", e.version, e.author), 11.0, 400, "faint"),
                        ]),
                        wrap(&e.description, 12.0, "dim"),
                    ].into_iter().chain(package::needs_app(&e.min_app).map(|v|
                        wrap(&format!("Necesita DeskGadgets {v} o posterior. Actualiza la app arriba y después instala el gadget."), 12.0, "warn"))).collect()),
                    btn,
                ])])
            }).collect();
            if entries.is_empty() {
                v.push(text("La galería está vacía.", 13.0, 400, "dim"));
            }
            v.push(guide());
            v.push(footer());
            col(10.0, v)
        }
    }
}

fn guide() -> Value {
    setting("Crea tu propio gadget", "Guía paso a paso con un ejemplo en Rust, los permisos, los componentes y cómo publicarlo.", button("Ver la guía", "ghost", &format!("c:{CMD_GUIDE}")))
}

fn setting(title: &str, desc: &str, control: Value) -> Value {
    card(vec![row(12.0, vec![
        json!({"t":"col","gap":2,"flex":1,"children":[text(title, 14.0, 600, "fg"), wrap(desc, 12.0, "dim")]}),
        control,
    ])])
}

fn settings(a: &App) -> Value {
    let gaps: Vec<Value> = GAPS.iter().map(|g| json!({"t":"button","label":format!("{g}"),"style":"ghost","w":36,
        "selected": a.cfg.gap == *g, "action": format!("c:{}", CMD_GAP + *g as u32)})).collect();
    col(10.0, vec![
        text("Colocación", 12.0, 600, "faint"),
        setting("Bloquear todos los gadgets", "Nadie podrá moverlos ni cambiarles el tamaño. También puedes bloquear cada uno en Instalados.", toggle(a.cfg.lock_all, &format!("c:{CMD_LOCK_ALL}"))),
        setting("Acoplar automáticamente", "Al mover o cambiar el tamaño, se alinean entre sí y con los bordes de la pantalla. Mantén Alt para moverlos libremente.", toggle(a.cfg.snap, &format!("c:{CMD_SNAP}"))),
        setting("Espaciado", "Separación entre gadgets acoplados y con el borde de la pantalla, en píxeles.", row(4.0, gaps)),
        setting("Organizar gadgets", "Los pone en columna, en la esquina superior derecha de su monitor. Los bloqueados no se mueven.", button("Organizar", "primary", &format!("c:{CMD_ARRANGE}"))),
        text("Actualizaciones", 12.0, 600, "faint"),
        updates(a),
        setting("Buscar actualizaciones automáticamente", "Cada 6 horas comprueba si hay una versión nueva de DeskGadgets o de tus gadgets, y te avisa con una notificación de Windows. La app nueva se descarga sola.", toggle(a.cfg.auto_update, &format!("c:{CMD_UPDATE_AUTO}"))),
        text("General", 12.0, 600, "faint"),
        setting("Iniciar con Windows", "Abre DeskGadgets al iniciar sesión.", toggle(autostart(), &format!("c:{CMD_AUTOSTART}"))),
        setting("Ocultar gadgets", "Esconde todos los gadgets sin cerrarlos; dejan de actualizarse mientras tanto. Atajo: Ctrl+Alt+G, desde cualquier app.", toggle(a.hidden, &format!("c:{CMD_SHOW_ALL}"))),
        setting("Ocultar durante juegos y pantalla completa", "Cuando un juego o un vídeo ocupa toda la pantalla, se ocultan los gadgets de ese monitor; los de los demás monitores siguen visibles. Vuelven al salir.", toggle(a.cfg.hide_fullscreen, &format!("c:{CMD_FULLSCREEN}"))),
        setting("Instalar desde archivo", "Instala un gadget .wasm de tu equipo. Se te mostrarán sus permisos antes.", button("Elegir archivo…", "ghost", &format!("c:{CMD_INSTALL_FILE}"))),
        guide(),
        setting("Carpeta de gadgets", &gadgets_dir().display().to_string(), button("Abrir", "ghost", &format!("c:{CMD_OPEN_FOLDER}"))),
        setting("Actualizar ahora", "Pide datos nuevos a todos los gadgets.", button("Actualizar", "ghost", &format!("c:{CMD_REFRESH}"))),
        setting(&format!("DeskGadgets v{}", env!("CARGO_PKG_VERSION")), "Código abierto (MIT).", button("GitHub", "ghost", &format!("c:{CMD_ABOUT}"))),
        row(8.0, vec![spacer(), button("Salir de DeskGadgets", "danger", &format!("c:{CMD_EXIT}"))]),
    ])
}

fn updates(a: &App) -> Value {
    let current = env!("CARGO_PKG_VERSION");
    let check = || button("Buscar ahora", "ghost", &format!("c:{CMD_UPDATE_CHECK}"));
    let busy = |l: &str| json!({"t":"button","label":l,"style":"disabled"});
    let (desc, control) = match &a.update {
        Update::Idle => (format!("Tienes la versión {current}."), check()),
        Update::Checking => (format!("Tienes la versión {current}. Buscando versiones nuevas…"), busy("Buscando…")),
        Update::UpToDate => (format!("Tienes la última versión ({current})."), check()),
        Update::Downloading(v) => (format!("Descargando la versión {v}…"), busy("Descargando…")),
        Update::Ready(v, _) => (format!("La versión {v} está descargada y verificada. Al instalarla, DeskGadgets se cerrará y volverá a abrirse."), button(&format!("Instalar {v}"), "primary", &format!("c:{CMD_UPDATE_INSTALL}"))),
        Update::Failed(e) => (format!("No se pudo comprobar: {e}"), button("Reintentar", "ghost", &format!("c:{CMD_UPDATE_CHECK}"))),
    };
    setting("Versión de DeskGadgets", &desc, control)
}

pub fn repo_url() -> &'static str { REPO_URL }
