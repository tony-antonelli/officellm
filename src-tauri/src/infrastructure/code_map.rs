use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::system::project_files;
use crate::domain::catalog::{CodeFile, CodeMap, CodeSymbol};

const SKIP: [&str; 9] = [
    "build",
    "node_modules",
    "target",
    "dist",
    "vendor",
    "__pycache__",
    "venv",
    "gen",
    "generated",
];
const MAX_FILES: usize = 800;
const MAX_BYTES: u64 = 256 * 1024;
const MAX_SIG: usize = 80;
const MIN_NAME: usize = 3;

#[derive(Clone, Copy, PartialEq)]
enum Lang {
    Go,
    Rust,
    Script,
    Python,
    Jvm,
    Swift,
    Dart,
    CSharp,
}

fn lang(path: &Path) -> Option<Lang> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    if name.ends_with(".min.js") || name.ends_with(".d.ts") || name.ends_with(".pb.go") {
        return None;
    }
    Some(match ext.as_str() {
        "go" => Lang::Go,
        "rs" => Lang::Rust,
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => Lang::Script,
        "py" => Lang::Python,
        "java" | "kt" | "kts" | "scala" => Lang::Jvm,
        "swift" => Lang::Swift,
        "dart" => Lang::Dart,
        "cs" => Lang::CSharp,
        _ => return None,
    })
}

fn code_files(root: &Path) -> (Vec<PathBuf>, bool) {
    let (files, full) = project_files(root, &SKIP, MAX_FILES * 4);
    let mut code: Vec<PathBuf> = files
        .into_iter()
        .filter(|p| {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            lang(p).is_some()
                && !is_test(&name)
                && !p.strip_prefix(root).unwrap_or(p).components().any(|c| {
                    c.as_os_str()
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .ends_with("_test")
                })
        })
        .collect();
    let more = full || code.len() > MAX_FILES;
    code.truncate(MAX_FILES);
    (code, more)
}

fn is_test(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with("_test.go")
        || n.contains(".test.")
        || n.contains(".spec.")
        || n.starts_with("test_")
        || n.ends_with("_test.py")
        || n.ends_with("test.java")
        || n.ends_with("tests.cs")
}

pub fn stamp(root: &Path) -> String {
    let (files, full) = code_files(root);
    let mut size = 0u64;
    let mut newest = 0u128;
    for f in &files {
        if let Ok(md) = fs::metadata(f) {
            size += md.len();
            let t = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            newest = newest.max(t);
        }
    }
    format!("{}:{size}:{newest}:{full}", files.len())
}

fn strip_prefixes<'a>(mut s: &'a str, words: &[&str]) -> &'a str {
    loop {
        let before = s;
        for w in words {
            if let Some(rest) = s.strip_prefix(w) {
                if rest.starts_with(' ') {
                    s = rest.trim_start();
                }
            }
        }
        if s == before {
            return s;
        }
    }
}

fn ident(s: &str) -> Option<&str> {
    let end = s
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .unwrap_or(s.len());
    let id = &s[..end];
    (id.chars().count() >= MIN_NAME && !id.chars().next()?.is_ascii_digit()).then_some(id)
}

fn after_keyword<'a>(s: &'a str, keywords: &[&str]) -> Option<&'a str> {
    keywords.iter().find_map(|k| {
        s.strip_prefix(k)
            .filter(|r| r.starts_with(' '))
            .map(|r| r.trim_start())
    })
}

