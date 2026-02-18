# Cap Contributor Guide

## Introduction

### What is Cap?

Cap is an open source and privacy focused alternative to Loom. It's a video messaging tool that allows you to record, edit and share videos in seconds.

The development of Cap is still in its early stages, so please bare with us as we build out this guide.

### What is this guide?

This guide is for anyone who wants to contribute to Cap. It's a work in progress, and will be updated regularly.

### How can I contribute?

There are many ways to contribute to Cap. You can:

- [Report a bug](https://github.com/CapSoftware/cap/issues/new)
- [Suggest a feature (via Discord)](https://discord.com/invite/y8gdQ3WRN3)
- Submit a PR

## Runing Cap

### Development Requirements

Before anything else, make sure you have the following installed:

- Node Version 20+
- Rust 1.88.0+
- pnpm 8.10.5+
- Docker ([OrbStack](https://orbstack.dev/) recommended)

### General Setup

Run `pnpm install`, then run `pnpm cap-setup` to install native dependencies such as FFmpeg.

On Windows, llvm, clang, and VCPKG must be installed.
On MacOS, cmake must be installed.
`pnpm cap-setup` does not yet install these dependencies for you.

Run `pnpm env-setup` to generate a `.env` file configured for your environment.
It will ask you which apps you intend to run, whether you'd like to use Docker to run S3 (MinIO) and MySQL locally,
and allow you to provide overrides as needed.

To run both `@cap/desktop` and `@cap/web` together, use `pnpm dev`.
To run only one of them, use `pnpm dev:desktop` or `pnpm dev:web` respectively.

### `@cap/desktop` (desktop app)

When running `@cap/desktop` from a terminal on macOS,
you will need to grant permissions (screen recording, microphone, etc.) to the terminal, not the Cap app.
For example, if you run `pnpm dev:desktop` in the macOS `Terminal.app`,
you will need to grant permissions to it instead of `Cap - Development.app`.

#### Where are my recordings stored?

You can find your recordings at `~/Library/Application Support/so.cap.desktop.dev/recordings` on macOS,
`%programfiles%/so.cap.desktop.dev/recordings` on Windows,
and `~/.local/share/so.cap.desktop.dev/recordings` on Linux.

#### Linux Requirements

On Linux, Cap uses **XDG Desktop Portal** with **PipeWire** for screen capture. **This requires a Wayland session** - portal-based screen capture does not work on X11.

##### Supported Environments (Wayland only)

| Desktop Environment | Install Command |
|---------------------|-----------------|
| **GNOME (Wayland)** | `sudo apt install xdg-desktop-portal-gnome` |
| **KDE Plasma (Wayland)** | `sudo apt install xdg-desktop-portal-kde` |
| **Sway, Hyprland, River** (wlroots-based) | `sudo apt install xdg-desktop-portal-wlr` |

After installing, restart the portal service:

```bash
systemctl --user restart xdg-desktop-portal
```

##### X11 Users (i3, XFCE, etc.)

**Portal-based screen capture is NOT supported on X11.** If you're using an X11 window manager like i3, you have two options:

1. **Switch to Sway** (recommended) - Sway is an i3-compatible Wayland compositor:
   ```bash
   sudo apt install sway xdg-desktop-portal-wlr
   ```
   Log out and select "Sway" as your session. Your i3 config will mostly work with minor adjustments.

2. **Wait for X11 support** - Native X11 screen capture support may be added in a future release.

##### Troubleshooting

- **"Portal error: A portal frontend implementing org.freedesktop.portal.ScreenCast was not found"**
  - You're likely on X11. Check with: `echo $XDG_SESSION_TYPE`
  - If it says "x11", switch to a Wayland session.

- **Make sure PipeWire is running:** `systemctl --user status pipewire`

- **Verify portal is active:** `systemctl --user status xdg-desktop-portal`

### `@cap/web` (cap.so website)

When running `pnpm dev` or `pnpm dev:web`, a MySQL database and MinIO S3 server will also be using Docker.
If you want to _only_ run the `@cap/web` NextJS app, `cd` into `./apps/web` and run `pnpm dev`.
