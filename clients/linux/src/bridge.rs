//! Interactive NDJSON bridge (`windolive-linux --ui-bridge`) for the native
//! GTK4 / Libadwaita desktop app.

use std::io::{self, BufRead, Write};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use windolive_client_core::backend::Backends;
use windolive_client_core::privacy::{CaptureScope, TargetBinding};
use windolive_client_core::protocol::{BrainEvent, ConfirmRequest, Mode};
use windolive_client_core::safety::ConfirmPolicy;
use windolive_client_core::transport::WsTransport;
use windolive_client_core::{Client, ClientConfig};

use crate::ax::LinuxAccessibility;
use crate::brain;
use crate::capture::LinuxCapture;
use crate::input::LinuxInput;
use crate::monitor::LinuxUserMonitor;
use crate::probe::LinuxProcessProbe;
use crate::CLIENT_NAME;

fn emit(val: Value) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{val}");
    let _ = out.flush();
}

fn spawn_stdin_reader() -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("windolive-bridge-stdin".into())
        .spawn(move || {
            let stdin = io::stdin();
            for line in stdin.lock().lines().map_while(Result::ok) {
                let trimmed = line.trim().to_string();
                if !trimmed.is_empty() && tx.send(trimmed).is_err() {
                    break;
                }
            }
            let _ = tx.send("{\"cmd\":\"quit\"}".into());
        })
        .ok();
    rx
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        if chunk.len() < 2 {
            break;
        }
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk.len() > 2 && chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk.len() > 3 && chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

fn build_backends(bound: Option<TargetBinding>) -> Backends {
    Backends {
        capture: Box::new(LinuxCapture::new(bound)),
        ax: Box::new(LinuxAccessibility),
        input: Box::new(LinuxInput::new()),
        probe: Box::new(LinuxProcessProbe),
    }
}

/// Open a `Client<WsTransport>` with stdin receiver shared safely via Arc<Mutex<Receiver<String>>>.
fn connect_shared(
    url: &str,
    owner_token: Option<String>,
    mode: Mode,
    private: Option<&str>,
    stdin_rx: std::sync::Arc<std::sync::Mutex<Receiver<String>>>,
    pending_cmds: std::sync::Arc<std::sync::Mutex<Vec<Value>>>,
    origin: Instant,
) -> Result<(Client<WsTransport>, LinuxUserMonitor), String> {
    let bound = private.and_then(LinuxProcessProbe::find_by_name);
    let scope = match (private, bound) {
        (Some(name), Some(binding)) => CaptureScope::Private {
            display: 1,
            binding,
            name: name.to_string(),
        },
        _ => CaptureScope::FullScreen { display: 1 },
    };
    let mut cfg = ClientConfig::new(CLIENT_NAME);
    cfg.mode = mode;
    cfg.scope = scope;
    cfg.drive_consent = mode == Mode::Drive;
    cfg.confirm = ConfirmPolicy::Deny;
    cfg.owner_token = owner_token;

    let transport = WsTransport::connect(url, Duration::from_secs(15))
        .map_err(|e| format!("failed to connect to brain at {url}: {e}"))?;
    let mut client = Client::new(cfg, transport, build_backends(bound));
    let monitor = LinuxUserMonitor::start(origin);
    client.set_user_monitor(monitor.user_monitor());

    let rx_ref = std::sync::Arc::clone(&stdin_rx);
    let q_ref = std::sync::Arc::clone(&pending_cmds);
    client.set_confirmer(Box::new(move |req: &ConfirmRequest| -> bool {
        emit(json!({
            "ev": "confirm_request",
            "id": req.confirm_id,
            "action": req.summary,
            "reason": req.question.clone().unwrap_or_else(|| req.summary.clone()),
            "countdown_s": req.countdown_s,
        }));
        let deadline = Instant::now() + Duration::from_secs_f64(req.countdown_s.clamp(5.0, 60.0));
        while Instant::now() < deadline {
            let line = match rx_ref.lock() {
                Ok(rx) => match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(l) => Some(l),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return false,
                },
                Err(_) => return false,
            };
            let Some(l) = line else { continue };
            let Ok(v) = serde_json::from_str::<Value>(&l) else {
                continue;
            };
            let cmd = v.get("cmd").and_then(Value::as_str).unwrap_or("");
            if cmd == "confirm" {
                let id_ok = v
                    .get("id")
                    .and_then(Value::as_str)
                    .is_none_or(|id| id == req.confirm_id);
                if id_ok {
                    return v.get("allow").and_then(Value::as_bool).unwrap_or(false);
                }
            } else if cmd == "stop" || cmd == "quit" {
                if let Ok(mut q) = q_ref.lock() {
                    q.push(v);
                }
                return false;
            } else if let Ok(mut q) = q_ref.lock() {
                q.push(v);
            }
        }
        false
    }));

    client.start(Duration::from_secs(15))?;
    Ok((client, monitor))
}

