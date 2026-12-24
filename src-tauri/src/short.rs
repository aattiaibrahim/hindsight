//! Make a Short: a vertical 9:16 copy (1080×1920) of a clip for YouTube Shorts,
//! TikTok and Reels, next to the original. Three layouts:
//! - Crop: a 9:16 window of the picture, filling the screen (you pick where across).
//! - Fit: the whole picture across the middle, over a blurred, zoomed copy of itself.
//! - Facecam on top: the camera's box from the clip on top, the game under it.
//!
//! This only works out the picture (ffmpeg's filter graph); library::make_short runs it.

use crate::library::Crop;
use serde::Deserialize;

/// The Short's size.
pub const W: u32 = 1080;
pub const H: u32 = 1920;

#[derive(Clone, Debug, Deserialize)]
pub struct Opts {
    /// "crop" | "fit" | "cam"
    pub layout: String,
    /// Where the frame sits across the picture: its centre, from 0 (left) to 1 (right).
    pub x: f64,
    /// Facecam on top: where the camera is in the clip, as fractions of the picture.
    #[serde(default)]
    pub cam: Option<Crop>,
}

fn even(v: f64) -> u32 {
    (v.round().max(2.0) as u32) & !1
}

/// The biggest part of a `w`×`h` picture with the shape `aspect` (width / height),
/// centred on `x` across (kept inside the picture) and in the middle up and down:
/// (width, height, left, top), all even, as the encoder needs.
pub fn window(w: u32, h: u32, aspect: f64, x: f64) -> (u32, u32, u32, u32) {
    let (w2, h2) = (w & !1, h & !1);
    let (cw, ch) = if w as f64 / h as f64 > aspect { (even(h as f64 * aspect).min(w2), h2) } else { (w2, even(w as f64 / aspect).min(h2)) };
    let x = if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.5 };
    let left = ((x * w as f64 - cw as f64 / 2.0).round().clamp(0.0, (w2 - cw) as f64) as u32) & !1;
    let top = ((h2 - ch) / 2) & !1;
    (cw, ch, left, top)
}

/// The camera's box in pixels (kept inside the picture, at least 16 pixels each way).
pub fn cam_box(w: u32, h: u32, c: &Crop) -> (u32, u32, u32, u32) {
    let cw = even(c.w.clamp(0.02, 1.0) * w as f64).clamp(16, w & !1);
    let ch = even(c.h.clamp(0.02, 1.0) * h as f64).clamp(16, h & !1);
    let left = ((c.x.clamp(0.0, 1.0) * w as f64).round() as u32).min((w & !1) - cw) & !1;
    let top = ((c.y.clamp(0.0, 1.0) * h as f64).round() as u32).min((h & !1) - ch) & !1;
    (cw, ch, left, top)
}

/// How tall the camera is on top: its own shape across the Short's width, between a
/// quarter and half of the screen.
pub fn cam_height(cw: u32, ch: u32) -> u32 {
    even((W as f64 * ch as f64 / cw.max(1) as f64).clamp(480.0, 960.0))
}

