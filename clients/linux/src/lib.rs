//! Native Linux client for WINDOLIVE.
//!
//! Combines `windolive-client-core` (protocol, session, safety, privacy) with
//! Fedora/GNOME Wayland backends: `tine` (`screenshot`, `windows`, `focus`,
//! `tine-input.sock` `/dev/uinput`), `computer-use-linux` (AT-SPI2 tree),
//! `/dev/input/event*` double-Esc & takeover monitor, and an interactive
//! NDJSON `--ui-bridge` mode for the GTK4 / Libadwaita Fluid Glass HUD.

pub mod ax;
pub mod brain;
pub mod bridge;
pub mod capture;
pub mod input;
pub mod monitor;
pub mod probe;

use std::time::Instant;

use windolive_client_core::backend::Backends;
use windolive_client_core::consent::Gate;
use windolive_client_core::fakes;
use windolive_client_core::protocol::Mode;
use windolive_client_core::runner::{self, Args, FAKE_TARGET, RunHooks};

use crate::ax::LinuxAccessibility;
use crate::capture::LinuxCapture;
use crate::input::LinuxInput;
use crate::monitor::LinuxUserMonitor;
use crate::probe::LinuxProcessProbe;

pub const CLIENT_NAME: &str = concat!(
    "windolive-linux/",
    env!("CARGO_PKG_VERSION_MAJOR"),
    ".",
    env!("CARGO_PKG_VERSION_MINOR")
);

pub const USAGE: &str = "usage: windolive-linux [--brain URL] [--text TEXT] [--mode dry-run|background|guide|drive] [--private NAME] [--seconds N] [--fake] [--yes] [--ui-bridge]";

fn parse_cli(args: &[String]) -> Result<(Args, bool), String> {
    let mut ui_bridge = false;
    let mut filtered = Vec::new();
    let mut drive_requested = false;
    let mut yes = false;

    let mut it = args.iter();
    while let Some(tok) = it.next() {
        match tok.as_str() {
            "--ui-bridge" => ui_bridge = true,
            "--yes" => {
                yes = true;
                filtered.push(tok.clone());
            }
            "--mode" => {
                filtered.push(tok.clone());
                if let Some(m) = it.next() {
                    if m == "drive" {
                        drive_requested = true;
                        filtered.push("dry-run".into());
                    } else {
                        filtered.push(m.clone());
                    }
                }
            }
            other => filtered.push(other.to_string()),
        }
    }

    let mut parsed = runner::parse_args(&filtered).map_err(|e| {
        if e.contains("usage:") {
            USAGE.to_string()
        } else {
            e
        }
    })?;
    if drive_requested {
        if ui_bridge || yes {
            parsed.mode = Mode::Drive;
            parsed.drive_consent = true;
        } else {
            return Err("drive mode requires --yes in CLI mode or --ui-bridge (with GUI consent)".into());
        }
    }
    Ok((parsed, ui_bridge))
}

pub fn main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (a, ui_bridge) = match parse_cli(&args) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    if ui_bridge {
        return bridge::run_ui_bridge(&a.brain, a.mode, a.private);
    }

    let print = |line: String| println!("{line}");
    let result = if a.fake {
        let backends = fakes::backends(a.private.as_ref().map(|_| FAKE_TARGET)).0;
        runner::run_with_output(CLIENT_NAME, &a, backends, RunHooks::fake(), print)
    } else {
        run_real(&a, print)
    };
    runner::exit_code(result)
}

fn run_real(a: &Args, print: impl FnMut(String)) -> Result<(), String> {
    let ensured = brain::ensure(&a.brain, true)?;
    let _started = ensured.started;
    let a = Args {
        brain: ensured.url,
        ..a.clone()
    };
    let bound = a.private.as_deref().and_then(LinuxProcessProbe::find_by_name);
    let backends = Backends {
        capture: Box::new(LinuxCapture::new(bound)),
        ax: Box::new(LinuxAccessibility),
        input: Box::new(LinuxInput::new()),
        probe: Box::new(LinuxProcessProbe),
    };
    let monitor = LinuxUserMonitor::start(Instant::now());
    let mut hooks = RunHooks::fake();
    hooks.target = bound.unwrap_or(FAKE_TARGET);
    hooks.user_events = monitor.user_monitor();
    hooks.owner_token = ensured.owner_token;
    hooks.consent = Some(Gate::terminal(a.yes));
    runner::run_with_output(CLIENT_NAME, &a, backends, hooks, print)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windolive_client_core::protocol::platform_of;

    #[test]
    fn client_name_reports_linux_platform() {
        assert_eq!(platform_of(CLIENT_NAME), Some("linux"));
    }
}
