use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tracing::{debug, error, info, warn};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::shm::{self, ConnectionExt as ShmConnectionExt};
use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};
use x11rb::rust_connection::RustConnection;

use crate::{CropBounds, Error, Result};

type FrameCallback = Arc<std::sync::Mutex<Option<Box<dyn FnMut(X11Frame) + Send + 'static>>>>;

pub struct X11Capturer {
    running: Arc<AtomicBool>,
    crop_bounds: CropBounds,
    fps: u32,
    frame_callback: FrameCallback,
    thread_handle: Option<std::thread::JoinHandle<()>>,
}

pub struct X11Frame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub timestamp: Duration,
}

impl X11Capturer {
    pub fn new(
        fps: u32,
        crop_bounds: Option<CropBounds>,
        frame_callback: impl FnMut(X11Frame) + Send + 'static,
    ) -> Result<Self> {
        let (conn, screen_num) = RustConnection::connect(None)
            .map_err(|e| Error::X11Connection(format!("Failed to connect to X11: {e}")))?;

        let screen = &conn.setup().roots[screen_num];

        let crop_bounds = crop_bounds.unwrap_or(CropBounds {
            x: 0,
            y: 0,
            width: screen.width_in_pixels as u32,
            height: screen.height_in_pixels as u32,
        });

        info!(
            "X11 capture initialized: {}x{} at ({},{}) @ {}fps",
            crop_bounds.width, crop_bounds.height, crop_bounds.x, crop_bounds.y, fps
        );

        Ok(Self {
            running: Arc::new(AtomicBool::new(false)),
            crop_bounds,
            fps,
            frame_callback: Arc::new(std::sync::Mutex::new(Some(Box::new(frame_callback)))),
            thread_handle: None,
        })
    }

    pub fn width(&self) -> u32 {
        self.crop_bounds.width
    }

    pub fn height(&self) -> u32 {
        self.crop_bounds.height
    }

    pub fn start(&mut self) -> Result<()> {
        if self.running.load(Ordering::SeqCst) {
            return Ok(());
        }

        self.running.store(true, Ordering::SeqCst);

        let running = self.running.clone();
        let crop_bounds = self.crop_bounds;
        let fps = self.fps;
        let callback_arc = self.frame_callback.clone();
        let callback = callback_arc.lock().ok().and_then(|mut guard| guard.take());

        let handle = std::thread::spawn(move || {
            if let Err(e) = run_capture_loop(running, crop_bounds, fps, callback) {
                error!("X11 capture error: {}", e);
            }

            if let Ok(mut guard) = callback_arc.lock() {
                *guard = None;
            }
        });

        self.thread_handle = Some(handle);

        info!("X11 capture started at {}fps", fps);
        Ok(())
    }

    pub fn stop(&mut self) -> Result<()> {
        self.running.store(false, Ordering::SeqCst);
        if let Some(handle) = self.thread_handle.take()
            && let Err(e) = handle.join()
        {
            warn!("X11 capture thread panicked: {:?}", e);
        }
        info!("X11 capture stopped");
        Ok(())
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

impl Drop for X11Capturer {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        if let Some(handle) = self.thread_handle.take() {
            handle.join().ok();
        }
    }
}

fn run_capture_loop(
    running: Arc<AtomicBool>,
    crop_bounds: CropBounds,
    fps: u32,
    mut callback: Option<Box<dyn FnMut(X11Frame) + Send + 'static>>,
) -> Result<()> {
    if fps == 0 {
        return Err(Error::X11Connection(
            "FPS must be greater than 0".to_string(),
        ));
    }

    let (conn, screen_num) = RustConnection::connect(None)
        .map_err(|e| Error::X11Connection(format!("Failed to connect to X11: {e}")))?;

    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    let depth = screen.root_depth;

    let shm_available = conn
        .extension_information(shm::X11_EXTENSION_NAME)
        .map_err(|e| Error::X11Connection(format!("Failed to query SHM extension: {e}")))?
        .is_some();

    if shm_available {
        debug!("Using MIT-SHM for fast X11 capture at {}fps", fps);
        run_shm_capture_loop(&conn, root, crop_bounds, depth, fps, running, &mut callback)
    } else {
        warn!(
            "MIT-SHM not available, using slow get_image fallback at {}fps",
            fps
        );
        run_fallback_capture_loop(&conn, root, crop_bounds, fps, running, &mut callback)
    }
}

struct ShmGuard<'a> {
    conn: &'a RustConnection,
    seg_id: u32,
    shm_addr: *mut libc::c_void,
}

