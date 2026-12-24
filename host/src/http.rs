//! `http.get` for gadgets. HTTPS only, and only to the exact hosts the manifest lists as `http:<host>`
//! permissions, which the user accepted when installing. Requests run on their own thread: a gadget calls
//! `http.get` on every update and gets the cached answer; when a new one arrives the app calls `update` again.
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

const MAX_BODY: usize = 1 << 20;
const MAX_CACHED: usize = 32;
const MAX_BUSY: usize = 4;
const MAX_PER_MINUTE: usize = 30;
const RETRY: Duration = Duration::from_secs(60);

/// A public host name: no IP addresses, ports or local-network names, so a gadget cannot reach into the user's network.
pub fn valid_host(h: &str) -> bool {
    let labels: Vec<&str> = h.split('.').collect();
    let tld = labels.last().copied().unwrap_or("");
    h.len() <= 253 && labels.len() >= 2
        && labels.iter().all(|l| (1..=63).contains(&l.len()) && !l.starts_with('-') && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
        && tld.bytes().any(|b| b.is_ascii_lowercase()) // not an IPv4 address
        && !matches!(tld, "local" | "localhost" | "lan" | "internal" | "home" | "arpa")
}

/// Splits an `https://host/path?query` URL. Anything unusual (user@, port, spaces, #) is refused, not guessed.
pub fn split_url(url: &str) -> Option<(&str, String)> {
    let rest = url.strip_prefix("https://")?;
    if url.len() > 2048 || !rest.bytes().all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'<' | b'>' | b'\\' | b'#')) {
        return None;
    }
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(end);
    valid_host(host).then(|| (host, if path.starts_with('/') { path.to_string() } else { format!("/{path}") }))
}

#[derive(Default)]
struct Cached {
    /// Last good answer and when it arrived.
    good: Option<(Instant, Value)>,
    /// Last failure since then.
    failed: Option<(Instant, Value)>,
    busy: bool,
    used: Option<Instant>,
}

/// One gadget's requests.
#[derive(Default)]
pub struct Http {
    cache: Arc<Mutex<HashMap<String, Cached>>>,
    started: VecDeque<Instant>,
}

impl Http {
    /// `args`: `{url, headers?, max_age_s?}`. `done` runs on the request's thread when an answer arrives.
    pub fn get(&mut self, args: &Value, perms: &[String], done: impl FnOnce() + Send + 'static) -> Value {
        let url = args["url"].as_str().unwrap_or("");
        let Some((host, path)) = split_url(url) else {
            return json!({ "error": "url inválida: usa https://sitio/ruta, sin puerto" });
        };
        if !perms.iter().any(|p| p.strip_prefix("http:") == Some(host)) {
            return json!({ "error": format!("permiso 'http:{host}' no declarado en el manifiesto") });
        }
        let headers = match headers(&args["headers"]) {
            Ok(h) => h,
            Err(e) => return json!({ "error": e }),
        };
        let max_age = Duration::from_secs(args["max_age_s"].as_u64().unwrap_or(600).clamp(30, 86_400));
        let now = Instant::now();
        let key = format!("{url}\n{headers}");
        let mut cache = self.cache.lock().unwrap();
        let busy = cache.values().filter(|c| c.busy).count();
        if !cache.contains_key(&key) && cache.len() >= MAX_CACHED {
            let old = cache.iter().filter(|(_, c)| !c.busy).min_by_key(|(_, c)| c.used).map(|(k, _)| k.clone());
            old.map(|k| cache.remove(&k));
        }
        let c = cache.entry(key.clone()).or_default();
        c.used = Some(now);
        let due = !c.busy
            && c.good.as_ref().is_none_or(|(t, _)| now.duration_since(*t) >= max_age)
            && c.failed.as_ref().is_none_or(|(t, _)| now.duration_since(*t) >= RETRY);
        while self.started.front().is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60)) {
            self.started.pop_front();
        }
        if due && busy < MAX_BUSY && self.started.len() < MAX_PER_MINUTE {
            c.busy = true;
            self.started.push_back(now);
            let (host, cache) = (host.to_string(), self.cache.clone());
            std::thread::spawn(move || {
                let r = fetch(&host, &path, &headers);
                if let Some(c) = cache.lock().unwrap().get_mut(&key) {
                    c.busy = false;
                    match answer(r) {
                        Ok(v) => (c.good, c.failed) = (Some((Instant::now(), v)), None),
                        Err(v) => c.failed = Some((Instant::now(), v)),
                    }
                }
                done();
            });
        }
        match (&c.good, &c.failed) {
            (Some((t, v)), _) => {
                let mut v = v.clone();
                v["age_s"] = json!(now.duration_since(*t).as_secs());
                v
            }
            (None, Some((_, e))) => e.clone(),
            (None, None) => json!({ "pending": true }),
        }
    }
}

