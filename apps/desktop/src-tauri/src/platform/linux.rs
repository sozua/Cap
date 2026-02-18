pub fn detect_gnome_dark_mode() -> bool {
    if let Ok(output) = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if stdout.contains("dark") {
            return true;
        }
    }
    if let Ok(output) = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "gtk-theme"])
        .output()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if stdout.to_lowercase().contains("dark") {
            return true;
        }
    }
    false
}

pub fn detect_kde_dark_mode() -> bool {
    let home = match std::env::var("HOME") {
        Ok(h) => h,
        Err(_) => return false,
    };
    let path = std::path::PathBuf::from(&home).join(".config/kdeglobals");
    let contents = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => return false,
    };

    let mut in_general = false;
    let mut in_colors_window = false;
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_general = trimmed == "[General]";
            in_colors_window = trimmed == "[Colors:Window]";
            continue;
        }
        if in_general
            && let Some(value) = trimmed.strip_prefix("ColorScheme=")
            && value.to_lowercase().contains("dark")
        {
            return true;
        }
        if in_colors_window && let Some(value) = trimmed.strip_prefix("BackgroundNormal=") {
            let parts: Vec<&str> = value.split(',').collect();
            if parts.len() >= 3
                && let (Ok(r), Ok(g), Ok(b)) = (
                    parts[0].trim().parse::<u32>(),
                    parts[1].trim().parse::<u32>(),
                    parts[2].trim().parse::<u32>(),
                )
            {
                let luminance = r * 299 + g * 587 + b * 114;
                if luminance < 128000 {
                    return true;
                }
            }
        }
    }
    false
}

pub fn detect_xfce_dark_mode() -> bool {
    if let Ok(output) = std::process::Command::new("xfconf-query")
        .args(["-c", "xsettings", "-p", "/Net/ThemeName"])
        .output()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if stdout.to_lowercase().contains("dark") {
            return true;
        }
    }
    false
}

pub fn detect_gtk_env_dark_mode() -> bool {
    if let Ok(theme) = std::env::var("GTK_THEME")
        && theme.to_lowercase().contains("dark")
    {
        return true;
    }
    false
}

pub fn detect_xdg_portal_dark_mode() -> bool {
    if let Ok(output) = std::process::Command::new("busctl")
        .args([
            "--user",
            "call",
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            "Read",
            "ss",
            "org.freedesktop.appearance",
            "color-scheme",
        ])
        .output()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if stdout.contains("1") {
            return true;
        }
    }
    false
}

pub fn is_system_dark_mode() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_lowercase();

    if desktop.contains("kde") || desktop.contains("plasma") {
        return detect_kde_dark_mode();
    }
    if desktop.contains("xfce") {
        return detect_xfce_dark_mode();
    }
    if desktop.contains("gnome") || desktop.contains("unity") || desktop.contains("cinnamon") {
        return detect_gnome_dark_mode();
    }

    if detect_gtk_env_dark_mode() {
        return true;
    }
    if detect_xdg_portal_dark_mode() {
        return true;
    }
    detect_gnome_dark_mode()
}
