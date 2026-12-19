//! Gadget packages: a single `.wasm` file whose `gadget` custom section holds the JSON manifest.
use crate::caps::PERMISSIONS;
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::System::Com::Urlmon::URLDownloadToFileW;

#[derive(Deserialize, Clone, Debug)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_interval")]
    pub interval_ms: u64,
    #[serde(default = "default_width")]
    pub width: f32,
    #[serde(default)]
    pub permissions: Vec<String>,
    /// Segoe Fluent Icons glyph shown in the gadget center.
    #[serde(default)]
    pub icon: String,
    /// Options shown in the gadget center; the gadget reads their values with `settings.get`.
    #[serde(default)]
    pub settings: Vec<Setting>,
    /// Oldest DeskGadgets version the gadget works with ("" = any).
    #[serde(default)]
    pub min_app: String,
}

/// The app version a gadget asks for, when this app is older than that.
pub fn needs_app(min_app: &str) -> Option<&str> {
    crate::update::newer(min_app, env!("CARGO_PKG_VERSION")).then_some(min_app)
}

#[derive(Deserialize, Clone, Debug)]
pub struct Setting {
    pub key: String,
    pub label: String,
    /// "bool" (a switch) or "choice" (one of `options`).
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub default: Value,
}

impl Setting {
    /// `v` if it is valid for this setting, else the default (or false / the first option).
    pub fn value(&self, v: Option<&Value>) -> Value {
        let ok = |v: &Value| if self.kind == "bool" { v.is_boolean() } else { v.as_str().is_some_and(|s| self.options.iter().any(|o| o == s)) };
        match v.filter(|v| ok(v)).or(Some(&self.default).filter(|v| ok(v))) {
            Some(v) => v.clone(),
            None if self.kind == "bool" => Value::Bool(false),
            None => Value::String(self.options[0].clone()),
        }
    }
}

impl Manifest {
    /// Every setting's value, from the user's saved ones.
    pub fn settings_values(&self, saved: &serde_json::Map<String, Value>) -> Value {
        Value::Object(self.settings.iter().map(|s| (s.key.clone(), s.value(saved.get(&s.key)))).collect())
    }
}
fn default_interval() -> u64 { 2000 }
fn default_width() -> f32 { 280.0 }

/// Entry of the online gallery (`registry/index.json` in the GitHub repo).
#[derive(Deserialize, Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon: String,
    /// See `Manifest::min_app`; written by build.ps1 so the gallery can tell before downloading.
    #[serde(default)]
    pub min_app: String,
}

pub struct Installed {
    pub manifest: Manifest,
    pub path: PathBuf,
}

/// Reads and validates the manifest. This is the trust boundary for third-party packages.
pub fn manifest(wasm: &[u8]) -> Result<Manifest, String> {
    let section = custom_section(wasm, "gadget").ok_or("no es un gadget (falta la sección 'gadget')")?;
    let mut m: Manifest = serde_json::from_slice(section).map_err(|e| format!("manifiesto inválido: {e}"))?;
    if m.id.is_empty() || m.id.len() > 64 || !m.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_') {
        return Err(format!("id inválido: '{}' (usa a-z, 0-9, - o _)", m.id));
    }
    if let Some(v) = needs_app(&m.min_app) {
        return Err(format!("necesita DeskGadgets {v} o posterior: actualiza la app primero"));
    }
    if let Some(p) = m.permissions.iter().find(|p| !PERMISSIONS.iter().any(|(k, _)| k == p)) {
        return Err(format!("permiso desconocido: '{p}' (puede que necesite una versión más nueva de DeskGadgets)"));
    }
    if m.settings.len() > 16 {
        return Err("demasiadas opciones (máximo 16)".into());
    }
    for st in &m.settings {
        let options_ok = if st.kind == "choice" { (1..=8).contains(&st.options.len()) } else { st.kind == "bool" };
        if st.key.is_empty() || st.key.len() > 32 || st.label.is_empty() || !options_ok {
            return Err(format!("opción inválida: '{}' (type \"bool\", o \"choice\" con 1 a 8 options)", st.key));
        }
    }
    m.interval_ms = m.interval_ms.clamp(250, 3_600_000);
    m.width = m.width.clamp(120.0, 640.0);
    Ok(m)
}

fn custom_section<'a>(b: &'a [u8], wanted: &str) -> Option<&'a [u8]> {
    fn leb(b: &[u8], i: &mut usize) -> Option<usize> {
        let (mut r, mut s) = (0usize, 0);
        loop {
            let x = *b.get(*i)?;
            *i += 1;
            r |= ((x & 0x7f) as usize) << s;
            if x < 0x80 { return Some(r); }
            s += 7;
            if s > 28 { return None; }
        }
    }
    if b.get(..8)? != b"\0asm\x01\0\0\0" {
        return None;
    }
    let mut i = 8;
    while i < b.len() {
        let id = b[i];
        i += 1;
        let size = leb(b, &mut i)?;
        let end = i.checked_add(size).filter(|e| *e <= b.len())?;
        if id == 0 {
            let mut j = i;
            let n = leb(b, &mut j)?;
            if b.get(j..j.checked_add(n)?)? == wanted.as_bytes() {
                return b.get(j + n..end);
            }
        }
        i = end;
    }
    None
}

