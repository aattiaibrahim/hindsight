//! The native engine (Windows Graphics Capture + NVENC) is Windows-only. Elsewhere
//! `encoders::is_nvenc()` is false, so the recorder never starts it.
#![allow(dead_code)]

pub mod window {
    #[derive(Clone, Copy, Debug, serde::Deserialize, Eq, PartialEq, serde::Serialize)]
    pub struct WindowId {
        pub handle: usize,
        pub pid: u32,
    }
    impl WindowId {
        pub fn dimensions(self) -> Option<(i32, i32)> { None }
    }
    #[derive(serde::Serialize)]
    pub struct CaptureWindow { pub id: WindowId }
    pub static SELECTED: std::sync::Mutex<Option<WindowId>> = std::sync::Mutex::new(None);
    pub fn selected() -> Option<WindowId> { None }
    pub fn auto() -> Option<WindowId> { None }
    pub fn source() -> Option<WindowId> { None }
    pub fn set_auto(_: Option<WindowId>) {}
    pub fn set_game_only(_: bool) {}
    pub fn end_auto_if_left() -> bool { false }
    pub fn list() -> Vec<CaptureWindow> { Vec::new() }
}

pub mod away {
    pub fn set_on(_: bool) {}
    pub fn cover_pixels(_: u32, _: u32, _: &str) -> Result<Vec<u8>, String> {
        Err("Hiding part of a clip is only available on Windows.".into())
    }
}

pub mod watch {
    pub fn take_notices() -> Vec<String> { Vec::new() }
    pub fn take_frozen_save() -> bool { false }
}

pub mod preview {
    pub fn frame(_: String, _: Option<super::window::WindowId>, _: bool) -> Result<Vec<u8>, String> {
        Err("Screen preview is only available on Windows.".into())
    }
}

pub mod nvenc {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Codec {
        H264,
        Hevc,
        Av1,
    }

    impl Codec {
        pub fn setting(self) -> &'static str {
            match self {
                Codec::H264 => "h264",
                Codec::Hevc => "hevc",
                Codec::Av1 => "av1",
            }
        }
    }

    /// No NVENC through this path off Windows.
    pub fn supported_codecs() -> Vec<Codec> {
        Vec::new()
    }

    pub fn nvidia_gpu_name() -> String {
        String::new()
    }
}

pub mod pipeline {
    use crate::audio::AudioRing;
    use crate::{monitors, settings::Settings};
    use std::collections::VecDeque;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    pub struct VPacket {
        pub data: Arc<Vec<u8>>,
    }

    pub struct VideoRing {
        pub fps: u32,
        pub packets: VecDeque<VPacket>,
    }

    pub struct AudioTrack {
        pub ring: Arc<Mutex<AudioRing>>,
    }

    pub struct Buffers {
        pub key: String,
        pub video: Mutex<VideoRing>,
        pub audio: Vec<AudioTrack>,
    }

    pub struct Pipeline {
        pub buffers: Arc<Buffers>,
        pub labels: Vec<String>,
        pub audio_error: Option<String>,
    }

    const WINDOWS_ONLY: &str = "Native capture is only on Windows.";

    impl Pipeline {
        pub fn start(_s: &Settings, _m: &monitors::Monitor, _w: u32, _h: u32, _key: String) -> Result<Pipeline, String> {
            Err(WINDOWS_ONLY.into())
        }
        pub fn start_source(s: &Settings, m: &monitors::Monitor, w: u32, h: u32, key: String, _: Option<super::window::WindowId>) -> Result<Pipeline, String> {
            Self::start(s, m, w, h, key)
        }
        pub fn failed(&self) -> Option<String> {
            Some(WINDOWS_ONLY.into())
        }
        pub fn frame_age(&self) -> Duration {
            Duration::ZERO
        }
        pub fn begin_recording(&self, _dir: &Path, _part: u32) -> Result<(), String> {
            Err(WINDOWS_ONLY.into())
        }
        pub fn end_recording(&self) -> Option<(PathBuf, u32)> {
            None
        }
    }

    pub fn save(_runs: &[Arc<Buffers>], _seconds: u32, _out: &Path, _scratch: &Path) -> Result<(), String> {
        Err(WINDOWS_ONLY.into())
    }

    /// Same marker as on Windows, so a half-saved clip from there is still hidden.
    pub const SAVING: &str = ".saving";

    pub fn recover_saves(_clips_dir: &Path) -> Vec<String> {
        Vec::new()
    }

    pub fn mux_recording_parts(_dir: &Path) {}
}
