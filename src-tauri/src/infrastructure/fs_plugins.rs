use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use crate::domain::plugin::{
    per_machine, valid_id, PluginManifest, PluginSource, RunOutcome, BIN_DIR, PLATFORMS_DIR,
    PLUGIN_FILE, SOURCE_FILE,
};
use crate::error::{AppError, AppResult};
use crate::infrastructure::fs_skills::unpack_with;
use crate::infrastructure::system;
use crate::ports::{ExecSpec, PluginRunner, PluginStore};
use crate::shared::new_id;

const SKIP: [&str; 4] = [".git", "node_modules", ".DS_Store", "__pycache__"];
const OUTPUT_LIMIT: usize = 256 * 1024;
const MAX_UNPACKED: u64 = 6 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 100_000;

fn unpack(archive: &[u8], dest: &Path) -> AppResult<()> {
    unpack_with(archive, dest, MAX_UNPACKED, MAX_ENTRIES)
}

pub struct FsPluginStore;

fn bad_name() -> AppError {
    AppError::msg(tr!("Tên plugin không hợp lệ.", "Invalid plugin name."))
}

fn parse(dir: &Path) -> Option<PluginManifest> {
    serde_json::from_slice(&fs::read(dir.join(PLUGIN_FILE)).ok()?).ok()
}

fn package_root(tmp: &Path) -> AppResult<PathBuf> {
    if tmp.join(PLUGIN_FILE).is_file() {
        return Ok(tmp.to_path_buf());
    }
    let dirs: Vec<PathBuf> = fs::read_dir(tmp)?
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    match dirs.as_slice() {
        [only] if only.join(PLUGIN_FILE).is_file() => Ok(only.clone()),
        _ => Err(AppError::msg(tr!(
            "Gói không có tệp plugin.json.",
            "The package has no plugin.json."
        ))),
    }
}

fn manifest_of(dir: &Path) -> AppResult<PluginManifest> {
    let bytes = fs::read(dir.join(PLUGIN_FILE))?;
    serde_json::from_slice(&bytes).map_err(|e| {
        AppError::msg(tr!(
            "plugin.json không đọc được: {}",
            "plugin.json could not be read: {}",
            e
        ))
    })
}

fn copy_tree(from: &Path, to: &Path) -> AppResult<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)?.flatten() {
        let name = e.file_name();
        if SKIP.contains(&name.to_string_lossy().as_ref()) {
            continue;
        }
        let ft = e.file_type()?;
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            copy_tree(&e.path(), &to.join(&name))?;
        } else {
            fs::copy(e.path(), to.join(&name))?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn mark_runnable(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    for sub in [BIN_DIR, "scripts"] {
        for f in walk(&dir.join(sub)) {
            if let Ok(meta) = fs::metadata(&f) {
                let mut perm = meta.permissions();
                perm.set_mode(perm.mode() | 0o755);
                let _ = fs::set_permissions(&f, perm);
            }
        }
    }
}

#[cfg(not(unix))]
fn mark_runnable(_: &Path) {}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        if SKIP.contains(&e.file_name().to_string_lossy().as_ref()) {
            continue;
        }
        match e.file_type() {
            Ok(t) if t.is_dir() => out.extend(walk(&e.path())),
            Ok(t) if t.is_file() => out.push(e.path()),
            _ => {}
        }
    }
    out
}

fn for_machine(pkg: &Path, platform: &str) -> AppResult<()> {
    let all = pkg.join(PLATFORMS_DIR);
    if !all.is_dir() {
        return Ok(());
    }
    let mine = all.join(platform);
    if mine.is_dir() {
        copy_tree(&mine, pkg)?;
    }
    fs::remove_dir_all(&all)?;
    Ok(())
}

fn place(root: &Path, name: &str, ready: &Path) -> AppResult<()> {
    let target = root.join(name);
    if target.exists() {
        fs::remove_dir_all(&target)?;
    }
    fs::rename(ready, &target)?;
    Ok(())
}

fn staging(root: &Path) -> PathBuf {
    root.join(format!(".incoming.{}", new_id()))
}

