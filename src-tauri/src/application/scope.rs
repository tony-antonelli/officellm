use serde_json::Value;
use std::path::{Component, Path, PathBuf};

use crate::domain::chat::{RISKY_COMMANDS, RISKY_GIT};

const PROTECTED: [&str; 2] = [".officellm", ".git"];
const OPEN_INSIDE_PROTECTED: [&str; 1] = [".officellm/attachments"];
const WRITE_TOOLS: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];
const READ_TOOLS: [&str; 4] = ["Read", "Glob", "Grep", "LS"];
const SYSTEM_BINS: [&str; 6] = [
    "/bin",
    "/usr/bin",
    "/usr/local/bin",
    "/opt/homebrew/bin",
    "/opt/local/bin",
    "/Library/TeX/texbin",
];
const DEVICES: [&str; 3] = ["/dev/null", "/dev/stdout", "/dev/stderr"];
const SHELL_BUILTINS: [&str; 4] = ["eval", "exec", "source", "."];
const INTERPRETERS: [&str; 12] = [
    "python", "python3", "node", "ruby", "perl", "bash", "sh", "zsh", "deno", "bun", "php", "lua",
];
const INLINE_FLAGS: [&str; 4] = ["-c", "-e", "--eval", "-p"];
const OPERATORS: [&str; 6] = ["|", "||", "&&", ";", "&", "|&"];
const WRITES_ALL: [&str; 7] = ["rm", "rmdir", "touch", "mkdir", "tee", "truncate", "unlink"];
const WRITES_LAST: [&str; 3] = ["cp", "ln", "install"];

pub struct ProjectScope {
    project: PathBuf,
    writable: Vec<PathBuf>,
    readable: Vec<PathBuf>,
}

fn clean(base: &Path, p: &Path) -> PathBuf {
    let joined = if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    };
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn real(p: &Path) -> PathBuf {
    let mut head = p.to_path_buf();
    let mut tail = vec![];
    loop {
        if let Ok(r) = head.canonicalize() {
            let mut out = r;
            for t in tail.iter().rev() {
                out.push(t);
            }
            return out;
        }
        match (head.file_name().map(|n| n.to_os_string()), head.parent()) {
            (Some(name), Some(parent)) => {
                tail.push(name);
                head = parent.to_path_buf();
            }
            _ => return p.to_path_buf(),
        }
    }
}

fn tokens(command: &str) -> Option<Vec<String>> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    started = true;
                }
                c if c.is_whitespace() => {
                    if started || !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                        started = false;
                    }
                }
                '&' if cur.ends_with('>') => cur.push(c),
                ';' | '|' | '&' => {
                    if started || !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                        started = false;
                    }
                    let mut op = c.to_string();
                    if let Some(&n) = chars.peek() {
                        if (c == '|' && (n == '|' || n == '&')) || (c == '&' && n == '&') {
                            op.push(n);
                            chars.next();
                        } else if c == '&' && n == '>' {
                            chars.next();
                            out.push(">".into());
                            continue;
                        }
                    }
                    out.push(op);
                }
                _ => cur.push(c),
            },
        }
    }
    if quote.is_some() {
        return None;
    }
    if started || !cur.is_empty() {
        out.push(cur);
    }
    Some(out)
}

fn path_like(t: &str) -> bool {
    t.contains('/') || t == ".." || t.starts_with('~')
}

impl ProjectScope {
    pub fn new(project: &Path, writable: Vec<PathBuf>, readable: Vec<PathBuf>) -> Self {
        let project = real(project);
        let mut w = vec![project.clone()];
        w.extend(writable.iter().map(|p| real(p)));
        Self {
            project,
            writable: w,
            readable: readable.iter().map(|p| real(p)).collect(),
        }
    }

    fn resolve(&self, cwd: &Path, raw: &str) -> PathBuf {
        real(&clean(cwd, Path::new(raw)))
    }

