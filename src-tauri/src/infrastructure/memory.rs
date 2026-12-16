use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    App,
    View,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Graphics,
    Ai,
    Build,
    Other,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Share {
    pub part: Part,
    pub bytes: u64,
    pub count: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Usage {
    pub total: u64,
    pub parts: Vec<Share>,
}

#[derive(Clone, Debug)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub path: String,
    pub bytes: u64,
}

const AI: [&str; 7] = [
    "claude", "codex", "gemini", "copilot", "opencode", "ollama", "node",
];
const BUILD: [&str; 6] = [
    "tectonic", "ffmpeg", "chrome", "chromium", "python", "msedge",
];
const PATH_DEPTH: usize = 4;

fn part_of(path: &str) -> Part {
    let lower = path.to_lowercase();
    let mut names: Vec<&str> = lower.rsplit(['/', '\\']).take(PATH_DEPTH).collect();
    if names
        .first()
        .is_some_and(|n| n.starts_with("msedgewebview2"))
    {
        return Part::View;
    }
    let exe = names.remove(0);
    let named = |n: &str, list: &[&str]| list.iter().any(|x| n.starts_with(x));
    if named(exe, &BUILD) || exe.contains("chrome") {
        return Part::Build;
    }
    if named(exe, &AI) || names.iter().any(|n| named(n, &AI)) {
        return Part::Ai;
    }
    Part::Other
}

pub fn summarize(app: u32, webview: &[(u32, Part)], all: &[Process]) -> Usage {
    let by_pid: HashMap<u32, &Process> = all.iter().map(|p| (p.pid, p)).collect();
    let mut sums: BTreeMap<Part, (u64, usize)> = BTreeMap::new();
    for p in all {
        let fixed = webview.iter().find(|(pid, _)| *pid == p.pid);
        let part = if p.pid == app {
            Some(Part::App)
        } else if let Some((_, part)) = fixed {
            Some(*part)
        } else {
            let mut top = p;
            let mut hops = 0;
            loop {
                if top.parent == app {
                    break Some(part_of(&top.path));
                }
                hops += 1;
                match by_pid.get(&top.parent) {
                    Some(next) if hops < 32 && next.pid != top.pid => top = next,
                    _ => break None,
                }
            }
        };
        if let Some(part) = part {
            let e = sums.entry(part).or_default();
            e.0 += p.bytes;
            e.1 += 1;
        }
    }
    Usage {
        total: sums.values().map(|v| v.0).sum(),
        parts: sums
            .into_iter()
            .map(|(part, (bytes, count))| Share { part, bytes, count })
            .collect(),
    }
}

pub fn usage(app: &tauri::AppHandle) -> Option<Usage> {
    let me = std::process::id();
    let webview = sys::webview(app);
    let all = sys::processes(me, &webview);
    (!all.is_empty()).then(|| summarize(me, &webview, &all))
}

pub fn collect(app: &tauri::AppHandle) {
    sys::collect(app);
}

#[cfg(target_os = "macos")]
mod sys {
    use std::ffi::c_void;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use objc2::runtime::AnyObject;
    use objc2::{msg_send, sel};
    use tauri::Manager;

    use super::{Part, Process};

    const MAX_PIDS: usize = 1024;
    const WAIT: Duration = Duration::from_secs(2);

    unsafe fn pid_from(obj: *mut AnyObject, name: objc2::runtime::Sel) -> Option<u32> {
        if obj.is_null() {
            return None;
        }
        let known: bool = msg_send![obj, respondsToSelector: name];
        if !known {
            return None;
        }
        let pid: i32 = if name == sel!(_webProcessIdentifier) {
            msg_send![obj, _webProcessIdentifier]
        } else if name == sel!(_gpuProcessIdentifier) {
            msg_send![obj, _gpuProcessIdentifier]
        } else {
            msg_send![obj, _networkProcessIdentifier]
        };
        u32::try_from(pid).ok().filter(|p| *p > 0)
    }

