use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pipewire as pw;
use pw::{
    context::Context,
    main_loop::MainLoop,
    properties::properties,
    spa::{
        param::video::{VideoFormat, VideoInfoRaw},
        pod::Pod,
        utils::Direction,
    },
    stream::{Stream, StreamFlags},
};
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

use crate::{CropBounds, Error, Result, portal::PortalSession};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Bgra,
    Rgba,
    Bgrx,
    Rgbx,
    Unknown,
}

impl From<VideoFormat> for PixelFormat {
    fn from(format: VideoFormat) -> Self {
        match format {
            VideoFormat::BGRA => PixelFormat::Bgra,
            VideoFormat::RGBA => PixelFormat::Rgba,
            VideoFormat::BGRx => PixelFormat::Bgrx,
            VideoFormat::RGBx => PixelFormat::Rgbx,
            _ => PixelFormat::Unknown,
        }
    }
}

pub struct VideoFrame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub format: PixelFormat,
    pub timestamp: Duration,
}

pub enum Frame {
    Video(VideoFrame),
}

pub struct Capturer {
    session: PortalSession,
    running: Arc<AtomicBool>,
    frame_tx: Option<mpsc::Sender<Frame>>,
    thread_handle: Mutex<Option<JoinHandle<()>>>,
    frames_captured: Arc<AtomicU64>,
    frames_dropped: Arc<AtomicU64>,
}

impl Capturer {
    pub fn builder(session: PortalSession) -> CapturerBuilder {
        CapturerBuilder {
            session,
            frame_callback: None,
            crop_bounds: None,
        }
    }

    pub fn start(&self) -> Result<()> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        let node_id = self.session.node_id;
        let frame_tx = self.frame_tx.clone();
        let running_clone = self.running.clone();
        let frames_captured = self.frames_captured.clone();
        let frames_dropped = self.frames_dropped.clone();

        self.frames_captured.store(0, Ordering::Relaxed);
        self.frames_dropped.store(0, Ordering::Relaxed);

        let handle = std::thread::spawn(move || {
            if let Err(e) = run_pipewire_loop(
                node_id,
                frame_tx,
                running_clone,
                frames_captured,
                frames_dropped,
            ) {
                error!("PipeWire loop error: {}", e);
            }
        });

        if let Ok(mut thread_handle) = self.thread_handle.lock() {
            *thread_handle = Some(handle);
        } else {
            warn!("Failed to store thread handle - thread cleanup may not work correctly");
        }

        info!("Started capture");
        Ok(())
    }

    pub fn stop(&self) -> Result<()> {
        self.running.store(false, Ordering::SeqCst);

        if let Ok(mut thread_handle) = self.thread_handle.lock()
            && let Some(handle) = thread_handle.take()
        {
            let timeout = Duration::from_secs(2);
            let start = std::time::Instant::now();

            loop {
                if handle.is_finished() {
                    if let Err(e) = handle.join() {
                        warn!("PipeWire thread panicked: {:?}", e);
                    }
                    break;
                }

                if start.elapsed() > timeout {
                    warn!(
                        "PipeWire thread did not stop within {:?}, abandoning",
                        timeout
                    );
                    break;
                }

                std::thread::sleep(Duration::from_millis(50));
            }
        }

        info!("Stopped capture");
        Ok(())
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

impl Drop for Capturer {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);

        if let Ok(mut thread_handle) = self.thread_handle.lock()
            && let Some(handle) = thread_handle.take()
        {
            let timeout = Duration::from_millis(500);
            let start = std::time::Instant::now();

            while !handle.is_finished() && start.elapsed() < timeout {
                std::thread::sleep(Duration::from_millis(10));
            }

            if handle.is_finished() {
                handle.join().ok();
            }
        }
    }
}

pub struct CapturerBuilder {
    session: PortalSession,
    frame_callback: Option<Box<dyn FnMut(Frame) + Send + 'static>>,
    crop_bounds: Option<CropBounds>,
}

impl CapturerBuilder {
    pub fn with_frame_callback(mut self, cb: impl FnMut(Frame) + Send + 'static) -> Self {
        self.frame_callback = Some(Box::new(cb));
        self
    }

    pub fn with_crop_bounds(mut self, bounds: CropBounds) -> Self {
        self.crop_bounds = Some(bounds);
        self
    }

    pub fn build(self) -> Result<Capturer> {
        let (tx, mut rx) = mpsc::channel(8);
        let crop_bounds = self.crop_bounds;

        if let Some(mut callback) = self.frame_callback {
            let future = async move {
                while let Some(frame) = rx.recv().await {
                    let cropped_frame = if let Some(bounds) = crop_bounds {
                        crop_frame(frame, bounds)
                    } else {
                        frame
                    };
                    callback(cropped_frame);
                }
            };

            match tokio::runtime::Handle::try_current() {
                Ok(handle) => {
                    handle.spawn(future);
                }
                Err(_) => {
                    std::thread::spawn(move || {
                        let rt = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .expect("failed to create tokio runtime for frame callback");
                        rt.block_on(future);
                    });
                }
            }
        }

        Ok(Capturer {
            session: self.session,
            running: Arc::new(AtomicBool::new(false)),
            frame_tx: Some(tx),
            thread_handle: Mutex::new(None),
            frames_captured: Arc::new(AtomicU64::new(0)),
            frames_dropped: Arc::new(AtomicU64::new(0)),
        })
    }
}

