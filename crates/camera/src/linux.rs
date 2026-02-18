use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use tracing::{debug, error, info, warn};
use v4l::FourCC;
use v4l::capability::Flags as CapabilityFlags;
use v4l::frameinterval::FrameIntervalEnum;
use v4l::framesize::FrameSizeEnum;
use v4l::prelude::*;
use v4l::video::Capture;

fn list_v4l2_devices() -> Vec<(String, String)> {
    let mut devices = Vec::new();

    if let Ok(entries) = std::fs::read_dir("/dev") {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(name) = path.file_name().and_then(|n| n.to_str())
                && name.starts_with("video")
                && let Some(device_name) = get_device_name(&path)
            {
                let device_path = path.to_string_lossy().to_string();
                if !device_name.is_empty() && is_capture_device(&device_path) {
                    devices.push((device_path, device_name));
                }
            }
        }
    }

    devices
}

fn get_device_name(path: &std::path::Path) -> Option<String> {
    let device_name = path.file_name()?.to_str()?;
    let sysfs_path = format!("/sys/class/video4linux/{}/name", device_name);

    if let Ok(content) = std::fs::read_to_string(&sysfs_path) {
        let name = content.trim().to_string();
        if !name.is_empty() {
            return Some(name);
        }
    }

    Some(device_name.to_string())
}

fn is_capture_device(device_path: &str) -> bool {
    let Ok(dev) = Device::with_path(device_path) else {
        return false;
    };

    let Ok(caps) = dev.query_caps() else {
        return false;
    };

    caps.capabilities.contains(CapabilityFlags::VIDEO_CAPTURE)
}

