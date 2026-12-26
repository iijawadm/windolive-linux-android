"""Screen grab backends. Each returns a Picture already at the target size.

- ScreenCaptureKit (macOS 14+): SCScreenshotManager with an SCContentFilter
  that can exclude apps by bundle id. The GPU scales to the target size, so a
  5K display costs about the same as a 1280 px one.
- mss: portable fallback (CGWindowListCreateImage on macOS). Scales on CPU.
"""

from __future__ import annotations

import sys
import threading
import time

from ..picture import Picture
from ..types import DisplayGeometry
from .gate import downscale, fit_size


class CaptureError(RuntimeError):
    pass


def _from_cgimage(cgimage) -> Picture:
    import Quartz as Q

    w = Q.CGImageGetWidth(cgimage)
    h = Q.CGImageGetHeight(cgimage)
    bpr = Q.CGImageGetBytesPerRow(cgimage)
    data = Q.CGDataProviderCopyData(Q.CGImageGetDataProvider(cgimage))
    return Picture.from_bgrx(bytes(data), (w, h), bpr)


def _wait(fn, timeout: float = 5.0):
    """Call an ObjC API that takes a completion handler; block for its result."""
    done = threading.Event()
    box: dict = {}

    def handler(*args):
        box["args"] = args
        done.set()

    fn(handler)
    if not done.wait(timeout):
        raise CaptureError("ScreenCaptureKit timed out")
    return box["args"]


class SCKBackend:
    name = "screencapturekit"

    def __init__(self, exclude_bundle_ids: list[str] | None = None, shows_cursor: bool = True):
        import ScreenCaptureKit  # noqa: F401  (import check)

        self.exclude = set(exclude_bundle_ids or [])
        self.shows_cursor = shows_cursor
        self._filter = None
        self._filter_display: int | None = None
        self._filter_at = 0.0

    def _content(self):
        import ScreenCaptureKit as SCK

        content, error = _wait(
            lambda h: (
                SCK.SCShareableContent.getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler_(
                    False, True, h
                )
            )
        )
        if content is None:
            raise CaptureError(f"no shareable content (Screen Recording permission?): {error}")
        return content

    def _get_filter(self, display: DisplayGeometry):
        import ScreenCaptureKit as SCK

        now = time.monotonic()
        if self._filter is not None and self._filter_display == display.display_id and now - self._filter_at < 5.0:
            return self._filter
        content = self._content()
        sc_display = next((d for d in content.displays() if int(d.displayID()) == display.display_id), None)
        if sc_display is None:
            raise CaptureError(f"display {display.display_id} not shareable")
        apps = [a for a in content.applications() if a.bundleIdentifier() in self.exclude]
        self._filter = SCK.SCContentFilter.alloc().initWithDisplay_excludingApplications_exceptingWindows_(
            sc_display, apps, []
        )
        self._filter_display = display.display_id
        self._filter_at = now
        return self._filter

    def grab(self, display: DisplayGeometry, max_edge: int) -> Picture:
        import ScreenCaptureKit as SCK

        filt = self._get_filter(display)
        w, h = fit_size(int(display.width_pt * display.scale), int(display.height_pt * display.scale), max_edge)
        cfg = SCK.SCStreamConfiguration.alloc().init()
        cfg.setWidth_(w)
        cfg.setHeight_(h)
        cfg.setShowsCursor_(self.shows_cursor)
        cfg.setScalesToFit_(True)
        image, error = _wait(
            lambda hnd: SCK.SCScreenshotManager.captureImageWithFilter_configuration_completionHandler_(filt, cfg, hnd)
        )
        if image is None:
            raise CaptureError(f"capture failed: {error}")
        return _from_cgimage(image)


class MSSBackend:
    name = "mss"

    def __init__(self) -> None:
        import mss

        # mss objects are thread-affine on Windows (capture runs on the
        # Capturer thread), so create one per grab instead of sharing it.
        self._mss = mss.MSS

    def grab(self, display: DisplayGeometry, max_edge: int) -> Picture:
        region = {
            "left": int(display.x),
            "top": int(display.y),
            "width": int(display.width_pt),
            "height": int(display.height_pt),
        }
        with self._mss() as sct:
            shot = sct.grab(region)
        # ScreenShot.bgra copies the whole buffer. raw is read in place, and
        # the picture is still an independent copy.
        pixels = getattr(shot, "raw", None)
        if pixels is None:
            pixels = shot.bgra
        img = Picture.from_bgrx(pixels, shot.size)
        return downscale(img, max_edge)


