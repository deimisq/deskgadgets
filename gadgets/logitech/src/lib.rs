//! Logitech devices through the local G HUB service.
use gadget_sdk::{host, json, ui::*, Value};

gadget_sdk::gadget!(r#"{"id":"logitech","name":"Logitech","version":"0.2.0","author":"DeskGadgets",
  "description":"Batería, autonomía, carga y conexión de tus dispositivos Logitech (vía G HUB)",
  "icon":"\uE772","interval_ms":30000,"width":300,"permissions":["logitech"]}"#, update);

pub struct Device {
    name: String,
    kind: String,
    connection: String,
    online: bool,
    battery: Option<Battery>,
}

pub struct Battery {
    percent: f64,
    hours_left: Option<f64>,
    full_life: Option<f64>,
    charging: bool,
    full: bool,
    critical: bool,
}

fn update() -> Value {
    let list = host::call("logitech.get", &json!({"path": "/devices/list"}));
    let mut items = vec![row(6.0, vec![
        icon("\u{E772}", 13.0, "accent"),
        with(styled("Logitech", 12.0, 600, "dim"), "flex", 1),
        styled("G HUB", 11.0, 400, "faint"),
    ])];
    let Some(infos) = list["deviceInfos"].as_array() else {
        items.push(styled("G HUB no está abierto", 13.0, 400, "warn"));
        return col(12.0, items);
    };
    for info in infos {
        let id = info["id"].as_str().unwrap_or_default();
        let batt = if info["state"] == "ACTIVE" && info["capabilities"]["hasBatteryStatus"] == true {
            host::call("logitech.get", &json!({"path": format!("/battery/{id}/state")}))
        } else {
            Value::Null
        };
        items.push(device_view(&parse(info, &batt)));
    }
    if infos.is_empty() {
        items.push(styled("No hay dispositivos", 13.0, 400, "dim"));
    }
    col(12.0, items)
}

pub fn parse(info: &Value, batt: &Value) -> Device {
    let s = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
    Device {
        name: s(&info["givenName"]).or(s(&info["displayName"])).unwrap_or("?".into()),
        kind: s(&info["deviceType"]).unwrap_or_default(),
        connection: s(&info["displayConnectionType"]).or(s(&info["connectionType"])).unwrap_or_default(),
        online: info["state"] == "ACTIVE",
        battery: batt["percentage"].as_f64().map(|p| Battery {
            percent: p,
            hours_left: batt["mileage"].as_f64().filter(|h| *h > 0.0),
            full_life: batt["maxLifeSpan"].as_f64().filter(|h| *h > 0.0),
            charging: batt["charging"] == true,
            full: batt["fullyCharged"] == true,
            critical: batt["criticalLevel"] == true,
        }),
    }
}

fn device_view(d: &Device) -> Value {
    let glyph = match d.kind.as_str() {
        "MOUSE" => "\u{E962}",
        "HEADSET" => "\u{E7F6}",
        "KEYBOARD" => "\u{E765}",
        _ => "\u{E772}",
    };
    let (gauge, status, status_color, detail) = match (&d.battery, d.online) {
        (_, false) => (
            with(ring(0.0, 52.0, "faint", "—"), "label_color", "faint"),
            "Apagado o fuera de alcance".to_string(), "faint", None,
        ),
        (None, true) => (
            with(icon(glyph, 24.0, "dim"), "w", 52),
            "Conectado".to_string(), "good", None,
        ),
        (Some(b), true) => {
            let v = b.percent / 100.0;
            let color = if b.charging { "accent" } else { level_color(v, true) };
            let (status, sc) = if b.full {
                ("Carga completa".into(), "good")
            } else if b.charging {
                ("\u{26A1} Cargando".into(), "accent")
            } else if b.critical {
                ("Batería crítica: cárgalo".into(), "bad")
            } else {
                (b.hours_left.map(|h| format!("{} restantes", duration(h))).unwrap_or("En uso".into()), "fg")
            };
            let detail = b.full_life.map(|h| format!("Carga completa ≈ {}", duration(h)));
            (ring(v, 52.0, color, &format!("{:.0}%", b.percent)), status, sc, detail)
        }
    };
    let mut info = vec![
        row(6.0, vec![icon(glyph, 13.0, "dim"), styled(&d.name, 14.0, 600, "fg")]),
        styled(&status, 12.0, 400, status_color),
    ];
    let mut meta: Vec<String> = Vec::new();
    if !d.connection.is_empty() {
        meta.push(d.connection.clone());
    }
    meta.extend(detail);
    if !meta.is_empty() {
        info.push(styled(&meta.join(" · "), 11.0, 400, "faint"));
    }
    row(12.0, vec![gauge, col(2.0, info)])
}

fn duration(h: f64) -> String {
    if h < 1.0 { format!("{:.0} min", h * 60.0) } else { format!("{h:.0} h") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ghub_payloads() {
        let mouse = json!({"id":"dev5","state":"ACTIVE","displayName":"G703 LIGHTSPEED","givenName":"",
            "deviceType":"MOUSE","displayConnectionType":"LIGHTSPEED"});
        let batt = json!({"percentage":34,"mileage":11.72,"maxLifeSpan":34.47,"charging":false});
        let d = parse(&mouse, &batt);
        let b = d.battery.as_ref().unwrap();
        assert_eq!((d.name.as_str(), d.online, b.percent, b.charging), ("G703 LIGHTSPEED", true, 34.0, false));
        assert_eq!(duration(b.hours_left.unwrap()), "12 h");

        let headset = json!({"state":"BLOCKED","displayName":"G522","givenName":"Casco","deviceType":"HEADSET"});
        let d = parse(&headset, &Value::Null);
        assert!(!d.online && d.battery.is_none() && d.name == "Casco");
        assert_eq!(duration(0.5), "30 min");
    }
}
