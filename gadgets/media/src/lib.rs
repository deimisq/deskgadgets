//! What is playing in any app that reports to Windows (Spotify, browsers, the media player...), with controls.
use gadget_sdk::{host, json, ui::*, Value};

gadget_sdk::gadget!(r#"{"id":"media","name":"Reproductor","version":"0.1.0","author":"DeskGadgets",
  "description":"Lo que suena en Spotify, el navegador u otra app, con pausa, anterior y siguiente",
  "icon":"\uE8D6","interval_ms":1000,"width":300,"permissions":["media"]}"#, update);

fn update() -> Value {
    while let Some(cmd) = host::action() {
        host::call("media.control", &json!({ "cmd": cmd }));
    }
    let m = host::call("media.get", &json!({}));
    if !m.is_object() || m.get("error").is_some() {
        return col(6.0, vec![
            row(8.0, vec![icon("\u{E8D6}", 16.0, "faint"), styled("Nada en reproducción", 14.0, 600, "dim")]),
            with(styled("Reproduce algo en Spotify, el navegador u otra app.", 12.0, 400, "faint"), "wrap", true),
        ]);
    }
    let s = |k: &str| m[k].as_str().unwrap_or("").to_string();
    let b = |k: &str| m[k].as_bool().unwrap_or(false);
    let (pos, dur) = (m["position"].as_f64().unwrap_or(0.0), m["duration"].as_f64().unwrap_or(0.0));
    let playing = b("playing");
    let title = if s("title").is_empty() { "Sin título".to_string() } else { s("title") };
    let artist = [s("artist"), s("album")].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ");

    let mut items = vec![
        row(6.0, vec![
            icon("\u{E8D6}", 13.0, if playing { "accent" } else { "faint" }),
            with(styled(&s("app"), 11.0, 500, "faint"), "flex", 1),
            styled(if playing { "Reproduciendo" } else { "En pausa" }, 11.0, 500, "faint"),
        ]),
        with(styled(&title, 16.0, 600, "fg"), "wrap", true),
    ];
    if !artist.is_empty() {
        items.push(with(styled(&artist, 12.0, 400, "dim"), "wrap", true));
    }
    if dur > 0.0 {
        items.push(with(with(bar(pos / dur, "accent"), "h", 4), "margin_top", 4));
        items.push(row(6.0, vec![
            styled(&clock(pos), 11.0, 400, "faint"),
            with(with(styled(&clock(dur), 11.0, 400, "faint"), "flex", 1), "align", "right"),
        ]));
    }
    let ctl = |glyph: &str, cmd: &str, on: bool| {
        if on { button(glyph, "", cmd) } else { json!({"t":"button","icon":glyph,"style":"disabled"}) }
    };
    items.push(row(8.0, vec![
        col(0.0, vec![]),
        ctl("\u{E892}", "prev", b("can_prev")),
        ctl(if playing { "\u{E769}" } else { "\u{E768}" }, "toggle", b("can_toggle")),
        ctl("\u{E893}", "next", b("can_next")),
        col(0.0, vec![]),
    ]));
    col(6.0, items)
}

/// 75 → "1:15", 3725 → "1:02:05".
fn clock(secs: f64) -> String {
    let t = secs.max(0.0) as u64;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t % 3600 / 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_times() {
        assert_eq!(super::clock(75.4), "1:15");
        assert_eq!(super::clock(3725.0), "1:02:05");
        assert_eq!(super::clock(-3.0), "0:00");
    }
}
