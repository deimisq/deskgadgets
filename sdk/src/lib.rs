//! SDK for DeskGadgets gadgets.
//!
//! A gadget is a WebAssembly module that the app calls every `interval_ms`.
//! On each call it reads data from the host (`host::call`) and returns a UI tree
//! (see `ui`) that the app draws. See README.md for the full ABI.
//!
//! ```ignore
//! gadget_sdk::gadget!(r#"{"id":"hello","name":"Hola","version":"0.1.0","author":"yo",
//!     "interval_ms":1000,"permissions":[]}"#, update);
//! fn update() -> gadget_sdk::Value { gadget_sdk::ui::text("Hola") }
//! ```
pub use serde_json::{json, Value};

pub mod host {
    use serde_json::Value;

    #[cfg(target_arch = "wasm32")]
    #[link(wasm_import_module = "host")]
    unsafe extern "C" {
        #[link_name = "call"]
        fn host_call(method: *const u8, method_len: usize, args: *const u8, args_len: usize) -> usize;
        #[link_name = "take"]
        fn host_take(dst: *mut u8);
        #[link_name = "ui"]
        fn host_ui(ptr: *const u8, len: usize);
    }

    /// Calls a host capability, e.g. `call("system.stats", &json!({}))`.
    /// Returns `{"error": "..."}` when the method is unknown or not allowed by the manifest permissions.
    #[cfg(target_arch = "wasm32")]
    pub fn call(method: &str, args: &Value) -> Value {
        let a = args.to_string();
        let len = unsafe { host_call(method.as_ptr(), method.len(), a.as_ptr(), a.len()) };
        let mut buf = vec![0u8; len];
        unsafe { host_take(buf.as_mut_ptr()) };
        serde_json::from_slice(&buf).unwrap_or(Value::Null)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn call(_method: &str, _args: &Value) -> Value {
        Value::Null // native builds (unit tests) have no host
    }

    #[doc(hidden)]
    pub fn submit(ui: &Value) {
        #[cfg(target_arch = "wasm32")]
        {
            let s = ui.to_string();
            unsafe { host_ui(s.as_ptr(), s.len()) }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = ui;
    }

    pub fn log(msg: &str) {
        call("log", &Value::String(msg.into()));
    }

    /// The next click on an element of this gadget that has an `action` (see `ui::button`), if any.
    /// After a click the app calls `update` right away, so read it there.
    pub fn action() -> Option<String> {
        call("ui.action", &Value::Null).as_str().map(str::to_string)
    }

    /// The values of the options declared in the manifest's `settings`, keyed by `key`.
    /// Apps older than 0.7 return an error object: read each value with a default.
    pub fn settings() -> Value {
        call("settings.get", &Value::Null)
    }

    /// The value last given to `save` (null if none). Kept on disk between runs, up to 64 KB.
    pub fn load() -> Value {
        call("storage.get", &Value::Null)
    }

    pub fn save(v: &Value) {
        call("storage.set", &serde_json::json!({ "value": v }));
    }

    /// Shows a Windows notification signed with the gadget's name (permission `notify`, app 0.10+).
    /// At most one every 30 s: returns false if it was not shown.
    pub fn notify(title: &str, text: &str) -> bool {
        call("notify.show", &serde_json::json!({ "title": title, "text": text }))["ok"] == true
    }

    /// Reads an https address (permission `http:<host>`, app 0.12+). Never waits: call it on every update with
    /// the same `url`. Returns `{"pending":true}` until the first answer arrives (then `update` runs again),
    /// `{"error":"..."}`, or `{"status":200,"json":...,"age_s":n}` (`"body"` instead of `"json"` if it is not JSON).
    /// The answer is reused for `max_age_s` seconds. For headers, use `call("http.get", ...)`.
    pub fn http_get(url: &str, max_age_s: u32) -> Value {
        call("http.get", &serde_json::json!({ "url": url, "max_age_s": max_age_s }))
    }
}

/// Percent-encodes a value for a URL: `encode("São Paulo")` → `S%C3%A3o%20Paulo`.
pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[test]
fn encodes_url_values() {
    assert_eq!(encode("São Paulo&a=1"), "S%C3%A3o%20Paulo%26a%3D1");
}

/// Builders for the UI tree. Every node is plain JSON, so you can also write it by hand.
/// Colors: palette names (`fg`, `dim`, `faint`, `accent`, `good`, `warn`, `bad`) or `#RRGGBB[AA]`.
pub mod ui {
    use serde_json::{json, Value};

    /// Vertical stack.
    pub fn col(gap: f32, children: Vec<Value>) -> Value { json!({"t":"col","gap":gap,"children":children}) }
    /// Horizontal stack; children with `"flex"` share the free width (bars, sparks and cols flex by default).
    pub fn row(gap: f32, children: Vec<Value>) -> Value { json!({"t":"row","gap":gap,"children":children}) }
    pub fn text(v: &str) -> Value { json!({"t":"text","v":v}) }
    /// Text with size (DIPs), weight (100-900) and color.
    pub fn styled(v: &str, size: f32, weight: u32, color: &str) -> Value {
        json!({"t":"text","v":v,"size":size,"weight":weight,"color":color})
    }
    /// Glyph from the Segoe Fluent Icons font, e.g. `"\u{E962}"` (mouse).
    pub fn icon(glyph: &str, size: f32, color: &str) -> Value { json!({"t":"icon","v":glyph,"size":size,"color":color}) }
    /// Progress bar, `v` in 0..=1.
    pub fn bar(v: f64, color: &str) -> Value { json!({"t":"bar","v":v,"color":color}) }
    /// Circular gauge, `v` in 0..=1, with a label in the center.
    pub fn ring(v: f64, size: f32, color: &str, label: &str) -> Value {
        json!({"t":"ring","v":v,"size":size,"color":color,"label":label})
    }
    /// Line chart of values in 0..=1 (oldest first).
    pub fn spark(values: &[f64], color: &str) -> Value { json!({"t":"spark","values":values,"color":color}) }
    pub fn divider() -> Value { json!({"t":"divider"}) }
    /// Clickable button; a click reaches the gadget as `host::action() == Some(action)`.
    /// `icon` is a Segoe Fluent Icons glyph, `label` may be empty.
    pub fn button(icon: &str, label: &str, action: &str) -> Value {
        let mut b = json!({"t":"button","style":"ghost","action":action});
        if !icon.is_empty() { b["icon"] = icon.into(); }
        if !label.is_empty() { b["label"] = label.into(); }
        b
    }
    /// Makes a node open an https page in the browser when clicked (permission `link`, app 0.12+).
    pub fn link(node: Value, url: &str) -> Value { with(node, "action", format!("open:{url}")) }
    /// Sets a property on a node: `with(text("x"), "align", "right")`.
    pub fn with(mut node: Value, key: &str, v: impl Into<Value>) -> Value {
        node[key] = v.into();
        node
    }
    /// Green / amber / red for a level in 0..=1 where high is good (battery) or bad (CPU).
    pub fn level_color(v: f64, high_is_good: bool) -> &'static str {
        let bad = if high_is_good { 1.0 - v } else { v };
        if bad > 0.85 { "bad" } else if bad > 0.65 { "warn" } else { "good" }
    }
}

#[doc(hidden)]
pub const fn bytes<const N: usize>(s: &str) -> [u8; N] {
    let b = s.as_bytes();
    let mut a = [0u8; N];
    let mut i = 0;
    while i < N {
        a[i] = b[i];
        i += 1;
    }
    a
}

/// Declares the gadget: embeds the JSON manifest in the wasm `gadget` custom section
/// and exports `update`, which the app calls every `interval_ms`.
#[macro_export]
macro_rules! gadget {
    ($manifest:literal, $update:path) => {
        const __GADGET_MANIFEST_STR: &str = $manifest;
        #[used]
        #[unsafe(link_section = "gadget")]
        static __GADGET_MANIFEST: [u8; __GADGET_MANIFEST_STR.len()] =
            $crate::bytes::<{ __GADGET_MANIFEST_STR.len() }>(__GADGET_MANIFEST_STR);

        #[unsafe(export_name = "update")]
        pub extern "C" fn __gadget_update() {
            let ui: $crate::Value = $update();
            $crate::host::submit(&ui);
        }
    };
}