    pub fn webview(app: &tauri::AppHandle) -> Vec<(u32, Part)> {
        let Some(window) = app.get_webview_window("main") else {
            return vec![];
        };
        let (tx, rx) = channel();
        let sent = window.with_webview(move |w| {
            let view = w.inner().cast::<AnyObject>();
            let pids = unsafe {
                let config: *mut AnyObject = msg_send![view, configuration];
                let store: *mut AnyObject = if config.is_null() {
                    std::ptr::null_mut()
                } else {
                    msg_send![config, websiteDataStore]
                };
                [
                    (pid_from(view, sel!(_webProcessIdentifier)), Part::View),
                    (pid_from(view, sel!(_gpuProcessIdentifier)), Part::Graphics),
                    (pid_from(store, sel!(_networkProcessIdentifier)), Part::View),
                ]
            };
            let _ = tx.send(
                pids.into_iter()
                    .filter_map(|(pid, part)| pid.map(|p| (p, part)))
                    .collect::<Vec<_>>(),
            );
        });
        if sent.is_err() {
            return vec![];
        }
        rx.recv_timeout(WAIT).unwrap_or_default()
    }

    pub fn collect(app: &tauri::AppHandle) {
        let Some(window) = app.get_webview_window("main") else {
            return;
        };
        let _ = window.with_webview(|w| unsafe {
            let view = w.inner().cast::<AnyObject>();
            let config: *mut AnyObject = msg_send![view, configuration];
            if config.is_null() {
                return;
            }
            let pool: *mut AnyObject = msg_send![config, processPool];
            if pool.is_null() {
                return;
            }
            let known: bool = msg_send![
                pool,
                respondsToSelector: sel!(_garbageCollectJavaScriptObjectsForTesting)
            ];
            if known {
                let _: () = msg_send![pool, _garbageCollectJavaScriptObjectsForTesting];
            }
        });
    }

    fn footprint(pid: u32) -> Option<u64> {
        let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            libc::proc_pid_rusage(
                pid as i32,
                libc::RUSAGE_INFO_V2,
                (&mut info as *mut libc::rusage_info_v2).cast(),
            )
        };
        (ok == 0).then_some(info.ri_phys_footprint)
    }

    fn path(pid: u32) -> String {
        let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        let n = unsafe {
            libc::proc_pidpath(
                pid as i32,
                buf.as_mut_ptr().cast::<c_void>(),
                buf.len() as u32,
            )
        };
        String::from_utf8_lossy(&buf[..n.max(0) as usize]).into_owned()
    }

    fn children(pid: u32) -> Vec<u32> {
        let mut buf = [0i32; MAX_PIDS];
        let n = unsafe {
            libc::proc_listchildpids(
                pid as i32,
                buf.as_mut_ptr().cast::<c_void>(),
                std::mem::size_of_val(&buf) as i32,
            )
        };
        buf.iter()
            .take(n.max(0) as usize)
            .filter_map(|p| u32::try_from(*p).ok())
            .filter(|p| *p > 0)
            .collect()
    }

    pub fn processes(me: u32, webview: &[(u32, Part)]) -> Vec<Process> {
        let mut out: Vec<Process> = vec![];
        let mut queue = vec![(me, 0)];
        queue.extend(webview.iter().map(|(pid, _)| (*pid, 0)));
        while let Some((pid, parent)) = queue.pop() {
            if out.iter().any(|p| p.pid == pid) {
                continue;
            }
            let Some(bytes) = footprint(pid) else {
                continue;
            };
            out.push(Process {
                pid,
                parent,
                path: path(pid),
                bytes,
            });
            queue.extend(children(pid).into_iter().map(|c| (c, pid)));
        }
        out
    }
}

#[cfg(windows)]
mod sys {
    use std::collections::HashSet;

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    use super::{Part, Process};

    pub fn webview(_: &tauri::AppHandle) -> Vec<(u32, Part)> {
        vec![]
    }

    pub fn collect(_: &tauri::AppHandle) {}

