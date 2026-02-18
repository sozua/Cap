use super::*;
use crate::output_pipeline::{self, AudioFrame, FFmpegVideoFrame, SetupCtx};
use anyhow::anyhow;
use cap_media_info::{AudioInfo, VideoInfo};
use cap_timestamp::Timestamp;
use futures::{FutureExt as _, channel::mpsc, future::BoxFuture};
use scap_pipewire::{
    CaptureSource, Capturer, CropBounds as PipeWireCropBounds, Frame, PortalSession, X11Capturer,
    is_x11_session,
};
use scap_targets::Display;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tracing::{debug, info, warn};

#[derive(Debug)]
pub struct LinuxCapture;

impl ScreenCaptureFormat for LinuxCapture {
    type VideoFormat = Vec<u8>;

    fn pixel_format() -> ffmpeg::format::Pixel {
        ffmpeg::format::Pixel::BGRA
    }

    fn audio_info() -> AudioInfo {
        AudioInfo::new(
            ffmpeg::format::Sample::F32(ffmpeg::format::sample::Type::Planar),
            48_000,
            2,
        )
        .expect("stereo F32 planar audio config is always valid")
    }
}

pub enum CaptureBackend {
    PipeWire(Capturer),
    X11(Arc<Mutex<X11Capturer>>),
}

pub struct VideoSourceConfig {
    pub video_info: VideoInfo,
    pub(crate) frame_rx: flume::Receiver<RawVideoFrame>,
    pub backend: CaptureBackend,
}

pub(crate) struct RawVideoFrame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub timestamp: Timestamp,
}

pub struct VideoSource {
    video_info: VideoInfo,
    backend: CaptureBackend,
}

impl output_pipeline::VideoSource for VideoSource {
    type Config = VideoSourceConfig;
    type Frame = FFmpegVideoFrame;

    #[allow(clippy::manual_async_fn)]
    fn setup(
        config: Self::Config,
        video_tx: mpsc::Sender<Self::Frame>,
        _ctx: &mut SetupCtx,
    ) -> impl Future<Output = anyhow::Result<Self>> + Send
    where
        Self: Sized,
    {
        async move {
            let frame_rx = config.frame_rx;
            let mut video_tx = video_tx;
            let video_info = config.video_info;

            tokio::spawn(async move {
                while let Ok(raw_frame) = frame_rx.recv_async().await {
                    let mut ffmpeg_frame = ffmpeg::frame::Video::new(
                        LinuxCapture::pixel_format(),
                        raw_frame.width,
                        raw_frame.height,
                    );

                    let linesize = ffmpeg_frame.stride(0);
                    let src_stride = raw_frame.width as usize * 4;

                    for y in 0..raw_frame.height as usize {
                        let src_start = y * src_stride;
                        let dst_start = y * linesize;
                        let src_end = src_start + src_stride;
                        let dst_end = dst_start + src_stride;

                        if src_end <= raw_frame.data.len() {
                            ffmpeg_frame.data_mut(0)[dst_start..dst_end]
                                .copy_from_slice(&raw_frame.data[src_start..src_end]);
                        }
                    }

                    let frame = FFmpegVideoFrame {
                        inner: ffmpeg_frame,
                        timestamp: raw_frame.timestamp,
                    };

                    if video_tx.try_send(frame).is_err() {
                        break;
                    }
                }
            });

            Ok(VideoSource {
                video_info,
                backend: config.backend,
            })
        }
    }

    fn video_info(&self) -> VideoInfo {
        self.video_info
    }