fn definition(line: &str, lang: Lang) -> Option<String> {
    let indent = line.len() - line.trim_start().len();
    let t = line.trim();
    if t.starts_with("//") || t.starts_with('#') && lang != Lang::Python || t.starts_with('*') {
        return None;
    }
    let name = match lang {
        Lang::Go => {
            if indent > 0 {
                return None;
            }
            if let Some(r) = t.strip_prefix("func ") {
                let r = if r.starts_with('(') {
                    r.split_once(')').map(|x| x.1.trim_start())?
                } else {
                    r
                };
                ident(r)
            } else {
                after_keyword(t, &["type"]).and_then(ident)
            }
        }
        Lang::Rust => {
            if indent > 4 {
                return None;
            }
            let r = strip_prefixes(
                t,
                &[
                    "pub",
                    "pub(crate)",
                    "pub(super)",
                    "async",
                    "const",
                    "unsafe",
                ],
            );
            after_keyword(r, &["fn", "struct", "enum", "trait", "type"]).and_then(ident)
        }
        Lang::Script => {
            if indent > 2 {
                return None;
            }
            let r = strip_prefixes(t, &["export", "default", "async", "declare", "abstract"]);
            after_keyword(
                r,
                &[
                    "function",
                    "function*",
                    "class",
                    "interface",
                    "type",
                    "enum",
                ],
            )
            .and_then(ident)
            .or_else(|| {
                (t.starts_with("export ") && indent == 0)
                    .then(|| after_keyword(r, &["const", "let"]))
                    .flatten()
                    .and_then(ident)
            })
        }
        Lang::Python => {
            if indent > 4 {
                return None;
            }
            let r = strip_prefixes(t, &["async"]);
            let id = after_keyword(r, &["def", "class"]).and_then(ident)?;
            if id.starts_with('_') {
                return None;
            }
            Some(id)
        }
        Lang::Jvm | Lang::CSharp => {
            if indent > 4 {
                return None;
            }
            let r = strip_prefixes(
                t,
                &[
                    "public",
                    "internal",
                    "protected",
                    "abstract",
                    "sealed",
                    "static",
                    "final",
                    "open",
                    "data",
                    "partial",
                    "private",
                ],
            );
            after_keyword(
                r,
                &[
                    "class",
                    "interface",
                    "enum",
                    "object",
                    "record",
                    "struct",
                    "fun",
                ],
            )
            .and_then(ident)
        }
        Lang::Swift => {
            if indent > 4 {
                return None;
            }
            let r = strip_prefixes(t, &["public", "open", "final", "internal", "static"]);
            after_keyword(r, &["func", "class", "struct", "protocol", "enum", "actor"])
                .and_then(ident)
        }
        Lang::Dart => {
            if indent > 0 {
                return None;
            }
            let r = strip_prefixes(t, &["abstract", "sealed", "base", "final"]);
            after_keyword(r, &["class", "mixin", "enum", "extension"]).and_then(ident)
        }
    }?;
    let mut sig = t
        .split(" {")
        .next()
        .unwrap_or(t)
        .trim_end_matches(['{', ' ', ':'])
        .to_string();
    if sig.chars().count() > MAX_SIG {
        sig = sig.chars().take(MAX_SIG).collect::<String>() + "…";
    }
    Some(format!("{name}\u{0}{sig}"))
}

fn is_plain_word(name: &str) -> bool {
    name.chars().count() <= 6 && name.chars().all(|c| c.is_ascii_lowercase())
}

fn tokens(text: &str) -> HashSet<&str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| w.len() >= MIN_NAME)
        .collect()
}

