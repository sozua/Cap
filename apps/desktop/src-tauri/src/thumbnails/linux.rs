use super::*;
use image::{ImageEncoder, RgbaImage, codecs::png::PngEncoder};
use std::io::Cursor;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, ImageFormat, ImageOrder};
use x11rb::rust_connection::RustConnection;

pub async fn capture_display_thumbnail(display: &scap_targets::Display) -> Option<String> {
    let bounds = display.raw_handle().logical_bounds();
    let result = tokio::task::spawn_blocking(move || capture_x11_display(bounds))
        .await
        .ok()??;

    let img = RgbaImage::from_raw(result.width, result.height, result.data)?;
    let thumbnail = normalize_thumbnail_dimensions(&img);

    let mut png_data = Cursor::new(Vec::new());
    let encoder = PngEncoder::new(&mut png_data);
    encoder
        .write_image(
            thumbnail.as_raw(),
            thumbnail.width(),
            thumbnail.height(),
            image::ColorType::Rgba8.into(),
        )
        .ok()?;

    Some(base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        png_data.into_inner(),
    ))
}

pub async fn capture_window_thumbnail(window: &scap_targets::Window) -> Option<String> {
    let window_id_str = window.id().to_string();
    let window_id: u32 = window_id_str.parse().ok()?;

    let result = tokio::task::spawn_blocking(move || capture_x11_window(window_id))
        .await
        .ok()??;

    let img = RgbaImage::from_raw(result.width, result.height, result.data)?;
    let thumbnail = normalize_thumbnail_dimensions(&img);

    let mut png_data = Cursor::new(Vec::new());
    let encoder = PngEncoder::new(&mut png_data);
    encoder
        .write_image(
            thumbnail.as_raw(),
            thumbnail.width(),
            thumbnail.height(),
            image::ColorType::Rgba8.into(),
        )
        .ok()?;

    Some(base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        png_data.into_inner(),
    ))
}

struct CaptureResult {
    data: Vec<u8>,
    width: u32,
    height: u32,
}

fn capture_x11_display(
    bounds: Option<scap_targets::bounds::LogicalBounds>,
) -> Option<CaptureResult> {
    let (conn, screen_num) = RustConnection::connect(None).ok()?;

    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;

    let (x, y, width, height) = if let Some(bounds) = bounds {
        (
            bounds.position().x() as i16,
            bounds.position().y() as i16,
            bounds.size().width() as u32,
            bounds.size().height() as u32,
        )
    } else {
        (
            0i16,
            0i16,
            screen.width_in_pixels as u32,
            screen.height_in_pixels as u32,
        )
    };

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
        .ok()?
        .reply()
        .ok()?;

    let rgba_data = convert_to_rgba(
        &image.data,
        width,
        height,
        conn.setup().image_byte_order,
        image.depth,
    );

    Some(CaptureResult {
        data: rgba_data,
        width,
        height,
    })
}

fn capture_x11_window(window_id: u32) -> Option<CaptureResult> {
    let (conn, _screen_num) = RustConnection::connect(None).ok()?;

    let geometry = conn.get_geometry(window_id).ok()?.reply().ok()?;
    let width = geometry.width as u32;
    let height = geometry.height as u32;

    if width == 0 || height == 0 {
        return None;
    }

    let image = conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            window_id,
            0,
            0,
            width as u16,
            height as u16,
            !0,
        )
        .ok()?
        .reply()
        .ok()?;

    let rgba_data = convert_to_rgba(
        &image.data,
        width,
        height,
        conn.setup().image_byte_order,
        image.depth,
    );

    Some(CaptureResult {
        data: rgba_data,
        width,
        height,
    })
}

fn convert_to_rgba(
    data: &[u8],
    width: u32,
    height: u32,
    byte_order: ImageOrder,
    depth: u8,
) -> Vec<u8> {
    let pixel_count = (width * height) as usize;
    let mut rgba = Vec::with_capacity(pixel_count * 4);

    if depth == 24 || depth == 32 {
        let is_little_endian = byte_order == ImageOrder::LSB_FIRST;

        for i in 0..pixel_count {
            let offset = i * 4;
            if offset + 3 < data.len() {
                if is_little_endian {
                    rgba.push(data[offset + 2]);
                    rgba.push(data[offset + 1]);
                    rgba.push(data[offset]);
                    rgba.push(255);
                } else {
                    rgba.push(data[offset + 1]);
                    rgba.push(data[offset + 2]);
                    rgba.push(data[offset + 3]);
                    rgba.push(255);
                }
            }
        }
    } else {
        for chunk in data.chunks(4) {
            if chunk.len() >= 4 {
                rgba.push(chunk[0]);
                rgba.push(chunk[1]);
                rgba.push(chunk[2]);
                rgba.push(255);
            }
        }
    }

    rgba
}
