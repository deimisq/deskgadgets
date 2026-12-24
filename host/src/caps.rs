//! Capabilities the host offers to gadgets through `host.call(method, args)`.
//! Each namespace (`system`, `logitech`) must be listed in the gadget's manifest permissions.
use serde_json::{json, Value};
use std::net::TcpStream;
use std::time::{Duration, Instant};
use tungstenite::{client::IntoClientRequest, Message, WebSocket};
use windows::core::PCWSTR;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as MediaManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_LONGDATE, TIME_NOSECONDS};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PDH_FMT, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhOpenQueryW,
};

/// Permissions a manifest may request, with the text shown to the user before installing.
const PERMISSIONS: &[(&str, &str)] = &[
    ("system", "Leer uso de CPU, GPU, memoria, discos, red y batería"),
    ("logitech", "Leer tus dispositivos Logitech desde G HUB"),
    ("media", "Ver lo que se reproduce (música y vídeo) y pausarlo o cambiar de pista"),
    ("notify", "Mostrarte notificaciones de Windows"),
    ("link", "Abrir páginas web en tu navegador cuando haces clic"),
];

/// What a permission lets the gadget do, or None if this app does not know it.
/// `http:<host>` is one permission per site.
pub fn describe(perm: &str) -> Option<String> {
    match perm.strip_prefix("http:") {
        Some(host) => crate::http::valid_host(host).then(|| format!("Conectarse a {host}")),
        None => PERMISSIONS.iter().find(|(k, _)| *k == perm).map(|(_, d)| d.to_string()),
    }
}

#[derive(Default)]
pub struct Caps {
    sys: Sampler,
    stats: Option<(Instant, Value)>,
    ghub: Option<WebSocket<TcpStream>>,
    /// Last failed G HUB attempt: gadgets poll every few seconds, and a hung G HUB
    /// would otherwise block every gadget's update for the read timeout each time.
    ghub_failed: Option<Instant>,
    media: Option<MediaManager>,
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
            "media.get" => self.media().and_then(|m| media_now(&m).ok()).unwrap_or(Value::Null),
            "media.control" => match (self.media().and_then(|m| m.GetCurrentSession().ok()), args["cmd"].as_str()) {
                (Some(s), Some(cmd)) => {
                    let r = match cmd {
                        "toggle" => s.TryTogglePlayPauseAsync(),
                        "next" => s.TrySkipNextAsync(),
                        "prev" => s.TrySkipPreviousAsync(),
                        _ => return json!({ "error": "cmd: toggle, next o prev" }),
                    };
                    json!({ "ok": r.and_then(|op| op.join()).unwrap_or(false) })
                }
                (None, _) => json!({ "error": "no hay nada reproduciéndose" }),
                _ => json!({ "error": "falta cmd" }),
            },
            "logitech.get" => match args["path"].as_str() {
                Some(p) if p.starts_with('/') && p.len() < 200 => self.ghub_get(p),
                _ => json!({ "error": "path inválido" }),
            },
            _ => json!({ "error": format!("método desconocido: {method}") }),
        }
    }

    /// The system media session manager, created on first use.
    fn media(&mut self) -> Option<MediaManager> {
        if self.media.is_none() {
            self.media = MediaManager::RequestAsync().and_then(|op| op.join()).ok();
        }
        self.media.clone()
    }

    /// Read-only GET to the G HUB agent websocket. Null = path does not exist for that device.
    fn ghub_get(&mut self, path: &str) -> Value {
        if self.ghub.is_none() {
            if self.ghub_failed.is_some_and(|t| t.elapsed() < Duration::from_secs(15)) {
                return json!({ "error": "G HUB no disponible" });
            }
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
            self.ghub = None; // reconnect after a pause
            self.ghub_failed = Some(Instant::now());
            json!({ "error": "G HUB no disponible" })
        })
    }
}