/// ffmpeg's filter graph from the clip (input 0) to the Short's picture `[v]`, with the
/// title (input 1, a picture) at the top when there is one.
pub fn graph(w: u32, h: u32, fps: f64, o: &Opts, title: bool) -> String {
    let mut g: Vec<String> = Vec::new();
    // Where the title goes: near the top, or on the line between camera and game.
    let mut title_y = "150".to_string();
    match o.layout.as_str() {
        "fit" => {
            // The whole picture across the middle (or up the middle, if it's tall).
            let (fw, fh) = if w as f64 / h as f64 >= W as f64 / H as f64 { (W, even(W as f64 * h as f64 / w as f64).min(H)) } else { (even(H as f64 * w as f64 / h as f64).min(W), H) };
            // The fill: small, blurred and a little darker (blurring a quarter-size copy is
            // as soft and much quicker), then scaled up.
            g.push("[0:v:0]split=2[sa][sb]".into());
            g.push(format!(
                "[sa]scale=270:480:force_original_aspect_ratio=increase,crop=270:480,gblur=sigma=10,colorchannelmixer=rr=0.78:gg=0.78:bb=0.78,scale={W}:{H},setsar=1[bg]"
            ));
            g.push(format!("[sb]scale={fw}:{fh}:flags=lanczos,setsar=1[fg]"));
            g.push("[bg][fg]overlay=(W-w)/2:(H-h)/2[base]".into());
        }
        "cam" if o.cam.is_some() => {
            let (cw, ch, cx, cy) = cam_box(w, h, o.cam.as_ref().unwrap());
            let top = cam_height(cw, ch);
            let bottom = H - top;
            let (gw, gh, gx, gy) = window(w, h, W as f64 / bottom as f64, o.x);
            g.push("[0:v:0]split=2[sa][sb]".into());
            g.push(format!("[sa]crop={cw}:{ch}:{cx}:{cy},scale={W}:{top}:force_original_aspect_ratio=increase:flags=lanczos,crop={W}:{top},setsar=1[top]"));
            g.push(format!("[sb]crop={gw}:{gh}:{gx}:{gy},scale={W}:{bottom}:flags=lanczos,setsar=1[bot]"));
            g.push("[top][bot]vstack=inputs=2[base]".into());
            title_y = format!("{top}-h/2");
        }
        _ => {
            let (cw, ch, cx, cy) = window(w, h, W as f64 / H as f64, o.x);
            g.push(format!("[0:v:0]crop={cw}:{ch}:{cx}:{cy},scale={W}:{H}:flags=lanczos,setsar=1[base]"));
        }
    }
    // Shorts play at up to 60 frames a second.
    let rate = if fps > 60.5 { "fps=60," } else { "" };
    if title {
        g.push(format!("[base][1:v]overlay=x=(W-w)/2:y={title_y},{rate}format=yuv420p[v]"));
    } else {
        g.push(format!("[base]{rate}format=yuv420p[v]"));
    }
    g.join(";")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(layout: &str, x: f64, cam: Option<Crop>) -> Opts {
        Opts { layout: layout.into(), x, cam }
    }

    #[test]
    fn crop_window_is_9_by_16_and_stays_inside() {
        // 1920×1080: 608 wide (1080 × 9/16 = 607.5, made even), full height.
        assert_eq!(window(1920, 1080, 9.0 / 16.0, 0.5), (608, 1080, 656, 0));
        assert_eq!(window(1920, 1080, 9.0 / 16.0, 0.0), (608, 1080, 0, 0));
        assert_eq!(window(1920, 1080, 9.0 / 16.0, 1.0), (608, 1080, 1312, 0));
        assert_eq!(window(1920, 1080, 9.0 / 16.0, f64::NAN), (608, 1080, 656, 0));
        // 2560×1440 and an odd-sized clip: even sizes, inside the picture.
        let (cw, ch, l, t) = window(2560, 1440, 9.0 / 16.0, 0.9);
        assert_eq!((cw, ch, t), (810, 1440, 0));
        assert!(l + cw <= 2560 && l % 2 == 0);
        let (cw, ch, l, t) = window(1281, 721, 9.0 / 16.0, 0.3);
        assert!(cw % 2 == 0 && ch % 2 == 0 && l % 2 == 0 && t % 2 == 0 && l + cw <= 1281 && ch <= 721);
        // Already tall (a phone video): the whole width, a 9:16 slice of the height.
        assert_eq!(window(1080, 2400, 9.0 / 16.0, 0.5), (1080, 1920, 0, 240));
    }

    #[test]
    fn camera_box_stays_in_the_picture() {
        let c = Crop { x: 0.8, y: 0.7, w: 0.25, h: 0.25, fit: None };
        let (cw, ch, l, t) = cam_box(1920, 1080, &c);
        assert_eq!((cw, ch), (480, 270));
        assert!(l + cw <= 1920 && t + ch <= 1080, "{l} {t}");
        assert_eq!(cam_height(480, 270), 608);
        // A tall box is at most half the screen, a flat one at least a quarter.
        assert_eq!(cam_height(100, 400), 960);
        assert_eq!(cam_height(800, 100), 480);
    }

    #[test]
    fn graphs_end_in_one_1080x1920_picture() {
        let crop = graph(1920, 1080, 60.0, &opts("crop", 0.5, None), false);
        assert_eq!(crop, "[0:v:0]crop=608:1080:656:0,scale=1080:1920:flags=lanczos,setsar=1[base];[base]format=yuv420p[v]");
        let fit = graph(1920, 1080, 144.0, &opts("fit", 0.5, None), true);
        assert!(fit.contains("[sb]scale=1080:608:"), "{fit}");
        assert!(fit.contains("gblur") && fit.contains("[1:v]overlay=x=(W-w)/2:y=150,fps=60,format=yuv420p[v]"), "{fit}");
        let cam = graph(1920, 1080, 30.0, &opts("cam", 0.5, Some(Crop { x: 0.75, y: 0.0, w: 0.25, h: 0.25, fit: None })), true);
        assert!(cam.contains("[sa]crop=480:270:1440:0,scale=1080:608:") && cam.contains("vstack=inputs=2[base]"), "{cam}");
        // The game fills the 1312 pixels under the camera.
        assert!(cam.contains("scale=1080:1312:"), "{cam}");
        assert!(cam.contains("y=608-h/2,format=yuv420p[v]"), "{cam}");
        // Facecam without a box falls back to a crop.
        assert!(graph(1920, 1080, 30.0, &opts("cam", 0.5, None), false).starts_with("[0:v:0]crop=608:1080"));
    }
}