class LinuxWaylandBackend:
    """Zero-popup GNOME Wayland capture via tine/computer-use-linux/grim, with mss fallback."""

    name = "linux-wayland"

    def __init__(self) -> None:
        import shutil

        self._tine = shutil.which("tine")
        self._cul = shutil.which("computer-use-linux")
        self._grim = shutil.which("grim")
        self._ffmpeg = shutil.which("ffmpeg")
        if not (self._tine or self._cul or self._grim):
            raise CaptureError("no Wayland screenshot tool found (expected tine, computer-use-linux, or grim)")

    def _decode_png(self, path: str) -> Picture:
        # Prefer ffmpeg -> mjpeg -> simplejpeg (zero extra Python deps in .venv).
        import subprocess

        if self._ffmpeg:
            proc = subprocess.run(
                [
                    self._ffmpeg,
                    "-loglevel",
                    "error",
                    "-i",
                    path,
                    "-f",
                    "image2pipe",
                    "-vcodec",
                    "mjpeg",
                    "-q:v",
                    "2",
                    "-",
                ],
                capture_output=True,
                timeout=5,
                check=False,
            )
            if proc.returncode == 0 and proc.stdout:
                return Picture.from_jpeg(proc.stdout)
        # Fallback: system python3 Pillow if available.
        proc = subprocess.run(
            [
                "/usr/bin/python3",
                "-c",
                "import sys, io; from PIL import Image; im=Image.open(sys.argv[1]).convert('RGB'); b=io.BytesIO(); im.save(b,'JPEG',quality=90); sys.stdout.buffer.write(b.getvalue())",
                path,
            ],
            capture_output=True,
            timeout=5,
            check=False,
        )
        if proc.returncode == 0 and proc.stdout:
            return Picture.from_jpeg(proc.stdout)
        raise CaptureError("could not decode captured PNG screenshot")

    def grab(self, display: DisplayGeometry, max_edge: int) -> Picture:
        import json
        import os
        import subprocess
        import tempfile

        fd, tmp = tempfile.mkstemp(prefix="windolive-cap-", suffix=".png")
        os.close(fd)
        try:
            captured = False
            if self._tine:
                res = subprocess.run(
                    [self._tine, "screenshot", "--output", tmp],
                    capture_output=True,
                    text=True,
                    timeout=8,
                    check=False,
                )
                captured = res.returncode == 0 and os.path.getsize(tmp) > 0
            if not captured and self._cul:
                res = subprocess.run(
                    [self._cul, "screenshot"],
                    capture_output=True,
                    text=True,
                    timeout=8,
                    check=False,
                )
                if res.returncode == 0 and res.stdout.strip():
                    try:
                        meta = json.loads(res.stdout)
                        src = meta.get("path")
                        if src and os.path.isfile(src):
                            img = self._decode_png(src)
                            return downscale(img, max_edge)
                    except ValueError:
                        pass
            if not captured and self._grim:
                res = subprocess.run([self._grim, tmp], capture_output=True, timeout=8, check=False)
                captured = res.returncode == 0 and os.path.getsize(tmp) > 0
            if not captured:
                raise CaptureError("Wayland screenshot failed via tine, computer-use-linux, and grim")
            img = self._decode_png(tmp)
            return downscale(img, max_edge)
        finally:
            try:
                os.unlink(tmp)
            except OSError:
                pass


def make_backend(prefer: str = "auto", exclude_bundle_ids: list[str] | None = None):
    errors = []
    if sys.platform == "win32":
        if exclude_bundle_ids:
            raise CaptureError("--exclude-app requires macOS. Windows captures the entire selected display.")
        if prefer in ("sck", "screencapturekit"):
            raise CaptureError("sck is macOS-only; use --capture-backend mss on Windows")
        if prefer == "auto":
            prefer = "mss"
    if sys.platform.startswith("linux"):
        if prefer in ("sck", "screencapturekit"):
            raise CaptureError("sck is macOS-only; use auto, linux-wayland, or mss on Linux")
        if prefer in ("auto", "linux-wayland", "wayland", "tine"):
            try:
                return LinuxWaylandBackend()
            except Exception as exc:
                errors.append(f"linux-wayland: {exc}")
        if prefer == "auto":
            prefer = "mss"
    if prefer in ("auto", "sck", "screencapturekit"):
        try:
            return SCKBackend(exclude_bundle_ids)
        except Exception as exc:  # pyobjc missing or macOS < 14
            errors.append(f"sck: {exc}")
    if prefer in ("auto", "mss"):
        try:
            return MSSBackend()
        except Exception as exc:
            errors.append(f"mss: {exc}")
    raise CaptureError("; ".join(errors) or f"unknown capture backend {prefer}")