    fn start(&mut self) -> BoxFuture<'_, anyhow::Result<()>> {
        async {
            match &mut self.backend {
                CaptureBackend::PipeWire(capturer) => {
                    capturer.start().map_err(|e| anyhow!("{e}"))?;
                    info!("PipeWire capture started");
                }
                CaptureBackend::X11(capturer) => {
                    capturer
                        .lock()
                        .map_err(|e| anyhow!("X11 capturer lock poisoned: {e}"))?
                        .start()
                        .map_err(|e| anyhow!("{e}"))?;
                    info!("X11 capture started");
                }
            }
            Ok(())
        }
        .boxed()
    }

    fn stop(&mut self) -> BoxFuture<'_, anyhow::Result<()>> {
        async {
            match &mut self.backend {
                CaptureBackend::PipeWire(capturer) => {
                    capturer.stop().map_err(|e| anyhow!("{e}"))?;
                    info!("PipeWire capture stopped");
                }
                CaptureBackend::X11(capturer) => {
                    capturer
                        .lock()
                        .map_err(|e| anyhow!("X11 capturer lock poisoned: {e}"))?
                        .stop()
                        .map_err(|e| anyhow!("{e}"))?;
                    info!("X11 capture stopped");
                }
            }
            Ok(())
        }
        .boxed()
    }
}

pub struct SystemAudioSourceConfig {
    audio_info: AudioInfo,
    source_name: Option<String>,
}

impl SystemAudioSourceConfig {
    pub fn new(source_name: Option<String>) -> Self {
        Self {
            audio_info: LinuxCapture::audio_info(),
            source_name,
        }
    }
}

pub struct SystemAudioSource {
    audio_info: AudioInfo,
    capturer: scap_pipewire::PulseAudioCapturer,
}

impl output_pipeline::AudioSource for SystemAudioSource {
    type Config = SystemAudioSourceConfig;

    #[allow(clippy::manual_async_fn)]
    fn setup(
        config: Self::Config,
        mut audio_tx: mpsc::Sender<AudioFrame>,
        _ctx: &mut SetupCtx,
    ) -> impl Future<Output = anyhow::Result<Self>> + Send + 'static
    where
        Self: Sized,
    {
        async move {
            let start_instant = Instant::now();
            let audio_info = config.audio_info;
            let source_name = config.source_name;

            debug!("Linux system audio: creating PulseAudio capturer (lazy init)");

            let mut capturer = scap_pipewire::PulseAudioCapturer::new(None)
                .map_err(|e| anyhow!("Failed to create PulseAudio capturer: {e}"))?;

            capturer
                .start(source_name, move |frame| {
                    let timestamp = Timestamp::Instant(start_instant + frame.timestamp);
                    let audio_frame =
                        AudioFrame::new(audio_info.wrap_frame(&frame.data), timestamp);
                    let _ = audio_tx.try_send(audio_frame);
                })
                .map_err(|e| anyhow!("Failed to start PulseAudio capture: {e}"))?;

            info!("Linux system audio capture started via PulseAudio");

            Ok(Self {
                audio_info,
                capturer,
            })
        }
    }

    fn audio_info(&self) -> AudioInfo {
        self.audio_info
    }

    fn stop(&mut self) -> impl Future<Output = anyhow::Result<()>> + Send {
        self.capturer.stop();
        async { Ok(()) }
    }
}

impl ScreenCaptureConfig<LinuxCapture> {
    fn get_capture_crop_bounds(&self) -> Option<PipeWireCropBounds> {
        let display = Display::from_id(&self.config.display)?;
        let display_pos = display.raw_handle().logical_position();

        if let Some(ref area_bounds) = self.config.crop_bounds {
            Some(PipeWireCropBounds::new(
                (display_pos.x() + area_bounds.position().x()) as i32,
                (display_pos.y() + area_bounds.position().y()) as i32,
                area_bounds.size().width() as u32,
                area_bounds.size().height() as u32,
            ))
        } else {
            let size = display.raw_handle().logical_size()?;
            Some(PipeWireCropBounds::new(
                display_pos.x() as i32,
                display_pos.y() as i32,
                size.width() as u32,
                size.height() as u32,
            ))
        }
    }

    pub async fn to_sources(
        &self,
    ) -> anyhow::Result<(VideoSourceConfig, Option<SystemAudioSourceConfig>)> {
        if is_x11_session() {
            info!("Detected X11 session, using X11 capture");
            return self.create_x11_sources().await;
        }

        debug!("Attempting PipeWire/Portal capture for Wayland session");

        match self.try_pipewire_sources().await {
            Ok(sources) => Ok(sources),
            Err(e) => {
                warn!("PipeWire capture failed: {e}, falling back to X11");
                self.create_x11_sources().await
            }
        }
    }

