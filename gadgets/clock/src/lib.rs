use gadget_sdk::{host, json, ui::*, Value};

gadget_sdk::gadget!(r#"{"id":"clock","name":"Reloj","version":"0.2.0","author":"DeskGadgets",
  "description":"Hora y fecha","icon":"\uE823","interval_ms":1000,"width":260,"permissions":[]}"#, update);

fn update() -> Value {
    let t = host::call("time.now", &json!({}));
    let secs = t["seconds"].as_f64().unwrap_or(0.0);
    col(2.0, vec![
        styled(t["time"].as_str().unwrap_or("--:--"), 46.0, 250, "fg"),
        styled(t["date"].as_str().unwrap_or(""), 14.0, 400, "dim"),
        with(with(bar(secs / 59.0, "accent"), "h", 2), "margin_top", 8),
    ])
}