    fn protected(&self, p: &Path) -> bool {
        let Ok(rel) = p.strip_prefix(&self.project) else {
            return false;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        PROTECTED
            .iter()
            .any(|d| rel == *d || rel.starts_with(&format!("{d}/")))
            && !OPEN_INSIDE_PROTECTED
                .iter()
                .any(|d| rel == *d || rel.starts_with(&format!("{d}/")))
    }

    fn can_write(&self, p: &Path) -> bool {
        self.writable.iter().any(|r| p.starts_with(r)) && !self.protected(p)
    }

    fn can_read(&self, p: &Path) -> bool {
        self.can_write(p) || self.readable.iter().any(|r| p.starts_with(r))
    }

    pub fn allows(&self, tool: &str, input: &Value) -> bool {
        let field = |k: &str| input.get(k).and_then(|v| v.as_str());
        if WRITE_TOOLS.contains(&tool) {
            return field("file_path")
                .or_else(|| field("notebook_path"))
                .is_some_and(|f| self.can_write(&self.resolve(&self.project, f)));
        }
        if READ_TOOLS.contains(&tool) {
            return field("file_path")
                .or_else(|| field("path"))
                .is_none_or(|f| self.can_read(&self.resolve(&self.project, f)));
        }
        if tool == "Bash" {
            return field("command").is_some_and(|c| self.command_ok(c));
        }
        false
    }

    fn command_ok(&self, command: &str) -> bool {
        if command.contains(['`', '\n', '\r', '$']) || command.contains("<(") {
            return false;
        }
        let Some(toks) = tokens(command) else {
            return false;
        };
        let mut cwd = self.project.clone();
        let mut first = true;
        let mut seg: Vec<&str> = vec![];
        let mut i = 0;
        while i < toks.len() {
            let t = toks[i].as_str();
            if OPERATORS.contains(&t) {
                if !self.segment_ok(&seg, &cwd) {
                    return false;
                }
                seg.clear();
                first = true;
                i += 1;
                continue;
            }
            let (redirect, target) = split_redirect(t);
            if redirect {
                let target = match target {
                    "" => {
                        i += 1;
                        match toks.get(i) {
                            Some(n) => n.as_str(),
                            None => return false,
                        }
                    }
                    s => s,
                };
                if target.starts_with('&') {
                    i += 1;
                    continue;
                }
                if !DEVICES.contains(&target) && !self.can_write(&self.resolve(&cwd, target)) {
                    return false;
                }
                i += 1;
                continue;
            }
            if first {
                first = false;
                if path_like(t) && !self.can_run(&cwd, t) {
                    return false;
                }
                seg.push(t);
                if t == "cd" {
                    let to = toks.get(i + 1).map(String::as_str).unwrap_or("");
                    if to.is_empty() || OPERATORS.contains(&to) {
                        return false;
                    }
                    let next = self.resolve(&cwd, to);
                    if !self.can_write(&next) {
                        return false;
                    }
                    cwd = next;
                    seg.push(to);
                    i += 2;
                    continue;
                }
                i += 1;
                continue;
            }
            if path_like(t) {
                let value = t.split_once('=').map(|(_, v)| v).unwrap_or(t);
                if !DEVICES.contains(&value) && !self.can_read(&self.resolve(&cwd, value)) {
                    return false;
                }
                if value.starts_with('~') || value == ".." {
                    return false;
                }
            }
            seg.push(t);
            i += 1;
        }
        self.segment_ok(&seg, &cwd)
    }

    fn can_run(&self, cwd: &Path, t: &str) -> bool {
        if t.starts_with('~') {
            return false;
        }
        let p = self.resolve(cwd, t);
        self.can_read(&p)
            || SYSTEM_BINS
                .iter()
                .any(|b| p.starts_with(real(Path::new(b))))
    }

    fn segment_ok(&self, seg: &[&str], cwd: &Path) -> bool {
        let skip = match seg.first() {
            Some(c) if Path::new(c).file_name().is_some_and(|n| n == "env") => {
                1 + seg[1..]
                    .iter()
                    .take_while(|a| a.contains('=') || a.starts_with('-'))
                    .count()
            }
            _ => 0,
        };
        let seg = &seg[skip.min(seg.len())..];
        let Some(cmd) = seg.first() else {
            return true;
        };
        let name = Path::new(cmd)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if RISKY_COMMANDS.contains(&name.as_str()) || SHELL_BUILTINS.contains(&name.as_str()) {
            return false;
        }
        if name == "git" && seg.iter().any(|a| RISKY_GIT.contains(a)) {
            return false;
        }
        if INTERPRETERS.contains(&name.as_str())
            && seg[1..]
                .iter()
                .any(|a| INLINE_FLAGS.contains(a) || a.starts_with("-c") && a.len() > 2)
        {
            return false;
        }
        let args: Vec<PathBuf> = seg[1..]
            .iter()
            .filter(|a| !a.starts_with('-'))
            .map(|a| self.resolve(cwd, a))
            .collect();
        let bad = |p: &PathBuf| *p == self.project || !self.can_write(p);
        let in_place = name == "sed" && seg[1..].iter().any(|a| a.starts_with("-i"));
        if WRITES_ALL.contains(&name.as_str()) || name == "mv" || in_place {
            let files = if in_place {
                args.iter().skip(1).collect::<Vec<_>>()
            } else {
                args.iter().collect()
            };
            if files.into_iter().any(bad) {
                return false;
            }
        }
        !(WRITES_LAST.contains(&name.as_str()) && args.last().is_some_and(bad))
    }
}

fn split_redirect(t: &str) -> (bool, &str) {
    for op in ["&>>", "&>", "2>>", "1>>", ">>", "2>", "1>", ">", "<"] {
        if let Some(rest) = t.strip_prefix(op) {
            return (true, rest);
        }
    }
    (false, t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn setup() -> (PathBuf, ProjectScope) {
        let base =
            std::env::temp_dir().join(format!("officellm-scope-{}", crate::shared::new_id()));
        let project = base.join("Đồ án");
        let plugin = base.join("plugins/uml");
        let knowledge = base.join("tai-lieu");
        for d in [
            &project,
            &plugin.join("bin"),
            &knowledge,
            &project.join(".officellm/attachments"),
        ] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(plugin.join("bin/render"), "").unwrap();
        let scope = ProjectScope::new(
            &project,
            vec![project.join(".officellm/attachments")],
            vec![plugin, knowledge, project.join(".officellm/attachments")],
        );
        (base, scope)
    }

    fn bash(s: &ProjectScope, c: &str) -> bool {
        s.allows("Bash", &json!({ "command": c }))
    }

    #[test]
    fn edits_inside_the_project_pass_and_outside_ask() {
        let (base, s) = setup();
        let p = base.join("Đồ án");
        let w = |f: &str| s.allows("Write", &json!({ "file_path": f }));
        assert!(w(&p.join("chuong/chuong-1.tex").to_string_lossy()));
        assert!(w("hinh/so-do.png"));
        assert!(s.allows(
            "Edit",
            &json!({ "file_path": p.join("main.tex").to_string_lossy() })
        ));
        assert!(w(&p.join(".officellm/attachments/a.png").to_string_lossy()));
        assert!(!w(&p.join(".officellm/sync.json").to_string_lossy()));
        assert!(!w(&p.join(".git/config").to_string_lossy()));
        assert!(!w("../ngoai.tex"));
        assert!(!w(&base.join("tai-lieu/goc.pdf").to_string_lossy()));
        assert!(!w("/etc/hosts"));
        assert!(s.allows(
            "Read",
            &json!({ "file_path": base.join("tai-lieu/goc.pdf").to_string_lossy() })
        ));
        assert!(!s.allows("Read", &json!({ "file_path": "/etc/passwd" })));
        assert!(!s.allows("WebFetch", &json!({ "url": "https://x" })));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn project_commands_pass() {
        let (base, s) = setup();
        let render = base.join("plugins/uml/bin/render");
        assert!(bash(
            &s,
            &format!("\"{}\" hinh/uml/*.puml", render.display())
        ));
        assert!(bash(&s, "python3 scripts/gen_anh.py --out hinh/a.png"));
        assert!(bash(&s, "tectonic -X compile main.tex 2>/dev/null"));
        assert!(bash(&s, "mkdir -p hinh/uml && ls hinh | head -5"));
        assert!(bash(&s, "cd hinh && rm cu.png"));
        assert!(bash(
            &s,
            "/usr/bin/env python3 tools/x.py > build/log.txt 2>&1"
        ));
        assert!(bash(&s, "sed -i '' 's/cu/moi/' chuong/a.tex"));
        assert!(bash(&s, "mv hinh/a.png hinh/b.png"));
        assert!(bash(
            &s,
            &format!(
                "cp {}/goc.pdf tai-lieu-copy.pdf",
                base.join("tai-lieu").display()
            )
        ));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn risky_or_outside_commands_still_ask() {
        let (base, s) = setup();
        for c in [
            "rm -rf /",
            "rm -rf .",
            "rm ../x",
            "cat ~/.ssh/id_rsa",
            "cp main.tex /tmp/x",
            "echo hi > /etc/motd",
            "curl https://example.com -o a.html",
            "python3 -c 'import os; os.remove(\"/x\")'",
            "node -e \"require('fs')\"",
            "sudo ls",
            "git push origin main",
            "echo $HOME",
            "ls `pwd`",
            "cd .. && ls",
            "cd /tmp && rm x",
            "npm install left-pad",
            "open main.pdf",
            "echo 'unterminated",
            "touch .officellm/sync.json",
            "ls\nrm -rf /",
            "cp main.tex ../tai-lieu/goc.pdf",
            "touch ../tai-lieu/x",
            "/usr/bin/env python3 -c 'print(1)'",
            "env FOO=1 python3 -c x",
            "sed -i '' s/a/b/ ../tai-lieu/goc.txt",
        ] {
            assert!(!bash(&s, c), "{c}");
        }
        let _ = fs::remove_dir_all(base);
    }
}
