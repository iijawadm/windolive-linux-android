//! Listen-only Linux `/dev/input/event*` monitor for double-Esc abort and user takeover.

#[cfg(unix)]
use std::fs::{self, File};
#[cfg(not(unix))]
use std::fs::File;
use std::io::Read;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windolive_client_core::safety::{UserEvent, UserEventKind};
use windolive_client_core::session::UserMonitor;

const EV_KEY: u16 = 0x01;
const EV_REL: u16 = 0x02;
const KEY_ESC: u16 = 1;
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;
const REL_X: u16 = 0x00;
const REL_Y: u16 = 0x01;
const REL_WHEEL: u16 = 0x08;
const INPUT_EVENT_SIZE: usize = 24;
#[cfg(unix)]
const O_NONBLOCK: i32 = 0o4000;
#[cfg(unix)]
const VIRTUAL_MARKERS: [&str; 5] = ["tine", "ydotool", "uinput", "windolive", "virtual"];

#[cfg(unix)]
fn is_virtual(event_name: &str) -> bool {
    let sys_path = format!("/sys/class/input/{event_name}/device/name");
    let Ok(name) = fs::read_to_string(sys_path) else {
        return false;
    };
    let lower = name.to_lowercase();
    VIRTUAL_MARKERS.iter().any(|m| lower.contains(m))
}

#[cfg(unix)]
fn open_physical_devices() -> Vec<File> {
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return files;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("event") || is_virtual(&name) {
            continue;
        }
        if let Ok(f) = fs::OpenOptions::new()
            .read(true)
            .custom_flags(O_NONBLOCK)
            .open(entry.path())
        {
            files.push(f);
        }
    }
    files
}

#[cfg(not(unix))]
fn open_physical_devices() -> Vec<File> {
    Vec::new()
}

fn decode_event(chunk: &[u8]) -> Option<(u16, u16, i32)> {
    if chunk.len() < INPUT_EVENT_SIZE {
        return None;
    }
    let etype = u16::from_ne_bytes([chunk[16], chunk[17]]);
    let code = u16::from_ne_bytes([chunk[18], chunk[19]]);
    let value = i32::from_ne_bytes([chunk[20], chunk[21], chunk[22], chunk[23]]);
    Some((etype, code, value))
}

pub struct LinuxUserMonitor {
    events: Arc<Mutex<Vec<UserEvent>>>,
    stop: Arc<AtomicBool>,
    origin: Instant,
    _handle: Option<thread::JoinHandle<()>>,
}

impl LinuxUserMonitor {
    pub fn start(origin: Instant) -> Self {
        let events = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let ev_clone = Arc::clone(&events);
        let stop_clone = Arc::clone(&stop);

        let handle = thread::Builder::new()
            .name("windolive-evdev".into())
            .spawn(move || {
                let mut devs = open_physical_devices();
                if devs.is_empty() {
                    return;
                }
                let mut buf = [0u8; INPUT_EVENT_SIZE * 16];
                let mut last_move = Instant::now() - Duration::from_secs(1);
                while !stop_clone.load(Ordering::Relaxed) {
                    let mut got_any = false;
                    for dev in &mut devs {
                        while let Ok(n) = dev.read(&mut buf) {
                            if n < INPUT_EVENT_SIZE {
                                break;
                            }
                            got_any = true;
                            let t = origin.elapsed().as_secs_f64();
                            for chunk in buf[..n].chunks_exact(INPUT_EVENT_SIZE) {
                                let Some((etype, code, value)) = decode_event(chunk) else {
                                    continue;
                                };
                                let kind = if etype == EV_KEY && value == 1 {
                                    if code == KEY_ESC {
                                        Some(UserEventKind::KeyDown { escape: true })
                                    } else if matches!(code, BTN_LEFT | BTN_RIGHT | BTN_MIDDLE) {
                                        Some(UserEventKind::MouseDown)
                                    } else {
                                        Some(UserEventKind::KeyDown { escape: false })
                                    }
                                } else if etype == EV_REL {
                                    if code == REL_WHEEL && value != 0 {
                                        Some(UserEventKind::Scroll)
                                    } else if matches!(code, REL_X | REL_Y)
                                        && value.abs() >= 6
                                        && last_move.elapsed() > Duration::from_millis(80)
                                    {
                                        last_move = Instant::now();
                                        Some(UserEventKind::MouseMove)
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                };
                                if let Some(kind) = kind {
                                    if let Ok(mut q) = ev_clone.lock() {
                                        q.push(UserEvent { kind, tag: 0, t });
                                    }
                                }
                            }
                        }
                    }
                    if !got_any {
                        thread::sleep(Duration::from_millis(12));
                    }
                }
            })
            .ok();

        Self {
            events,
            stop,
            origin,
            _handle: handle,
        }
    }

    pub fn user_monitor(&self) -> UserMonitor {
        let events = Arc::clone(&self.events);
        Box::new(move || {
            let Ok(mut q) = events.lock() else {
                return Vec::new();
            };
            std::mem::take(&mut *q)
        })
    }

    pub fn origin(&self) -> Instant {
        self.origin
    }
}

impl Drop for LinuxUserMonitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