fn query_device_formats(device_path: &str) -> Vec<Format> {
    let mut formats = Vec::new();

    let Ok(dev) = Device::with_path(device_path) else {
        warn!("Failed to open device: {}", device_path);
        return get_fallback_formats();
    };

    let fourcc_mjpeg = FourCC::new(b"MJPG");
    let fourcc_yuyv = FourCC::new(b"YUYV");
    let fourcc_nv12 = FourCC::new(b"NV12");
    let fourcc_rgb3 = FourCC::new(b"RGB3");
    let fourcc_bgr3 = FourCC::new(b"BGR3");
    let supported_formats = [
        (fourcc_yuyv, V4L2PixelFormat::Yuyv),
        (fourcc_nv12, V4L2PixelFormat::Nv12),
        (fourcc_rgb3, V4L2PixelFormat::Rgb24),
        (fourcc_bgr3, V4L2PixelFormat::Bgr24),
        (fourcc_mjpeg, V4L2PixelFormat::Mjpeg),
    ];

    for (fourcc, pixel_format) in &supported_formats {
        let Ok(framesizes) = dev.enum_framesizes(*fourcc) else {
            continue;
        };

        for framesize in framesizes {
            let resolutions: Vec<(u32, u32)> = match framesize.size {
                FrameSizeEnum::Discrete(discrete) => {
                    vec![(discrete.width, discrete.height)]
                }
                FrameSizeEnum::Stepwise(stepwise) => {
                    let mut res = Vec::new();
                    let standard_resolutions = [(1920, 1080), (1280, 720), (640, 480), (320, 240)];
                    for (w, h) in standard_resolutions {
                        if w >= stepwise.min_width
                            && w <= stepwise.max_width
                            && h >= stepwise.min_height
                            && h <= stepwise.max_height
                        {
                            res.push((w, h));
                        }
                    }
                    res
                }
            };

            for (width, height) in resolutions {
                let frame_rates = query_frame_rates(&dev, *fourcc, width, height);

                for fps in frame_rates {
                    formats.push(Format {
                        native: LinuxCameraFormat {
                            width,
                            height,
                            frame_rate: fps,
                            pixel_format: *pixel_format,
                        },
                        info: FormatInfo {
                            width,
                            height,
                            frame_rate: fps as f32,
                        },
                    });
                }
            }
        }
    }

    if formats.is_empty() {
        return get_fallback_formats();
    }

    formats.sort_by(|a, b| {
        let pixels_a = a.info.width * a.info.height;
        let pixels_b = b.info.width * b.info.height;
        pixels_b.cmp(&pixels_a).then_with(|| {
            b.info
                .frame_rate
                .partial_cmp(&a.info.frame_rate)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    });

    formats.dedup_by(|a, b| {
        a.info.width == b.info.width
            && a.info.height == b.info.height
            && (a.info.frame_rate - b.info.frame_rate).abs() < 0.1
    });

    formats
}

fn query_frame_rates(dev: &Device, fourcc: FourCC, width: u32, height: u32) -> Vec<u32> {
    let fallback_rates = vec![30, 15];

    let Ok(intervals) = dev.enum_frameintervals(fourcc, width, height) else {
        return fallback_rates;
    };

    let mut rates: Vec<u32> = intervals
        .into_iter()
        .filter_map(|fi| match fi.interval {
            FrameIntervalEnum::Discrete(d) => {
                if d.numerator > 0 && d.denominator > 0 {
                    Some(d.denominator / d.numerator)
                } else {
                    None
                }
            }
            FrameIntervalEnum::Stepwise(s) => {
                if s.min.numerator > 0 && s.min.denominator > 0 {
                    Some(s.min.denominator / s.min.numerator)
                } else {
                    None
                }
            }
        })
        .filter(|fps| (10..=120).contains(fps))
        .collect();

    rates.sort_by(|a, b| b.cmp(a));
    rates.dedup();

    if rates.is_empty() {
        fallback_rates
    } else {
        rates
    }
}

fn get_fallback_formats() -> Vec<Format> {
    let fallback_resolutions = [(1280, 720), (640, 480), (320, 240)];
    fallback_resolutions
        .into_iter()
        .map(|(w, h)| Format {
            native: LinuxCameraFormat {
                width: w,
                height: h,
                frame_rate: 30,
                pixel_format: V4L2PixelFormat::Yuyv,
            },
            info: FormatInfo {
                width: w,
                height: h,
                frame_rate: 30.0,
            },
        })
        .collect()
}

pub(super) fn list_cameras_impl() -> impl Iterator<Item = CameraInfo> {
    let devices = list_v4l2_devices();

    devices
        .into_iter()
        .map(|(device_path, name)| CameraInfo {
            device_id: device_path,
            model_id: None,
            display_name: name,
        })
        .collect::<Vec<_>>()
        .into_iter()
}

impl CameraInfo {
    pub(super) fn formats_impl(&self) -> Option<Vec<Format>> {
        let formats = query_device_formats(&self.device_id);
        if formats.is_empty() {
            None
        } else {
            Some(formats)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum V4L2PixelFormat {
    Yuyv,
    Mjpeg,
    Nv12,
    Rgb24,
    Bgr24,
}

#[derive(Debug, Clone)]
pub struct LinuxCameraFormat {
    pub width: u32,
    pub height: u32,
    pub frame_rate: u32,
    pub pixel_format: V4L2PixelFormat,
}

pub type NativeFormat = LinuxCameraFormat;

pub struct LinuxCaptureHandle {
    running: Arc<AtomicBool>,
    thread_handle: Option<std::thread::JoinHandle<()>>,
}

impl LinuxCaptureHandle {
    pub fn stop_capturing(mut self) -> Result<(), String> {
        self.running.store(false, Ordering::SeqCst);
        if let Some(handle) = self.thread_handle.take() {
            handle
                .join()
                .map_err(|_| "Failed to join camera thread".to_string())?;
        }
        Ok(())
    }
}

impl Drop for LinuxCaptureHandle {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(handle) = self.thread_handle.take() {
            let _ = handle.join();
        }
    }
}

pub type NativeCaptureHandle = LinuxCaptureHandle;

#[derive(Debug, Clone)]
pub struct NativeCapturedFrame {
    data: Arc<Vec<u8>>,
    width: u32,
    height: u32,
}

impl NativeCapturedFrame {
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn data_arc(&self) -> &Arc<Vec<u8>> {
        &self.data
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
}

#[derive(thiserror::Error, Debug)]
pub enum LinuxCameraError {
    #[error("FFmpeg error: {0}")]
    FFmpeg(String),
    #[error("Device not found")]
    DeviceNotFound,
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

pub(super) fn start_capturing_impl(
    camera: &CameraInfo,
    format: Format,
    mut callback: impl FnMut(CapturedFrame) + Send + 'static,
) -> Result<LinuxCaptureHandle, StartCapturingError> {
    let device_path = camera.device_id.clone();
    let width = format.info.width;
    let height = format.info.height;
    let frame_rate = format.native.frame_rate;
    let pixel_format = format.native.pixel_format;

    if !std::path::Path::new(&device_path).exists() {
        return Err(StartCapturingError::DeviceNotFound);
    }

    let running = Arc::new(AtomicBool::new(true));
    let running_clone = running.clone();

    let thread_handle = std::thread::spawn(move || {
        info!(
            "Starting camera capture: {} at {}x{} {}fps",
            device_path, width, height, frame_rate
        );

        if let Err(e) = run_v4l2_capture(
            &device_path,
            width,
            height,
            frame_rate,
            pixel_format,
            &running_clone,
            &mut callback,
        ) {
            error!("Camera capture error: {}", e);
        }

        info!("Camera capture stopped");
    });

    Ok(LinuxCaptureHandle {
        running,
        thread_handle: Some(thread_handle),
    })
}

fn open_v4l2_device(
    device_path: &str,
    running: &Arc<AtomicBool>,
) -> Result<Device, LinuxCameraError> {
    let max_retries = 10;
    for attempt in 0..max_retries {
        if !running.load(Ordering::SeqCst) {
            return Err(LinuxCameraError::Io(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "Capture cancelled",
            )));
        }
        match Device::with_path(device_path) {
            Ok(dev) => return Ok(dev),
            Err(e) if attempt < max_retries - 1 => {
                warn!(
                    "Failed to open V4L2 device (attempt {}/{}): {}. Retrying...",
                    attempt + 1,
                    max_retries,
                    e
                );
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            Err(e) => return Err(LinuxCameraError::Io(e)),
        }
    }
    unreachable!()
}

fn create_v4l2_stream(
    dev: &Device,
    width: u32,
    height: u32,
    frame_rate: u32,
    pixel_format: V4L2PixelFormat,
) -> Result<(v4l::io::mmap::Stream<'_>, u32, u32, usize, Option<u32>), LinuxCameraError> {
    let fourcc = match pixel_format {
        V4L2PixelFormat::Yuyv => FourCC::new(b"YUYV"),
        V4L2PixelFormat::Mjpeg => FourCC::new(b"MJPG"),
        V4L2PixelFormat::Nv12 => FourCC::new(b"NV12"),
        V4L2PixelFormat::Rgb24 => FourCC::new(b"RGB3"),
        V4L2PixelFormat::Bgr24 => FourCC::new(b"BGR3"),
    };

    let mut fmt = dev.format()?;
    fmt.width = width;
    fmt.height = height;
    fmt.fourcc = fourcc;
    let fmt = dev.set_format(&fmt)?;
    let actual_width = fmt.width;
    let actual_height = fmt.height;
    let stride = fmt.stride as usize;
    let colorspace = fmt.colorspace;

    let mut params = dev.params()?;
    params.interval = v4l::fraction::Fraction::new(1, frame_rate);
    let _ = dev.set_params(&params);

    let stream = v4l::io::mmap::Stream::with_buffers(dev, v4l::buffer::Type::VideoCapture, 4)?;

    Ok((
        stream,
        actual_width,
        actual_height,
        stride,
        Some(colorspace as u32),
    ))
}

const POLL_TIMEOUT_MS: i32 = 3000;
const STREAM_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const MAX_CONSECUTIVE_STALLS: u32 = 3;

fn restart_stream<'a>(
    dev: &'a Device,
    stream: &mut Option<v4l::io::mmap::Stream<'a>>,
    width: u32,
    height: u32,
    frame_rate: u32,
    pixel_format: V4L2PixelFormat,
    stream_frame_count: &mut u64,
) -> bool {
    drop(stream.take());
    match create_v4l2_stream(dev, width, height, frame_rate, pixel_format) {
        Ok((new_stream, ..)) => {
            *stream = Some(new_stream);
            *stream_frame_count = 0;
            info!("V4L2 stream restarted successfully");
            true
        }
        Err(e) => {
            error!("Failed to restart V4L2 stream: {}", e);
            false
        }
    }
}

fn run_v4l2_capture(
    device_path: &str,
    width: u32,
    height: u32,
    frame_rate: u32,
    pixel_format: V4L2PixelFormat,
    running: &Arc<AtomicBool>,
    callback: &mut impl FnMut(CapturedFrame),
) -> Result<(), LinuxCameraError> {
    use v4l::io::traits::CaptureStream;

    let dev = open_v4l2_device(device_path, running)?;
    let handle = dev.handle();

    let (stream, actual_width, actual_height, stride, colorspace) =
        create_v4l2_stream(&dev, width, height, frame_rate, pixel_format)?;
    let mut stream = Some(stream);

    let mut mjpeg_decoder = if pixel_format == V4L2PixelFormat::Mjpeg {
        ffmpeg::init().map_err(|e| LinuxCameraError::FFmpeg(e.to_string()))?;
        Some(MjpegState::new()?)
    } else {
        None
    };

    let start_time = std::time::Instant::now();

    info!(
        "V4L2 camera capture ready: {}x{} stride={} {:?}",
        actual_width, actual_height, stride, pixel_format
    );

    let mut v4l2_frame_count: u64 = 0;
    let mut stream_frame_count: u64 = 0;
    let mut consecutive_stalls: u32 = 0;

    while running.load(Ordering::SeqCst) {
        if stream_frame_count > 0 {
            match handle.poll(libc::POLLIN, POLL_TIMEOUT_MS) {
                Ok(0) => {
                    if !running.load(Ordering::SeqCst) {
                        break;
                    }
                    consecutive_stalls += 1;
                    warn!(
                        "V4L2 capture stall detected (poll timeout {}/{}), restarting stream",
                        consecutive_stalls, MAX_CONSECUTIVE_STALLS
                    );
                    if consecutive_stalls >= MAX_CONSECUTIVE_STALLS {
                        error!(
                            "V4L2 capture stalled after {} consecutive timeouts, giving up",
                            consecutive_stalls
                        );
                        break;
                    }
                    if !restart_stream(
                        &dev,
                        &mut stream,
                        width,
                        height,
                        frame_rate,
                        pixel_format,
                        &mut stream_frame_count,
                    ) {
                        break;
                    }
                    continue;
                }
                Ok(_) => {}
                Err(e) => {
                    if !running.load(Ordering::SeqCst) {
                        break;
                    }
                    if e.raw_os_error() == Some(libc::EINTR) {
                        continue;
                    }
                    warn!("V4L2 poll error: {}", e);
                    continue;
                }
            }
        }

        let s = match stream.as_mut() {
            Some(s) => s,
            None => break,
        };

        let (buf, _meta) = match CaptureStream::next(s) {
            Ok(r) => r,
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                if !running.load(Ordering::SeqCst) {
                    break;
                }
                consecutive_stalls += 1;
                warn!(
                    "V4L2 capture stall detected (stream timeout {}/{}), restarting stream",
                    consecutive_stalls, MAX_CONSECUTIVE_STALLS
                );
                if consecutive_stalls >= MAX_CONSECUTIVE_STALLS {
                    error!(
                        "V4L2 capture stalled after {} consecutive timeouts, giving up",
                        consecutive_stalls
                    );
                    break;
                }
                if !restart_stream(
                    &dev,
                    &mut stream,
                    width,
                    height,
                    frame_rate,
                    pixel_format,
                    &mut stream_frame_count,
                ) {
                    break;
                }
                continue;
            }
            Err(e) => {
                if !running.load(Ordering::SeqCst) {
                    break;
                }
                warn!("V4L2 read error: {}", e);
                continue;
            }
        };

        consecutive_stalls = 0;

        let data = match pixel_format {
            V4L2PixelFormat::Yuyv => {
                yuyv_to_rgb_with_cs(buf, actual_width, actual_height, stride, colorspace)
            }
            V4L2PixelFormat::Nv12 => {
                nv12_to_rgb_with_cs(buf, actual_width, actual_height, stride, colorspace)
            }
            V4L2PixelFormat::Rgb24 => copy_packed(buf, actual_width, actual_height, stride, 3),
            V4L2PixelFormat::Bgr24 => bgr_to_rgb(buf, actual_width, actual_height, stride),
            V4L2PixelFormat::Mjpeg => {
                match mjpeg_decoder
                    .as_mut()
                    .and_then(|s| s.decode_to_rgb(buf).ok().flatten())
                {
                    Some(d) => d,
                    None => {
                        debug!("MJPEG decode failed, skipping frame");
                        continue;
                    }
                }
            }
        };

        if stream_frame_count == 0
            && let Some(s) = stream.as_mut()
        {
            s.set_timeout(STREAM_TIMEOUT);
        }
        stream_frame_count += 1;

        v4l2_frame_count += 1;
        if v4l2_frame_count.is_multiple_of(90) {
            debug!("V4L2 loop frame #{}", v4l2_frame_count);
        }

        callback(CapturedFrame {
            native: NativeCapturedFrame {
                data: Arc::new(data),
                width: actual_width,
                height: actual_height,
            },
            timestamp: start_time.elapsed(),
        });
    }

    info!("V4L2 capture stopping (running=false), releasing device");

    Ok(())
}

#[derive(Debug, Clone, Copy)]
struct YuvCoeffs {
    y_mult: i32,
    cr_r: i32,
    cb_g: i32,
    cr_g: i32,
    cb_b: i32,
    y_offset: i32,
}

fn detect_yuv_coefficients(_width: u32, height: u32, colorspace: Option<u32>) -> YuvCoeffs {
    let is_full_range = colorspace == Some(7);

    let is_hd = height >= 720;

    match (is_hd, is_full_range) {
        (false, true) => YuvCoeffs {
            y_mult: 256,
            cr_r: 359,
            cb_g: 88,
            cr_g: 183,
            cb_b: 454,
            y_offset: 0,
        },
        (false, false) => YuvCoeffs {
            y_mult: 298,
            cr_r: 409,
            cb_g: 100,
            cr_g: 208,
            cb_b: 516,
            y_offset: 16,
        },
        (true, true) => YuvCoeffs {
            y_mult: 256,
            cr_r: 403,
            cb_g: 48,
            cr_g: 120,
            cb_b: 475,
            y_offset: 0,
        },
        (true, false) => YuvCoeffs {
            y_mult: 298,
            cr_r: 459,
            cb_g: 55,
            cr_g: 136,
            cb_b: 541,
            y_offset: 16,
        },
    }
}

fn yuyv_to_rgb_with_cs(
    src: &[u8],
    width: u32,
    height: u32,
    stride: usize,
    colorspace: Option<u32>,
) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let c = detect_yuv_coefficients(width, height, colorspace);
    let mut rgb = Vec::with_capacity(w * h * 3);

    for y in 0..h {
        let row_start = y * stride;
        for x in (0..w).step_by(2) {
            let base = row_start + x * 2;
            if base + 3 >= src.len() {
                break;
            }

            let y0 = src[base] as i32;
            let cb = src[base + 1] as i32 - 128;
            let y1 = src[base + 2] as i32;
            let cr = src[base + 3] as i32 - 128;

            let c0 = y0 - c.y_offset;
            let c1 = y1 - c.y_offset;

            rgb.push(((c.y_mult * c0 + c.cr_r * cr + 128) >> 8).clamp(0, 255) as u8);
            rgb.push(((c.y_mult * c0 - c.cb_g * cb - c.cr_g * cr + 128) >> 8).clamp(0, 255) as u8);
            rgb.push(((c.y_mult * c0 + c.cb_b * cb + 128) >> 8).clamp(0, 255) as u8);

            rgb.push(((c.y_mult * c1 + c.cr_r * cr + 128) >> 8).clamp(0, 255) as u8);
            rgb.push(((c.y_mult * c1 - c.cb_g * cb - c.cr_g * cr + 128) >> 8).clamp(0, 255) as u8);
            rgb.push(((c.y_mult * c1 + c.cb_b * cb + 128) >> 8).clamp(0, 255) as u8);
        }
    }

    rgb
}

fn nv12_to_rgb_with_cs(
    src: &[u8],
    width: u32,
    height: u32,
    stride: usize,
    colorspace: Option<u32>,
) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let co = detect_yuv_coefficients(width, height, colorspace);
    let mut rgb = Vec::with_capacity(w * h * 3);

    let y_plane_size = stride * h;

    for y in 0..h {
        for x in 0..w {
            let y_val = src[y * stride + x] as i32;

            let uv_row = y / 2;
            let uv_col = x & !1;
            let uv_offset = y_plane_size + uv_row * stride + uv_col;

            let cb = if uv_offset < src.len() {
                src[uv_offset] as i32 - 128
            } else {
                0
            };
            let cr = if uv_offset + 1 < src.len() {
                src[uv_offset + 1] as i32 - 128
            } else {
                0
            };

            let c_val = y_val - co.y_offset;
            rgb.push(((co.y_mult * c_val + co.cr_r * cr + 128) >> 8).clamp(0, 255) as u8);
            rgb.push(
                ((co.y_mult * c_val - co.cb_g * cb - co.cr_g * cr + 128) >> 8).clamp(0, 255) as u8,
            );
            rgb.push(((co.y_mult * c_val + co.cb_b * cb + 128) >> 8).clamp(0, 255) as u8);
        }
    }

    rgb
}

fn copy_packed(
    src: &[u8],
    width: u32,
    height: u32,
    stride: usize,
    bytes_per_pixel: usize,
) -> Vec<u8> {
    let row_bytes = width as usize * bytes_per_pixel;
    let h = height as usize;

    if stride == row_bytes {
        let total = row_bytes * h;
        if total <= src.len() {
            return src[..total].to_vec();
        }
    }

    let mut out = Vec::with_capacity(row_bytes * h);
    for y in 0..h {
        let start = y * stride;
        let end = start + row_bytes;
        if end > src.len() {
            break;
        }
        out.extend_from_slice(&src[start..end]);
    }
    out
}

fn bgr_to_rgb(src: &[u8], width: u32, height: u32, stride: usize) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let mut rgb = Vec::with_capacity(w * h * 3);

    for y in 0..h {
        let row_start = y * stride;
        for x in 0..w {
            let base = row_start + x * 3;
            if base + 2 >= src.len() {
                break;
            }
            rgb.push(src[base + 2]);
            rgb.push(src[base + 1]);
            rgb.push(src[base]);
        }
    }

    rgb
}

struct MjpegState {
    decoder: ffmpeg::decoder::Video,
    scaler: Option<ffmpeg::software::scaling::Context>,
    decoded_frame: ffmpeg::frame::Video,
}

impl MjpegState {
    fn new() -> Result<Self, LinuxCameraError> {
        let codec = ffmpeg::codec::decoder::find(ffmpeg::codec::Id::MJPEG)
            .ok_or_else(|| LinuxCameraError::FFmpeg("MJPEG codec not found".to_string()))?;

        let decoder_context = ffmpeg::codec::context::Context::new_with_codec(codec);

        let mut decoder = decoder_context.decoder().video().map_err(|e| {
            LinuxCameraError::FFmpeg(format!("Failed to create MJPEG decoder: {e}"))
        })?;

        decoder.check(ffmpeg::codec::decoder::Check::IGNORE_ERROR);

        Ok(Self {
            decoder,
            scaler: None,
            decoded_frame: ffmpeg::frame::Video::empty(),
        })
    }

    fn decode_to_rgb(&mut self, jpeg_data: &[u8]) -> Result<Option<Vec<u8>>, LinuxCameraError> {
        let packet = ffmpeg::Packet::copy(jpeg_data);

        static FFMPEG_LOG_LOCK: Mutex<()> = Mutex::new(());
        let send_result = {
            let _guard = FFMPEG_LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            unsafe {
                ffmpeg::ffi::av_log_set_level(ffmpeg::ffi::AV_LOG_FATAL);
            }
            let result = self.decoder.send_packet(&packet);
            unsafe {
                ffmpeg::ffi::av_log_set_level(ffmpeg::ffi::AV_LOG_ERROR);
            }
            result
        };
        send_result?;

        if self.decoder.receive_frame(&mut self.decoded_frame).is_err() {
            return Ok(None);
        }

        let w = self.decoded_frame.width();
        let h = self.decoded_frame.height();

        if self.scaler.is_none() {
            self.scaler = Some(
                ffmpeg::software::scaling::Context::get(
                    self.decoded_frame.format(),
                    w,
                    h,
                    ffmpeg::format::Pixel::RGB24,
                    w,
                    h,
                    ffmpeg::software::scaling::Flags::BILINEAR,
                )
                .map_err(|e| LinuxCameraError::FFmpeg(e.to_string()))?,
            );
        }

        let scaler = self.scaler.as_mut().unwrap();
        let mut rgb_frame = ffmpeg::frame::Video::new(ffmpeg::format::Pixel::RGB24, w, h);
        scaler
            .run(&self.decoded_frame, &mut rgb_frame)
            .map_err(|e| LinuxCameraError::FFmpeg(e.to_string()))?;

        let rgb_stride = rgb_frame.stride(0);
        let row_bytes = (w * 3) as usize;
        let src_data = rgb_frame.data(0);

        let data = if rgb_stride == row_bytes {
            src_data[..row_bytes * h as usize].to_vec()
        } else {
            let mut packed = Vec::with_capacity((w * h * 3) as usize);
            for y in 0..h as usize {
                let start = y * rgb_stride;
                let end = start + row_bytes;
                if end > src_data.len() {
                    break;
                }
                packed.extend_from_slice(&src_data[start..end]);
            }
            packed
        };

        Ok(Some(data))
    }
}

impl From<ffmpeg::Error> for LinuxCameraError {
    fn from(e: ffmpeg::Error) -> Self {
        LinuxCameraError::FFmpeg(e.to_string())
    }
}
