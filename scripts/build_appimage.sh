#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APPDIR="$ROOT/build/LinuxLive.AppDir"
DIST="$ROOT/dist"
OUT="$DIST/LinuxLive-x86_64.AppImage"
APPIMAGETOOL="${APPIMAGETOOL:-$HOME/AppImages/appimagetool.appimage}"

if [[ ! -x "$APPIMAGETOOL" ]]; then
  if command -v appimagetool >/dev/null 2>&1; then
    APPIMAGETOOL="$(command -v appimagetool)"
  else
    echo "ERROR: appimagetool not found (set APPIMAGETOOL=/path/to/appimagetool)" >&2
    exit 1
  fi
fi

echo "=== 1/4 Building stripped release windolive-linux ==="
cargo build --release --manifest-path "$ROOT/clients/Cargo.toml" -p windolive-linux
RUST_BIN="$ROOT/clients/target/release/windolive-linux"

echo "=== 2/4 Staging AppDir ==="
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" \
         "$APPDIR/usr/share/linuxlive/linux_app" \
         "$APPDIR/usr/share/linuxlive/assets" \
         "$APPDIR/usr/share/linuxlive/src" \
         "$APPDIR/usr/share/linuxlive/site-packages" \
         "$APPDIR/usr/share/linuxlive/python" \
         "$DIST"

cp "$RUST_BIN" "$APPDIR/usr/bin/windolive-linux"
strip "$APPDIR/usr/bin/windolive-linux" 2>/dev/null || true
chmod +x "$APPDIR/usr/bin/windolive-linux"

# GUI app, assets, and brain Python source
cp "$ROOT/linux_app/"*.py "$APPDIR/usr/share/linuxlive/linux_app/"
cp "$ROOT/assets/linuxlive-icon.png" "$ROOT/assets/linuxlive-icon.svg" "$ROOT/assets/linuxlive-logo.svg" "$APPDIR/usr/share/linuxlive/assets/"
cp "$ROOT/assets/linuxlive-icon.png" "$APPDIR/linuxlive.png"
ln -sf linuxlive.png "$APPDIR/.DirIcon"
cp -r "$ROOT/src/windolive" "$APPDIR/usr/share/linuxlive/src/"
cp "$ROOT/clients/android/adb_bridge.py" "$APPDIR/usr/share/linuxlive/adb_bridge.py"
chmod +x "$APPDIR/usr/share/linuxlive/adb_bridge.py"
find "$APPDIR/usr/share/linuxlive" -name "__pycache__" -type d -exec rm -rf {} +

# Bundle relocatable uv CPython 3.13 base runtime (matches .venv C extensions!)
VENV_PY="$ROOT/.venv/bin/python"
if [[ ! -x "$VENV_PY" ]]; then
  echo "ERROR: $VENV_PY missing. Run 'make venv' first." >&2
  exit 1
fi
PY_BASE="$("$VENV_PY" -c 'import sys; print(sys.base_prefix)')"
echo "Bundling relocatable Python from: $PY_BASE"
cp -a "$PY_BASE/bin" "$APPDIR/usr/share/linuxlive/python/"
cp -a "$PY_BASE/lib" "$APPDIR/usr/share/linuxlive/python/"
# Trim unused stdlib tests/idle/tkinter/static libs to keep AppImage lean
rm -rf "$APPDIR/usr/share/linuxlive/python/lib/"python3.*/test \
       "$APPDIR/usr/share/linuxlive/python/lib/"python3.*/idlelib \
       "$APPDIR/usr/share/linuxlive/python/lib/"python3.*/tkinter \
       "$APPDIR/usr/share/linuxlive/python/lib/"python3.*/turtledemo \
       "$APPDIR/usr/share/linuxlive/python/lib/"python3.*/ensurepip \
       "$APPDIR/usr/share/linuxlive/python/lib/"python3.*/config-*-linux-gnu \
       "$APPDIR/usr/share/linuxlive/python/lib/tcl"* \
       "$APPDIR/usr/share/linuxlive/python/lib/tk"* \
       "$APPDIR/usr/share/linuxlive/python/bin/"idle* \
       "$APPDIR/usr/share/linuxlive/python/bin/"pip* 2>/dev/null || true