#[cfg(test)]
mod real {
    use super::*;
    use crate::library::{make_short, probe, ShortFrom};

    fn luma(path: &str, x: u32, y: u32, w: u32, h: u32) -> f64 {
        // The first frame, grey, then the average brightness of a box in it.
        let raw = crate::ffmpeg::cmd("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-i", path, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "gray", "-"])
            .output()
            .unwrap()
            .stdout;
        assert_eq!(raw.len(), (W * H) as usize);
        let mut sum = 0.0;
        for yy in y..y + h {
            for xx in x..x + w {
                sum += raw[(yy * W + xx) as usize] as f64;
            }
        }
        sum / (w * h) as f64
    }

    /// Shorts made from a 1080p clip with two sound tracks: each layout comes out
    /// 1080×1920 with one track, the title is drawn at the top, a trim with a part sped
    /// through is as long as Save would make it, and nothing is left behind.
    #[test]
    fn shorts_come_out_vertical_with_the_title_on_top() {
        crate::ffmpeg::init(None);
        if crate::ffmpeg::skip_media_tests() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("hindsight-short-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("Test 2026-01-01 00-00-00.mp4");
        let made = crate::ffmpeg::cmd("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=30:d=6,format=yuv420p"])
            .args(["-f", "lavfi", "-i", "sine=f=440:d=6", "-f", "lavfi", "-i", "sine=f=660:d=6"])
            .args(["-map", "0", "-map", "1", "-map", "2", "-c:v", "h264_nvenc", "-cq", "20", "-g", "30", "-c:a", "aac"])
            .args(["-metadata:s:a:0", "title=Game", "-metadata:s:a:1", "title=Mic"])
            .arg(&src)
            .status()
            .unwrap();
        assert!(made.success());
        // A white title, 900×160.
        let png = dir.join("title.png");
        let made = crate::ffmpeg::cmd("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "color=c=white:s=900x160", "-frames:v", "1"])
            .arg(&png)
            .status()
            .unwrap();
        assert!(made.success());
        let title = std::fs::read(&png).unwrap();
        std::fs::remove_file(&png).unwrap();
        let path = src.to_string_lossy().into_owned();
        let whole = ShortFrom { pieces: None, fast: &[], quiet: &[], shape: None, hides: &[] };
        let cam = Some(crate::library::Crop { x: 0.75, y: 0.0, w: 0.25, h: 0.25, fit: None });
        for (layout, cam) in [("crop", None), ("fit", None), ("cam", cam)] {
            let o = Opts { layout: layout.into(), x: 0.3, cam };
            let out = make_short(&path, &whole, &Default::default(), &o, Some(&title)).unwrap();
            assert!(out.ends_with("Test 2026-01-01 00-00-00 (Short).mp4"), "{out}");
            let p = probe(&out).unwrap();
            eprintln!("{layout}: {}x{} {:.2}s {} track(s) {}", p.width, p.height, p.duration, p.audio_tracks, p.codec);
            assert_eq!((p.width, p.height, p.audio_tracks), (1080, 1920, 1));
            assert_eq!(p.codec, "h264");
            assert!((p.duration - 6.0).abs() < 0.15);
            // The title: white across the middle of where it goes.
            let y = if layout == "cam" { 608 - 80 } else { 150 };
            let l = luma(&out, 300, y + 40, 480, 80);
            eprintln!("  title brightness {l:.0}");
            assert!(l > 230.0, "{layout}: no title ({l})");
            std::fs::remove_file(&out).unwrap();
        }
        // No title: the testsrc picture there, not white.
        let o = Opts { layout: "crop".into(), x: 0.5, cam: None };
        let out = make_short(&path, &whole, &Default::default(), &o, None).unwrap();
        assert!(luma(&out, 300, 190, 480, 80) < 230.0);
        std::fs::remove_file(&out).unwrap();
        // Studio's trim: 0-2 s as it is, 2-6 s sped through at 4x.
        let pieces = [(0.0, 2.0), (2.0, 6.0)];
        let fast = [0.0, 4.0];
        let from = ShortFrom { pieces: Some(&pieces), fast: &fast, quiet: &[false, true], shape: None, hides: &[] };
        let out = make_short(&path, &from, &Default::default(), &o, None).unwrap();
        let p = probe(&out).unwrap();
        let want = crate::library::segments_len(&[(0.0, 2.0, 0.0), (2.0, 6.0, 4.0)], None);
        eprintln!("trim: {:.2}s (expected {want:.2}), {}x{}", p.duration, p.width, p.height);
        assert!((p.duration - want).abs() < 0.15, "{}", p.duration);
        assert_eq!((p.width, p.height, p.audio_tracks), (1080, 1920, 1));
        std::fs::remove_file(&out).unwrap();
        // Only the clip is left: no hidden trim, title or part files.
        let left: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, vec!["Test 2026-01-01 00-00-00.mp4"], "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
