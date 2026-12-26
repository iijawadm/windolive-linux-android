//! Linux `/proc` process probe with PID-reuse-safe `starttime` binding.

use std::fs;
use std::path::Path;

use windolive_client_core::privacy::{ProcessProbe, TargetBinding};

pub struct LinuxProcessProbe;

impl LinuxProcessProbe {
    /// Parse field 22 (`starttime` ticks since boot) from `/proc/<pid>/stat`,
    /// safely handling process names containing spaces or parentheses.
    pub fn parse_stat_starttime(stat: &str) -> Option<u64> {
        let close = stat.rfind(')')?;
        let rest = stat.get(close + 1..)?;
        let fields: Vec<&str> = rest.split_whitespace().collect();
        // After ')': index 0 is state (field 3), index 19 is starttime (field 22).
        fields.get(19)?.parse::<u64>().ok()
    }

    pub fn comm(pid: u32) -> Option<String> {
        fs::read_to_string(format!("/proc/{pid}/comm"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub fn cmdline(pid: u32) -> Option<String> {
        let bytes = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        let s = String::from_utf8_lossy(&bytes).replace('\0', " ");
        let trimmed = s.trim().to_string();
        (!trimmed.is_empty()).then_some(trimmed)
    }

    /// Resolve a user-facing app name (e.g. "vivaldi", "files") to a running process binding.
    pub fn find_by_name(name: &str) -> Option<TargetBinding> {
        let needle = name.trim().to_lowercase();
        if needle.is_empty() {
            return None;
        }
        let probe = LinuxProcessProbe;
        let entries = fs::read_dir(Path::new("/proc")).ok()?;
        let mut best: Option<TargetBinding> = None;
        for entry in entries.flatten() {
            let fname = entry.file_name();
            let Some(pid) = fname.to_str().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            let comm = Self::comm(pid).unwrap_or_default().to_lowercase();
            let cmd = Self::cmdline(pid).unwrap_or_default().to_lowercase();
            let exact = comm == needle;
            let partial = comm.contains(&needle) || cmd.contains(&needle);
            if exact || partial {
                if let Some(start_time) = probe.start_time(pid) {
                    let binding = TargetBinding { pid, start_time };
                    if exact {
                        return Some(binding);
                    }
                    if best.is_none() {
                        best = Some(binding);
                    }
                }
            }
        }
        best
    }
}

impl ProcessProbe for LinuxProcessProbe {
    fn start_time(&self, pid: u32) -> Option<u64> {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        Self::parse_stat_starttime(&stat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stat_with_parens_and_spaces() {
        let sample = "1234 (my (weird) proc) S 1 1234 1234 0 -1 4194304 100 0 0 0 10 20 0 0 20 0 1 0 987654 1000 50";
        assert_eq!(LinuxProcessProbe::parse_stat_starttime(sample), Some(987654));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_self_starttime() {
        let probe = LinuxProcessProbe;
        let pid = std::process::id();
        assert!(probe.start_time(pid).is_some_and(|t| t > 0));
    }
}
