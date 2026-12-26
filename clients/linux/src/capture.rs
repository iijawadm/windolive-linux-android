//! Zero-popup GNOME Wayland screen capture via `tine screenshot`, with
//! `computer-use-linux` / `grim` fallback and Private-mode region masking.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use windolive_client_core::backend::{Capture, Frame};
use windolive_client_core::privacy::{CapturePlan, TargetBinding, WindowInfo};
use windolive_client_core::protocol::DisplayInfo;

use crate::probe::LinuxProcessProbe;

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn parse_xrandr_displays() -> Vec<DisplayInfo> {
    let Ok(out) = Command::new("xrandr").arg("--current").output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut list = Vec::new();
    let mut next_id = 1u32;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(_name) = parts.next() else { continue };
        if parts.next() != Some("connected") {
            continue;
        }
        let Some(tok) = parts.next() else { continue };
        let is_primary = tok == "primary";
        let geom = if is_primary {
            match parts.next() {
                Some(g) => g,
                None => continue,
            }
        } else {
            tok
        };
        let Some((wh, xy)) = geom.split_once('+') else { continue };
        let Some((w_s, h_s)) = wh.split_once('x') else { continue };
        let Some((x_s, y_s)) = xy.split_once('+') else { continue };
        let (Ok(w), Ok(h), Ok(x), Ok(y)) = (
            w_s.parse::<f64>(),
            h_s.parse::<f64>(),
            x_s.parse::<f64>(),
            y_s.parse::<f64>(),
        ) else {
            continue;
        };
        let info = DisplayInfo {
            id: next_id,
            width_pt: w,
            height_pt: h,
            scale: 1.0,
            origin: [x, y],
        };
        if is_primary {
            list.insert(0, info);
        } else {
            list.push(info);
        }
        next_id += 1;
    }
    list
}

/// Parse one line from `tine windows`:
/// `Title [WM_CLASS] 1920x1045 at (0,35) (focused)`
pub fn parse_tine_window_line(line: &str) -> Option<(String, [f64; 4], bool)> {
    let raw = line.trim();
    if raw.is_empty() {
        return None;
    }
    let focused = raw.ends_with("(focused)");
    let body = raw.strip_suffix("(focused)").unwrap_or(raw).trim();
    let (left, coords) = body.rsplit_once(" at (")?;
    let coords = coords.strip_suffix(')')?;
    let (xs, ys) = coords.split_once(',')?;
    let (x, y) = (xs.trim().parse::<f64>().ok()?, ys.trim().parse::<f64>().ok()?);
    let (title_part, size_str) = left.rsplit_once(' ')?;
    let (ws, hs) = size_str.split_once('x')?;
    let (w, h) = (ws.trim().parse::<f64>().ok()?, hs.trim().parse::<f64>().ok()?);
    let title = title_part.split(" [").next().unwrap_or(title_part).trim().to_string();
    Some((title, [x, y, w, h], focused))
}

fn temp_path(prefix: &str, ext: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("{prefix}-{}-{ts}-{n}.{ext}", std::process::id()))
}

pub struct LinuxCapture {
    displays: Vec<DisplayInfo>,
    bound_target: Option<TargetBinding>,
}

impl LinuxCapture {
    pub fn new(bound_target: Option<TargetBinding>) -> Self {
        let mut displays = parse_xrandr_displays();
        if displays.is_empty() {
            displays.push(DisplayInfo {
                id: 1,
                width_pt: 1920.0,
                height_pt: 1080.0,
                scale: 1.0,
                origin: [0.0, 0.0],
            });
        }
        Self {
            displays,
            bound_target,
        }
    }

    fn capture_png(&self, dst: &PathBuf) -> Result<(), String> {
        if let Ok(out) = Command::new("tine")
            .args(["screenshot", "--output"])
            .arg(dst)
            .output()
        {
            if out.status.success() && fs::metadata(dst).is_ok_and(|m| m.len() > 0) {
                return Ok(());
            }
        }
        if let Ok(out) = Command::new("grim").arg(dst).output() {
            if out.status.success() && fs::metadata(dst).is_ok_and(|m| m.len() > 0) {
                return Ok(());
            }
        }
        Err("Wayland screenshot failed via tine and grim".into())
    }