/// `Name: value\r\n` lines; refuses anything that could add another header or change where the request goes.
fn headers(v: &Value) -> Result<String, String> {
    let mut out = String::new();
    for (k, v) in v.as_object().into_iter().flatten() {
        let v = v.as_str().unwrap_or("");
        let name_ok = !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !["host", "connection", "content-length", "transfer-encoding", "cookie"].contains(&k.to_ascii_lowercase().as_str());
        if !name_ok || !v.bytes().all(|b| (0x20..0x7f).contains(&b)) || out.len() + v.len() > 8192 {
            return Err(format!("cabecera no permitida: {k}"));
        }
        out += &format!("{k}: {v}\r\n");
    }
    Ok(out)
}

fn answer(r: Result<(u32, Vec<u8>), String>) -> Result<Value, Value> {
    let (status, body) = r.map_err(|e| json!({ "error": e }))?;
    let mut v = json!({ "status": status });
    match serde_json::from_slice::<Value>(&body) {
        Ok(j) => v["json"] = j,
        Err(_) => v["body"] = String::from_utf8_lossy(&body).into(),
    }
    if (200..300).contains(&status) {
        return Ok(v);
    }
    v["error"] = format!("el servidor respondió {status}").into();
    Err(v)
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}
fn handle(h: *mut c_void) -> Result<Handle, String> {
    if h.is_null() { Err("sin conexión".into()) } else { Ok(Handle(h)) }
}

/// Certificates are checked by WinHTTP. Redirects are not followed: they could lead to a host the user did not accept.
fn fetch(host: &str, path: &str, headers: &str) -> Result<(u32, Vec<u8>), String> {
    let err = |e: windows::core::Error| format!("sin conexión con {host}: {}", e.message().trim());
    unsafe {
        let s = handle(WinHttpOpen(w!("DeskGadgets"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(s.0, 10_000, 10_000, 10_000, 10_000).map_err(err)?;
        let c = handle(WinHttpConnect(s.0, &HSTRING::from(host), 443, 0))?;
        let r = handle(WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        let off = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&off.to_ne_bytes())).map_err(err)?;
        let h: Vec<u16> = headers.encode_utf16().collect();
        WinHttpSendRequest(r.0, (!h.is_empty()).then_some(&h[..]), None, 0, 0, 0).map_err(err)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(err)?;
        let (mut status, mut len) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(),
            Some(&mut status as *mut u32 as _), &mut len, std::ptr::null_mut()).map_err(err)?;
        let (mut body, mut buf) = (Vec::new(), vec![0u8; 16 << 10]);
        // a server that drips data forever must not keep the request alive
        let start = Instant::now();
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, buf.as_mut_ptr() as _, buf.len() as u32, &mut n).map_err(err)?;
            if n == 0 {
                return Ok((status, body));
            }
            body.extend_from_slice(&buf[..n as usize]);
            if body.len() > MAX_BODY {
                return Err("la respuesta pasa de 1 MB".into());
            }
            if start.elapsed() > Duration::from_secs(30) {
                return Err(format!("{host} tarda demasiado"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_public_https_urls() {
        assert_eq!(split_url("https://api.x.com/a?b=1"), Some(("api.x.com", "/a?b=1".into())));
        assert_eq!(split_url("https://api.x.com?b=1"), Some(("api.x.com", "/?b=1".into())));
        for bad in ["http://x.com/", "https://localhost/", "https://192.168.1.1/", "https://router.lan/", "https://x.com:8080/",
            "https://a@x.com/", "https://x.com\\@y.com/", "https://X.com/", "https://x.com/a b", "https://x.com/\r\nHost: y", "https://x.com/#a", "https:///a", "file:///c:/"] {
            assert_eq!(split_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_reaches_declared_hosts() {
        let perms = ["http:api.x.com".to_string()];
        for u in ["https://x.com/", "https://api.x.com.evil.com/", "https://evil.com/api.x.com"] {
            let r = Http::default().get(&json!({ "url": u }), &perms, || panic!("must not run"));
            assert!(r["error"].as_str().unwrap().contains("permiso"), "{u}: {r}");
        }
        assert!(headers(&json!({"A": "x\r\nHost: y"})).is_err() && headers(&json!({"Host": "y"})).is_err());
        assert_eq!(headers(&json!({"X-Key": "abc"})).unwrap(), "X-Key: abc\r\n");
    }

    #[test]
    fn keeps_good_answers_and_reports_failures() {
        assert_eq!(answer(Ok((200, b"{\"a\":1}".to_vec()))), Ok(json!({"status": 200, "json": {"a": 1}})));
        assert_eq!(answer(Ok((200, b"hola".to_vec()))), Ok(json!({"status": 200, "body": "hola"})));
        assert_eq!(answer(Ok((302, vec![]))).unwrap_err()["status"], 302);
        let mut h = Http::default();
        let old = Instant::now();
        h.cache.lock().unwrap().insert("https://x.com/\n".into(), Cached {
            good: Some((old, json!({"status": 200, "body": "a"}))), failed: Some((old, json!({"error": "e"}))), ..Default::default() });
        let r = h.get(&json!({"url": "https://x.com/"}), &["http:x.com".into()], || panic!("fresh: must not run"));
        assert_eq!(r["body"], "a");
    }
}