    fn private_bytes(pid: u32) -> Option<u64> {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut info: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            info.cb = size;
            let ok = K32GetProcessMemoryInfo(
                handle,
                (&mut info as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                size,
            );
            CloseHandle(handle);
            (ok != 0).then_some(info.PrivateUsage as u64)
        }
    }

    fn snapshot() -> Vec<(u32, u32, String)> {
        let mut out = vec![];
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return out;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut more = Process32FirstW(snap, &mut entry) != 0;
            while more {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|c| *c == 0)
                    .unwrap_or(entry.szExeFile.len());
                out.push((
                    entry.th32ProcessID,
                    entry.th32ParentProcessID,
                    String::from_utf16_lossy(&entry.szExeFile[..len]),
                ));
                more = Process32NextW(snap, &mut entry) != 0;
            }
            CloseHandle(snap);
        }
        out
    }

    pub fn processes(me: u32, _: &[(u32, Part)]) -> Vec<Process> {
        let all = snapshot();
        let mut family = HashSet::from([me]);
        loop {
            let before = family.len();
            for (pid, parent, _) in &all {
                if *pid != 0 && family.contains(parent) {
                    family.insert(*pid);
                }
            }
            if family.len() == before {
                break;
            }
        }
        all.into_iter()
            .filter(|(pid, _, _)| family.contains(pid))
            .filter_map(|(pid, parent, path)| {
                private_bytes(pid).map(|bytes| Process {
                    pid,
                    parent,
                    path,
                    bytes,
                })
            })
            .collect()
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod sys {
    use super::{Part, Process};

    pub fn webview(_: &tauri::AppHandle) -> Vec<(u32, Part)> {
        vec![]
    }

    pub fn collect(_: &tauri::AppHandle) {}

    pub fn processes(_: u32, _: &[(u32, Part)]) -> Vec<Process> {
        vec![]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, parent: u32, path: &str, bytes: u64) -> Process {
        Process {
            pid,
            parent,
            path: path.into(),
            bytes,
        }
    }

    fn bytes(u: &Usage, part: Part) -> u64 {
        u.parts
            .iter()
            .find(|s| s.part == part)
            .map_or(0, |s| s.bytes)
    }

    #[test]
    fn names_the_part_from_the_program() {
        let cases = [
            ("/opt/homebrew/bin/tectonic", Part::Build),
            (
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
                Part::Build,
            ),
            ("chrome-headless-shell.exe", Part::Build),
            ("/Users/a/.local/share/claude/versions/2.1.9", Part::Ai),
            ("node.exe", Part::Ai),
            ("msedgewebview2.exe", Part::View),
            ("/usr/bin/git", Part::Other),
        ];
        for (path, want) in cases {
            assert_eq!(part_of(path), want, "{path}");
        }
    }

    #[test]
    fn counts_grandchildren_with_the_program_that_started_them() {
        let all = [
            process(1, 0, "officellm", 10),
            process(2, 0, "WebContent", 100),
            process(3, 0, "GPU", 20),
            process(4, 1, "/x/claude/versions/2.1.9", 30),
            process(5, 4, "/bin/zsh", 5),
            process(6, 99, "/opt/homebrew/bin/tectonic", 1000),
        ];
        let u = summarize(1, &[(2, Part::View), (3, Part::Graphics)], &all);
        assert_eq!(bytes(&u, Part::App), 10);
        assert_eq!(bytes(&u, Part::View), 100);
        assert_eq!(bytes(&u, Part::Graphics), 20);
        assert_eq!(bytes(&u, Part::Ai), 35);
        assert_eq!(bytes(&u, Part::Build), 0);
        assert_eq!(u.total, 165);
    }

    #[test]
    fn survives_a_parent_loop() {
        let all = [process(1, 0, "officellm", 10), process(7, 7, "x", 3)];
        assert_eq!(summarize(1, &[], &all).total, 10);
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn measures_this_process() {
        let me = std::process::id();
        let all = sys::processes(me, &[]);
        assert!(all.iter().any(|p| p.pid == me && p.bytes > 0));
    }
}
