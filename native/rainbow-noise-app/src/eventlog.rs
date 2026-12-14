//! A small record of what happened, so that a night's playback can be checked
//! in the morning. Written from the interface thread only.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

/// Past this size the log is moved aside and started again.
const LIMIT: u64 = 1 << 20;

static PATH: OnceLock<PathBuf> = OnceLock::new();

/// `%APPDATA%\Rainbow Noise\events.log`.
pub fn default_path() -> Option<PathBuf> {
    Some(crate::settings::default_path()?.with_file_name("events.log"))
}

/// Sets where `write` goes. Until then, nothing is written.
pub fn open(path: PathBuf) {
    rotate(&path, LIMIT);
    let _ = PATH.set(path);
}

/// Adds a timestamped line. A failure to log is not worth stopping for.
pub fn write(message: &str) {
    if let Some(path) = PATH.get() {
        let _ = append(path, message);
    }
}

fn rotate(path: &Path, limit: u64) {
    if fs::metadata(path).is_ok_and(|m| m.len() > limit) {
        let _ = fs::rename(path, path.with_extension("old.log"));
    }
}

fn append(path: &Path, message: &str) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let mut now = SYSTEMTIME::default();
    // SAFETY: fills the structure passed to it.
    unsafe { GetLocalTime(&mut now) };
    writeln!(
        file,
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {message}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    )
}

/// Processor time used so far and memory in use, for the log.
pub fn usage() -> String {
    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    let mut memory = PROCESS_MEMORY_COUNTERS::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: the pseudo-handle is always valid, and each pointer is to a
    // structure of the size given.
    unsafe {
        let process = GetCurrentProcess();
        GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
        K32GetProcessMemoryInfo(process, &mut memory, size);
    }
    // File times count in 100 ns.
    let seconds = (ticks(kernel) + ticks(user)) / 10_000_000;
    format!(
        "processor time {seconds} s, memory {} MB",
        memory.WorkingSetSize >> 20
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_stamped_and_appended_and_a_large_log_moves_aside() {
        let folder = std::env::temp_dir().join(format!("rainbow-noise-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let path = folder.join("events.log");

        append(&path, "started").unwrap();
        append(&path, "quit").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with(" started") && lines[1].ends_with(" quit"));
        assert_eq!(lines[0].len(), "2026-01-01 00:00:00 started".len());

        rotate(&path, 1000);
        assert!(path.exists());
        rotate(&path, 10);
        assert!(!path.exists() && folder.join("events.old.log").exists());
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn usage_reports_some_memory() {
        assert!(!usage().ends_with(" 0 MB"), "{}", usage());
    }
}