pub fn run_ui_bridge(brain_url: &str, initial_mode: Mode, initial_private: Option<String>) -> i32 {
    let ensured = match brain::ensure(brain_url, true) {
        Ok(e) => e,
        Err(e) => {
            emit(json!({"ev": "error", "code": "brain_start", "message": e}));
            return 1;
        }
    };
    let _started_guard = ensured.started;
    let url = ensured.url;
    let owner_token = ensured.owner_token;
    let stdin_rx = std::sync::Arc::new(std::sync::Mutex::new(spawn_stdin_reader()));
    let pending_cmds: std::sync::Arc<std::sync::Mutex<Vec<Value>>> =
        std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let origin = Instant::now();

    let mut mode = initial_mode;
    let mut private = initial_private;

    let (mut client, mut _monitor) = match connect_shared(
        &url,
        owner_token.clone(),
        mode,
        private.as_deref(),
        std::sync::Arc::clone(&stdin_rx),
        std::sync::Arc::clone(&pending_cmds),
        origin,
    ) {
        Ok(pair) => pair,
        Err(e) => {
            emit(json!({"ev": "error", "code": "connect", "message": e}));
            return 1;
        }
    };

    emit(json!({
        "ev": "ready",
        "mode": mode.as_str(),
        "brain": url,
        "private": private,
    }));
    emit(json!({"ev": "state", "status": "idle", "detail": "Ready"}));

    let mut active = false;
    let mut last_capture = Instant::now() - Duration::from_secs(10);

    loop {
        // 1. Drain any queued UI commands.
        let mut cmds: Vec<Value> = pending_cmds
            .lock()
            .map(|mut v| std::mem::take(&mut *v))
            .unwrap_or_default();
        if let Ok(rx) = stdin_rx.lock() {
            loop {
                match rx.try_recv() {
                    Ok(line) => {
                        if let Ok(v) = serde_json::from_str::<Value>(&line) {
                            cmds.push(v);
                        }
                    }
                    Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
                }
            }
        }

        for v in cmds {
            let cmd = v.get("cmd").and_then(Value::as_str).unwrap_or("");
            match cmd {
                "quit" => {
                    let _ = client.release_input();
                    emit(json!({"ev": "state", "status": "stopped", "detail": "Quit"}));
                    return 0;
                }
                "stop" => {
                    let released = client.release_input();
                    let _ = client.send_wrong();
                    active = false;
                    emit(json!({
                        "ev": "state",
                        "status": "stopped",
                        "detail": if released.is_empty() {
                            "Stopped".to_string()
                        } else {
                            format!("Stopped (released: {})", released.join(", "))
                        }
                    }));
                }
                "wrong" => {
                    let _ = client.send_wrong();
                    active = false;
                    emit(json!({"ev": "state", "status": "idle", "detail": "Marked wrong"}));
                }
                "text" => {
                    let text = v.get("text").and_then(Value::as_str).unwrap_or("").trim();
                    if !text.is_empty() {
                        if client.stopped() {
                            if let Ok((new_client, new_mon)) = connect_shared(
                                &url,
                                owner_token.clone(),
                                mode,
                                private.as_deref(),
                                std::sync::Arc::clone(&stdin_rx),
                                std::sync::Arc::clone(&pending_cmds),
                                origin,
                            ) {
                                client = new_client;
                                _monitor = new_mon;
                            }
                        }
                        active = true;
                        emit(json!({"ev": "state", "status": "thinking", "detail": text}));
                        let _ = client.capture_once();
                        last_capture = Instant::now();
                        if let Err(e) = client.send_text(text) {
                            emit(json!({"ev": "error", "code": "send_text", "message": e}));
                            active = false;
                        }
                    }
                }
                "speech" => {
                    if let Some(b64) = v.get("pcm_b64").and_then(Value::as_str) {
                        if let Some(pcm) = decode_base64(b64) {
                            if client.stopped() {
                                if let Ok((new_client, new_mon)) = connect_shared(
                                    &url,
                                    owner_token.clone(),
                                    mode,
                                    private.as_deref(),
                                    std::sync::Arc::clone(&stdin_rx),
                                    std::sync::Arc::clone(&pending_cmds),
                                    origin,
                                ) {
                                    client = new_client;
                                    _monitor = new_mon;
                                }
                            }
                            active = true;
                            emit(json!({"ev": "state", "status": "thinking", "detail": "Listening..."}));
                            let _ = client.capture_once();
                            last_capture = Instant::now();
                            if let Err(e) = client.send_speech(&pcm) {
                                emit(json!({"ev": "error", "code": "send_speech", "message": e}));
                                active = false;
                            }
                        }
                    }
                }
                "mode" => {
                    let new_mode = v
                        .get("mode")
                        .and_then(Value::as_str)
                        .and_then(Mode::parse)
                        .unwrap_or(mode);
                    let new_priv = v
                        .get("private")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                    let _ = client.release_input();
                    mode = new_mode;
                    private = new_priv;
                    match connect_shared(
                        &url,
                        owner_token.clone(),
                        mode,
                        private.as_deref(),
                        std::sync::Arc::clone(&stdin_rx),
                        std::sync::Arc::clone(&pending_cmds),
                        origin,
                    ) {
                        Ok((new_client, new_mon)) => {
                            client = new_client;
                            _monitor = new_mon;
                            active = false;
                            emit(json!({
                                "ev": "ready",
                                "mode": mode.as_str(),
                                "brain": url,
                                "private": private,
                            }));
                            emit(json!({"ev": "state", "status": "idle", "detail": format!("Mode: {}", mode.as_str())}));
                        }
                        Err(e) => {
                            emit(json!({"ev": "error", "code": "reconnect", "message": e}));
                        }
                    }
                }
                _ => {}
            }
        }

        // 2. Poll evdev double-Esc / takeover (only interrupt while a task is active).
        if let Ok(dec) = client.poll_user() {
            if active {
                match dec {
                    windolive_client_core::safety::Decision::KillAll => {
                        let released = client.release_input();
                        active = false;
                        emit(json!({
                            "ev": "state",
                            "status": "stopped",
                            "detail": format!("Esc×2 stop (released: {})", released.len())
                        }));
                    }
                    windolive_client_core::safety::Decision::Interrupt => {
                        let _ = client.release_input();
                        active = false;
                        emit(json!({"ev": "state", "status": "stopped", "detail": "User takeover"}));
                    }
                    windolive_client_core::safety::Decision::Ignore => {}
                }
            }
        }

        // 3. Stream periodic frames while a task is active.
        if active && last_capture.elapsed() >= Duration::from_millis(900) {
            let _ = client.capture_once();
            last_capture = Instant::now();
        }

        // 4. Pump one brain event.
        match client.pump(Duration::from_millis(60)) {
            Ok(Some(ev)) => match ev {
                BrainEvent::Label(l) => {
                    let lower = l.label.to_lowercase();
                    let status = if matches!(lower.as_str(), "paused" | "listening" | "idle") {
                        active = false;
                        "idle"
                    } else if lower.contains("act") || lower.contains("run") {
                        "acting"
                    } else if lower.contains("think") || lower.contains("plan") {
                        "thinking"
                    } else {
                        "thinking"
                    };
                    emit(json!({
                        "ev": "label",
                        "text": l.label,
                        "detail": l.detail,
                    }));
                    emit(json!({"ev": "state", "status": status, "detail": l.label}));
                }
                BrainEvent::Say(s) => {
                    emit(json!({"ev": "say", "text": s.text}));
                }
                BrainEvent::Commands(c) => {
                    let lines: Vec<String> = c.cmds.iter().map(|w| w.line.clone()).collect();
                    emit(json!({"ev": "commands", "lines": lines}));
                    emit(json!({"ev": "state", "status": "acting", "detail": format!("{} step(s)", lines.len())}));
                }
                BrainEvent::TaskUpdated(t) => {
                    emit(json!({
                        "ev": "task",
                        "status": t.state,
                        "summary": t.title,
                    }));
                }
                BrainEvent::Error(e) => {
                    active = false;
                    emit(json!({"ev": "error", "code": e.code, "message": e.message}));
                    emit(json!({"ev": "state", "status": "error", "detail": e.message}));
                }
                BrainEvent::Stop(_) => {
                    active = false;
                    emit(json!({"ev": "state", "status": "stopped", "detail": "Stopped by brain"}));
                }
                _ => {}
            },
            Ok(None) => {}
            Err(e) => {
                emit(json!({"ev": "error", "code": "pump", "message": e}));
                thread::sleep(Duration::from_millis(200));
            }
        }
    }
}
