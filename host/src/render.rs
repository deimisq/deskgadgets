//! Draws a gadget's UI tree (JSON) with Direct2D/DirectWrite into a per-pixel-alpha layered window.
//! Nodes: col, row, text, icon, bar, ring, spark, divider (see README.md).
use serde_json::Value;
use std::collections::HashMap;
use windows::core::{Result, BOOL, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

pub const PAD: f32 = 16.0;
const RADIUS: f32 = 14.0;

type C = D2D1_COLOR_F;

fn rgba(r: u8, g: u8, b: u8, a: f32) -> C {
    C { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a }
}

pub struct Renderer {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    font: HSTRING,
    icon_font: HSTRING,
    formats: HashMap<(u32, u32, bool), IDWriteTextFormat>,
    round: ID2D1StrokeStyle,
    accent: C,
}

pub struct Surface {
    rt: Option<ID2D1DCRenderTarget>,
    dc: HDC,
    bmp: HBITMAP,
    size: (i32, i32),
}

impl Default for Surface {
    fn default() -> Self {
        Surface { rt: None, dc: unsafe { CreateCompatibleDC(None) }, bmp: HBITMAP::default(), size: (0, 0) }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.bmp.is_invalid() {
                let _ = DeleteObject(self.bmp.into());
            }
            let _ = DeleteDC(self.dc);
        }
    }
}

enum Kind {
    Group,
    Text(IDWriteTextLayout, C),
    Bar(f32, C),
    Ring { v: f32, color: C, label: Option<(IDWriteTextLayout, C)>, sub: Option<IDWriteTextLayout> },
    Spark(Vec<f32>, C),
    Divider,
}

struct Item {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    kind: Kind,
    kids: Vec<Item>,
}

impl Item {
    fn new(w: f32, h: f32, kind: Kind) -> Self { Item { x: 0.0, y: 0.0, w, h, kind, kids: Vec::new() } }
}