fn run_pipewire_loop(
    node_id: u32,
    frame_tx: Option<mpsc::Sender<Frame>>,
    running: Arc<AtomicBool>,
    frames_captured: Arc<AtomicU64>,
    frames_dropped: Arc<AtomicU64>,
) -> Result<()> {
    let mainloop = MainLoop::new(None).map_err(|e| Error::PipeWire(e.to_string()))?;
    let context = Context::new(&mainloop).map_err(|e| Error::PipeWire(e.to_string()))?;
    let core = context
        .connect(None)
        .map_err(|e| Error::PipeWire(e.to_string()))?;

    let stream = Stream::new(
        &core,
        "cap-screen-capture",
        properties! {
            *pw::keys::MEDIA_TYPE => "Video",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::MEDIA_ROLE => "Screen",
        },
    )
    .map_err(|e| Error::PipeWire(e.to_string()))?;

    let frame_tx_clone = frame_tx.clone();
    let start_instant = Instant::now();

    let _listener = stream
        .add_local_listener_with_user_data(StreamData {
            format: None,
            frame_tx: frame_tx_clone,
            frames_captured: frames_captured.clone(),
            frames_dropped: frames_dropped.clone(),
            consecutive_drops: 0,
            backpressure_active: false,
            last_backpressure_log: Instant::now(),
        })
        .process(move |stream, data| {
            if let Some(mut buffer) = stream.dequeue_buffer() {
                let datas = buffer.datas_mut();
                if datas.is_empty() {
                    return;
                }

                let data_ref = &mut datas[0];
                let chunk_size;
                let chunk_stride;
                {
                    let chunk = data_ref.chunk();
                    if chunk.size() == 0 {
                        return;
                    }
                    chunk_size = chunk.size() as usize;
                    chunk_stride = chunk.stride() as u32;
                }

                if data.format.is_none() || data_ref.data().is_none() {
                    return;
                }

                if data.backpressure_active {
                    data.consecutive_drops += 1;
                    data.frames_dropped.fetch_add(1, Ordering::Relaxed);

                    if data.consecutive_drops % 30 == 0
                        && data.last_backpressure_log.elapsed() >= Duration::from_secs(1)
                    {
                        warn!(
                            "PipeWire backpressure: skipped {} consecutive frames",
                            data.consecutive_drops
                        );
                        data.last_backpressure_log = Instant::now();
                    }

                    if data.consecutive_drops % 4 == 0 {
                        data.backpressure_active = false;
                        data.consecutive_drops = 0;
                    }

                    return;
                }

                let format = data.format.as_ref().unwrap();
                let slice = data_ref.data().unwrap();
                let frame_data = slice[..chunk_size].to_vec();

                let frame = VideoFrame {
                    data: frame_data,
                    width: format.size().width,
                    height: format.size().height,
                    stride: chunk_stride,
                    format: format.format().into(),
                    timestamp: start_instant.elapsed(),
                };

                if let Some(tx) = &data.frame_tx {
                    if tx.try_send(Frame::Video(frame)).is_err() {
                        data.frames_dropped.fetch_add(1, Ordering::Relaxed);
                        data.consecutive_drops += 1;

                        if data.consecutive_drops >= 4 {
                            data.backpressure_active = true;
                            warn!(
                                "PipeWire backpressure activated after {} consecutive drops",
                                data.consecutive_drops
                            );
                            data.last_backpressure_log = Instant::now();
                        }
                    } else {
                        data.frames_captured.fetch_add(1, Ordering::Relaxed);
                        data.consecutive_drops = 0;
                    }
                }
            }
        })
        .param_changed(|_, data, id, pod| {
            if id != pw::spa::param::ParamType::Format.as_raw() {
                return;
            }

            if let Some(pod) = pod
                && pw::spa::param::format_utils::parse_format(pod).is_ok()
            {
                let mut format = VideoInfoRaw::new();
                format.parse(pod).ok();
                debug!(
                    "Format changed: {:?} {}x{}",
                    format.format(),
                    format.size().width,
                    format.size().height
                );
                data.format = Some(format);
            }
        })
        .register()
        .map_err(|e| Error::PipeWire(e.to_string()))?;

    let obj = pw::spa::pod::object!(
        pw::spa::utils::SpaTypes::ObjectParamFormat,
        pw::spa::param::ParamType::EnumFormat,
        pw::spa::pod::property!(
            pw::spa::param::format::FormatProperties::MediaType,
            Id,
            pw::spa::param::format::MediaType::Video
        ),
        pw::spa::pod::property!(
            pw::spa::param::format::FormatProperties::MediaSubtype,
            Id,
            pw::spa::param::format::MediaSubtype::Raw
        ),
        pw::spa::pod::property!(
            pw::spa::param::format::FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            pw::spa::param::video::VideoFormat::BGRA,
            pw::spa::param::video::VideoFormat::RGBA,
            pw::spa::param::video::VideoFormat::BGRx,
            pw::spa::param::video::VideoFormat::RGBx
        ),
    );

    let values: Vec<u8> = pw::spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &pw::spa::pod::Value::Object(obj),
    )
    .map_err(|e| Error::PipeWire(format!("Failed to serialize params: {:?}", e)))?
    .0
    .into_inner();

    let pod = Pod::from_bytes(&values)
        .ok_or_else(|| Error::PipeWire("Failed to parse pod".to_string()))?;
    let mut params = [pod];

    stream
        .connect(
            Direction::Input,
            Some(node_id),
            StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS,
            &mut params,
        )
        .map_err(|e| Error::PipeWire(e.to_string()))?;

    info!("Connected to PipeWire node {}", node_id);

    let mut last_stats_time = Instant::now();
    let mut last_dropped_count = 0u64;

    loop {
        if !running.load(Ordering::Relaxed) {
            break;
        }

        mainloop.loop_().iterate(Duration::from_millis(16));

        let elapsed = last_stats_time.elapsed();
        if elapsed >= Duration::from_secs(5) {
            let captured = frames_captured.load(Ordering::Relaxed);
            let dropped = frames_dropped.load(Ordering::Relaxed);
            let new_drops = dropped.saturating_sub(last_dropped_count);

            if new_drops > 0 {
                let total = captured + dropped;
                let drop_pct = if total > 0 {
                    (dropped as f64 / total as f64) * 100.0
                } else {
                    0.0
                };
                warn!(
                    "PipeWire capture: {new_drops} frames dropped in last {:.0}s ({dropped} total dropped, {drop_pct:.1}% drop rate)",
                    elapsed.as_secs_f64()
                );
            }

            last_dropped_count = dropped;
            last_stats_time = Instant::now();
        }
    }

    Ok(())
}