impl<'a> Drop for ShmGuard<'a> {
    fn drop(&mut self) {
        if let Err(e) = self.conn.shm_detach(self.seg_id) {
            debug!("Failed to detach SHM segment: {:?}", e);
        }
        let detach_result = unsafe { libc::shmdt(self.shm_addr) };
        if detach_result != 0 {
            debug!(
                "Failed to detach shared memory: errno={}",
                std::io::Error::last_os_error()
            );
        }
    }
}

fn run_shm_capture_loop(
    conn: &RustConnection,
    root: u32,
    crop_bounds: CropBounds,
    _depth: u8,
    fps: u32,
    running: Arc<AtomicBool>,
    callback: &mut Option<Box<dyn FnMut(X11Frame) + Send + 'static>>,
) -> Result<()> {
    let width = crop_bounds.width;
    let height = crop_bounds.height;
    let x = crop_bounds.x as i16;
    let y = crop_bounds.y as i16;

    let bytes_per_pixel = 4u32;
    let stride = width as usize * bytes_per_pixel as usize;
    let size = stride
        .checked_mul(height as usize)
        .ok_or_else(|| Error::X11Connection("SHM size overflow".to_string()))?;

    if size == 0 {
        return Err(Error::X11Connection(
            "SHM size must be non-zero".to_string(),
        ));
    }

    let shm_id = unsafe { libc::shmget(libc::IPC_PRIVATE, size, libc::IPC_CREAT | 0o600) };

    if shm_id < 0 {
        return Err(Error::X11Connection(
            "Failed to create shared memory segment".to_string(),
        ));
    }

    let shm_addr = unsafe { libc::shmat(shm_id, std::ptr::null(), 0) };
    if shm_addr == (-1isize) as *mut libc::c_void {
        unsafe { libc::shmctl(shm_id, libc::IPC_RMID, std::ptr::null_mut()) };
        return Err(Error::X11Connection(
            "Failed to attach shared memory".to_string(),
        ));
    }

    unsafe { libc::shmctl(shm_id, libc::IPC_RMID, std::ptr::null_mut()) };

    let seg_id = match conn.generate_id() {
        Ok(id) => id,
        Err(e) => {
            unsafe { libc::shmdt(shm_addr) };
            return Err(Error::X11Connection(format!("Failed to generate ID: {e}")));
        }
    };
    if let Err(e) = conn.shm_attach(seg_id, shm_id as u32, false) {
        unsafe { libc::shmdt(shm_addr) };
        return Err(Error::X11Connection(format!("Failed to attach SHM: {e}")));
    }
    if let Err(e) = conn.flush() {
        unsafe { libc::shmdt(shm_addr) };
        return Err(Error::X11Connection(format!("Failed to flush: {e}")));
    }

    let _shm_guard = ShmGuard {
        conn,
        seg_id,
        shm_addr,
    };

    let start_time = Instant::now();
    let frame_interval = Duration::from_micros(1_000_000 / fps as u64);

    while running.load(Ordering::SeqCst) {
        let frame_start = Instant::now();

        let cookie = conn
            .shm_get_image(
                root,
                x,
                y,
                width as u16,
                height as u16,
                !0,
                ImageFormat::Z_PIXMAP.into(),
                seg_id,
                0,
            )
            .map_err(|e| Error::X11Connection(format!("Failed to get SHM image: {e}")))?;

        let _reply = cookie
            .reply()
            .map_err(|e| Error::X11Connection(format!("Failed to get SHM reply: {e}")))?;

        let timestamp = start_time.elapsed();

        let rgba_data = unsafe { std::slice::from_raw_parts(shm_addr as *const u8, size).to_vec() };

        if let Some(cb) = callback {
            let frame = X11Frame {
                data: rgba_data,
                width,
                height,
                timestamp,
            };
            cb(frame);
        }

        let elapsed = frame_start.elapsed();
        if elapsed < frame_interval {
            std::thread::sleep(frame_interval.saturating_sub(elapsed));
        }
    }

    Ok(())
}

