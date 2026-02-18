use std::cell::RefCell;
use std::str::FromStr;
use tracing::{debug, error, warn};

const ICON_TARGET_SIZE: u32 = 256;
use x11rb::{
    connection::Connection,
    protocol::{
        randr::{self, ConnectionExt as RandrConnectionExt},
        xproto::{self, Atom, ConnectionExt},
    },
    rust_connection::RustConnection,
};

use crate::bounds::{
    LogicalBounds, LogicalPosition, LogicalSize, PhysicalBounds, PhysicalPosition, PhysicalSize,
};

thread_local! {
    static X11_CONNECTION: RefCell<Option<(RustConnection, usize)>> = const { RefCell::new(None) };
}

fn with_connection<T>(f: impl FnOnce(&RustConnection, usize) -> T) -> Option<T> {
    X11_CONNECTION.with(|cell| {
        let mut borrow = cell.borrow_mut();
        if borrow.is_none() {
            *borrow = match RustConnection::connect(None) {
                Ok(conn) => Some(conn),
                Err(e) => {
                    debug!("Failed to connect to X11 display: {}", e);
                    return None;
                }
            };
        }
        let (conn, screen_num) = borrow.as_ref()?;
        Some(f(conn, *screen_num))
    })
}

fn get_root_window(conn: &RustConnection, screen_num: usize) -> xproto::Window {
    conn.setup().roots[screen_num].root
}

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct DisplayImpl {
    crtc: randr::Crtc,
    x: i16,
    y: i16,
    width: u16,
    height: u16,
    physical_width_mm: u32,
    physical_height_mm: u32,
    refresh_rate_mhz: u32,
    is_primary: bool,
}

impl DisplayImpl {
    pub fn primary() -> Self {
        let displays = Self::list();

        if let Some(primary) = displays.iter().find(|d| d.is_primary) {
            return *primary;
        }

        if let Some(first) = displays.into_iter().next() {
            debug!("No primary display marked, using first available display");
            return first;
        }

        error!(
            "No displays available - returning dummy display. Screen capture may not work correctly."
        );
        Self::dummy()
    }

    pub fn list() -> Vec<Self> {
        with_connection(Self::list_inner).unwrap_or_else(|| {
            warn!("No X11 connection available for display enumeration");
            vec![]
        })
    }

    fn list_inner(conn: &RustConnection, screen_num: usize) -> Vec<Self> {
        let root = get_root_window(conn, screen_num);

        let Ok(resources) = conn.randr_get_screen_resources_current(root) else {
            warn!("Failed to get RandR screen resources");
            return vec![];
        };

        let Ok(resources) = resources.reply() else {
            warn!("Failed to get RandR screen resources reply");
            return vec![];
        };

        let primary = conn
            .randr_get_output_primary(root)
            .ok()
            .and_then(|r| r.reply().ok())
            .map(|p| p.output);

        let mut displays = Vec::new();

        for output in &resources.outputs {
            let Ok(output_info) = conn.randr_get_output_info(*output, resources.config_timestamp)
            else {
                continue;
            };
            let Ok(output_info) = output_info.reply() else {
                continue;
            };

            if output_info.crtc == 0 || output_info.connection != randr::Connection::CONNECTED {
                continue;
            }

            let Ok(crtc_info) =
                conn.randr_get_crtc_info(output_info.crtc, resources.config_timestamp)
            else {
                continue;
            };
            let Ok(crtc_info) = crtc_info.reply() else {
                continue;
            };

            let refresh_rate_mhz = if crtc_info.mode != 0 {
                resources
                    .modes
                    .iter()
                    .find(|m| m.id == crtc_info.mode)
                    .map(|m| {
                        if m.htotal > 0 && m.vtotal > 0 {
                            ((m.dot_clock as u64 * 1000) / (m.htotal as u64 * m.vtotal as u64))
                                as u32
                        } else {
                            60000
                        }
                    })
                    .unwrap_or(60000)
            } else {
                60000
            };

            displays.push(DisplayImpl {
                crtc: output_info.crtc,
                x: crtc_info.x,
                y: crtc_info.y,
                width: crtc_info.width,
                height: crtc_info.height,
                physical_width_mm: output_info.mm_width,
                physical_height_mm: output_info.mm_height,
                refresh_rate_mhz,
                is_primary: Some(*output) == primary,
            });
        }

        displays
    }

