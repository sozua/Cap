#!/bin/bash
set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/../../.." && pwd)"
DESKTOP_DIR="$PROJECT_ROOT/apps/desktop"
BUILD_DIR="$PROJECT_ROOT/target/appimage"
APPDIR="$BUILD_DIR/Cap.AppDir"

echo "=== Building Cap AppImage ==="
echo "Project root: $PROJECT_ROOT"

cd "$PROJECT_ROOT"

if ! command -v linuxdeploy &> /dev/null; then
    echo "Error: linuxdeploy is required but not found."
    echo "Install it from: https://github.com/linuxdeploy/linuxdeploy/releases"
    exit 1
fi

if ! command -v patchelf &> /dev/null; then
    echo "Error: patchelf is required but not found."
    echo "Install it with: sudo apt install patchelf"
    exit 1
fi

if ! command -v linuxdeploy-plugin-gstreamer.sh &> /dev/null; then
    echo "=== Downloading linuxdeploy GStreamer plugin ==="
    GSTREAMER_PLUGIN_URL="https://raw.githubusercontent.com/linuxdeploy/linuxdeploy-plugin-gstreamer/master/linuxdeploy-plugin-gstreamer.sh"
    mkdir -p ~/.local/bin
    curl -L "$GSTREAMER_PLUGIN_URL" -o ~/.local/bin/linuxdeploy-plugin-gstreamer.sh
    chmod +x ~/.local/bin/linuxdeploy-plugin-gstreamer.sh
    echo "GStreamer plugin installed to ~/.local/bin/"
fi

if [ ! -f "$PROJECT_ROOT/target/release/Cap - Development" ]; then
    echo "=== Building Tauri application ==="
    cd "$DESKTOP_DIR"
    pnpm tauri build --no-bundle
else
    echo "=== Binary already exists, skipping build ==="
fi

echo "=== Creating AppDir structure ==="
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin"
mkdir -p "$APPDIR/usr/lib"
mkdir -p "$APPDIR/usr/share/applications"
mkdir -p "$APPDIR/usr/share/icons/hicolor/128x128/apps"
mkdir -p "$APPDIR/usr/share/icons/hicolor/256x256/apps"
mkdir -p "$APPDIR/usr/share/icons/hicolor/32x32/apps"
mkdir -p "$APPDIR/usr/share/metainfo"

cp "$PROJECT_ROOT/target/release/Cap - Development" "$APPDIR/usr/bin/cap"

cat > "$APPDIR/usr/share/applications/cap.desktop" << EOF
[Desktop Entry]
Name=Cap
GenericName=Screen Recorder
Comment=Beautiful screen recordings, owned by you
Exec=cap %U
Icon=cap
Terminal=false
Type=Application
Categories=AudioVideo;Recorder;Video;Utility;
Keywords=screen;record;capture;video;recording;
StartupNotify=true
StartupWMClass=cap
EOF

cp "$DESKTOP_DIR/src-tauri/icons/128x128.png" "$APPDIR/usr/share/icons/hicolor/128x128/apps/cap.png"
cp "$DESKTOP_DIR/src-tauri/icons/32x32.png" "$APPDIR/usr/share/icons/hicolor/32x32/apps/cap.png"
if [ -f "$DESKTOP_DIR/src-tauri/icons/128x128@2x.png" ]; then
    cp "$DESKTOP_DIR/src-tauri/icons/128x128@2x.png" "$APPDIR/usr/share/icons/hicolor/256x256/apps/cap.png"
fi

echo "=== Bundling WebKit helper processes ==="
WEBKIT_HELPERS_BUNDLED=false
WEBKIT_APPDIR="$APPDIR/usr/lib/webkit2gtk-4.1"
mkdir -p "$WEBKIT_APPDIR"

WEBKIT_SEARCH_PATHS=(
    "/usr/lib/x86_64-linux-gnu/webkit2gtk-4.1"
    "/usr/lib64/webkit2gtk-4.1"
    "/usr/lib/webkit2gtk-4.1"
    "/usr/lib/aarch64-linux-gnu/webkit2gtk-4.1"
)

WEBKIT_SRC_DIR=""
for search_path in "${WEBKIT_SEARCH_PATHS[@]}"; do
    if [ -f "$search_path/WebKitNetworkProcess" ]; then
        WEBKIT_SRC_DIR="$search_path"
        break
    fi
done

if [ -n "$WEBKIT_SRC_DIR" ]; then
    echo "Found WebKit helpers in: $WEBKIT_SRC_DIR"
    for helper in WebKitNetworkProcess WebKitWebProcess WebKitGPUProcess; do
        if [ -f "$WEBKIT_SRC_DIR/$helper" ]; then
            cp "$WEBKIT_SRC_DIR/$helper" "$WEBKIT_APPDIR/$helper"
            patchelf --set-rpath '$ORIGIN/../' "$WEBKIT_APPDIR/$helper" 2>/dev/null || true
            echo "  Bundled $helper"
        fi
    done
    WEBKIT_HELPERS_BUNDLED=true
