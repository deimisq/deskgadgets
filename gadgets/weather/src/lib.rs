//! Weather for a city the user types, from Open-Meteo (no key needed). Uses only public SDK pieces:
//! `http:<host>` permissions, text/choice options and a link.
use gadget_sdk::{encode, host, ui::*, Value};

gadget_sdk::gadget!(r#"{"id":"weather","name":"Clima","version":"0.1.0","author":"DeskGadgets",
  "description":"Tiempo actual y previsión de tu ciudad. Envía el nombre de la ciudad a Open-Meteo.com",
  "icon":"\uE753","interval_ms":60000,"width":300,
  "permissions":["http:geocoding-api.open-meteo.com","http:api.open-meteo.com","link"],
  "settings":[
    {"key":"ciudad","label":"Ciudad (puedes añadir el país: Córdoba, España)","type":"text"},
    {"key":"unidades","label":"Unidades","type":"choice","options":["°C","°F"],"default":"°C"},
    {"key":"dias","label":"Mostrar los próximos días","type":"bool","default":true}
  ]}"#, update);

fn update() -> Value {
    let s = host::settings();
    let city = s["ciudad"].as_str().unwrap_or("").trim();
    if city.is_empty() {
        return message("¿De qué ciudad?", "Escríbela en el Centro de gadgets, en las opciones de Clima.");
    }
    let name = city.split(',').next().unwrap_or(city).trim();
    let geo = host::http_get(&format!("https://geocoding-api.open-meteo.com/v1/search?count=20&language=es&format=json&name={}", encode(name)), 86_400);
    if let Some(m) = waiting(&geo) {
        return m;
    }
    let Some(place) = find_place(&geo["json"], city) else {
        return message("No encuentro esa ciudad", &format!("Revisa «{city}» en las opciones de Clima."));
    };
    let fahrenheit = s["unidades"] == "°F";
    let units = if fahrenheit { "&temperature_unit=fahrenheit&wind_speed_unit=mph" } else { "" };
    let w = host::http_get(&format!("https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}\
        &current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m,is_day\
        &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&forecast_days=5&timezone=auto{units}",
        place["latitude"], place["longitude"]), 900);
    if let Some(m) = waiting(&w) {
        return m;
    }
    view(place, &w, s["dias"] != false, if fahrenheit { "mph" } else { "km/h" })
}

/// What to show while there is no answer yet, or none could be had.
fn waiting(r: &Value) -> Option<Value> {
    if r["pending"] == true {
        return Some(message("Consultando el tiempo…", "Un momento."));
    }
    r["error"].as_str().map(|e| message("No se pudo consultar el tiempo", &format!("{e}. Se reintenta cada minuto.")))
}

fn message(title: &str, text: &str) -> Value {
    col(6.0, vec![
        row(8.0, vec![icon("\u{E753}", 16.0, "faint"), styled(title, 14.0, 600, "dim")]),
        with(styled(text, 12.0, 400, "faint"), "wrap", true),
    ])
}

/// The first result that matches what the user wrote after the comma (country, its code, or region), if anything.
fn find_place<'a>(geo: &'a Value, city: &str) -> Option<&'a Value> {
    let hint = city.split_once(',').map(|(_, h)| h.trim().to_lowercase()).unwrap_or_default();
    geo["results"].as_array()?.iter().find(|p| {
        let field = |k: &str| p[k].as_str().unwrap_or("").to_lowercase();
        hint.is_empty() || field("country_code") == hint || field("country").contains(&hint) || field("admin1").contains(&hint)
    })
}

