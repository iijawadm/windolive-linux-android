//! Auto-launcher for the local WINDOLIVE Python brain on Linux.

use std::io::{BufRead, BufReader};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windolive_client_core::owner;

pub const START_WAIT: Duration = Duration::from_secs(30);
const KEEP_LINES: usize = 120;

pub fn find_python() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("WINDOLIVE_PYTHON") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        // Repo build: <repo>/clients/target/release/windolive-linux -> <repo>/.venv/bin/python
        let mut cur: Option<&Path> = exe.parent();
        for _ in 0..5 {
            if let Some(dir) = cur {
                let candidate = dir.join(".venv").join("bin").join("python");
                if candidate.is_file() {
                    return Some(candidate);
                }
                cur = dir.parent();
            }
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let fallback = PathBuf::from(home).join("windolive-linux/.venv/bin/python");
    if fallback.is_file() {
        return Some(fallback);
    }
    None
}

pub fn listening(addr: SocketAddr) -> bool {
    TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok()
}

pub struct StartedBrain {
    child: Child,
    _output: Arc<Mutex<Vec<String>>>,
    _readers: Vec<JoinHandle<()>>,
}

impl StartedBrain {
    pub fn start(mut cmd: Command, addr: SocketAddr, wait: Duration) -> Result<Self, String> {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                format!(
                    "cannot start Windolive brain ({}): {e}",
                    cmd.get_program().to_string_lossy()
                )
            })?;

        let output = Arc::new(Mutex::new(Vec::new()));
        let mut readers = Vec::new();
        for pipe in [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
            child
                .stderr
                .take()
                .map(|s| Box::new(s) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            let buf_out = Arc::clone(&output);
            readers.push(std::thread::spawn(move || {
                for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                    if let Ok(mut v) = buf_out.lock() {
                        if v.len() >= KEEP_LINES {
                            v.remove(0);
                        }
                        v.push(line);
                    }
                }
            }));
        }

        let deadline = Instant::now() + wait;
        while Instant::now() < deadline {
            if listening(addr) {
                return Ok(Self {
                    child,
                    _output: output,
                    _readers: readers,
                });
            }
            if let Ok(Some(status)) = child.try_wait() {
                let tail = output.lock().ok().map(|v| v.join("\n")).unwrap_or_default();
                return Err(format!("Windolive brain exited early ({status}):\n{tail}"));
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        let tail = output.lock().ok().map(|v| v.join("\n")).unwrap_or_default();
        let _ = child.kill();
        let _ = child.wait();
        Err(format!(
            "Windolive brain did not listen on {addr} within {}s:\n{tail}",
            wait.as_secs()
        ))
    }
}

impl Drop for StartedBrain {
    fn drop(&mut self) {
        // Closing stdin lets WINDOLIVE_EXIT_WITH_APP=1 shut the brain down cleanly.
        drop(self.child.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct EnsuredBrain {
    pub url: String,
    pub owner_token: Option<String>,
    pub started: Option<StartedBrain>,
}

pub fn ensure(url: &str, allow_autostart: bool) -> Result<EnsuredBrain, String> {
    let addr = windolive_client_core::transport::loopback_addr(url)?;
    if listening(addr) {
        return Ok(EnsuredBrain {
            url: url.to_string(),
            owner_token: owner::from_env(url),
            started: None,
        });
    }
    if !allow_autostart {
        return Err(format!("no Windolive brain listening at {url}"));
    }
    let python = find_python().ok_or("could not locate Windolive brain Python (.venv/bin/python)")?;
    let token = owner::random_hex()?;
    let mut cmd = Command::new(&python);
    cmd.args(["-B", "-m", "windolive.cli", "serve", "--host"])
        .arg(addr.ip().to_string())
        .arg("--port")
        .arg(addr.port().to_string())
        .env("WINDOLIVE_EXIT_WITH_APP", "1")
        .env(owner::TOKEN_ENV, &token);
    let started = StartedBrain::start(cmd, addr, START_WAIT)?;
    Ok(EnsuredBrain {
        url: url.to_string(),
        owner_token: Some(token),
        started: Some(started),
    })
}
