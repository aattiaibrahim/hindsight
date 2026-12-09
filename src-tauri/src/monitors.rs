//! Monitor list, in the same order ffmpeg's ddagrab uses.

use serde::Serialize;

#[cfg(windows)]
use windows::Win32::Foundation::POINT;
#[cfg(windows)]
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    /// DXGI output index on the first GPU (what ddagrab's output_idx expects)
    pub index: u32,
    pub name: String,
    /// The screen's own hardware path (maker, model and the port it's plugged
    /// into). It stays the same when Windows renumbers DISPLAY1, DISPLAY2…
    pub id: String,
    /// The monitor's own name, as Windows Settings shows it ("DELL S2721DGF"); "" if
    /// Windows doesn't know it. DISPLAY6 / DISPLAY7 are only Windows' internal numbers.
    pub friendly: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
}

/// Resolve the display at most twice a second rather than once per preview frame.
pub fn preview_source(name: &str, id: &str, mode: &str, fixed: &str, fixed_id: &str) -> Result<String, String> {
    use std::{sync::Mutex, time::{Duration, Instant}};
    type Cached = (String, Instant, Option<String>);
    static SOURCE: Mutex<Option<Cached>> = Mutex::new(None);
    let key = format!("{name}|{id}|{mode}|{fixed}|{fixed_id}");
    let mut source = SOURCE.lock().unwrap_or_else(|e| e.into_inner());
    if source.as_ref().is_none_or(|(old, at, _)| old != &key || at.elapsed() >= Duration::from_millis(500)) {
        let monitors = list();
        let monitor = (!name.is_empty()).then(|| find_fixed(name, id, &monitors)).flatten().cloned()
            .or_else(|| pick(mode, fixed, fixed_id, &monitors));
        *source = Some((key, Instant::now(), monitor.map(|m| m.name)));
    }
    source.as_ref().and_then(|(_, _, name)| name.clone()).ok_or_else(|| "No screen found".into())
}

impl Monitor {
    pub fn label(&self) -> String {
        let short = if self.friendly.is_empty() {
            self.name.trim_start_matches(r"\\.\").replace("DISPLAY", "Display ")
        } else {
            self.friendly.clone()
        };
        format!("{short} · {}×{}", self.width, self.height)
    }
}

/// A small PNG of what's on a monitor right now (for the recording-area preview
/// in Settings): scaled to `max_w` wide on the GPU-free GDI path, cheap enough
/// for a few frames a second while that page is open.
/// The screen as RGBA pixels, at most `max_w` wide: (width, height, pixels). For the live
/// preview in Settings, drawn straight onto a canvas: no PNG to make and read (that took
/// most of the time), and a quick scaling (the picture is small anyway).
#[cfg(windows)]
pub fn preview_rgba(m: &Monitor, max_w: i32, with_cursor: bool) -> Result<(u32, u32, Vec<u8>), String> {
    use windows::Win32::Graphics::Gdi::*;
    if m.width <= 0 || m.height <= 0 {
        return Err("No screen".into());
    }
    let w = max_w.min(m.width).max(16);
    let h = ((m.height as f64 * w as f64 / m.width as f64).round() as i32).max(9);
    let mut px = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        SetStretchBltMode(mem, COLORONCOLOR);
        let ok = StretchBlt(mem, 0, 0, w, h, Some(screen), m.x, m.y, m.width, m.height, SRCCOPY);
        // A screen copy has no mouse pointer: draw it in (scaled like the picture), as
        // the clips will have it when "Show mouse cursor in clips" is on.
        if with_cursor {
            draw_cursor(mem, m, w as f64 / m.width as f64);
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        SelectObject(mem, old);
        let rows = GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !ok.as_bool() || rows == 0 {
            return Err("Couldn't read the screen".into());
        }
    }
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    Ok((w as u32, h as u32, px))
}

/// The mouse pointer onto a preview of `m` drawn at `scale`, if it's on that screen.
#[cfg(windows)]
fn draw_cursor(dc: windows::Win32::Graphics::Gdi::HDC, m: &Monitor, scale: f64) {
    use windows::Win32::Graphics::Gdi::DeleteObject;
    use windows::Win32::UI::WindowsAndMessaging::{
        CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo, GetSystemMetrics, HICON, ICONINFO, SM_CXCURSOR, SM_CYCURSOR,
    };
    unsafe {
        let mut ci = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut ci).is_err() || ci.flags.0 & CURSOR_SHOWING.0 == 0 || ci.hCursor.is_invalid() {
            return;
        }
        let (x, y) = (ci.ptScreenPos.x - m.x, ci.ptScreenPos.y - m.y);
        if x < 0 || y < 0 || x >= m.width || y >= m.height {
            return;
        }
        let icon = HICON(ci.hCursor.0);
        let mut ii = ICONINFO::default();
        let (hx, hy) = if GetIconInfo(icon, &mut ii).is_ok() {
            let _ = DeleteObject(ii.hbmMask.into());
            if !ii.hbmColor.is_invalid() {
                let _ = DeleteObject(ii.hbmColor.into());
            }
            (ii.xHotspot as f64, ii.yHotspot as f64)
        } else {
            (0.0, 0.0)
        };
        // Never smaller than 12 px, or it's lost in a small preview.
        let (sw, sh) = (GetSystemMetrics(SM_CXCURSOR).max(1) as f64, GetSystemMetrics(SM_CYCURSOR).max(1) as f64);
        let s = scale.max(12.0 / sw);
        let px = (x as f64 * scale - hx * s).round() as i32;
        let py = (y as f64 * scale - hy * s).round() as i32;
        let _ = DrawIconEx(dc, px, py, icon, (sw * s).round() as i32, (sh * s).round() as i32, 0, None, DI_NORMAL);
    }
}