impl Renderer {
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut coll = None;
            dw.GetSystemFontCollection(&mut coll, false)?;
            let has = |name: &str| {
                let (mut i, mut found) = (0u32, BOOL(0));
                coll.as_ref().is_some_and(|c| c.FindFamilyName(&HSTRING::from(name), &mut i, &mut found).is_ok() && found.as_bool())
            };
            let font = if has("Segoe UI Variable Display") { "Segoe UI Variable Display" } else { "Segoe UI" };
            let icon_font = if has("Segoe Fluent Icons") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" };
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() },
                None,
            )?;
            Ok(Renderer { d2d, dw, font: font.into(), icon_font: icon_font.into(), formats: HashMap::new(), round, accent: accent_color() })
        }
    }

    fn color(&self, v: &Value, default: &str) -> C {
        match v.as_str().unwrap_or(default) {
            "fg" => rgba(242, 242, 246, 1.0),
            "dim" => rgba(176, 178, 190, 1.0),
            "faint" => rgba(118, 120, 132, 1.0),
            "accent" => self.accent,
            "good" => rgba(76, 217, 130, 1.0),
            "warn" => rgba(255, 184, 48, 1.0),
            "bad" => rgba(255, 90, 95, 1.0),
            "track" => rgba(255, 255, 255, 0.10),
            s => parse_hex(s).unwrap_or(rgba(242, 242, 246, 1.0)),
        }
    }

    fn format(&mut self, size: f32, weight: u32, icon: bool) -> Result<IDWriteTextFormat> {
        let key = ((size * 10.0) as u32, weight, icon);
        if let Some(f) = self.formats.get(&key) {
            return Ok(f.clone());
        }
        let f = unsafe {
            let f = self.dw.CreateTextFormat(
                if icon { &self.icon_font } else { &self.font },
                None,
                DWRITE_FONT_WEIGHT(weight.clamp(100, 900) as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                windows::core::w!(""),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let sign = self.dw.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &sign)?;
            f
        };
        self.formats.insert(key, f.clone());
        Ok(f)
    }

    fn text(&mut self, s: &str, size: f32, weight: u32, icon: bool, max_w: f32, wrap: bool, align: &str) -> Result<(IDWriteTextLayout, f32, f32)> {
        let f = self.format(size, weight, icon)?;
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let l = self.dw.CreateTextLayout(&w, &f, max_w.max(1.0), 10_000.0)?;
            if wrap {
                l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            }
            l.SetTextAlignment(match align {
                "right" => DWRITE_TEXT_ALIGNMENT_TRAILING,
                "center" => DWRITE_TEXT_ALIGNMENT_CENTER,
                _ => DWRITE_TEXT_ALIGNMENT_LEADING,
            })?;
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m)?;
            Ok((l, m.widthIncludingTrailingWhitespace, m.height))
        }
    }

    fn build(&mut self, n: &Value, avail: f32, stretch: bool) -> Result<Item> {
        let fixed = n["w"].as_f64().map(|v| v as f32);
        let avail = fixed.unwrap_or(avail).max(0.0);
        let f = |k: &str, d: f64| n[k].as_f64().unwrap_or(d) as f32;
        Ok(match n["t"].as_str().unwrap_or("") {
            t @ ("text" | "icon") => {
                let icon = t == "icon";
                let align = n["align"].as_str().unwrap_or(if icon && fixed.is_some() { "center" } else { "left" });
                let (l, tw, th) = self.text(
                    n["v"].as_str().unwrap_or(""), f("size", if icon { 16.0 } else { 13.0 }),
                    n["weight"].as_u64().unwrap_or(400) as u32, icon, avail, n["wrap"] == true, align,
                )?;
                let w = if stretch || fixed.is_some() { avail } else { tw.ceil().min(avail) };
                Item::new(w, th.ceil(), Kind::Text(l, self.color(&n["color"], "fg")))
            }
            "bar" => Item::new(avail, f("h", 6.0), Kind::Bar(f("v", 0.0).clamp(0.0, 1.0), self.color(&n["color"], "accent"))),
            "spark" => {
                let vals = n["values"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0).clamp(0.0, 1.0) as f32).collect()).unwrap_or_default();
                Item::new(avail, f("h", 32.0), Kind::Spark(vals, self.color(&n["color"], "accent")))
            }
            "ring" => {
                let s = f("size", 56.0);
                let label = match n["label"].as_str() {
                    Some(t) => Some((self.text(t, (s * 0.25).max(10.0), 600, false, s, false, "center")?.0, self.color(&n["label_color"], "fg"))),
                    None => None,
                };
                let sub = match n["sub"].as_str() {
                    Some(t) => Some(self.text(t, (s * 0.16).max(9.0), 500, false, s, false, "center")?.0),
                    None => None,
                };
                Item::new(s, s, Kind::Ring { v: f("v", 0.0).clamp(0.0, 1.0), color: self.color(&n["color"], "accent"), label, sub })
            }
            "divider" => Item::new(avail, 1.0, Kind::Divider),
            "col" => {
                let gap = f("gap", 6.0);
                let mut it = Item::new(avail, 0.0, Kind::Group);
                let mut y = 0.0;
                for c in n["children"].as_array().into_iter().flatten() {
                    y += c["margin_top"].as_f64().unwrap_or(0.0) as f32;
                    let mut k = self.build(c, avail, true)?;
                    k.y = y;
                    y += k.h + gap;
                    it.kids.push(k);
                }
                it.h = (y - gap).max(0.0);
                it
            }
            "row" => {
                let gap = f("gap", 8.0);
                let kids = n["children"].as_array().cloned().unwrap_or_default();
                let flex = |c: &Value| c["flex"].as_f64().unwrap_or(if matches!(c["t"].as_str(), Some("bar" | "spark" | "col")) { 1.0 } else { 0.0 }) as f32;
                let total_gap = gap * kids.len().saturating_sub(1) as f32;
                let mut built: Vec<Option<Item>> = Vec::new();
                let mut used = total_gap;
                for c in &kids {
                    if flex(c) > 0.0 {
                        built.push(None);
                    } else {
                        let k = self.build(c, (avail - used).max(0.0), false)?;
                        used += k.w;
                        built.push(Some(k));
                    }
                }
                let free = (avail - used).max(0.0);
                let sum: f32 = kids.iter().map(flex).sum();
                let mut it = Item::new(avail, 0.0, Kind::Group);
                let mut x = 0.0;
                for (c, b) in kids.iter().zip(built) {
                    let mut k = match b {
                        Some(k) => k,
                        None => self.build(c, free * flex(c) / sum, true)?,
                    };
                    k.x = x;
                    x += k.w + gap;
                    it.h = it.h.max(k.h);
                    it.kids.push(k);
                }
                for k in &mut it.kids {
                    k.y = (it.h - k.h) / 2.0;
                }
                it
            }
            _ => Item::new(0.0, 0.0, Kind::Group),
        })
    }

    /// Lays out and draws `ui` into the window. `width` in DIPs, `scale` = DPI / 96.
    pub fn render(&mut self, s: &mut Surface, hwnd: HWND, ui: &Value, width: f32, scale: f32) -> Result<()> {
        let root = self.build(ui, width - 2.0 * PAD, true).map_err(|e| ctx(e, "layout"))?;
        let height = root.h + 2.0 * PAD;
        let (pw, ph) = ((width * scale).ceil() as i32, (height * scale).ceil() as i32);
        unsafe {
            if s.size != (pw, ph) {
                let bi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: pw,
                        biHeight: -ph,
                        biPlanes: 1,
                        biBitCount: 32,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits = std::ptr::null_mut();
                let bmp = CreateDIBSection(Some(s.dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).map_err(|e| ctx(e, "dib"))?;
                SelectObject(s.dc, bmp.into());
                if !s.bmp.is_invalid() {
                    let _ = DeleteObject(s.bmp.into());
                }
                s.bmp = bmp;
                s.size = (pw, ph);
            }
            if s.rt.is_none() {
                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE, // small surfaces: CPU raster is as fast and avoids loading the GPU driver (~40 MB)
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    ..Default::default()
                };
                let rt = self.d2d.CreateDCRenderTarget(&props).map_err(|e| ctx(e, "rt"))?;
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                s.rt = Some(rt);
            }
            let rt = s.rt.clone().unwrap();
            rt.BindDC(s.dc, &RECT { left: 0, top: 0, right: pw, bottom: ph }).map_err(|e| ctx(e, "bind"))?;
            rt.SetDpi(96.0 * scale, 96.0 * scale);
            rt.BeginDraw();
            rt.Clear(Some(&rgba(0, 0, 0, 0.0)));
            self.background(&rt, width, height).map_err(|e| ctx(e, "bg"))?;
            self.draw(&rt, &root, PAD, PAD).map_err(|e| ctx(e, "draw"))?;
            if rt.EndDraw(None, None).is_err() {
                s.rt = None; // device lost: recreate on next frame
                return Ok(());
            }
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
            UpdateLayeredWindow(hwnd, None, None, Some(&SIZE { cx: pw, cy: ph }), Some(s.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA).map_err(|e| ctx(e, "ulw"))?;
        }
        Ok(())
    }

    fn background(&self, rt: &ID2D1DCRenderTarget, w: f32, h: f32) -> Result<()> {
        unsafe {
            let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: 0.5, top: 0.5, right: w - 0.5, bottom: h - 0.5 }, radiusX: RADIUS, radiusY: RADIUS };
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: rgba(38, 40, 48, 0.97) },
                D2D1_GRADIENT_STOP { position: 1.0, color: rgba(20, 21, 26, 0.97) },
            ];
            let sc = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let g = rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: pt(0.0, 0.0), endPoint: pt(0.0, h) }, None, &sc,
            )?;
            rt.FillRoundedRectangle(&rr, &g);
            rt.DrawRoundedRectangle(&rr, &rt.CreateSolidColorBrush(&rgba(255, 255, 255, 0.08), None)?, 1.0, None);
        }
        Ok(())
    }

    fn draw(&self, rt: &ID2D1DCRenderTarget, it: &Item, ox: f32, oy: f32) -> Result<()> {
        let (x, y) = (ox + it.x, oy + it.y);
        let brush = |c: &C| unsafe { rt.CreateSolidColorBrush(c, None) };
        unsafe {
            match &it.kind {
                Kind::Group => {}
                Kind::Text(l, c) => rt.DrawTextLayout(pt(x, y), l, &brush(c)?, D2D1_DRAW_TEXT_OPTIONS_NONE),
                Kind::Bar(v, c) => {
                    let r = it.h / 2.0;
                    let rr = |w: f32| D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + it.h }, radiusX: r, radiusY: r };
                    rt.FillRoundedRectangle(&rr(it.w), &brush(&self.color(&"track".into(), ""))?);
                    if *v > 0.0 {
                        rt.FillRoundedRectangle(&rr((it.w * v).max(it.h)), &brush(c)?);
                    }
                }
                Kind::Ring { v, color, label, sub } => {
                    let stroke = (it.w * 0.09).max(3.0);
                    let r = it.w / 2.0 - stroke / 2.0;
                    let (cx, cy) = (x + it.w / 2.0, y + it.h / 2.0);
                    let e = D2D1_ELLIPSE { point: pt(cx, cy), radiusX: r, radiusY: r };
                    rt.DrawEllipse(&e, &brush(&self.color(&"track".into(), ""))?, stroke, None);
                    if *v >= 0.999 {
                        rt.DrawEllipse(&e, &brush(color)?, stroke, None);
                    } else if *v > 0.001 {
                        let geo = self.d2d.CreatePathGeometry()?;
                        let sink = geo.Open()?;
                        let a = (-90.0 + 360.0 * v).to_radians();
                        sink.BeginFigure(pt(cx, cy - r), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddArc(&D2D1_ARC_SEGMENT {
                            point: pt(cx + r * a.cos(), cy + r * a.sin()),
                            size: D2D_SIZE_F { width: r, height: r },
                            rotationAngle: 0.0,
                            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                            arcSize: if *v > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                        });
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        sink.Close()?;
                        rt.DrawGeometry(&geo, &brush(color)?, stroke, &self.round);
                    }
                    let metrics = |l: &IDWriteTextLayout| {
                        let mut m = DWRITE_TEXT_METRICS::default();
                        let _ = l.GetMetrics(&mut m);
                        m.height
                    };
                    let lh = label.as_ref().map(|(l, _)| metrics(l)).unwrap_or(0.0);
                    let sh = sub.as_ref().map(metrics).unwrap_or(0.0);
                    let top = cy - (lh + sh) / 2.0;
                    if let Some((l, c)) = label {
                        rt.DrawTextLayout(pt(x, top), l, &brush(c)?, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    }
                    if let Some(l) = sub {
                        rt.DrawTextLayout(pt(x, top + lh - 1.0), l, &brush(&self.color(&"dim".into(), ""))?, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    }
                }
                Kind::Spark(vals, c) if vals.len() >= 2 => {
                    let step = it.w / (vals.len() - 1) as f32;
                    let p = |i: usize| pt(x + i as f32 * step, y + 1.0 + (it.h - 2.0) * (1.0 - vals[i]));
                    let line = self.d2d.CreatePathGeometry()?;
                    let area = self.d2d.CreatePathGeometry()?;
                    let (ls, as_) = (line.Open()?, area.Open()?);
                    ls.BeginFigure(p(0), D2D1_FIGURE_BEGIN_HOLLOW);
                    as_.BeginFigure(pt(x, y + it.h), D2D1_FIGURE_BEGIN_FILLED);
                    as_.AddLine(p(0));
                    for i in 1..vals.len() {
                        ls.AddLine(p(i));
                        as_.AddLine(p(i));
                    }
                    as_.AddLine(pt(x + it.w, y + it.h));
                    ls.EndFigure(D2D1_FIGURE_END_OPEN);
                    as_.EndFigure(D2D1_FIGURE_END_CLOSED);
                    ls.Close()?;
                    as_.Close()?;
                    let stops = [
                        D2D1_GRADIENT_STOP { position: 0.0, color: C { a: 0.35, ..*c } },
                        D2D1_GRADIENT_STOP { position: 1.0, color: C { a: 0.0, ..*c } },
                    ];
                    let sc = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
                    let g = rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: pt(0.0, y), endPoint: pt(0.0, y + it.h) }, None, &sc)?;
                    rt.FillGeometry(&area, &g, None);
                    rt.DrawGeometry(&line, &brush(c)?, 1.6, &self.round);
                }
                Kind::Spark(..) => {}
                Kind::Divider => rt.FillRectangle(&D2D_RECT_F { left: x, top: y, right: x + it.w, bottom: y + 1.0 }, &brush(&rgba(255, 255, 255, 0.07))?),
            }
        }
        for k in &it.kids {
            self.draw(rt, k, x, y)?;
        }
        Ok(())
    }
}