else
    echo "WARNING: WebKit helper processes not found on this system."
    echo "The AppImage may crash on systems without webkit2gtk-4.1 installed."
fi

echo "=== Bundling GIO modules ==="
GIO_APPDIR="$APPDIR/usr/lib/gio/modules"
mkdir -p "$GIO_APPDIR"

GIO_SEARCH_PATHS=(
    "/usr/lib/x86_64-linux-gnu/gio/modules"
    "/usr/lib64/gio/modules"
    "/usr/lib/gio/modules"
    "/usr/lib/aarch64-linux-gnu/gio/modules"
)

for search_path in "${GIO_SEARCH_PATHS[@]}"; do
    if [ -d "$search_path" ] && ls "$search_path"/*.so &>/dev/null; then
        cp "$search_path"/*.so "$GIO_APPDIR/" 2>/dev/null || true
        echo "Bundled GIO modules from $search_path"
        break
    fi
done

echo "=== Bundling GDK pixbuf loaders ==="
GDK_PIXBUF_APPDIR="$APPDIR/usr/lib/gdk-pixbuf-2.0/2.10.0/loaders"
mkdir -p "$GDK_PIXBUF_APPDIR"

GDK_PIXBUF_SEARCH_PATHS=(
    "/usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders"
    "/usr/lib64/gdk-pixbuf-2.0/2.10.0/loaders"
    "/usr/lib/gdk-pixbuf-2.0/2.10.0/loaders"
    "/usr/lib/aarch64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders"
)

for search_path in "${GDK_PIXBUF_SEARCH_PATHS[@]}"; do
    if [ -d "$search_path" ] && ls "$search_path"/*.so &>/dev/null; then
        cp "$search_path"/*.so "$GDK_PIXBUF_APPDIR/" 2>/dev/null || true
        echo "Bundled GDK pixbuf loaders from $search_path"

        GDK_PIXBUF_QUERY="$(command -v gdk-pixbuf-query-loaders 2>/dev/null || command -v gdk-pixbuf-query-loaders-64 2>/dev/null || true)"
        if [ -n "$GDK_PIXBUF_QUERY" ]; then
            GDK_PIXBUF_MODULEDIR="$GDK_PIXBUF_APPDIR" "$GDK_PIXBUF_QUERY" "$GDK_PIXBUF_APPDIR"/*.so > "$APPDIR/usr/lib/gdk-pixbuf-2.0/2.10.0/loaders.cache" 2>/dev/null || true
            echo "Generated loaders.cache"
        fi
        break
    fi
done

echo "=== Bundling GTK IM modules ==="
GTK_IM_APPDIR="$APPDIR/usr/lib/gtk-3.0/3.0.0/immodules"
mkdir -p "$GTK_IM_APPDIR"

GTK_IM_SEARCH_PATHS=(
    "/usr/lib/x86_64-linux-gnu/gtk-3.0/3.0.0/immodules"
    "/usr/lib64/gtk-3.0/3.0.0/immodules"
    "/usr/lib/gtk-3.0/3.0.0/immodules"
    "/usr/lib/aarch64-linux-gnu/gtk-3.0/3.0.0/immodules"
)

for search_path in "${GTK_IM_SEARCH_PATHS[@]}"; do
    if [ -d "$search_path" ] && ls "$search_path"/*.so &>/dev/null; then
        cp "$search_path"/*.so "$GTK_IM_APPDIR/" 2>/dev/null || true
        echo "Bundled GTK IM modules from $search_path"

        GTK_QUERY="$(command -v gtk-query-immodules-3.0 2>/dev/null || command -v gtk-query-immodules-3.0-64 2>/dev/null || true)"
        if [ -n "$GTK_QUERY" ]; then
            "$GTK_QUERY" "$GTK_IM_APPDIR"/*.so > "$GTK_IM_APPDIR/../immodules.cache" 2>/dev/null || true
            echo "Generated immodules.cache"
        fi
        break
    fi
done

cat > "$APPDIR/AppRun" << 'APPRUN_EOF'
#!/bin/bash
SELF=$(readlink -f "$0")
HERE=${SELF%/*}
export PATH="${HERE}/usr/bin:${PATH}"
export LD_LIBRARY_PATH="${HERE}/usr/lib:${LD_LIBRARY_PATH}"
export XDG_DATA_DIRS="${HERE}/usr/share:${XDG_DATA_DIRS}"
export GST_PLUGIN_PATH="${HERE}/usr/lib/gstreamer-1.0"
export GST_PLUGIN_SCANNER="${HERE}/usr/libexec/gstreamer-1.0/gst-plugin-scanner"
export WEBKIT_EXEC_PATH="${HERE}/usr/lib/webkit2gtk-4.1"
export GIO_MODULE_DIR="${HERE}/usr/lib/gio/modules"
export WEBKIT_DISABLE_DMABUF_RENDERER=1
export GDK_BACKEND="${GDK_BACKEND:-x11}"

for d in /usr/lib/x86_64-linux-gnu/dri /usr/lib64/dri /usr/lib/dri /usr/lib/aarch64-linux-gnu/dri; do
    if [ -d "$d" ]; then
        export LIBGL_DRIVERS_PATH="${LIBGL_DRIVERS_PATH:+${LIBGL_DRIVERS_PATH}:}$d"
    fi
done

if [ -z "${VK_ICD_FILENAMES:-}" ]; then
    VK_ICD_FILES=""
    for d in /usr/share/vulkan/icd.d /etc/vulkan/icd.d; do
        if [ -d "$d" ]; then
            for f in "$d"/*.json; do
                [ -f "$f" ] && VK_ICD_FILES="${VK_ICD_FILES:+${VK_ICD_FILES}:}$f"
            done
        fi
    done
    if [ -n "$VK_ICD_FILES" ]; then
        export VK_ICD_FILENAMES="$VK_ICD_FILES"
    fi
fi

if [ -f "${HERE}/usr/lib/gdk-pixbuf-2.0/2.10.0/loaders.cache" ]; then
    export GDK_PIXBUF_MODULE_FILE="${HERE}/usr/lib/gdk-pixbuf-2.0/2.10.0/loaders.cache"
fi

if [ -f "${HERE}/usr/lib/gtk-3.0/3.0.0/immodules.cache" ]; then
    export GTK_IM_MODULE_FILE="${HERE}/usr/lib/gtk-3.0/3.0.0/immodules.cache"
fi

exec "${HERE}/usr/bin/cap" "$@"
APPRUN_EOF
chmod +x "$APPDIR/AppRun"

cp "$APPDIR/usr/share/applications/cap.desktop" "$APPDIR/cap.desktop"
cp "$APPDIR/usr/share/icons/hicolor/128x128/apps/cap.png" "$APPDIR/cap.png"
ln -sf "cap.png" "$APPDIR/.DirIcon"

echo "=== Running linuxdeploy ==="
cd "$BUILD_DIR"
linuxdeploy --appdir "$APPDIR" \
    --plugin gtk \
    --plugin gstreamer \
    --exclude-library "libGL.so*" \
    --exclude-library "libGLX.so*" \
    --exclude-library "libGLdispatch.so*" \
    --exclude-library "libGLESv2.so*" \
    --exclude-library "libEGL.so*" \
    --exclude-library "libvulkan.so*" \
    --exclude-library "libdrm.so*" \
    --exclude-library "libgbm.so*" \
    --exclude-library "libglapi.so*" \
    --output appimage

echo "=== Removing bundled GPU driver libraries ==="
rm -f "$APPDIR"/usr/lib/libGL.so* \
      "$APPDIR"/usr/lib/libGLX.so* \
      "$APPDIR"/usr/lib/libGLX_mesa.so* \
      "$APPDIR"/usr/lib/libGLdispatch.so* \
      "$APPDIR"/usr/lib/libGLESv2.so* \
      "$APPDIR"/usr/lib/libEGL.so* \
      "$APPDIR"/usr/lib/libEGL_mesa.so* \
      "$APPDIR"/usr/lib/libvulkan.so* \
      "$APPDIR"/usr/lib/libdrm.so* \
      "$APPDIR"/usr/lib/libgbm.so* \
      "$APPDIR"/usr/lib/libglapi.so* \
      2>/dev/null || true
rm -rf "$APPDIR"/usr/lib/dri 2>/dev/null || true

echo "=== Post-build validation ==="
VALIDATION_FAILED=false

if [ ! -f "$APPDIR/usr/bin/cap" ]; then
    echo "VALIDATION FAILED: Main binary missing"
    VALIDATION_FAILED=true
fi

if ! find "$APPDIR/usr/lib" -name "libwebkit2gtk-4.1*" -print -quit | grep -q .; then
    echo "WARNING: libwebkit2gtk-4.1 not found in AppDir (linuxdeploy may bundle it differently)"
fi

if [ ! -f "$APPDIR/usr/lib/webkit2gtk-4.1/WebKitNetworkProcess" ]; then
    echo "WARNING: WebKitNetworkProcess not bundled - AppImage may crash on minimal systems"
fi

if [ ! -f "$APPDIR/usr/lib/webkit2gtk-4.1/WebKitWebProcess" ]; then
    echo "WARNING: WebKitWebProcess not bundled - AppImage may crash on minimal systems"
fi

if ! find "$APPDIR/usr/lib/gstreamer-1.0" -name "*.so" -print -quit 2>/dev/null | grep -q .; then
    echo "WARNING: No GStreamer plugins found in AppDir"
fi

if [ "$VALIDATION_FAILED" = true ]; then
    echo "=== Build validation FAILED ==="
    exit 1
fi

echo "=== AppImage built successfully ==="
ls -la "$BUILD_DIR"/*.AppImage 2>/dev/null || echo "AppImage file created in $BUILD_DIR"