#[cfg(not(windows))]
pub fn preview_rgba(_m: &Monitor, _max_w: i32, _with_cursor: bool) -> Result<(u32, u32, Vec<u8>), String> {
    Err("No screen preview on this system yet".into())
}

#[cfg(windows)]
pub fn preview_png(m: &Monitor, max_w: i32) -> Result<Vec<u8>, String> {
    use windows::Win32::Graphics::Gdi::*;
    if m.width <= 0 || m.height <= 0 {
        return Err("No screen".into());
    }
    let w = max_w.min(m.width).max(16);
    let h = ((m.height as f64 * w as f64 / m.width as f64).round() as i32).max(9);
    let mut px = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        SetStretchBltMode(mem, HALFTONE);
        let ok = StretchBlt(mem, 0, 0, w, h, Some(screen), m.x, m.y, m.width, m.height, SRCCOPY);
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h; // top-down
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        SelectObject(mem, old);
        let rows = GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !ok.as_bool() || rows == 0 {
            return Err("Couldn't read the screen".into());
        }
    }
    // BGRA → RGB
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for p in px.chunks(4) {
        rgb.extend_from_slice(&[p[2], p[1], p[0]]);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(&rgb).map_err(|e| e.to_string())?;
    }
    Ok(out)
}
#[cfg(not(windows))]
/// Linux / macOS: no preview yet (phase 3 captures the screen there).
pub fn preview_png(_m: &Monitor, _max_w: i32) -> Result<Vec<u8>, String> {
    Err("No screen preview on this system yet".into())
}

#[cfg(windows)]
pub fn list() -> Vec<Monitor> {
    let mut out = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return out;
        };
        let Ok(adapter) = factory.EnumAdapters1(0) else {
            return out;
        };
        let names = friendly_names();
        let mut i = 0;
        while let Ok(output) = adapter.EnumOutputs(i) {
            if let Ok(d) = output.GetDesc() {
                let r = d.DesktopCoordinates;
                let name = String::from_utf16_lossy(&d.DeviceName)
                    .trim_end_matches('\0')
                    .to_string();
                let id = hardware_id(&name);
                let friendly = names.get(&name.to_lowercase()).cloned().unwrap_or_default();
                out.push(Monitor {
                    index: i,
                    name,
                    id,
                    friendly,
                    x: r.left,
                    y: r.top,
                    width: r.right - r.left,
                    height: r.bottom - r.top,
                    primary: r.left == 0 && r.top == 0,
                });
            }
            i += 1;
        }
    }
    out
}
#[cfg(not(windows))]
/// Linux / macOS: monitors come with screen capture (phase 3).
pub fn list() -> Vec<Monitor> {
    Vec::new()
}

