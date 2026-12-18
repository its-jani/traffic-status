//! OS process helpers for parent-bound session lifecycles.
//!
//! Keeps Win32 `kernel32` FFI isolated behind small, safe wrappers so the
//! session monitor and CLI can detect owning agent/shell PIDs and verify
//! liveness without extra crate dependencies.

use std::collections::{HashMap, HashSet};

/// Verify whether an OS process ID is currently alive.
pub fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }

    #[cfg(target_os = "windows")]
    {
        win32::is_process_alive_win32(pid)
    }

    #[cfg(not(target_os = "windows"))]
    {
        std::path::Path::new(&format!("/proc/{pid}")).exists()
    }
}

/// Detect the long-lived parent process ID (interactive shell or AI agent)
/// that invoked this CLI command, skipping short-lived subshells and launchers.
pub fn detect_parent_pid() -> Option<u32> {
    let launcher_pid = std::env::var("TRAFFIC_STATUS_LAUNCHER_PID")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|&p| p > 0);

    #[cfg(target_os = "windows")]
    {
        let table = win32::snapshot_processes();
        choose_owning_parent(std::process::id(), launcher_pid, &table)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = launcher_pid;
        None
    }
}

fn is_transient_wrapper(name: &str) -> bool {
    matches!(
        name.trim_end_matches(".exe"),
        "cmd" | "powershell" | "pwsh" | "conhost"
    )
}

fn is_shell_exe(name: &str) -> bool {
    matches!(
        name.trim_end_matches(".exe"),
        "pwsh" | "powershell" | "cmd" | "bash" | "sh" | "zsh" | "fish" | "nu"
    )
}

fn is_agent_exe(name: &str) -> bool {
    matches!(
        name.trim_end_matches(".exe"),
        "claude"
            | "qoder"
            | "codex"
            | "opencode"
            | "gemini"
            | "aider"
            | "goose"
            | "node"
            | "bun"
            | "deno"
            | "python"
            | "python3"
    )
}

/// Pure ancestor-selection heuristic over `(pid -> (parent_pid, lowercase_exe))`.
///
/// 1. Skips `launcher_pid` (and `node`/`cmd` wrappers directly beneath it when
///    invoked via `npx` / `traffic-status.js`).
/// 2. If invoked through a subshell (`bash -c` / `pwsh -c`) spawned by an AI
///    agent or runtime (`claude`, `qoder`, `codex`, `opencode`, `node`, …),
///    binds to that agent rather than the short-lived subshell.
/// 3. Otherwise binds to the interactive shell / direct parent process.
pub fn choose_owning_parent(
    my_pid: u32,
    launcher_pid: Option<u32>,
    table: &HashMap<u32, (u32, String)>,
) -> Option<u32> {
    let mut chain: Vec<(u32, String)> = Vec::new();
    let mut visited = HashSet::new();
    let mut cursor = table.get(&my_pid).map(|(ppid, _)| *ppid)?;

    for _ in 0..16 {
        if cursor == 0 || !visited.insert(cursor) {
            break;
        }
        let Some(&(next_ppid, ref exe)) = table.get(&cursor) else {
            // Even if snapshot missed the grandparent metadata, keep the PID if
            // we have nothing else yet.
            if chain.is_empty() && Some(cursor) != launcher_pid {
                return Some(cursor);
            }
            break;
        };
        chain.push((cursor, exe.to_ascii_lowercase()));
        cursor = next_ppid;
    }

    if chain.is_empty() {
        return None;
    }

    // Drop the Node wrapper + any npx/npm shim wrappers if started via JS CLI.
    let mut start = 0;
    if let Some(lpid) = launcher_pid {
        if let Some(pos) = chain.iter().position(|(pid, _)| *pid == lpid) {
            start = pos + 1;
            while start < chain.len() {
                let exe = chain[start].1.trim_end_matches(".exe");
                if matches!(exe, "node" | "cmd") {
                    start += 1;
                } else {
                    break;
                }
            }
        }
    }

    let slice = &chain[start.min(chain.len())..];
    if slice.is_empty() {
        return Some(chain[0].0);
    }

    // Skip transient Windows shell/conhost wrappers so the session binds to
    // the persistent terminal/IDE host above them.
    let mut skip = 0;
    while skip + 1 < slice.len() && is_transient_wrapper(&slice[skip].1) {
        skip += 1;
    }
    let slice = &slice[skip..];

    // If the immediate ancestor(s) are shells spawned to run a command by an
    // AI agent/runtime within 3 hops, bind to the agent instead of the ephemeral shell.
    if is_shell_exe(&slice[0].1) {
        let mut idx = 0;
        while idx < slice.len() && idx < 3 && is_shell_exe(&slice[idx].1) {
            idx += 1;
        }
        if idx < slice.len() && is_agent_exe(&slice[idx].1) {
            return Some(slice[idx].0);
        }
    }

    Some(slice[0].0)
}

