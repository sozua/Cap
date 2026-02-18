#![cfg(all(target_os = "linux", feature = "pipewire"))]

mod capture;
mod permission;
mod portal;
mod pulse_audio;
mod x11_capture;

pub use capture::{Capturer, CapturerBuilder, Frame, PixelFormat, VideoFrame};
pub use permission::{check_portal_available, has_permission, request_permission};
pub use portal::{CaptureSource, PortalSession};
pub use pulse_audio::{
    AudioConfig, PulseAudioCapturer, PulseAudioFrame, get_default_monitor_source,
    query_source_config,
};
pub use x11_capture::{X11Capturer, X11Frame, is_wayland_session, is_x11_session, is_xwayland};

#[derive(Debug, Clone, Copy, Default)]
pub struct CropBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl CropBounds {
    pub fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

pub fn is_system_audio_supported() -> bool {
    get_default_monitor_source().is_some()
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Portal error: {0}")]
    Portal(#[from] ashpd::Error),
    #[error("PipeWire error: {0}")]
    PipeWire(String),
    #[error("No streams available")]
    NoStreams,
    #[error("Capture not started")]
    NotStarted,
    #[error("Lock poisoned: {0}")]
    PoisonedLock(String),
    #[error("Session detection failed: {0}")]
    SessionDetectionFailed(String),
    #[error("X11 connection error: {0}")]
    X11Connection(String),
    #[error("PulseAudio error: {0}")]
    PulseAudio(String),
}

pub type Result<T> = std::result::Result<T, Error>;