fn run_fallback_capture_loop(
    conn: &RustConnection,
    root: u32,
    crop_bounds: CropBounds,
    fps: u32,
    running: Arc<AtomicBool>,
    callback: &mut Option<Box<dyn FnMut(X11Frame) + Send + 'static>>,
) -> Result<()> {
    let width = crop_bounds.width;
    let height = crop_bounds.height;
    let x = crop_bounds.x as i16;
    let y = crop_bounds.y as i16;

    let start_time = Instant::now();
    let frame_interval = Duration::from_micros(1_000_000 / fps as u64);

    while running.load(Ordering::SeqCst) {
        let frame_start = Instant::now();

        let image = conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                root,
                x,
                y,
                width as u16,
                height as u16,
                !0,
            )
            .map_err(|e| Error::X11Connection(format!("Failed to get image: {e}")))?
            .reply()
            .map_err(|e| Error::X11Connection(format!("Failed to get image reply: {e}")))?;

        let timestamp = start_time.elapsed();

        let data = image.data;

        if let Some(cb) = callback {
            let frame = X11Frame {
                data,
                width,
                height,
                timestamp,
            };
            cb(frame);
        }

        let elapsed = frame_start.elapsed();
        if elapsed < frame_interval {
            std::thread::sleep(frame_interval.saturating_sub(elapsed));
        }
    }

    Ok(())
}

pub fn is_x11_session() -> bool {
    let session_type = std::env::var("XDG_SESSION_TYPE").ok();
    let x11_display = std::env::var("DISPLAY").ok();
    let wayland_display = std::env::var("WAYLAND_DISPLAY").ok();

    let wayland_socket_exists = wayland_display
        .as_ref()
        .map(|d| {
            let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
            let socket_path = if d.starts_with('/') {
                d.clone()
            } else {
                format!("{}/{}", runtime_dir, d)
            };
            std::path::Path::new(&socket_path).exists()
        })
        .unwrap_or(false);

    let is_x11 = session_type
        .as_ref()
        .map(|s| s.to_lowercase() == "x11")
        .unwrap_or(false)
        || (x11_display.is_some() && !wayland_socket_exists && wayland_display.is_none());

    debug!(
        "Session detection: XDG_SESSION_TYPE={:?}, DISPLAY={:?}, WAYLAND_DISPLAY={:?}, wayland_socket_exists={}, is_x11={}",
        session_type, x11_display, wayland_display, wayland_socket_exists, is_x11
    );

    is_x11
}

pub fn is_wayland_session() -> bool {
    let session_type = std::env::var("XDG_SESSION_TYPE").ok();
    let wayland_display = std::env::var("WAYLAND_DISPLAY").ok();

    let wayland_socket_exists = wayland_display
        .as_ref()
        .map(|d| {
            let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
            let socket_path = if d.starts_with('/') {
                d.clone()
            } else {
                format!("{}/{}", runtime_dir, d)
            };
            std::path::Path::new(&socket_path).exists()
        })
        .unwrap_or(false);

    let is_wayland = session_type
        .as_ref()
        .map(|s| s.to_lowercase() == "wayland")
        .unwrap_or(false)
        || wayland_socket_exists;

    debug!(
        "Session detection: XDG_SESSION_TYPE={:?}, WAYLAND_DISPLAY={:?}, wayland_socket_exists={}, is_wayland={}",
        session_type, wayland_display, wayland_socket_exists, is_wayland
    );

    is_wayland
}

pub fn is_xwayland() -> bool {
    let x11_display = std::env::var("DISPLAY").ok();
    let wayland_display = std::env::var("WAYLAND_DISPLAY").ok();

    let is_xwayland = x11_display.is_some() && wayland_display.is_some();
    if is_xwayland {
        debug!("Detected XWayland environment (both DISPLAY and WAYLAND_DISPLAY set)");
    }
    is_xwayland
}