/// Each active display (\\.\DISPLAY7, lower case) and its monitor's own name, read
/// from the monitor itself (its EDID), as Windows Settings → Display shows it.
#[cfg(windows)]
fn friendly_names() -> std::collections::HashMap<String, String> {
    use windows::Win32::Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
        QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
    };
    let mut out = std::collections::HashMap::new();
    unsafe {
        let (mut np, mut nm) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).is_err() {
            return out;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None).is_err() {
            return out;
        }
        for p in &paths[..np as usize] {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            src.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            src.header.adapterId = p.sourceInfo.adapterId;
            src.header.id = p.sourceInfo.id;
            let mut tgt = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            tgt.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            tgt.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
            tgt.header.adapterId = p.targetInfo.adapterId;
            tgt.header.id = p.targetInfo.id;
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 || DisplayConfigGetDeviceInfo(&mut tgt.header) != 0 {
                continue;
            }
            let text = |w: &[u16]| String::from_utf16_lossy(w).trim_end_matches('\0').trim().to_string();
            let (gdi, name) = (text(&src.viewGdiDeviceName), text(&tgt.monitorFriendlyDeviceName));
            if !gdi.is_empty() && !name.is_empty() {
                out.insert(gdi.to_lowercase(), name);
            }
        }
    }
    out
}

/// The monitor's device path for a display like \\.\DISPLAY1, e.g.
/// `\\?\DISPLAY#DELA0C0#5&2f3c&0&UID4353#{…}`; "" if Windows doesn't say.
#[cfg(windows)]
fn hardware_id(display: &str) -> String {
    use windows::Win32::Graphics::Gdi::{DISPLAY_DEVICEW, EnumDisplayDevicesW};
    use windows::core::HSTRING;
    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;
    let mut dd = DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let ok = unsafe { EnumDisplayDevicesW(&HSTRING::from(display), 0, &mut dd, EDD_GET_DEVICE_INTERFACE_NAME) };
    if !ok.as_bool() {
        return String::new();
    }
    String::from_utf16_lossy(&dd.DeviceID).trim_end_matches('\0').to_string()
}

#[cfg(windows)]
fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p).ok()? };
    Some((p.x, p.y))
}
#[cfg(not(windows))]
fn cursor() -> Option<(i32, i32)> {
    None
}

/// The chosen screen: by its hardware id first (survives Windows renumbering
/// the displays), then by its DISPLAY number.
pub fn find_fixed<'a>(fixed: &str, fixed_id: &str, mons: &'a [Monitor]) -> Option<&'a Monitor> {
    (!fixed_id.is_empty())
        .then(|| mons.iter().find(|m| m.id.eq_ignore_ascii_case(fixed_id)))
        .flatten()
        .or_else(|| (fixed_id.is_empty() || mons.iter().all(|m| m.id.is_empty())).then(|| mons.iter().find(|m| m.name == fixed)).flatten())
}

static MISSING: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Which monitor to capture right now. Falls back to the primary, then to any.
pub fn pick(mode: &str, fixed: &str, fixed_id: &str, mons: &[Monitor]) -> Option<Monitor> {
    let primary = || mons.iter().find(|m| m.primary).or(mons.first()).cloned();
    match mode {
        "cursor" => cursor()
            .and_then(|(x, y)| {
                mons.iter()
                    .find(|m| x >= m.x && x < m.x + m.width && y >= m.y && y < m.y + m.height)
                    .cloned()
            })
            .or_else(primary),
        "fixed" => {
            let found = find_fixed(fixed, fixed_id, mons).cloned();
            // Say so once (not every tick) when the chosen screen isn't there.
            let note = if found.is_none() && !mons.is_empty() { format!("{fixed} {fixed_id}") } else { String::new() };
            let mut last = MISSING.lock().unwrap_or_else(|e| e.into_inner());
            if *last != note {
                if !note.is_empty() {
                    crate::log!("monitor: the chosen screen ({fixed}) isn't connected; recording the main display until it's back");
                }
                *last = note;
            }
            found.or_else(primary)
        }
        _ => primary(),
    }
}

#[cfg(test)]
mod pick_tests {
    use super::*;
    fn m(i: u32, name: &str, id: &str, primary: bool) -> Monitor {
        Monitor { index: i, name: name.into(), id: id.into(), friendly: String::new(), x: i as i32 * 1920, y: 0, width: 1920, height: 1080, primary }
    }