/// What the current media session (the one Windows shows in its media flyout) is playing.
fn media_now(m: &MediaManager) -> windows::core::Result<Value> {
    let s = m.GetCurrentSession()?;
    let props = s.TryGetMediaPropertiesAsync()?.join()?;
    let info = s.GetPlaybackInfo()?;
    let ctl = info.Controls()?;
    let playing = info.PlaybackStatus()? == PlaybackStatus::Playing;
    let tl = s.GetTimelineProperties()?;
    let secs = |t: windows::Foundation::TimeSpan| t.duration as f64 / 1e7;
    let mut position = secs(tl.Position()?) - secs(tl.StartTime()?);
    if playing {
        // apps report the position only now and then: add the time since that report
        let now = unsafe { GetSystemTimeAsFileTime() };
        let now = ((now.dwHighDateTime as i64) << 32 | now.dwLowDateTime as i64) as f64;
        position += ((now - tl.LastUpdatedTime()?.universal_time as f64) / 1e7).max(0.0);
    }
    let duration = secs(tl.EndTime()?) - secs(tl.StartTime()?);
    Ok(json!({
        "title": props.Title()?.to_string_lossy(),
        "artist": props.Artist()?.to_string_lossy(),
        "album": props.AlbumTitle()?.to_string_lossy(),
        "app": app_name(&s.SourceAppUserModelId()?.to_string_lossy()),
        "playing": playing,
        "position": if duration > 0.0 { position.clamp(0.0, duration) } else { 0.0 },
        "duration": duration.max(0.0),
        "can_toggle": ctl.IsPlayPauseToggleEnabled()?,
        "can_next": ctl.IsNextEnabled()?,
        "can_prev": ctl.IsPreviousEnabled()?,
    }))
}

