#![cfg(target_os = "linux")]

mod test_utils {
    use std::sync::Once;

    static INIT: Once = Once::new();

    pub fn init_tracing() {
        INIT.call_once(|| {
            tracing_subscriber::fmt()
                .with_env_filter(
                    tracing_subscriber::EnvFilter::from_default_env()
                        .add_directive(tracing::Level::DEBUG.into()),
                )
                .with_test_writer()
                .try_init()
                .ok();
        });
    }
}

#[test]
fn test_software_encoding_always_available() {
    test_utils::init_tracing();

    let libx264 = ffmpeg::encoder::find_by_name("libx264");
    assert!(
        libx264.is_some(),
        "libx264 software encoder must always be available as ultimate fallback"
    );

    let encoder = libx264.unwrap();
    println!("libx264 encoder available: {}", encoder.description());
}

#[test]
fn test_system_diagnostics_collection() {
    test_utils::init_tracing();

    let diagnostics = cap_recording::diagnostics::collect_diagnostics();

    println!("=== System Diagnostics ===");

    if let Some(ref version) = diagnostics.linux_version {
        println!("Linux: {}", version);
    } else {
        println!("Linux version: Could not detect");
    }

    println!(
        "Session: {} (wayland={}, x11={})",
        diagnostics.session_type, diagnostics.is_wayland, diagnostics.is_x11
    );
    println!(
        "PipeWire: {}, Portal: {}, PulseAudio: {}",
        diagnostics.pipewire_available,
        diagnostics.portal_available,
        diagnostics.pulse_audio_available
    );
    println!(
        "Screen capture supported: {}",
        diagnostics.screen_capture_supported
    );
    println!("Available encoders: {:?}", diagnostics.available_encoders);
    println!("Cameras: {}", diagnostics.camera_count);
    if let Some(ref gpu) = diagnostics.gpu_renderer {
        println!("GPU: {}", gpu);
    }

    assert!(
        diagnostics
            .available_encoders
            .contains(&"libx264".to_string()),
        "libx264 must be available"
    );
}

#[test]
fn test_session_type_detection() {
    test_utils::init_tracing();

    let is_wayland = scap_pipewire::is_wayland_session();
    let is_x11 = scap_pipewire::is_x11_session();

    println!("Session detection: wayland={}, x11={}", is_wayland, is_x11);

    let display = std::env::var("DISPLAY").ok();
    let wayland_display = std::env::var("WAYLAND_DISPLAY").ok();
    let session_type = std::env::var("XDG_SESSION_TYPE").ok();

    println!(
        "Environment: DISPLAY={:?}, WAYLAND_DISPLAY={:?}, XDG_SESSION_TYPE={:?}",
        display, wayland_display, session_type
    );

    if display.is_some() || wayland_display.is_some() {
        assert!(
            is_wayland || is_x11,
            "Should detect at least one session type when a display is set"
        );
    }
}

#[test]
fn test_encoder_availability_matrix() {
    test_utils::init_tracing();

    let h264_encoders = [
        ("h264_nvenc", "NVIDIA NVENC"),
        ("h264_vaapi", "VA-API"),
        ("h264_v4l2m2m", "V4L2 M2M"),
        ("libx264", "x264 Software"),
    ];

    let hevc_encoders = [
        ("hevc_nvenc", "NVIDIA NVENC HEVC"),
        ("hevc_vaapi", "VA-API HEVC"),
        ("libx265", "x265 Software"),
    ];

    println!("=== H.264 Encoder Availability ===");
    for (name, description) in h264_encoders {
        let available = ffmpeg::encoder::find_by_name(name).is_some();
        let status = if available { "Y" } else { "N" };
        println!("  [{}] {} ({})", status, description, name);
    }

    println!("\n=== HEVC/H.265 Encoder Availability ===");
    for (name, description) in hevc_encoders {
        let available = ffmpeg::encoder::find_by_name(name).is_some();
        let status = if available { "Y" } else { "N" };
        println!("  [{}] {} ({})", status, description, name);
    }
}