    fn dummy() -> Self {
        DisplayImpl {
            crtc: 0,
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            physical_width_mm: 527,
            physical_height_mm: 296,
            refresh_rate_mhz: 60000,
            is_primary: true,
        }
    }

    pub fn raw_id(&self) -> DisplayIdImpl {
        DisplayIdImpl(self.crtc as u64)
    }

    pub fn from_id(id: String) -> Option<Self> {
        let parsed_id = id.parse::<u64>().ok()?;
        Self::list().into_iter().find(|d| d.raw_id().0 == parsed_id)
    }

    pub fn logical_size(&self) -> Option<LogicalSize> {
        Some(LogicalSize::new(self.width as f64, self.height as f64))
    }

    pub fn logical_position(&self) -> LogicalPosition {
        LogicalPosition::new(self.x as f64, self.y as f64)
    }

    pub fn logical_bounds(&self) -> Option<LogicalBounds> {
        Some(LogicalBounds::new(
            self.logical_position(),
            self.logical_size()?,
        ))
    }

    pub fn physical_size(&self) -> Option<PhysicalSize> {
        Some(PhysicalSize::new(self.width as f64, self.height as f64))
    }

    pub fn physical_position(&self) -> Option<PhysicalPosition> {
        Some(PhysicalPosition::new(self.x as f64, self.y as f64))
    }

    pub fn physical_bounds(&self) -> Option<PhysicalBounds> {
        Some(PhysicalBounds::new(
            self.physical_position()?,
            self.physical_size()?,
        ))
    }

    pub fn get_containing_cursor() -> Option<Self> {
        let cursor = get_cursor_position()?;

        Self::list().into_iter().find(|display| {
            let Some(bounds) = display.logical_bounds() else {
                return false;
            };
            bounds.contains_point(cursor)
        })
    }

    pub fn refresh_rate(&self) -> f64 {
        self.refresh_rate_mhz as f64 / 1000.0
    }

    pub fn name(&self) -> Option<String> {
        let crtc = self.crtc;
        with_connection(|conn, screen_num| {
            let root = get_root_window(conn, screen_num);

            let resources = conn
                .randr_get_screen_resources_current(root)
                .ok()?
                .reply()
                .ok()?;

            for output in &resources.outputs {
                let output_info = conn
                    .randr_get_output_info(*output, resources.config_timestamp)
                    .ok()?
                    .reply()
                    .ok()?;

                if output_info.crtc as u64 == crtc as u64 {
                    let name = String::from_utf8_lossy(&output_info.name).to_string();
                    return Some(name);
                }
            }

            None
        })?
    }
}

fn get_cursor_position() -> Option<LogicalPosition> {
    with_connection(|conn, screen_num| {
        let root = get_root_window(conn, screen_num);

        let pointer = conn.query_pointer(root).ok()?.reply().ok()?;
        Some(LogicalPosition::new(
            pointer.root_x as f64,
            pointer.root_y as f64,
        ))
    })?
}

#[derive(Clone, Copy)]
pub struct WindowImpl {
    window: xproto::Window,
    x: i16,
    y: i16,
    width: u16,
    height: u16,
}

impl WindowImpl {
    pub fn list() -> Vec<Self> {
        with_connection(|conn, screen_num| {
            let root = get_root_window(conn, screen_num);
            let mut windows = Vec::new();

            let net_client_list = get_atom(conn, b"_NET_CLIENT_LIST");

            if let Some(atom) = net_client_list
                && let Some(window_list) = get_window_property_windows(conn, root, atom)
            {
                for window in window_list {
                    if let Some(w) = Self::from_xid(conn, window) {
                        windows.push(w);
                    }
                }
            }

            if windows.is_empty()
                && let Ok(tree) = conn.query_tree(root)
                && let Ok(tree) = tree.reply()
            {
                for window in tree.children {
                    if let Some(w) = Self::from_xid(conn, window)
                        && w.is_visible(conn)
                    {
                        windows.push(w);
                    }
                }
            }

            windows
        })
        .unwrap_or_else(|| {
            warn!("No X11 connection available for window enumeration");
            vec![]
        })
    }