fn view(place: &Value, r: &Value, days: bool, wind: &str) -> Value {
    let (now, daily) = (&r["json"]["current"], &r["json"]["daily"]);
    let deg = |v: &Value| v.as_f64().map(|t| format!("{}°", t.round() as i64)).unwrap_or("–".into());
    let num = |v: &Value| v.as_f64().map(|t| (t.round() as i64).to_string()).unwrap_or("–".into());
    let (emoji, sky) = sky(now["weather_code"].as_u64().unwrap_or(3), now["is_day"] != 0);
    let where_ = [&place["name"], &place["country"]].iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(", ");
    let mut items = vec![
        styled(&where_, 12.0, 500, "dim"),
        row(12.0, vec![
            styled(emoji, 40.0, 400, "fg"),
            styled(&deg(&now["temperature_2m"]), 44.0, 300, "fg"),
            col(2.0, vec![
                with(styled(sky, 14.0, 600, "fg"), "wrap", true),
                styled(&format!("Sensación {}", deg(&now["apparent_temperature"])), 12.0, 400, "dim"),
            ]),
        ]),
        styled(&format!("Máx. {}  ·  Mín. {}  ·  Lluvia {} %", deg(&daily["temperature_2m_max"][0]), deg(&daily["temperature_2m_min"][0]),
            num(&daily["precipitation_probability_max"][0])), 12.0, 400, "dim"),
        styled(&format!("Humedad {} %  ·  Viento {} {wind}", num(&now["relative_humidity_2m"]), num(&now["wind_speed_10m"])), 12.0, 400, "dim"),
    ];
    if days {
        let center = |v: Value| with(v, "align", "center");
        let next = (1..5).map(|i| col(3.0, vec![
            center(styled(weekday(daily["time"][i].as_str().unwrap_or("")), 11.0, 600, "faint")),
            center(styled(self::sky(daily["weather_code"][i].as_u64().unwrap_or(3), true).0, 20.0, 400, "fg")),
            center(styled(&deg(&daily["temperature_2m_max"][i]), 13.0, 600, "fg")),
            center(styled(&deg(&daily["temperature_2m_min"][i]), 12.0, 400, "faint")),
        ])).collect();
        items.push(with(divider(), "margin_top", 4));
        items.push(row(4.0, next));
    }
    let age = r["age_s"].as_u64().unwrap_or(0) / 60;
    let when = if age < 1 { "ahora".into() } else if age < 120 { format!("hace {age} min") } else { format!("hace {} h", age / 60) };
    items.push(row(6.0, vec![
        // stale data (offline): make its age stand out
        with(styled(&format!("Actualizado {when}"), 10.0, 400, if age > 60 { "warn" } else { "faint" }), "flex", 1),
        link(styled("Open-Meteo.com", 10.0, 400, "faint"), "https://open-meteo.com/"),
    ]));
    col(6.0, items)
}

/// WMO weather code → emoji and description.
fn sky(code: u64, day: bool) -> (&'static str, &'static str) {
    match code {
        0 => (if day { "☀️" } else { "🌙" }, "Despejado"),
        1 => (if day { "🌤️" } else { "🌙" }, "Casi despejado"),
        2 => (if day { "⛅" } else { "☁️" }, "Parcialmente nublado"),
        45 | 48 => ("🌫️", "Niebla"),
        51..=57 => ("🌦️", "Llovizna"),
        61..=67 => ("🌧️", "Lluvia"),
        71..=77 => ("🌨️", "Nieve"),
        80..=82 => ("🌧️", "Chubascos"),
        85 | 86 => ("🌨️", "Chubascos de nieve"),
        95..=99 => ("⛈️", "Tormenta"),
        _ => ("☁️", "Nublado"),
    }
}

/// "2026-12-24" → "Jue".
fn weekday(date: &str) -> &'static str {
    let p: Vec<usize> = date.split('-').filter_map(|x| x.parse().ok()).collect();
    let [y, m @ 1..=12, d] = p[..] else { return "" };
    let y = if m < 3 { y.saturating_sub(1) } else { y };
    let k = (y + y / 4 - y / 100 + y / 400 + [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][m - 1] + d) % 7;
    ["Dom", "Lun", "Mar", "Mié", "Jue", "Vie", "Sáb"][k]
}

#[cfg(test)]
mod tests {
    use super::*;
    use gadget_sdk::json;

    #[test]
    fn picks_the_city_the_user_means() {
        let geo = json!({"results": [
            {"name": "Córdoba", "country": "Argentina", "country_code": "AR", "admin1": "Provincia de Córdoba"},
            {"name": "Córdoba", "country": "España", "country_code": "ES", "admin1": "Andalucía"}]});
        assert_eq!(find_place(&geo, "Córdoba").unwrap()["country"], "Argentina");
        for c in ["Córdoba, españa", "Córdoba,ES", "Córdoba, Andalucía"] {
            assert_eq!(find_place(&geo, c).unwrap()["country"], "España", "{c}");
        }
        assert!(find_place(&geo, "Córdoba, Francia").is_none());
        assert!(find_place(&json!({}), "Nada").is_none());
    }

    #[test]
    fn names_days() {
        assert_eq!((weekday("2026-12-24"), weekday("2028-02-29"), weekday("x")), ("Jue", "Mar", ""));
    }

    #[test]
    fn survives_an_unexpected_answer() {
        view(&json!({}), &json!({"json": {"current": null}}), true, "km/h");
    }
}