impl PluginStore for FsPluginStore {
    fn folders(&self, root: &Path) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = fs::read_dir(root)
            .map(|rd| {
                rd.flatten()
                    .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                    .filter(|e| e.path().join(PLUGIN_FILE).is_file())
                    .map(|e| e.path())
                    .collect()
            })
            .unwrap_or_default();
        out.sort();
        out
    }

    fn read(&self, dir: &Path) -> Option<(PluginManifest, Option<PluginSource>)> {
        let m = parse(dir)?;
        let source = fs::read(dir.join(SOURCE_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        Some((m, source))
    }

    fn install_archive(
        &self,
        root: &Path,
        name: &str,
        archive: &[u8],
        source: &PluginSource,
    ) -> AppResult<()> {
        if !valid_id(name) {
            return Err(bad_name());
        }
        fs::create_dir_all(root)?;
        let tmp = staging(root);
        let result = (|| {
            fs::create_dir_all(&tmp)?;
            unpack(archive, &tmp)?;
            let pkg = package_root(&tmp)?;
            let m = manifest_of(&pkg)?;
            if m.name != name {
                return Err(AppError::msg(tr!(
                    "Gói ghi tên plugin là \"{}\", không phải \"{}\".",
                    "The package names the plugin \"{}\", not \"{}\".",
                    m.name,
                    name
                )));
            }
            for_machine(&pkg, &source.platform)?;
            mark_runnable(&pkg);
            fs::write(pkg.join(SOURCE_FILE), serde_json::to_vec_pretty(source)?)?;
            place(root, name, &pkg)
        })();
        let _ = fs::remove_dir_all(&tmp);
        result
    }

    fn install_folder(&self, root: &Path, from: &Path, platform: &str) -> AppResult<String> {
        fs::create_dir_all(root)?;
        let tmp = staging(root);
        let result = (|| {
            if from.is_file() {
                fs::create_dir_all(&tmp)?;
                unpack(&fs::read(from)?, &tmp)?;
            } else {
                copy_tree(from, &tmp)?;
            }
            let pkg = package_root(&tmp)?;
            let m = manifest_of(&pkg)?;
            if !valid_id(&m.name) {
                return Err(bad_name());
            }
            let _ = fs::remove_file(pkg.join(SOURCE_FILE));
            for_machine(&pkg, platform)?;
            mark_runnable(&pkg);
            place(root, &m.name, &pkg)?;
            Ok(m.name)
        })();
        let _ = fs::remove_dir_all(&tmp);
        result
    }

    fn remove(&self, root: &Path, name: &str) -> AppResult<()> {
        if !valid_id(name) {
            return Err(bad_name());
        }
        let target = root.join(name);
        if target.join(PLUGIN_FILE).is_file() {
            fs::remove_dir_all(target)?;
        }
        Ok(())
    }

    fn install_bin(&self, dir: &Path, archive: &[u8]) -> AppResult<()> {
        let parent = dir.parent().unwrap_or(dir);
        let tmp = staging(parent);
        let result = (|| {
            fs::create_dir_all(&tmp)?;
            unpack(archive, &tmp)?;
            let pkg = package_root(&tmp)?;
            let fresh = pkg.join(BIN_DIR);
            let target = dir.join(BIN_DIR);
            if target.exists() {
                fs::remove_dir_all(&target)?;
            }
            if fresh.is_dir() {
                fs::rename(&fresh, &target)?;
            }
            mark_runnable(dir);
            Ok(())
        })();
        let _ = fs::remove_dir_all(&tmp);
        result
    }

    fn fingerprint(&self, dir: &Path) -> String {
        let mut files: Vec<(String, PathBuf)> = walk(dir)
            .into_iter()
            .filter_map(|p| {
                let rel = p
                    .strip_prefix(dir)
                    .ok()?
                    .to_string_lossy()
                    .replace('\\', "/");
                let top = rel.split('/').next().unwrap_or_default();
                (!per_machine(top) && rel != SOURCE_FILE).then_some((rel, p))
            })
            .collect();
        files.sort();
        let mut h = Sha256::new();
        for (rel, p) in files {
            h.update(rel.as_bytes());
            h.update([0]);
            h.update(fs::read(&p).unwrap_or_default());
            h.update([0]);
        }
        h.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }
}

pub struct ProcessRunner;

fn drain(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        while let Ok(n) = r.read(&mut chunk) {
            if n == 0 {
                break;
            }
            if buf.len() < OUTPUT_LIMIT {
                buf.extend_from_slice(&chunk[..n.min(OUTPUT_LIMIT - buf.len())]);
            }
        }
        String::from_utf8_lossy(&buf).to_string()
    })
}

impl PluginRunner for ProcessRunner {
    fn exec(&self, spec: ExecSpec) -> AppResult<RunOutcome> {
        let started = Instant::now();
        let mut cmd = system::command(&spec.program);
        cmd.args(&spec.args)
            .current_dir(&spec.cwd)
            .envs(spec.env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| {
            AppError::msg(tr!(
                "Không chạy được {}: {}",
                "Could not start {}: {}",
                spec.program.to_string_lossy(),
                e
            ))
        })?;
        let out = child.stdout.take().map(drain);
        let err = child.stderr.take().map(drain);
        let mut timed_out = false;
        let status = loop {
            if let Some(s) = child.try_wait()? {
                break Some(s);
            }
            if started.elapsed() >= spec.timeout {
                timed_out = true;
                let _ = child.kill();
                break child.wait().ok();
            }
            std::thread::sleep(Duration::from_millis(40));
        };
        Ok(RunOutcome::Exec {
            code: status.and_then(|s| s.code()),
            stdout: out.and_then(|h| h.join().ok()).unwrap_or_default(),
            stderr: err.and_then(|h| h.join().ok()).unwrap_or_default(),
            timed_out,
            millis: started.elapsed().as_millis() as u64,
        })
    }