struct StreamData {
    format: Option<VideoInfoRaw>,
    frame_tx: Option<mpsc::Sender<Frame>>,
    frames_captured: Arc<AtomicU64>,
    frames_dropped: Arc<AtomicU64>,
    consecutive_drops: u32,
    backpressure_active: bool,
    last_backpressure_log: Instant,
}

fn crop_frame(frame: Frame, bounds: CropBounds) -> Frame {
    let Frame::Video(vf) = frame;

    if bounds.x == 0 && bounds.y == 0 && bounds.width == vf.width && bounds.height == vf.height {
        return Frame::Video(vf);
    }

    let src_width = vf.width as usize;
    let src_height = vf.height as usize;
    let bytes_per_pixel = 4usize;
    let src_stride = vf.stride as usize;

    let crop_x = bounds.x.max(0) as usize;
    let crop_y = bounds.y.max(0) as usize;
    let crop_width = bounds.width as usize;
    let crop_height = bounds.height as usize;

    if crop_x >= src_width || crop_y >= src_height {
        debug!(
            "Crop bounds ({}, {}) outside source dimensions {}x{}",
            crop_x, crop_y, src_width, src_height
        );
        return Frame::Video(vf);
    }

    let actual_crop_width = crop_width.min(src_width.saturating_sub(crop_x));
    let actual_crop_height = crop_height.min(src_height.saturating_sub(crop_y));

    if actual_crop_width == 0 || actual_crop_height == 0 {
        debug!(
            "Effective crop size is zero: {}x{}",
            actual_crop_width, actual_crop_height
        );
        return Frame::Video(vf);
    }

    let dst_stride = actual_crop_width * bytes_per_pixel;
    let mut cropped_data = vec![0u8; dst_stride * actual_crop_height];

    for row in 0..actual_crop_height {
        let src_row = crop_y + row;
        let src_start = src_row * src_stride + crop_x * bytes_per_pixel;
        let src_end = src_start + actual_crop_width * bytes_per_pixel;
        let dst_start = row * dst_stride;
        let dst_end = dst_start + actual_crop_width * bytes_per_pixel;

        if src_end <= vf.data.len() && dst_end <= cropped_data.len() {
            cropped_data[dst_start..dst_end].copy_from_slice(&vf.data[src_start..src_end]);
        }
    }

    Frame::Video(VideoFrame {
        data: cropped_data,
        width: actual_crop_width as u32,
        height: actual_crop_height as u32,
        stride: dst_stride as u32,
        format: vf.format,
        timestamp: vf.timestamp,
    })
}
