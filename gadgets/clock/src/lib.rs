use gadget_sdk::{host, json, ui::*, Value};

gadget_sdk::gadget!(r#"{"id":"clock","name":"Reloj","version":"0.4.0","author":"DeskGadgets",
  "description":"Hora con segundero, fecha, semana actual, número de semana, cuánto queda del día y del año, y cronómetro",
  "icon":"\uE823","interval_ms":1000,"width":280,"permissions":[],
  "settings":[
    {"key":"hora","label":"Formato de hora","type":"choice","options":["Del sistema","24 horas","12 horas"],"default":"Del sistema"},
    {"key":"semana","label":"Mostrar la semana","type":"bool","default":true},
    {"key":"progreso","label":"Mostrar el día y el año","type":"bool","default":true},
    {"key":"crono","label":"Mostrar el cronómetro","type":"bool","default":true}]}"#, update);

const DAYS: [&str; 7] = ["L", "M", "X", "J", "V", "S", "D"];

fn update() -> Value {
    let t = host::call("time.now", &json!({}));
    let n = |k: &str| t[k].as_i64().unwrap_or(0);
    let (h, m, s) = (n("hour"), n("minute"), n("seconds"));
    let (y, mo, d) = (n("year"), n("month").max(1), n("day").max(1));
    let today = days_from_civil(y, mo, d);
    let monday = today - (n("weekday") + 6) % 7; // weekday: 0 = domingo

    let greeting = match h { 6..=11 => "Buenos días", 12..=19 => "Buenas tardes", _ => "Buenas noches" };
    let week: Vec<Value> = (0..7).map(|i| {
        let (_, _, day) = civil_from_days(monday + i);
        let is_today = monday + i == today;
        let color = if is_today { "accent" } else if i >= 5 { "faint" } else { "dim" };
        let mut c = vec![
            with(styled(DAYS[i as usize], 10.0, 600, if is_today { "accent" } else { "faint" }), "align", "center"),
            with(styled(&day.to_string(), 14.0, if is_today { 700 } else { 400 }, color), "align", "center"),
        ];
        if is_today {
            c.push(with(with(bar(1.0, "accent"), "h", 2), "margin_top", 1));
        }
        col(3.0, c)
    }).collect();

    let day_secs = h * 3600 + m * 60 + s;
    let left = 86_400 - day_secs;
    let doy = today - days_from_civil(y, 1, 1) + 1;
    let year_len = days_from_civil(y + 1, 1, 1) - days_from_civil(y, 1, 1);
    let date = t["date"].as_str().unwrap_or("");

    // apps before 0.7 answer settings.get with an error object: every option falls back to its default
    let opts = host::settings();
    let on = |k: &str| opts[k].as_bool().unwrap_or(true);
    let (time, suffix) = match opts["hora"].as_str() {
        Some("24 horas") => (format!("{h:02}:{m:02}"), ""),
        Some("12 horas") => (format!("{}:{m:02}", (h + 11) % 12 + 1), if h < 12 { "a. m." } else { "p. m." }),
        _ => (t["time"].as_str().unwrap_or("--:--").to_string(), ""),
    };

    let mut items = vec![
        styled(greeting, 12.0, 500, "faint"),
        row(6.0, vec![
            styled(&time, 50.0, 250, "fg"),
            with(styled(suffix, 14.0, 500, "dim"), "flex", 1),
            with(ring(s as f64 / 60.0, 54.0, "accent", &format!("{s:02}")), "sub", "seg"),
        ]),
        styled(&capitalize(date), 13.0, 500, "dim"),
    ];
    if on("semana") {
        items.extend([divider(), row(4.0, week)]);
    }
    if on("progreso") {
        items.extend([
            divider(),
            progress("Hoy", day_secs as f64 / 86_400.0, &format!("quedan {} h {:02} min", left / 3600, left % 3600 / 60)),
            progress(&format!("{y}"), doy as f64 / year_len as f64, &format!("día {doy} de {year_len}  ·  semana {}", iso_week(today))),
        ]);
    }
    // older apps cannot send clicks to gadgets: no stopwatch there
    if on("crono") && opts.get("error").is_none() {
        items.extend([divider(), stopwatch(today * 86_400 + day_secs)]);
    }
    col(8.0, items)
}

/// Saved as `{"since": <start, in local seconds>, "acc": <seconds before the last pause>}`; `since` is null while paused.
fn stopwatch(now: i64) -> Value {
    let mut st = host::load();
    if !st.is_object() || st.get("error").is_some() {
        st = json!({ "since": null, "acc": 0 });
    }
    let elapsed = |st: &Value| st["acc"].as_i64().unwrap_or(0) + st["since"].as_i64().map_or(0, |t| (now - t).max(0));
    while let Some(a) = host::action() {
        st = match a.as_str() {
            "crono" if st["since"].is_null() => json!({ "since": now, "acc": elapsed(&st) }),
            "crono" => json!({ "since": null, "acc": elapsed(&st) }),
            "reset" => json!({ "since": null, "acc": 0 }),
            _ => continue,
        };
        host::save(&st);
    }
    let e = elapsed(&st);
    let running = !st["since"].is_null();
    row(6.0, vec![
        icon("\u{E916}", 14.0, if running { "accent" } else { "faint" }),
        with(styled("Cronómetro", 12.0, 500, "dim"), "flex", 1),
        styled(&format!("{:02}:{:02}:{:02}", e / 3600, e % 3600 / 60, e % 60), 15.0, 600, if running || e > 0 { "fg" } else { "faint" }),
        button(if running { "\u{E769}" } else { "\u{E768}" }, "", "crono"),
        button("\u{E72C}", "", "reset"),
    ])
}

fn progress(label: &str, v: f64, detail: &str) -> Value {
    col(4.0, vec![
        row(6.0, vec![
            styled(label, 11.0, 600, "fg"),
            with(with(styled(detail, 11.0, 400, "faint"), "flex", 1), "align", "right"),
        ]),
        with(bar(v, "accent"), "h", 4),
    ])
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Days since 1970-01-01 (proleptic Gregorian), Howard Hinnant's algorithm.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

/// ISO 8601 week: the week belongs to the year of its Thursday.
fn iso_week(days: i64) -> i64 {
    let weekday = (days + 3).rem_euclid(7); // 0 = lunes (1970-01-01 fue jueves)
    let thursday = days - weekday + 3;
    let (ty, _, _) = civil_from_days(thursday);
    (thursday - days_from_civil(ty, 1, 1)) / 7 + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(iso_week(days_from_civil(2026, 12, 14)), 51);
        assert_eq!(iso_week(days_from_civil(2021, 1, 3)), 53); // domingo de la semana 53 de 2020
        assert_eq!(iso_week(days_from_civil(2024, 12, 30)), 1);
        assert_eq!(capitalize("domingo, 14"), "Domingo, 14");
    }
}