    async fn try_pipewire_sources(
        &self,
    ) -> anyhow::Result<(VideoSourceConfig, Option<SystemAudioSourceConfig>)> {
        let system_audio_config = if self.system_audio {
            debug!("Linux screen capture: system audio enabled (will init PulseAudio later)");
            Some(SystemAudioSourceConfig::new(None))
        } else {
            None
        };

        debug!("Linux screen capture: creating portal session");

        let include_cursor = true;
        let source = CaptureSource::Monitor;

        let session = PortalSession::create(source, include_cursor)
            .map_err(|e| anyhow!("Portal session failed: {e}"))?;

        info!(
            "Portal session created: {}x{} node_id={}",
            session.width, session.height, session.node_id
        );

        let crop_bounds = self.get_capture_crop_bounds();

        if let Some(ref bounds) = crop_bounds {
            debug!(
                "PipeWire capture will crop to display at ({},{}) size {}x{}",
                bounds.x, bounds.y, bounds.width, bounds.height
            );
        }

        let (frame_tx, frame_rx) = flume::bounded(8);
        let start_instant = Instant::now();

        let mut builder = Capturer::builder(session.clone()).with_frame_callback(move |frame| {
            let Frame::Video(vf) = frame;
            let timestamp = Timestamp::Instant(start_instant + vf.timestamp);
            let raw_frame = RawVideoFrame {
                data: vf.data,
                width: vf.width,
                height: vf.height,
                timestamp,
            };
            let _ = frame_tx.try_send(raw_frame);
        });

        if let Some(bounds) = crop_bounds {
            builder = builder.with_crop_bounds(bounds);
        }

        let capturer = builder
            .build()
            .map_err(|e| anyhow!("Failed to build capturer: {e}"))?;

        let (output_width, output_height) = if let Some(bounds) = self.get_capture_crop_bounds() {
            (bounds.width, bounds.height)
        } else {
            (session.width, session.height)
        };

        let video_info = VideoInfo::from_raw_ffmpeg(
            LinuxCapture::pixel_format(),
            output_width,
            output_height,
            self.config.fps,
        );

        Ok((
            VideoSourceConfig {
                video_info,
                frame_rx,
                backend: CaptureBackend::PipeWire(capturer),
            },
            system_audio_config,
        ))
    }

    async fn create_x11_sources(
        &self,
    ) -> anyhow::Result<(VideoSourceConfig, Option<SystemAudioSourceConfig>)> {
        debug!("Linux screen capture: creating X11 capturer FIRST (before any audio init)");

        let crop_bounds = self.get_capture_crop_bounds();

        if let Some(ref bounds) = crop_bounds {
            debug!(
                "X11 capture will capture display at ({},{}) size {}x{}",
                bounds.x, bounds.y, bounds.width, bounds.height
            );
        }

        let (frame_tx, frame_rx) = flume::bounded(8);
        let start_instant = Instant::now();

        let capturer = X11Capturer::new(self.config.fps, crop_bounds, move |x11_frame| {
            let timestamp = Timestamp::Instant(start_instant + x11_frame.timestamp);
            let raw_frame = RawVideoFrame {
                data: x11_frame.data,
                width: x11_frame.width,
                height: x11_frame.height,
                timestamp,
            };
            let _ = frame_tx.try_send(raw_frame);
        })
        .map_err(|e| anyhow!("Failed to create X11 capturer: {e}"))?;

        let width = capturer.width();
        let height = capturer.height();

        info!("X11 capturer created: {}x{}", width, height);

        let system_audio_config = if self.system_audio {
            debug!("Linux screen capture: system audio enabled (will init PulseAudio later)");
            Some(SystemAudioSourceConfig::new(None))
        } else {
            None
        };

        let video_info = VideoInfo::from_raw_ffmpeg(
            LinuxCapture::pixel_format(),
            width,
            height,
            self.config.fps,
        );

        Ok((
            VideoSourceConfig {
                video_info,
                frame_rx,
                backend: CaptureBackend::X11(Arc::new(Mutex::new(capturer))),
            },
            system_audio_config,
        ))
    }
}