#[test]
fn test_camera_enumeration() {
    test_utils::init_tracing();

    println!("=== Camera Enumeration (V4L2) ===");
    let mut count = 0u32;
    for i in 0..64 {
        let path = format!("/dev/video{}", i);
        if std::path::Path::new(&path).exists() {
            println!("  Found: {}", path);
            count += 1;
        } else if i > 0 && !std::path::Path::new(&format!("/dev/video{}", i)).exists() {
            break;
        }
    }
    println!("Total V4L2 devices: {}", count);

    if count == 0 {
        println!("No cameras found. This is acceptable for headless/VM/CI environments.");
    }
}

#[test]
fn test_swscale_conversion_works() {
    test_utils::init_tracing();

    let config = cap_frame_converter::ConversionConfig::new(
        ffmpeg::format::Pixel::BGRA,
        1920,
        1080,
        ffmpeg::format::Pixel::NV12,
        1920,
        1080,
    );

    let result = cap_frame_converter::create_converter_with_details(config);
    assert!(
        result.is_ok(),
        "Frame converter should always succeed (with swscale fallback)"
    );

    let selection = result.unwrap();
    println!(
        "Converter backend: {:?}, fallback reason: {:?}",
        selection.backend, selection.fallback_reason
    );
}

#[test]
fn test_linux_compatibility_summary() {
    test_utils::init_tracing();

    println!("\n== LINUX COMPATIBILITY SUMMARY ==");

    let diagnostics = cap_recording::diagnostics::collect_diagnostics();

    let os_status = diagnostics
        .linux_version
        .as_deref()
        .unwrap_or("Unknown distro");
    println!("  OS: {}", os_status);

    let session_status = format!(
        "{} (wayland={}, x11={})",
        diagnostics.session_type, diagnostics.is_wayland, diagnostics.is_x11
    );
    println!("  Session: {}", session_status);

    let capture_status = if diagnostics.screen_capture_supported {
        "Available"
    } else {
        "Unavailable"
    };
    println!("  Screen Capture: {}", capture_status);

    println!(
        "  PipeWire: {}, Portal: {}, PulseAudio: {}",
        diagnostics.pipewire_available,
        diagnostics.portal_available,
        diagnostics.pulse_audio_available
    );

    let hw_encoders: Vec<&str> = diagnostics
        .available_encoders
        .iter()
        .filter(|e| !e.starts_with("lib"))
        .map(|s| s.as_str())
        .collect();
    if !hw_encoders.is_empty() {
        println!("  Encoding: {} hardware encoder(s)", hw_encoders.len());
    } else {
        println!("  Encoding: Software only (libx264)");
    }

    println!("  Cameras: {} V4L2 device(s)", diagnostics.camera_count);

    if let Some(ref gpu) = diagnostics.gpu_renderer {
        println!("  GPU: {}", gpu);
    } else {
        println!("  GPU: Not detected");
    }

    let converter_ok = cap_frame_converter::create_converter_with_details(
        cap_frame_converter::ConversionConfig::new(
            ffmpeg::format::Pixel::BGRA,
            1920,
            1080,
            ffmpeg::format::Pixel::NV12,
            1920,
            1080,
        ),
    )
    .is_ok();
    println!(
        "  Frame Conversion: {}",
        if converter_ok { "OK" } else { "Failed" }
    );

    println!("== END SUMMARY ==\n");
}