    fn from_xid(conn: &RustConnection, window: xproto::Window) -> Option<Self> {
        let geometry = conn.get_geometry(window).ok()?.reply().ok()?;

        let translated = conn
            .translate_coordinates(window, get_root_window(conn, 0), 0, 0)
            .ok()?
            .reply()
            .ok()?;

        Some(WindowImpl {
            window,
            x: translated.dst_x,
            y: translated.dst_y,
            width: geometry.width,
            height: geometry.height,
        })
    }

    fn is_visible(&self, conn: &RustConnection) -> bool {
        let Ok(attrs) = conn.get_window_attributes(self.window) else {
            return false;
        };
        let Ok(attrs) = attrs.reply() else {
            return false;
        };

        attrs.map_state == xproto::MapState::VIEWABLE
    }

    pub fn list_containing_cursor() -> Vec<Self> {
        let Some(cursor) = get_cursor_position() else {
            return vec![];
        };

        Self::list()
            .into_iter()
            .filter(|window| {
                let Some(bounds) = window.logical_bounds() else {
                    return false;
                };
                bounds.contains_point(cursor)
            })
            .collect()
    }

    pub fn get_topmost_at_cursor() -> Option<Self> {
        let windows = Self::list_containing_cursor();
        windows.into_iter().last()
    }

    pub fn id(&self) -> WindowIdImpl {
        WindowIdImpl(self.window as u64)
    }

    pub fn level(&self) -> Option<i32> {
        Some(0)
    }

    pub fn owner_name(&self) -> Option<String> {
        let window = self.window;
        with_connection(|conn, _| {
            let wm_class = get_atom(conn, b"WM_CLASS")?;

            if let Some(class_data) = get_window_property_string(conn, window, wm_class) {
                let parts: Vec<&str> = class_data.split('\0').collect();
                if parts.len() >= 2 && !parts[1].is_empty() {
                    return Some(parts[1].to_string());
                }
                if !parts.is_empty() && !parts[0].is_empty() {
                    return Some(parts[0].to_string());
                }
            }

            None
        })?
    }

    pub fn name(&self) -> Option<String> {
        let window = self.window;
        with_connection(|conn, _| {
            let net_wm_name = get_atom(conn, b"_NET_WM_NAME");
            let utf8_string = get_atom(conn, b"UTF8_STRING");

            if let (Some(prop), Some(type_atom)) = (net_wm_name, utf8_string)
                && let Some(name) = get_window_property_string_typed(conn, window, prop, type_atom)
                && !name.is_empty()
            {
                return Some(name);
            }

            let wm_name = get_atom(conn, b"WM_NAME")?;
            get_window_property_string(conn, window, wm_name)
        })?
    }

    pub fn logical_bounds(&self) -> Option<LogicalBounds> {
        Some(LogicalBounds::new(
            LogicalPosition::new(self.x as f64, self.y as f64),
            LogicalSize::new(self.width as f64, self.height as f64),
        ))
    }

    pub fn logical_size(&self) -> Option<LogicalSize> {
        Some(LogicalSize::new(self.width as f64, self.height as f64))
    }

    pub fn physical_bounds(&self) -> Option<PhysicalBounds> {
        Some(PhysicalBounds::new(
            PhysicalPosition::new(self.x as f64, self.y as f64),
            PhysicalSize::new(self.width as f64, self.height as f64),
        ))
    }

    pub fn physical_size(&self) -> Option<PhysicalSize> {
        Some(PhysicalSize::new(self.width as f64, self.height as f64))
    }

    pub fn app_icon(&self) -> Option<Vec<u8>> {
        let window = self.window;
        with_connection(|conn, _| get_app_icon(conn, window))?
    }

    pub fn display(&self) -> Option<DisplayImpl> {
        let displays = DisplayImpl::list();

        for display in displays {
            let Some(bounds) = display.logical_bounds() else {
                continue;
            };

            let window_center = LogicalPosition::new(
                self.x as f64 + self.width as f64 / 2.0,
                self.y as f64 + self.height as f64 / 2.0,
            );

            if bounds.contains_point(window_center) {
                return Some(display);
            }
        }

        DisplayImpl::list().into_iter().next()
    }
}