# Copy runtime site-packages from .venv (excluding dev/lint/test tools)
VENV_SITE="$("$VENV_PY" -c 'import sysconfig; print(sysconfig.get_paths()["purelib"])')"
cp -a "$VENV_SITE/." "$APPDIR/usr/share/linuxlive/site-packages/"
# Remove editable .pth / direct_url referencing build machine checkout
rm -f "$APPDIR/usr/share/linuxlive/site-packages/"*_windolive*.pth \
      "$APPDIR/usr/share/linuxlive/site-packages/"__editable__*windolive* \
      "$APPDIR/usr/share/linuxlive/site-packages/"windolive-*.dist-info/direct_url.json 2>/dev/null || true
rm -rf "$APPDIR/usr/share/linuxlive/site-packages/"{pytest,_pytest,pluggy,iniconfig,ruff,mypy,mypyc,coverage,pip,setuptools,wheel} \
       "$APPDIR/usr/share/linuxlive/site-packages/"{pytest,pluggy,iniconfig,ruff,mypy,coverage,pip,setuptools,wheel}-*.dist-info 2>/dev/null || true
find "$APPDIR/usr/share/linuxlive" -name "__pycache__" -type d -exec rm -rf {} +

cat > "$APPDIR/linuxlive.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=LinuxLive
GenericName=AI Desktop & Android Agent
Comment=Talk to Linux & Android. It sees your screen and acts safely (GNOME HIG, 0 VRAM Cairo).
Exec=AppRun --gui
Icon=linuxlive
Terminal=false
Categories=Utility;Accessibility;
Keywords=AI;voice;automation;android;linux;agent;linuxlive;windolive;
StartupWMClass=io.linuxlive.LinuxApp
EOF

cat > "$APPDIR/usr/share/linuxlive/brain-python" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
SHARE="$(cd "$(dirname "$0")" && pwd)"
export PYTHONHOME="$SHARE/python"
export PYTHONPATH="$SHARE/src:$SHARE/site-packages"
exec "$SHARE/python/bin/python3" "$@"
EOF
chmod +x "$APPDIR/usr/share/linuxlive/brain-python"

cat > "$APPDIR/AppRun" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
SHARE="$HERE/usr/share/linuxlive"
BRAIN_WRAP="$SHARE/brain-python"
RUST_BIN="$HERE/usr/bin/windolive-linux"

# Force zero-VRAM Cairo software rendering for the GTK4/Libadwaita UI.
export GSK_RENDERER=cairo
export VK_DRIVER_FILES=/dev/null
export VK_ICD_FILENAMES=/dev/null

export WINDOLIVE_PYTHON="$BRAIN_WRAP"
export LINUXLIVE_BRAIN_PY="$BRAIN_WRAP"
export LINUXLIVE_RUST_BIN="$RUST_BIN"
export LINUXLIVE_ADB_BRIDGE="$SHARE/adb_bridge.py"
export LINUXLIVE_ICON_PNG="$SHARE/assets/linuxlive-icon.png"
export PATH="$HERE/usr/bin:$PATH"

if [[ $# -eq 0 || "${1:-}" == "--gui" ]]; then
  shift || true
  exec /usr/bin/python3 "$SHARE/linux_app/windolive_app.py" "$@"
fi

case "${1:-}" in
  --version|-V)
    exec "$BRAIN_WRAP" -B -c "import windolive; print(windolive.__version__)"
    ;;
  serve|doctor|mcp|run|notes|keys|tasks|replay|version|bench|fast|speech-model|update|count)
    exec "$BRAIN_WRAP" -B -m windolive.cli "$@"
    ;;
  python-exec)
    shift
    exec "$BRAIN_WRAP" -B "$@"
    ;;
  *)
    exec "$RUST_BIN" "$@"
    ;;
esac
EOF
chmod +x "$APPDIR/AppRun"

echo "=== 3/4 Packing $OUT ==="
rm -f "$OUT"
ARCH=x86_64 "$APPIMAGETOOL" --appimage-extract-and-run "$APPDIR" "$OUT"
chmod +x "$OUT"

echo "=== 4/4 Cleaning staging dir & copying to ~/AppImages ==="
rm -rf "$APPDIR"
mkdir -p "$HOME/AppImages"
cp "$OUT" "$HOME/AppImages/LinuxLive-x86_64.AppImage"
ls -lh "$OUT" "$HOME/AppImages/LinuxLive-x86_64.AppImage"
