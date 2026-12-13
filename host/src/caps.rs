//! Capabilities the host offers to gadgets through `host.call(method, args)`.
//! Each namespace (`system`, `logitech`) must be listed in the gadget's manifest permissions.
use serde_json::{json, Value};
use std::net::TcpStream;
use std::time::{Duration, Instant};
use tungstenite::{client::IntoClientRequest, Message, WebSocket};
use windows::core::PCWSTR;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_LONGDATE, TIME_NOSECONDS};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

/// Permissions a manifest may request, with the text shown to the user before installing.
pub const PERMISSIONS: &[(&str, &str)] = &[
    ("system", "Leer uso de CPU, memoria, discos y red"),
    ("logitech", "Leer tus dispositivos Logitech desde G HUB"),
];

#[derive(Default)]
pub struct Caps {
    sys: Sampler,
    stats: Option<(Instant, Value)>,
    ghub: Option<WebSocket<TcpStream>>,
}

impl Caps {
    pub fn call(&mut self, method: &str, args: &Value, perms: &[String]) -> Value {
        let ns = method.split('.').next().unwrap_or("");
        if !matches!(ns, "time" | "log") && !perms.iter().any(|p| p == ns) {
            return json!({ "error": format!("permiso '{ns}' no declarado en el manifiesto") });
        }
        match method {
            "log" => Value::Null,
            "time.now" => time_now(),
            "system.stats" => {
                // several gadgets may ask in the same tick: share one sample so CPU/net deltas stay meaningful
                if !self.stats.as_ref().is_some_and(|(t, _)| t.elapsed() < Duration::from_millis(900)) {
                    self.stats = Some((Instant::now(), self.sys.sample()));
                }
                self.stats.as_ref().unwrap().1.clone()
            }
            "logitech.get" => match args["path"].as_str() {
                Some(p) if p.starts_with('/') && p.len() < 200 => self.ghub_get(p),
                _ => json!({ "error": "path inválido" }),
            },
            _ => json!({ "error": format!("método desconocido: {method}") }),
        }
    }

    /// Read-only GET to the G HUB agent websocket. Null = path does not exist for that device.
    fn ghub_get(&mut self, path: &str) -> Value {
        if self.ghub.is_none() {
            self.ghub = ghub_connect();
        }
        let r = self.ghub.as_mut().and_then(|ws| {
            ws.send(Message::text(json!({ "msgId": "", "verb": "GET", "path": path }).to_string())).ok()?;
            loop {
                let msg = ws.read().ok()?;
                let Ok(v) = serde_json::from_str::<Value>(msg.to_text().unwrap_or("")) else { continue };
                if v["path"] == path && v["verb"] == "GET" {
                    return Some(if v["result"]["code"] == "SUCCESS" { v["payload"].clone() } else { Value::Null });
                }
            }
        });
        r.unwrap_or_else(|| {
            self.ghub = None; // reconnect next time
            json!({ "error": "G HUB no disponible" })
        })
    }
}

fn ghub_connect() -> Option<WebSocket<TcpStream>> {
    let stream = TcpStream::connect_timeout(&"127.0.0.1:9010".parse().ok()?, Duration::from_secs(2)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(4))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(4))).ok()?;
    let mut req = "ws://localhost:9010".into_client_request().ok()?;
    req.headers_mut().insert("Origin", "file://".parse().ok()?);
    req.headers_mut().insert("Sec-WebSocket-Protocol", "json".parse().ok()?);
    tungstenite::client(req, stream).ok().map(|(ws, _)| ws)
}

fn time_now() -> Value {
    unsafe {
        let st = GetLocalTime();
        let mut t = [0u16; 64];
        let mut d = [0u16; 128];
        let tn = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&st), PCWSTR::null(), Some(&mut t));
        let dn = GetDateFormatEx(PCWSTR::null(), DATE_LONGDATE, Some(&st), PCWSTR::null(), Some(&mut d), PCWSTR::null());
        let s = |b: &[u16], n: i32| String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]);
        json!({
            "time": s(&t, tn), "date": s(&d, dn),
            "hour": st.wHour, "minute": st.wMinute, "seconds": st.wSecond,
            "year": st.wYear, "month": st.wMonth, "day": st.wDay, "weekday": st.wDayOfWeek,
        })
    }
}

#[derive(Default)]
struct Sampler {
    idle: u64,
    total: u64,
    net: Option<(Instant, u64, u64)>,
}

impl Sampler {
    fn sample(&mut self) -> Value {
        let (down, up) = self.net();
        json!({
            "cpu": self.cpu(),
            "ram_used": ram().0, "ram_total": ram().1,
            "disks": disks(),
            "net_down": down, "net_up": up,
            "uptime_s": unsafe { GetTickCount64() } / 1000,
        })
    }

    fn cpu(&mut self) -> f64 {
        let ft = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        let (mut i, mut k, mut u) = Default::default();
        if unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)) }.is_err() {
            return 0.0;
        }
        let (idle, total) = (ft(i), ft(k) + ft(u)); // kernel time includes idle time
        let (di, dt) = (idle.saturating_sub(self.idle), total.saturating_sub(self.total));
        (self.idle, self.total) = (idle, total);
        if dt == 0 { 0.0 } else { (100.0 * (1.0 - di as f64 / dt as f64)).clamp(0.0, 100.0) }
    }

    fn net(&mut self) -> (f64, f64) {
        let (mut rx, mut tx) = (0u64, 0u64);
        unsafe {
            let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut table).is_ok() {
                let t = &*table;
                for row in std::slice::from_raw_parts(t.Table.as_ptr(), t.NumEntries as usize) {
                    // physical adapters only, otherwise filter/virtual interfaces count the same bytes twice
                    if row.OperStatus == IfOperStatusUp && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0 {
                        rx += row.InOctets;
                        tx += row.OutOctets;
                    }
                }
                FreeMibTable(table as _);
            }
        }
        let now = Instant::now();
        let r = match self.net {
            Some((t, prx, ptx)) => {
                let s = now.duration_since(t).as_secs_f64().max(0.001);
                (rx.saturating_sub(prx) as f64 / s, tx.saturating_sub(ptx) as f64 / s)
            }
            None => (0.0, 0.0),
        };
        self.net = Some((now, rx, tx));
        r
    }
}

fn ram() -> (f64, f64) {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_err() {
        return (0.0, 0.0);
    }
    ((m.ullTotalPhys - m.ullAvailPhys) as f64, m.ullTotalPhys as f64)
}

fn disks() -> Vec<Value> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u8 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let name = format!("{}:", (b'A' + i) as char);
        let root: Vec<u16> = format!("{name}\\\0").encode_utf16().collect();
        let root = PCWSTR(root.as_ptr());
        const DRIVE_FIXED: u32 = 3;
        if unsafe { GetDriveTypeW(root) } != DRIVE_FIXED {
            continue;
        }
        let (mut free, mut total) = (0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(root, Some(&mut free), Some(&mut total), None) }.is_ok() && total > 0 {
            out.push(json!({ "name": name, "free": free, "total": total }));
        }
    }
    out
}