/// "Spotify.exe" → "Spotify", "MSEdge" → "Edge", "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic" → "Reproductor multimedia".
fn app_name(aumid: &str) -> String {
    let l = aumid.to_ascii_lowercase();
    let known = [("spotify", "Spotify"), ("chrome", "Chrome"), ("msedge", "Edge"), ("firefox", "Firefox"), ("zunemusic", "Reproductor multimedia"),
        ("vlc", "VLC"), ("brave", "Brave"), ("opera", "Opera"), ("youtube", "YouTube Music"), ("applemusic", "Apple Music")];
    if let Some((_, n)) = known.iter().find(|(k, _)| l.contains(k)) {
        return n.to_string();
    }
    let base = aumid.rsplit(['!', '\\']).next().unwrap_or(aumid);
    base.strip_suffix(".exe").or(base.strip_suffix(".EXE")).unwrap_or(base).to_string()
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

/// The PC's own battery (a laptop's, or a UPS Windows knows about); null when there is none.
fn battery() -> Value {
    let mut p = SYSTEM_POWER_STATUS::default();
    match unsafe { GetSystemPowerStatus(&mut p) } {
        Ok(()) => battery_json(&p),
        Err(_) => Value::Null,
    }
}

fn battery_json(p: &SYSTEM_POWER_STATUS) -> Value {
    // flag: 128 = no battery, 255 = unknown, bit 8 = charging; percent 255 and time u32::MAX = unknown
    if p.BatteryFlag & 128 != 0 || p.BatteryLifePercent > 100 {
        return Value::Null;
    }
    json!({
        "percent": p.BatteryLifePercent,
        "charging": p.BatteryFlag & 8 != 0,
        "plugged": p.ACLineStatus == 1,
        "seconds_left": (p.BatteryLifeTime != u32::MAX).then_some(p.BatteryLifeTime),
    })
}

#[derive(Default)]
struct Sampler {
    idle: u64,
    total: u64,
    net: Option<(Instant, u64, u64)>,
    /// Opened on first use; inner None when there is no hardware GPU or PDH fails.
    gpu: Option<Option<Gpu>>,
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
            "gpu": self.gpu.get_or_insert_with(Gpu::open).as_mut().map(Gpu::sample),
            "battery": battery(),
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

/// GPU load and dedicated memory, read like Task Manager does: "GPU Engine" and "GPU Adapter Memory"
/// performance counters (any vendor), for the adapter with the most dedicated memory.
struct Gpu {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    memory: PDH_HCOUNTER,
    name: String,
    luid: String,
    total: f64,
}

impl Gpu {
    fn open() -> Option<Gpu> {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            let desc = (0..)
                .map_while(|i| factory.EnumAdapters1(i).ok())
                .filter_map(|a| a.GetDesc1().ok())
                .filter(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
                .max_by_key(|d| d.DedicatedVideoMemory)?;
            let n = desc.Description.iter().position(|c| *c == 0).unwrap_or(desc.Description.len());
            let mut g = Gpu {
                query: PDH_HQUERY::default(),
                engines: PDH_HCOUNTER::default(),
                memory: PDH_HCOUNTER::default(),
                name: String::from_utf16_lossy(&desc.Description[..n]).trim().to_string(),
                luid: format!("luid_0x{:08x}_0x{:08x}", desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart),
                total: desc.DedicatedVideoMemory as f64,
            };
            // English names: counter names are localized (this machine runs Windows in Spanish)
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut g.query) != 0
                || PdhAddEnglishCounterW(g.query, windows::core::w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut g.engines) != 0
                || PdhAddEnglishCounterW(g.query, windows::core::w!("\\GPU Adapter Memory(*)\\Dedicated Usage"), 0, &mut g.memory) != 0
            {
                return None;
            }
            PdhCollectQueryData(g.query); // utilization is a rate: needs a previous sample
            Some(g)
        }
    }

    fn sample(&mut self) -> Value {
        unsafe { PdhCollectQueryData(self.query) };
        let used: f64 = counter_items(self.memory).iter().filter(|(n, _)| n.to_ascii_lowercase().contains(&self.luid)).map(|(_, v)| v).sum();
        json!({
            "name": self.name,
            "load": gpu_load(&counter_items(self.engines), &self.luid),
            "vram_used": used,
            "vram_total": self.total,
        })
    }
}

/// Task Manager's GPU %: per engine type (3D, Copy, VideoDecode...) add up every process, then take the busiest type.
fn gpu_load(items: &[(String, f64)], luid: &str) -> f64 {
    let mut by_type: std::collections::HashMap<&str, f64> = Default::default();
    for (name, v) in items {
        let lower = name.to_ascii_lowercase();
        if !lower.contains(luid) {
            continue;
        }
        if let Some(t) = name.rsplit("engtype_").next().filter(|_| lower.contains("engtype_")) {
            *by_type.entry(t).or_default() += v;
        }
    }
    by_type.values().copied().fold(0.0, f64::max).clamp(0.0, 100.0)
}

/// All instances of a wildcard counter as (instance name, value).
fn counter_items(c: PDH_HCOUNTER) -> Vec<(String, f64)> {
    const NOCAP100: u32 = 0x8000;
    let fmt = PDH_FMT(PDH_FMT_DOUBLE.0 | NOCAP100);
    let (mut size, mut count) = (0u32, 0u32);
    unsafe {
        if PdhGetFormattedCounterArrayW(c, fmt, &mut size, &mut count, None) != PDH_MORE_DATA {
            return Vec::new();
        }
        // items first, then the strings their names point into: one u64-aligned buffer for both
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(c, fmt, &mut size, &mut count, Some(items)) != 0 {
            return Vec::new();
        }
        std::slice::from_raw_parts(items, count as usize).iter()
            .filter(|i| i.FmtValue.CStatus <= 1) // PDH_CSTATUS_VALID_DATA / NEW_DATA
            .map(|i| (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_battery_state() {
        use super::*;
        let p = |ac, flag, pct, time| battery_json(&SYSTEM_POWER_STATUS { ACLineStatus: ac, BatteryFlag: flag, BatteryLifePercent: pct, BatteryLifeTime: time, ..Default::default() });
        assert_eq!(p(1, 128, 255, u32::MAX), Value::Null); // desktop
        assert_eq!(p(1, 255, 255, u32::MAX), Value::Null); // unknown
        assert_eq!(p(0, 1, 80, 7200), json!({"percent": 80, "charging": false, "plugged": false, "seconds_left": 7200}));
        assert_eq!(p(1, 9, 90, u32::MAX), json!({"percent": 90, "charging": true, "plugged": true, "seconds_left": null}));
    }

    #[test]
    fn names_media_apps() {
        assert_eq!(super::app_name("Spotify.exe"), "Spotify");
        assert_eq!(super::app_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Reproductor multimedia");
        assert_eq!(super::app_name("C:\\Apps\\foobar2000.exe"), "foobar2000");
    }

    #[test]
    fn gpu_load_is_busiest_engine_type_of_the_adapter() {
        let luid = "luid_0x00000000_0x0000d1f4";
        let items: Vec<(String, f64)> = [
            ("pid_10_luid_0x00000000_0x0000D1F4_phys_0_eng_0_engtype_3D", 30.0),
            ("pid_20_luid_0x00000000_0x0000D1F4_phys_0_eng_0_engtype_3D", 25.0),
            ("pid_20_luid_0x00000000_0x0000D1F4_phys_0_eng_5_engtype_VideoDecode", 40.0),
            ("pid_30_luid_0x00000000_0x0000AAAA_phys_0_eng_0_engtype_3D", 90.0), // other adapter
        ].iter().map(|(n, v)| (n.to_string(), *v)).collect();
        assert_eq!(super::gpu_load(&items, luid), 55.0);
        assert_eq!(super::gpu_load(&[], luid), 0.0);
    }
}