    /// This PC's screens and their ids: cargo test --lib live_monitor_ids -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_monitor_ids() {
        let mons = list();
        for m in &mons {
            println!("{} \"{}\" {}x{} primary={} id={}", m.name, m.friendly, m.width, m.height, m.primary, m.id);
        }
        assert!(mons.iter().all(|m| !m.id.is_empty()));
    }

    #[test]
    fn fixed_screen_survives_renumbering() {
        // Chosen as DISPLAY2 (the Dell); Windows now calls the Dell DISPLAY3.
        let mons = [m(0, r"\\.\DISPLAY1", "lg", true), m(1, r"\\.\DISPLAY3", "dell", false)];
        assert_eq!(pick("fixed", r"\\.\DISPLAY2", "dell", &mons).unwrap().id, "dell");
        // The renumbered name now belongs to another screen: the id still wins.
        let mons = [m(0, r"\\.\DISPLAY2", "lg", true), m(1, r"\\.\DISPLAY1", "dell", false)];
        assert_eq!(pick("fixed", r"\\.\DISPLAY2", "dell", &mons).unwrap().id, "dell");
        // Saved before ids existed: the name.
        assert_eq!(pick("fixed", r"\\.\DISPLAY1", "", &mons).unwrap().id, "dell");
        // Unplugged: the main display.
        assert_eq!(pick("fixed", r"\\.\DISPLAY1", "benq", &mons).unwrap().id, "lg");
    }
}

#[cfg(test)]
mod preview_tests {
    /// Needs a real screen: cargo test --lib preview_is -- --ignored
    #[test]
    #[ignore]
    fn preview_is_a_small_png_and_quick() {
        let m = super::list().into_iter().find(|m| m.primary).expect("a screen");
        let t = std::time::Instant::now();
        let png = super::preview_png(&m, 960).unwrap();
        let took = t.elapsed();
        println!("preview {} KB in {took:?} for {}x{}", png.len() / 1024, m.width, m.height);
        assert_eq!(&png[1..4], b"PNG");
        assert!(took.as_millis() < 400, "{took:?}");
    }
}

#[cfg(all(test, windows))]
mod preview_check {
    /// Each display's preview: its size and how bright it is on average (the pictures
    /// themselves aren't kept), and how long one takes.
    #[test]
    #[ignore]
    fn preview_every_display() {
        for m in super::list() {
            let t = std::time::Instant::now();
            let r = super::preview_png(&m, 960);
            let took = t.elapsed();
            match r {
                Ok(png) => {
                    let dec = png::Decoder::new(std::io::Cursor::new(png));
                    let mut rd = dec.read_info().unwrap();
                    let mut buf = vec![0; rd.output_buffer_size().unwrap()];
                    let info = rd.next_frame(&mut buf).unwrap();
                    let px = &buf[..info.buffer_size()];
                    let mean = px.iter().map(|v| *v as f64).sum::<f64>() / px.len() as f64;
                    eprintln!("{} id={:?} {}x{} at ({},{}) primary={} -> {}x{} mean {mean:.1} in {took:?}", m.name, m.id, m.width, m.height, m.x, m.y, m.primary, info.width, info.height);
                }
                Err(e) => eprintln!("{} -> error {e}", m.name),
            }
            let t = std::time::Instant::now();
            let (w, h, px) = super::preview_rgba(&m, 960, true).unwrap();
            eprintln!("   raw {w}x{h} ({} bytes) in {:?}", px.len(), t.elapsed());
        }
    }

    /// The mouse pointer is drawn into the preview of the screen it's on: compare a
    /// preview with and without it around the pointer.
    #[test]
    #[ignore]
    fn preview_shows_the_mouse_pointer() {
        let (cx, cy) = super::cursor().unwrap();
        let m = super::list().into_iter().find(|m| cx >= m.x && cy >= m.y && cx < m.x + m.width && cy < m.y + m.height).unwrap();
        let (w, h, with) = super::preview_rgba(&m, 960, true).unwrap();
        let (_, _, without) = super::preview_rgba(&m, 960, false).unwrap();
        let s = w as f64 / m.width as f64;
        let (px, py) = (((cx - m.x) as f64 * s) as i64, ((cy - m.y) as f64 * s) as i64);
        let mut changed = 0;
        for y in (py - 2).max(0)..(py + 16).min(h as i64) {
            for x in (px - 2).max(0)..(px + 16).min(w as i64) {
                let i = ((y * w as i64 + x) * 4) as usize;
                if with[i..i + 3] != without[i..i + 3] {
                    changed += 1;
                }
            }
        }
        eprintln!("{} at ({px},{py}): {changed} pixels differ near the pointer", m.label());
        assert!(changed > 10, "no pointer drawn");
    }
}