    fn which(&self, program: &str) -> Option<PathBuf> {
        let p = Path::new(program);
        if p.components().count() > 1 || p.is_absolute() {
            return p.is_file().then(|| p.to_path_buf());
        }
        system::which(program)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::fs_skills::zip_of;

    fn root() -> PathBuf {
        std::env::temp_dir().join(format!("officellm-plugins-{}", new_id()))
    }

    const MANIFEST: &[u8] = br#"{"name":"demo","title":"Demo","version":"1.0.0","api":1}"#;

    #[test]
    fn installs_from_an_archive_and_records_the_source() {
        let r = root();
        let zip = zip_of(&[
            ("plugin.json", MANIFEST),
            ("bin/tool", b"#!/bin/sh\necho hi\n"),
        ]);
        let src = PluginSource {
            id: "demo".into(),
            version: "1.0.0".into(),
            ..Default::default()
        };
        FsPluginStore
            .install_archive(&r, "demo", &zip, &src)
            .unwrap();
        let dir = r.join("demo");
        let (m, s) = FsPluginStore.read(&dir).unwrap();
        assert_eq!(m.title, "Demo");
        assert_eq!(s.unwrap().version, "1.0.0");
        assert_eq!(FsPluginStore.folders(&r), vec![dir.clone()]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join("bin/tool"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0o111);
        }
        assert!(FsPluginStore
            .install_archive(&r, "other", &zip, &src)
            .is_err());
        assert_eq!(fs::read_dir(&r).unwrap().count(), 1);
        FsPluginStore.remove(&r, "demo").unwrap();
        assert!(FsPluginStore.folders(&r).is_empty());
        let _ = fs::remove_dir_all(r);
    }

    #[test]
    fn a_source_folder_keeps_only_this_machines_platform() {
        let r = root();
        let src = root();
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("plugin.json"), MANIFEST).unwrap();
        for (os, body) in [("darwin-aarch64", "mac"), ("windows-x86_64", "win")] {
            let bin = src.join("platforms").join(os).join("bin");
            fs::create_dir_all(&bin).unwrap();
            fs::write(bin.join("tool"), body).unwrap();
        }
        FsPluginStore
            .install_folder(&r, &src, "windows-x86_64")
            .unwrap();
        assert_eq!(fs::read_to_string(r.join("demo/bin/tool")).unwrap(), "win");
        assert!(!r.join("demo/platforms").exists());
        let _ = fs::remove_dir_all(r);
        let _ = fs::remove_dir_all(src);
    }

    #[test]
    fn installs_a_folder_or_a_zip_with_a_wrapping_folder() {
        let r = root();
        let src = root();
        fs::create_dir_all(src.join("node_modules/x")).unwrap();
        fs::write(src.join("plugin.json"), MANIFEST).unwrap();
        fs::write(src.join("node_modules/x/a.js"), "x").unwrap();
        assert_eq!(
            FsPluginStore
                .install_folder(&r, &src, "darwin-aarch64")
                .unwrap(),
            "demo"
        );
        assert!(!r.join("demo/node_modules").exists());

        let zip_path = src.join("pkg.zip");
        fs::write(&zip_path, zip_of(&[("demo-1.0/plugin.json", MANIFEST)])).unwrap();
        assert_eq!(
            FsPluginStore
                .install_folder(&r, &zip_path, "darwin-aarch64")
                .unwrap(),
            "demo"
        );
        assert!(r.join("demo/plugin.json").is_file());
        let _ = fs::remove_dir_all(r);
        let _ = fs::remove_dir_all(src);
    }

    #[test]
    fn fingerprint_ignores_binaries_and_the_source_note() {
        let r = root();
        fs::create_dir_all(r.join("bin")).unwrap();
        fs::write(r.join("plugin.json"), MANIFEST).unwrap();
        let a = FsPluginStore.fingerprint(&r);
        fs::write(r.join("bin/x"), "binary").unwrap();
        fs::write(r.join(SOURCE_FILE), "{}").unwrap();
        assert_eq!(FsPluginStore.fingerprint(&r), a);
        fs::write(r.join("run.sh"), "echo").unwrap();
        assert_ne!(FsPluginStore.fingerprint(&r), a);
        let _ = fs::remove_dir_all(r);
    }

    #[cfg(unix)]
    #[test]
    fn runs_a_program_and_stops_it_at_the_deadline() {
        let r = ProcessRunner;
        let ok = r
            .exec(ExecSpec {
                program: PathBuf::from("/bin/sh"),
                args: vec!["-c".into(), "echo out; echo err >&2; exit 3".into()],
                cwd: std::env::temp_dir(),
                env: vec![],
                timeout: Duration::from_secs(10),
            })
            .unwrap();
        assert!(
            matches!(ok, RunOutcome::Exec { code: Some(3), ref stdout, ref stderr, timed_out: false, .. } if stdout == "out\n" && stderr == "err\n")
        );
        let slow = r
            .exec(ExecSpec {
                program: PathBuf::from("/bin/sh"),
                args: vec!["-c".into(), "sleep 5".into()],
                cwd: std::env::temp_dir(),
                env: vec![],
                timeout: Duration::from_millis(200),
            })
            .unwrap();
        assert!(matches!(
            slow,
            RunOutcome::Exec {
                timed_out: true,
                ..
            }
        ));
    }
}