pub fn build(root: &Path) -> CodeMap {
    let (files, truncated) = code_files(root);
    let mut texts = vec![];
    for f in &files {
        if fs::metadata(f).map(|m| m.len() > MAX_BYTES).unwrap_or(true) {
            continue;
        }
        if let (Ok(text), Some(l)) = (fs::read_to_string(f), lang(f)) {
            texts.push((f.clone(), l, text));
        }
    }
    let token_sets: Vec<HashSet<&str>> = texts.iter().map(|(_, _, t)| tokens(t)).collect();
    let mut used: HashMap<&str, usize> = HashMap::new();
    for set in &token_sets {
        for w in set {
            *used.entry(w).or_default() += 1;
        }
    }
    let found: Vec<Vec<(String, String)>> = texts
        .iter()
        .map(|(_, l, text)| {
            let mut seen = HashSet::new();
            text.lines()
                .filter_map(|line| definition(line, *l))
                .filter_map(|d| {
                    let (name, sig) = d.split_once('\u{0}')?;
                    seen.insert(name.to_string())
                        .then(|| (name.to_string(), sig.to_string()))
                })
                .collect()
        })
        .collect();
    let mut defined: HashMap<&str, usize> = HashMap::new();
    for defs in &found {
        for (name, _) in defs {
            *defined.entry(name.as_str()).or_default() += 1;
        }
    }
    let mut out: Vec<CodeFile> = texts
        .iter()
        .zip(&found)
        .map(|((path, _, _), defs)| {
            let mut symbols: Vec<CodeSymbol> = defs
                .iter()
                .map(|(name, sig)| {
                    let users = used.get(name.as_str()).copied().unwrap_or(1);
                    let owners = defined.get(name.as_str()).copied().unwrap_or(1);
                    let refs = users.saturating_sub(owners) / owners;
                    CodeSymbol {
                        sig: sig.clone(),
                        refs: if is_plain_word(name) { refs / 4 } else { refs },
                    }
                })
                .collect();
            symbols.sort_by_key(|s| std::cmp::Reverse(s.refs));
            let score = symbols.iter().take(5).map(|s| s.refs).sum::<usize>();
            CodeFile {
                path: path
                    .strip_prefix(root)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .replace('\\', "/"),
                score,
                symbols,
            }
        })
        .filter(|f| !f.symbols.is_empty())
        .collect();
    out.sort_by(|a, b| b.score.cmp(&a.score).then(a.path.cmp(&b.path)));
    CodeMap {
        files: out,
        scanned: texts.len(),
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defs(src: &str, l: Lang) -> Vec<String> {
        src.lines()
            .filter_map(|x| definition(x, l))
            .map(|d| d.split_once('\u{0}').unwrap().0.to_string())
            .collect()
    }

    #[test]
    fn finds_top_level_definitions() {
        assert_eq!(
            defs("func Pick(a int) {\nfunc (s *P2C) Score() float64 {\ntype Worker struct {\n\tfunc inner() {", Lang::Go),
            ["Pick", "Score", "Worker"]
        );
        assert_eq!(
            defs("pub(crate) fn safe_rel(x: &str) {\npub struct Foo;\n    pub async fn send(&self) {\n        fn deep() {}", Lang::Rust),
            ["safe_rel", "Foo", "send"]
        );
        assert_eq!(
            defs("export default function App() {\nexport const useNav = () => {\nconst local = 1\nexport interface Place {\nclass Pane {", Lang::Script),
            ["App", "useNav", "Place", "Pane"]
        );
        assert_eq!(
            defs("class Agent:\n    def run(self):\n    def _private(self):\n        def nested():\nasync def main():", Lang::Python),
            ["Agent", "run", "main"]
        );
    }

    #[test]
    fn plain_words_are_detected() {
        assert!(is_plain_word("len") && is_plain_word("status"));
        assert!(
            !is_plain_word("buildID") && !is_plain_word("safe_rel") && !is_plain_word("workerid")
        );
    }

    #[test]
    fn ranks_symbols_used_by_other_files() {
        let root = std::env::temp_dir().join(format!("officellm-code-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sched")).unwrap();
        fs::create_dir_all(root.join("node_modules/x")).unwrap();
        fs::write(
            root.join("sched/p2c.go"),
            "package sched\nfunc PickWorker() {}\nfunc helperOnly() {}\n",
        )
        .unwrap();
        fs::write(
            root.join("main.go"),
            "package main\nfunc main() { sched.PickWorker() }\n",
        )
        .unwrap();
        fs::write(
            root.join("cli.go"),
            "package main\nfunc Run() { sched.PickWorker() }\n",
        )
        .unwrap();
        fs::write(
            root.join("sched/p2c_test.go"),
            "func TestPick() { PickWorker() }\n",
        )
        .unwrap();
        fs::write(
            root.join("node_modules/x/i.js"),
            "export function PickWorker() {}\n",
        )
        .unwrap();
        let m = build(&root);
        assert_eq!(m.scanned, 3);
        assert_eq!(m.files[0].path, "sched/p2c.go");
        assert_eq!(m.files[0].symbols[0].sig, "func PickWorker()");
        assert_eq!(m.files[0].symbols[0].refs, 2);
        let before = stamp(&root);
        std::thread::sleep(std::time::Duration::from_millis(5));
        fs::write(root.join("cli.go"), "package main\nfunc Run2() {}\n").unwrap();
        assert_ne!(before, stamp(&root));
        let _ = fs::remove_dir_all(&root);
    }
}