#[test]
fn test_minimum_requirements_check() {
    test_utils::init_tracing();

    let mut requirements_met = true;

    println!("=== Minimum Requirements Check ===\n");

    println!("Required:");

    if ffmpeg::encoder::find_by_name("libx264").is_some() {
        println!("  [OK] FFmpeg with libx264 encoder");
    } else {
        println!("  [FAIL] libx264 encoder not available");
        requirements_met = false;
    }

    let diagnostics = cap_recording::diagnostics::collect_diagnostics();

    if diagnostics.is_wayland || diagnostics.is_x11 {
        println!(
            "  [OK] Display session detected ({})",
            diagnostics.session_type
        );
    } else {
        println!("  [FAIL] No display session detected");
        requirements_met = false;
    }

    if diagnostics.screen_capture_supported {
        println!("  [OK] Screen capture backend available");
    } else {
        println!("  [FAIL] No screen capture backend available");
        requirements_met = false;
    }

    println!("\nRecommended:");

    if diagnostics.pipewire_available {
        println!("  [OK] PipeWire available");
    } else {
        println!("  [WARN] PipeWire not available (needed for Wayland capture)");
    }

    if diagnostics.pulse_audio_available {
        println!("  [OK] PulseAudio available");
    } else {
        println!("  [WARN] PulseAudio not available (needed for audio capture)");
    }

    let hw_encoders: Vec<&str> = diagnostics
        .available_encoders
        .iter()
        .filter(|e| !e.starts_with("lib"))
        .map(|s| s.as_str())
        .collect();
    if !hw_encoders.is_empty() {
        println!("  [OK] Hardware encoder ({:?})", hw_encoders);
    } else {
        println!("  [WARN] No hardware encoders (CPU encoding will be used)");
    }

    println!("\n=== Result ===");
    if requirements_met {
        println!("System meets minimum requirements for Cap");
    } else {
        println!("Missing required components - Cap may not function correctly");
    }

    assert!(requirements_met, "Minimum requirements not met");
}

#[test]
#[ignore = "Requires running PipeWire daemon"]
fn test_pipewire_daemon_connection() {
    test_utils::init_tracing();

    let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
    let socket_path = format!("{}/pipewire-0", runtime_dir);

    assert!(
        std::path::Path::new(&socket_path).exists(),
        "PipeWire socket should exist at {}",
        socket_path
    );

    println!("PipeWire socket found at: {}", socket_path);
}

#[test]
#[ignore = "Requires XDG Desktop Portal service"]
fn test_portal_screencast_session() {
    test_utils::init_tracing();

    let rt = tokio::runtime::Runtime::new().unwrap();
    let available = rt.block_on(scap_pipewire::check_portal_available());

    assert!(
        available,
        "XDG Desktop Portal screencast interface should be available"
    );
    println!("Portal screencast interface is available");
}

#[test]
#[ignore = "Requires PulseAudio daemon"]
fn test_pulse_audio_connection() {
    test_utils::init_tracing();

    let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
    let socket_path = format!("{}/pulse/native", runtime_dir);

    assert!(
        std::path::Path::new(&socket_path).exists(),
        "PulseAudio socket should exist at {}",
        socket_path
    );

    let monitor = scap_pipewire::get_default_monitor_source();
    assert!(
        monitor.is_some(),
        "Should be able to find default PulseAudio monitor source"
    );
    println!("Default monitor source: {:?}", monitor);
}

#[test]
#[ignore = "Requires physical V4L2 camera"]
fn test_v4l2_camera_capture() {
    test_utils::init_tracing();

    let mut found = false;
    for i in 0..16 {
        let path = format!("/dev/video{}", i);
        if std::path::Path::new(&path).exists() {
            println!("V4L2 camera found at: {}", path);
            found = true;
        }
    }

    assert!(found, "At least one V4L2 camera device should exist");
}

#[test]
#[ignore = "Requires VA-API GPU driver"]
fn test_vaapi_encoding() {
    test_utils::init_tracing();

    let vaapi_h264 = ffmpeg::encoder::find_by_name("h264_vaapi");
    assert!(
        vaapi_h264.is_some(),
        "h264_vaapi should be available with VA-API drivers installed"
    );

    let vaapi_hevc = ffmpeg::encoder::find_by_name("hevc_vaapi");
    println!(
        "VA-API: H.264={}, HEVC={}",
        vaapi_h264.is_some(),
        vaapi_hevc.is_some()
    );
}