#[cfg(target_os = "windows")]
mod win32 {
    use std::collections::HashMap;
    use std::ffi::c_void;

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    const ERROR_ACCESS_DENIED: u32 = 5;
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const INVALID_HANDLE_VALUE: *mut c_void = (-1isize) as *mut c_void;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(
            dw_desired_access: u32,
            b_inherit_handle: i32,
            dw_process_id: u32,
        ) -> *mut c_void;
        fn GetExitCodeProcess(h_process: *mut c_void, lp_exit_code: *mut u32) -> i32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
        fn GetLastError() -> u32;
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> *mut c_void;
        fn Process32FirstW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(h_snapshot: *mut c_void, lppe: *mut ProcessEntry32W) -> i32;
    }

    struct HandleGuard(*mut c_void);

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: `self.0` is an open Win32 handle owned exclusively by this guard.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    pub fn is_process_alive_win32(pid: u32) -> bool {
        // SAFETY: Passing a plain process ID and access mask to `OpenProcess` is always valid.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            // Access denied means an elevated process exists, whereas invalid
            // parameter / other errors indicate the process is gone.
            // SAFETY: Thread-local Win32 last-error read.
            return unsafe { GetLastError() } == ERROR_ACCESS_DENIED;
        }
        let _guard = HandleGuard(handle);
        let mut exit_code: u32 = 0;
        // SAFETY: `handle` is a valid process handle and `exit_code` is a valid mutable u32.
        let ok = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
        ok != 0 && exit_code == STILL_ACTIVE
    }

    pub fn snapshot_processes() -> HashMap<u32, (u32, String)> {
        let mut table = HashMap::new();
        // SAFETY: `TH32CS_SNAPPROCESS` captures all system processes with no pointer args.
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap.is_null() || snap == INVALID_HANDLE_VALUE {
            return table;
        }
        let _guard = HandleGuard(snap);

        let mut entry = ProcessEntry32W {
            dw_size: std::mem::size_of::<ProcessEntry32W>() as u32,
            cnt_usage: 0,
            th32_process_id: 0,
            th32_default_heap_id: 0,
            th32_module_id: 0,
            cnt_threads: 0,
            th32_parent_process_id: 0,
            pc_pri_class_base: 0,
            dw_flags: 0,
            sz_exe_file: [0; 260],
        };

        // SAFETY: `snap` is a valid snapshot handle and `entry.dw_size` is initialized.
        let mut has_next = unsafe { Process32FirstW(snap, &mut entry) } != 0;
        while has_next {
            let len = entry
                .sz_exe_file
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.sz_exe_file.len());
            let exe = String::from_utf16_lossy(&entry.sz_exe_file[..len]);
            table.insert(entry.th32_process_id, (entry.th32_parent_process_id, exe));
            // SAFETY: Advancing iteration over valid snapshot handle into initialized `entry`.
            has_next = unsafe { Process32NextW(snap, &mut entry) } != 0;
        }

        table
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_process_is_alive_and_zero_is_dead() {
        assert!(is_process_alive(std::process::id()));
        assert!(!is_process_alive(0));
        assert!(!is_process_alive(u32::MAX - 3));
    }

    #[test]
    fn choose_owning_parent_skips_shell_wrappers_to_terminal_host() {
        let mut table = HashMap::new();
        table.insert(100, (1, "WindowsTerminal.exe".into()));
        table.insert(150, (100, "conhost.exe".into()));
        table.insert(200, (150, "pwsh.exe".into()));
        table.insert(250, (200, "cmd.exe".into()));
        table.insert(275, (250, "powershell.exe".into()));
        table.insert(300, (275, "traffic-status.exe".into()));

        assert_eq!(choose_owning_parent(300, None, &table), Some(100));
    }

    #[test]
    fn choose_owning_parent_binds_to_agent_above_shell_wrapper() {
        let mut table = HashMap::new();
        table.insert(100, (1, "Code.exe".into()));
        table.insert(150, (100, "pwsh.exe".into()));
        table.insert(200, (150, "opencode.exe".into()));
        table.insert(250, (200, "pwsh.exe".into()));
        table.insert(300, (250, "traffic-status.exe".into()));

        assert_eq!(choose_owning_parent(300, None, &table), Some(200));
    }

    #[test]
    fn choose_owning_parent_skips_ephemeral_agent_subshell() {
        let mut table = HashMap::new();
        table.insert(100, (1, "WindowsTerminal.exe".into()));
        table.insert(200, (100, "pwsh.exe".into()));
        table.insert(300, (200, "claude.exe".into()));
        table.insert(400, (300, "bash.exe".into()));
        table.insert(500, (400, "traffic-status.exe".into()));

        assert_eq!(choose_owning_parent(500, None, &table), Some(300));
    }

    #[test]
    fn choose_owning_parent_skips_npx_launcher_wrappers() {
        let mut table = HashMap::new();
        table.insert(100, (1, "WindowsTerminal.exe".into()));
        table.insert(200, (100, "pwsh.exe".into()));
        table.insert(300, (200, "cmd.exe".into()));
        table.insert(350, (300, "node.exe".into()));
        table.insert(400, (350, "node.exe".into()));
        table.insert(500, (400, "traffic-status.exe".into()));

        assert_eq!(choose_owning_parent(500, Some(400), &table), Some(100));
    }
}