fn pt(x: f32, y: f32) -> windows_numerics::Vector2 {
    windows_numerics::Vector2 { x, y }
}

fn ctx(e: windows::core::Error, what: &str) -> windows::core::Error {
    windows::core::Error::new(e.code(), format!("{what}: {}", e.message()))
}

fn parse_hex(s: &str) -> Option<C> {
    let h = s.strip_prefix('#')?;
    let b = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        6 => Some(rgba(b(0)?, b(2)?, b(4)?, 1.0)),
        8 => Some(rgba(b(0)?, b(2)?, b(4)?, b(6)? as f32 / 255.0)),
        _ => None,
    }
}

/// Windows accent color, lightened if too dark to read on the dark background.
fn accent_color() -> C {
    let (mut argb, mut opaque) = (0u32, BOOL(0));
    if unsafe { DwmGetColorizationColor(&mut argb, &mut opaque) }.is_err() {
        return rgba(79, 195, 247, 1.0);
    }
    let c = rgba((argb >> 16) as u8, (argb >> 8) as u8, argb as u8, 1.0);
    let lum = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let k = if lum < 0.45 { 0.45 } else { 0.0 };
    C { r: c.r + (1.0 - c.r) * k, g: c.g + (1.0 - c.g) * k, b: c.b + (1.0 - c.b) * k, a: 1.0 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_hex_colors() {
        let c = super::parse_hex("#FF000080").unwrap();
        assert!((c.r - 1.0).abs() < 1e-6 && (c.a - 128.0 / 255.0).abs() < 1e-6);
        assert!(super::parse_hex("#12").is_none() && super::parse_hex("red").is_none());
    }
}