    /// Crop/mask (for Private mode) and resize to max_edge=1280 JPEG via system Python Pillow.
    fn encode_jpeg(
        &self,
        png_path: &Path,
        display_bounds: [f64; 4],
        plan: &CapturePlan,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        let script = r#"
import io, json, sys
from PIL import Image, ImageDraw
src, db_s, reg_s, keep_s = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
im = Image.open(src).convert("RGB")
dw, dh = im.size
db = json.loads(db_s)
reg = json.loads(reg_s)
keep = json.loads(keep_s)
sx = dw / max(db[2], 1.0)
sy = dh / max(db[3], 1.0)
if keep is not None:
    mask = Image.new("RGB", (dw, dh), (0, 0, 0))
    for r in keep:
        x0 = max(0, int(round((r[0] - db[0]) * sx)))
        y0 = max(0, int(round((r[1] - db[1]) * sy)))
        x1 = min(dw, int(round((r[0] + r[2] - db[0]) * sx)))
        y1 = min(dh, int(round((r[1] + r[3] - db[1]) * sy)))
        if x1 > x0 and y1 > y0:
            mask.paste(im.crop((x0, y0, x1, y1)), (x0, y0))
    im = mask
cx0 = max(0, int(round((reg[0] - db[0]) * sx)))
cy0 = max(0, int(round((reg[1] - db[1]) * sy)))
cx1 = min(dw, int(round((reg[0] + reg[2] - db[0]) * sx)))
cy1 = min(dh, int(round((reg[1] + reg[3] - db[1]) * sy)))
if cx1 > cx0 and cy1 > cy0 and (cx0 > 0 or cy0 > 0 or cx1 < dw or cy1 < dh):
    im = im.crop((cx0, cy0, cx1, cy1))
max_edge = 1280
if max(im.size) > max_edge:
    im.thumbnail((max_edge, max_edge), Image.Resampling.BILINEAR)
buf = io.BytesIO()
im.save(buf, format="JPEG", quality=78, optimize=True)
data = buf.getvalue()
sys.stdout.buffer.write(f"{im.width} {im.height}\n".encode("ascii") + data)
"#;
        let out = Command::new("/usr/bin/python3")
            .args([
                "-c",
                script,
                &png_path.to_string_lossy(),
                &serde_json::to_string(&display_bounds).unwrap_or_default(),
                &serde_json::to_string(&plan.region).unwrap_or_default(),
                &serde_json::to_string(&plan.keep).unwrap_or_else(|_| "null".into()),
            ])
            .output()
            .map_err(|e| format!("JPEG encoder failed: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "JPEG encoder error: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        let Some(nl) = out.stdout.iter().position(|&b| b == b'\n') else {
            return Err("JPEG encoder returned malformed header".into());
        };
        let header = std::str::from_utf8(&out.stdout[..nl]).map_err(|_| "bad JPEG header utf8")?;
        let mut it = header.split_whitespace();
        let w: u32 = it.next().and_then(|s| s.parse().ok()).ok_or("bad width")?;
        let h: u32 = it.next().and_then(|s| s.parse().ok()).ok_or("bad height")?;
        let jpeg = out.stdout[nl + 1..].to_vec();
        Ok((jpeg, w, h))
    }
}

impl Capture for LinuxCapture {
    fn refresh(&mut self) {
        let fresh = parse_xrandr_displays();
        if !fresh.is_empty() {
            self.displays = fresh;
        }
    }

    fn displays(&self) -> Vec<DisplayInfo> {
        self.displays.clone()
    }

    fn display_bounds(&self, display: u32) -> Option<[f64; 4]> {
        self.displays
            .iter()
            .find(|d| d.id == display)
            .map(|d| [d.origin[0], d.origin[1], d.width_pt, d.height_pt])
    }

    fn windows(&self) -> Vec<WindowInfo> {
        let Ok(out) = Command::new("tine").arg("windows").output() else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let mut rows = Vec::new();
        for line in text.lines() {
            let Some((title, rect, _focused)) = parse_tine_window_line(line) else {
                continue;
            };
            let owner = LinuxProcessProbe::find_by_name(&title)
                .or(self.bound_target)
                .unwrap_or(TargetBinding { pid: 1, start_time: 1 });
            rows.push(WindowInfo {
                owner,
                rect,
                on_screen: rect[2] > 0.0 && rect[3] > 0.0,
            });
        }
        rows
    }

    fn grab(&mut self, display: u32, plan: &CapturePlan) -> Result<Frame, String> {
        let bounds = self
            .display_bounds(display)
            .unwrap_or([0.0, 0.0, 1920.0, 1080.0]);
        let png = temp_path("windolive-shot", "png");
        let cap_res = self.capture_png(&png);
        if let Err(e) = cap_res {
            let _ = fs::remove_file(&png);
            return Err(e);
        }
        let enc_res = self.encode_jpeg(&png, bounds, plan);
        let _ = fs::remove_file(&png);
        let (jpeg, width, height) = enc_res?;
        Ok(Frame {
            jpeg,
            width,
            height,
            owner: plan.keep.as_ref().and(self.bound_target),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tine_window_lines() {
        let line = "OpenCode [OpenCode] 1920x1045 at (0,35) (focused)";
        let (title, rect, focused) = parse_tine_window_line(line).unwrap();
        assert_eq!(title, "OpenCode");
        assert_eq!(rect, [0.0, 35.0, 1920.0, 1045.0]);
        assert!(focused);
    }
}
