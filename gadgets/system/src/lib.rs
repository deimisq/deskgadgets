use gadget_sdk::{host, json, ui::*, Value};
use std::collections::VecDeque;
use std::sync::Mutex;

gadget_sdk::gadget!(r#"{"id":"system","name":"Sistema","version":"0.5.0","author":"DeskGadgets",
  "description":"CPU, GPU, memoria, batería, discos, red y tiempo encendido, con las secciones que elijas","icon":"\uE950","interval_ms":2000,"width":280,
  "permissions":["system"],
  "settings":[
    {"key":"bateria","label":"Mostrar la batería, si el equipo tiene","type":"bool","default":true},
    {"key":"gpu","label":"Mostrar la GPU","type":"bool","default":true},
    {"key":"discos","label":"Mostrar los discos","type":"bool","default":true},
    {"key":"red","label":"Mostrar la red","type":"bool","default":true},
    {"key":"encendido","label":"Mostrar el tiempo encendido","type":"bool","default":true}]}"#, update);

static CPU_HISTORY: Mutex<VecDeque<f64>> = Mutex::new(VecDeque::new());

fn update() -> Value {
    let s = host::call("system.stats", &json!({}));
    if s.get("error").is_some() {
        return styled(s["error"].as_str().unwrap_or("error"), 13.0, 400, "bad");
    }
    let opts = host::settings(); // an error object on apps before 0.7: everything is shown
    let show = |k: &str| opts[k].as_bool().unwrap_or(true);
    let cpu = s["cpu"].as_f64().unwrap_or(0.0) / 100.0;
    let ram_used = s["ram_used"].as_f64().unwrap_or(0.0);
    let ram_total = s["ram_total"].as_f64().unwrap_or(1.0).max(1.0);
    let ram = ram_used / ram_total;

    let mut h = CPU_HISTORY.lock().unwrap();
    h.push_back(cpu);
    if h.len() > 40 {
        h.pop_front();
    }
    let hist: Vec<f64> = h.iter().copied().collect();

    let mut items = vec![
        header("\u{E950}", "Sistema"),
        row(14.0, vec![
            with(ring(cpu, 64.0, level_color(cpu, false), &pct(cpu)), "sub", "CPU"),
            with(ring(ram, 64.0, level_color(ram, false), &pct(ram)), "sub", "RAM"),
            col(4.0, vec![
                styled("Uso de CPU", 11.0, 400, "faint"),
                with(spark(&hist, "accent"), "h", 30),
                styled(&format!("{:.1} / {:.0} GB", ram_used / 1_073_741_824.0, ram_total / 1_073_741_824.0), 11.0, 400, "dim"),
            ]),
        ]),
    ];
    // null on PCs without a battery, missing on apps before 0.11
    if s["battery"].is_object() && show("bateria") {
        items.push(divider());
        items.push(battery_view(&s["battery"]));
    }
    // older hosts send no "gpu": the section is simply left out
    if let Some(g) = s["gpu"].as_object().filter(|_| show("gpu")) {
        items.push(divider());
        let load = g["load"].as_f64().unwrap_or(0.0) / 100.0;
        let vram_total = g["vram_total"].as_f64().unwrap_or(0.0);
        let vram_used = g["vram_used"].as_f64().unwrap_or(0.0);
        let mut gpu = vec![
            row(6.0, vec![
                icon("\u{E7F4}", 13.0, "dim"),
                with(styled(g["name"].as_str().unwrap_or("GPU"), 13.0, 600, "fg"), "flex", 1),
                styled(&pct(load), 13.0, 600, "fg"),
            ]),
            bar(load, level_color(load, false)),
        ];
        if vram_total > 0.0 {
            let v = (vram_used / vram_total).clamp(0.0, 1.0);
            gpu.push(row(6.0, vec![
                styled("VRAM", 11.0, 400, "faint"),
                with(styled(&format!("{} de {}", gb(vram_used), gb(vram_total)), 11.0, 400, "dim"), "flex", 1),
            ]));
            gpu.push(bar(v, level_color(v, false)));
        }
        items.push(col(5.0, gpu));
    }
    let disks = s["disks"].as_array().into_iter().flatten().filter(|_| show("discos"));
    for (k, d) in disks.enumerate() {
        if k == 0 {
            items.push(divider());
        }
        let total = d["total"].as_f64().unwrap_or(1.0).max(1.0);
        let free = d["free"].as_f64().unwrap_or(0.0);
        let used = 1.0 - free / total;
        items.push(col(5.0, vec![
            row(6.0, vec![
                icon("\u{EDA2}", 13.0, "dim"),
                styled(d["name"].as_str().unwrap_or("?"), 13.0, 600, "fg"),
                with(styled(&format!("{} libres de {}", gb(free), gb(total)), 12.0, 400, "dim"), "flex", 1),
            ]),
            bar(used, level_color(used, false)),
        ]));
    }
    let (net, up) = (show("red"), show("encendido"));
    if net || up {
        items.push(divider());
    }
    if net { items.push(row(8.0, vec![
        icon("\u{E896}", 13.0, "good"),
        with(styled(&rate(s["net_down"].as_f64().unwrap_or(0.0)), 12.0, 400, "fg"), "flex", 1),
        icon("\u{E898}", 13.0, "accent"),
        with(styled(&rate(s["net_up"].as_f64().unwrap_or(0.0)), 12.0, 400, "fg"), "flex", 1),
    ])); }
    if up { items.push(row(8.0, vec![
        icon("\u{E7E8}", 13.0, "dim"),
        styled(&format!("Encendido {}", uptime(s["uptime_s"].as_u64().unwrap_or(0))), 12.0, 400, "dim"),
    ])); }
    col(10.0, items)
}