fn get_app_icon(conn: &RustConnection, window: xproto::Window) -> Option<Vec<u8>> {
    let net_wm_icon = get_atom(conn, b"_NET_WM_ICON")?;

    let cookie = conn
        .get_property(
            false,
            window,
            net_wm_icon,
            xproto::AtomEnum::CARDINAL,
            0,
            u32::MAX,
        )
        .ok()?;
    let reply = cookie.reply().ok()?;

    if reply.value.is_empty() || reply.value.len() < 8 {
        return None;
    }

    let data: &[u32] = bytemuck::try_cast_slice(&reply.value).ok()?;
    if data.len() < 2 {
        return None;
    }

    let (best_width, best_height, best_offset) = find_best_icon(data)?;

    let pixel_count = (best_width * best_height) as usize;
    let pixel_data = &data[best_offset..best_offset + pixel_count];

    let mut rgba_data = Vec::with_capacity(pixel_count * 4);
    for &pixel in pixel_data {
        let a = ((pixel >> 24) & 0xFF) as u8;
        let r = ((pixel >> 16) & 0xFF) as u8;
        let g = ((pixel >> 8) & 0xFF) as u8;
        let b = (pixel & 0xFF) as u8;
        rgba_data.extend_from_slice(&[r, g, b, a]);
    }

    let img = image::RgbaImage::from_raw(best_width, best_height, rgba_data)?;
    let mut png_data = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut png_data),
        image::ImageFormat::Png,
    )
    .ok()?;

    Some(png_data)
}

fn find_best_icon(data: &[u32]) -> Option<(u32, u32, usize)> {
    let mut offset = 0;
    let mut best: Option<(u32, u32, usize)> = None;
    let target_size = ICON_TARGET_SIZE;

    while offset + 2 <= data.len() {
        let width = data[offset];
        let height = data[offset + 1];

        if width == 0 || height == 0 {
            break;
        }

        let pixel_count = (width * height) as usize;
        let icon_data_start = offset + 2;

        if icon_data_start + pixel_count > data.len() {
            break;
        }

        match &best {
            None => {
                best = Some((width, height, icon_data_start));
            }
            Some((bw, bh, _)) => {
                let current_size = (*bw).max(*bh);
                let new_size = width.max(height);

                let is_better_fit = new_size <= target_size && new_size > current_size;
                let is_smaller_oversize = current_size > target_size
                    && new_size < current_size
                    && new_size >= target_size;

                if is_better_fit || is_smaller_oversize {
                    best = Some((width, height, icon_data_start));
                }
            }
        }

        offset = icon_data_start + pixel_count;
    }

    best
}

fn get_atom(conn: &RustConnection, name: &[u8]) -> Option<Atom> {
    conn.intern_atom(false, name)
        .ok()?
        .reply()
        .ok()
        .map(|r| r.atom)
}

fn get_window_property_string(
    conn: &RustConnection,
    window: xproto::Window,
    property: Atom,
) -> Option<String> {
    let reply = conn
        .get_property(false, window, property, xproto::AtomEnum::ANY, 0, 1024)
        .ok()?
        .reply()
        .ok()?;

    if reply.value.is_empty() {
        return None;
    }

    Some(String::from_utf8_lossy(&reply.value).to_string())
}

fn get_window_property_string_typed(
    conn: &RustConnection,
    window: xproto::Window,
    property: Atom,
    type_atom: Atom,
) -> Option<String> {
    let reply = conn
        .get_property(false, window, property, type_atom, 0, 1024)
        .ok()?
        .reply()
        .ok()?;

    if reply.value.is_empty() {
        return None;
    }

    Some(String::from_utf8_lossy(&reply.value).to_string())
}

fn get_window_property_windows(
    conn: &RustConnection,
    window: xproto::Window,
    property: Atom,
) -> Option<Vec<xproto::Window>> {
    let reply = conn
        .get_property(
            false,
            window,
            property,
            xproto::AtomEnum::WINDOW,
            0,
            u32::MAX,
        )
        .ok()?
        .reply()
        .ok()?;

    if reply.value.is_empty() {
        return None;
    }

    let windows: Vec<xproto::Window> = reply
        .value
        .chunks_exact(4)
        .map(|chunk| u32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect();

    Some(windows)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DisplayIdImpl(u64);

impl std::fmt::Display for DisplayIdImpl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for DisplayIdImpl {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse()
            .map(Self)
            .map_err(|_| "Invalid display ID".to_string())
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct WindowIdImpl(u64);

impl std::fmt::Display for WindowIdImpl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for WindowIdImpl {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.parse()
            .map(Self)
            .map_err(|_| "Invalid window ID".to_string())
    }
}
