//! One way to stop, whatever asks for it. Esc twice, the app's Quit and
//! Ctrl+C in the terminal all end a running task the same way: the session
//! sees Esc twice (`hooks::stop_asked`), lets go of what the agent holds and
//! tells the brain, and only then does the process end.

/// What the console's Ctrl+C, Ctrl+Break or close does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Console {
    /// The first Ctrl+C or Ctrl+Break: stop the task as Esc twice does; the
    /// run ends on its own and prints "stopped".
    StopTask,
    /// Asked again while the stop is under way: end now (the default).
    EndNow,
    /// The console window is closing or Windows is logging off: Windows ends
    /// the process a few seconds after this returns, so stop the task and
    /// wait (up to [`CLOSE_WAIT_MS`]) for it to let go first.
    StopAndWait,
}

/// Windows' console control events (wincon.h).
pub const CTRL_C: u32 = 0;
pub const CTRL_BREAK: u32 = 1;

/// How long a console close or the app's Quit waits for the task to stop.
/// Windows gives a closing console 5 s.
pub const CLOSE_WAIT_MS: u64 = 3000;

pub fn on_console(event: u32, already_stopping: bool) -> Console {
    match event {
        CTRL_C | CTRL_BREAK if already_stopping => Console::EndNow,
        CTRL_C | CTRL_BREAK => Console::StopTask,
        _ => Console::StopAndWait,
    }
}

/// What the app's Quit does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quit {
    /// Nothing runs: quit now.
    Now,
    /// A task or a Live conversation runs: stop it as Esc twice does, quit
    /// when it has ended, or after [`CLOSE_WAIT_MS`] at the latest.
    AfterStop,
}

pub fn on_quit(task_running: bool) -> Quit {
    if task_running { Quit::AfterStop } else { Quit::Now }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_c_stops_the_task_first_and_ends_the_process_on_the_second_press() {
        assert_eq!(on_console(CTRL_C, false), Console::StopTask);
        assert_eq!(on_console(CTRL_BREAK, false), Console::StopTask);
        assert_eq!(on_console(CTRL_C, true), Console::EndNow);
        assert_eq!(on_console(CTRL_BREAK, true), Console::EndNow);
    }

    #[test]
    fn a_closing_console_stops_the_task_and_waits_for_it() {
        // CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT.
        for event in [2, 5, 6] {
            assert_eq!(on_console(event, false), Console::StopAndWait);
            assert_eq!(on_console(event, true), Console::StopAndWait);
        }
        const { assert!(CLOSE_WAIT_MS < 5000, "inside the 5 s Windows gives a closing console") };
    }

    #[test]
    fn quit_during_a_task_stops_it_first() {
        assert_eq!(on_quit(false), Quit::Now);
        assert_eq!(on_quit(true), Quit::AfterStop);
    }
}