fn battery_view(b: &Value) -> Value {
    let v = b["percent"].as_f64().unwrap_or(0.0) / 100.0;
    let charging = b["charging"] == true;
    col(5.0, vec![
        row(6.0, vec![
            icon(if charging { "\u{E83E}" } else { "\u{E83F}" }, 13.0, "dim"),
            styled("Batería", 13.0, 600, "fg"),
            with(styled(&battery_status(b), 12.0, 400, "dim"), "flex", 1),
            styled(&pct(v), 13.0, 600, "fg"),
        ]),
        bar(v, if charging { "accent" } else { level_color(v, true) }),
    ])
}
fn battery_status(b: &Value) -> String {
    match b["seconds_left"].as_u64() {
        _ if b["charging"] == true => "Cargando".into(),
        _ if b["plugged"] == true => "Conectada a la corriente".into(),
        Some(s) => format!("Quedan {}", uptime(s)),
        None => "En uso".into(),
    }
}
fn header(glyph: &str, title: &str) -> Value {
    row(6.0, vec![icon(glyph, 13.0, "accent"), styled(title, 12.0, 600, "dim")])
}
fn pct(v: f64) -> String { format!("{:.0}%", v * 100.0) }
fn gb(bytes: f64) -> String {
    let g = bytes / 1_073_741_824.0;
    if g >= 1000.0 { format!("{:.1} TB", g / 1024.0) } else if g >= 100.0 { format!("{g:.0} GB") } else { format!("{g:.1} GB") }
}
fn rate(bps: f64) -> String {
    if bps >= 1_048_576.0 { format!("{:.1} MB/s", bps / 1_048_576.0) } else { format!("{:.0} KB/s", bps / 1024.0) }
}
fn uptime(s: u64) -> String {
    let (d, h, m) = (s / 86400, s / 3600 % 24, s / 60 % 60);
    if d > 0 { format!("{d} d {h} h") } else { format!("{h} h {m} min") }
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats() {
        assert_eq!(super::gb(512.0 * 1_073_741_824.0), "512 GB");
        assert_eq!(super::rate(2.5 * 1_048_576.0), "2.5 MB/s");
        assert_eq!(super::uptime(90061), "1 d 1 h");
        let st = |charging: bool, plugged: bool, left: Option<u64>| super::battery_status(&super::json!({"percent": 50, "charging": charging, "plugged": plugged, "seconds_left": left}));
        assert_eq!(st(false, false, Some(12000)), "Quedan 3 h 20 min");
        assert_eq!(st(false, false, None), "En uso");
        assert_eq!(st(true, true, None), "Cargando");
        assert_eq!(st(false, true, None), "Conectada a la corriente");
    }
}
