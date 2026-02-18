use std::path::Path;

pub fn validate_linux_environment() {
    let display = std::env::var("DISPLAY").ok();
    let wayland_display = std::env::var("WAYLAND_DISPLAY").ok();

    if display.is_none() && wayland_display.is_none() {
        tracing::error!(
            "No display server detected (DISPLAY and WAYLAND_DISPLAY are both unset). Cap requires a graphical session."
        );
    }

    let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();

    let pipewire_available =
        !runtime_dir.is_empty() && Path::new(&format!("{}/pipewire-0", runtime_dir)).exists();
    if !pipewire_available {
        tracing::warn!("PipeWire socket not found. Screen capture on Wayland requires PipeWire.");
    }

    let pulse_available =
        !runtime_dir.is_empty() && Path::new(&format!("{}/pulse/native", runtime_dir)).exists();
    if !pulse_available {
        tracing::warn!(
            "PulseAudio socket not found. Audio capture may not work without PulseAudio."
        );
    }

    let is_wayland = wayland_display.is_some()
        || std::env::var("XDG_SESSION_TYPE")
            .map(|s| s.to_lowercase() == "wayland")
            .unwrap_or(false);

    if is_wayland && !pipewire_available {
        tracing::warn!("Wayland session detected without PipeWire. Screen capture will not work.");
    }

    if is_wayland {
        let dbus_portal_reachable = Path::new("/usr/share/dbus-1/services")
            .read_dir()
            .map(|entries| {
                entries
                    .flatten()
                    .any(|e| e.file_name().to_string_lossy().contains("portal"))
            })
            .unwrap_or(false);

        if !dbus_portal_reachable {
            tracing::warn!(
                "XDG Desktop Portal services may not be installed. Screen capture on Wayland requires portal access."
            );
        }
    }

    let has_x11 = display.is_some();
    let has_capture_backend = has_x11 || (is_wayland && pipewire_available);
    if !has_capture_backend {
        tracing::error!(
            "No screen capture backend available. Need either X11 (DISPLAY set) or Wayland with PipeWire."
        );
    }

    let display_str = display.as_deref().unwrap_or("unset");
    let wayland_str = wayland_display.as_deref().unwrap_or("unset");
    tracing::info!(
        "Linux environment: display={}, wayland={}, pipewire={}, pulseaudio={}",
        display_str,
        wayland_str,
        pipewire_available,
        pulse_available
    );
}