pub fn list(dir: &Path) -> Vec<Installed> {
    let mut v: Vec<Installed> = std::fs::read_dir(dir).into_iter().flatten().flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "wasm"))
        .filter_map(|path| Some(Installed { manifest: manifest(&std::fs::read(&path).ok()?).ok()?, path }))
        .collect();
    v.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
    v
}

pub fn install(dir: &Path, wasm: &[u8]) -> Result<Manifest, String> {
    let m = manifest(wasm)?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(format!("{}.wasm", m.id)), wasm).map_err(|e| e.to_string())?;
    Ok(m)
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut out = [0u8; 32];
    let _ = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) };
    out.iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads over HTTPS only.
pub fn download(url: &str) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err("solo se permiten descargas https://".into());
    }
    let tmp = std::env::temp_dir().join(format!("deskgadgets-{}.tmp", std::process::id()));
    unsafe { URLDownloadToFileW(None, &HSTRING::from(url), &HSTRING::from(tmp.as_os_str()), 0, None) }
        .map_err(|e| format!("no se pudo descargar {url}: {}", e.message()))?;
    let data = std::fs::read(&tmp).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&tmp);
    data
}

pub fn gallery(url: &str) -> Result<Vec<Entry>, String> {
    let data = download(url)?;
    let json = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&data); // tolerate a UTF-8 BOM
    serde_json::from_slice(json).map_err(|e| format!("galería inválida: {e}"))
}

/// Downloads a gallery entry and checks it matches the index (hash and id).
pub fn fetch(e: &Entry) -> Result<Vec<u8>, String> {
    let data = download(&e.url)?;
    if !sha256_hex(&data).eq_ignore_ascii_case(&e.sha256) {
        return Err("el archivo descargado no coincide con su SHA-256".into());
    }
    if manifest(&data)?.id != e.id {
        return Err("el id del paquete no coincide con la galería".into());
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wasm_with(section: &[u8]) -> Vec<u8> {
        let mut payload = vec![6u8];
        payload.extend(b"gadget");
        payload.extend(section);
        let mut b = b"\0asm\x01\0\0\0".to_vec();
        b.push(0);
        let mut n = payload.len();
        loop { // LEB128 length
            let byte = (n & 0x7f) as u8;
            n >>= 7;
            b.push(if n > 0 { byte | 0x80 } else { byte });
            if n == 0 { break; }
        }
        b.extend(payload);
        b
    }

    #[test]
    fn validates_manifest() {
        let ok = wasm_with(br#"{"id":"cpu-x","name":"X","version":"1","permissions":["system"],"interval_ms":1}"#);
        let m = manifest(&ok).unwrap();
        assert_eq!((m.id.as_str(), m.interval_ms, m.width), ("cpu-x", 250, 280.0));
        assert!(manifest(&wasm_with(br#"{"id":"../evil","name":"X","version":"1"}"#)).is_err());
        assert!(manifest(&wasm_with(br#"{"id":"a","name":"X","version":"1","permissions":["fs"]}"#)).is_err());
        assert!(manifest(b"\0asm\x01\0\0\0").is_err());
        assert!(manifest(b"garbage").is_err());
        assert!(manifest(&wasm_with(br#"{"id":"a","name":"X","version":"1","settings":[{"key":"k","label":"K","type":"choice","options":[]}]}"#)).is_err());
    }

    #[test]
    fn knows_when_the_app_is_too_old() {
        assert_eq!(needs_app("99.0.0"), Some("99.0.0"));
        assert_eq!((needs_app(""), needs_app("0.1.0"), needs_app(env!("CARGO_PKG_VERSION"))), (None, None, None));
        let m = br#"{"id":"x","name":"X","version":"1.0.0","min_app":"99.0.0"}"#;
        assert!(manifest(&wasm_with(m)).unwrap_err().contains("99.0.0"));
    }

    #[test]
    fn settings_fall_back_to_valid_defaults() {
        let m = manifest(&wasm_with(br#"{"id":"a","name":"X","version":"1","settings":[
            {"key":"h24","label":"24 h","type":"bool","default":true},
            {"key":"view","label":"Vista","type":"choice","options":["Todo","Hora"],"default":"Nada"}]}"#)).unwrap();
        let saved = serde_json::json!({"h24": "yes", "view": "Hora"});
        assert_eq!(m.settings_values(saved.as_object().unwrap()), serde_json::json!({"h24": true, "view": "Hora"}));
        assert_eq!(m.settings_values(&Default::default()), serde_json::json!({"h24": true, "view": "Todo"}));
    }

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
