use serde::Serialize;
use std::path::{Path, PathBuf};

const MAX_FILES: usize = 400;
const MAX_DEPTH: usize = 4;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AgentCommand {
    pub name: String,
    pub description: String,
    pub hint: String,
    pub project: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Format {
    Markdown,
    Toml,
}

struct Source {
    dir: PathBuf,
    format: Format,
    project: bool,
}

fn sources(llm: &str, home: &Path, project: Option<&Path>) -> Vec<Source> {
    let mut out = Vec::new();
    let mut add = |dir: PathBuf, format: Format, is_project: bool| {
        out.push(Source {
            dir,
            format,
            project: is_project,
        })
    };
    match llm {
        "claude" => {
            if let Some(p) = project {
                add(p.join(".claude/commands"), Format::Markdown, true);
            }
            add(home.join(".claude/commands"), Format::Markdown, false);
        }
        "codex" => {
            if let Some(p) = project {
                add(p.join(".codex/prompts"), Format::Markdown, true);
            }
            add(home.join(".codex/prompts"), Format::Markdown, false);
        }
        "gemini" => {
            if let Some(p) = project {
                add(p.join(".gemini/commands"), Format::Toml, true);
            }
            add(home.join(".gemini/commands"), Format::Toml, false);
        }
        _ => {}
    }
    out
}

fn walk(dir: &Path, ext: &str, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH || out.len() >= MAX_FILES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, ext, depth + 1, out);
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
}

fn name_of(root: &Path, file: &Path) -> String {
    let rel = file.strip_prefix(root).unwrap_or(file).with_extension("");
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join(":")
}

fn front_matter(text: &str) -> (Vec<(String, String)>, &str) {
    let Some(rest) = text.strip_prefix("---") else {
        return (Vec::new(), text);
    };
    let Some(end) = rest.find("\n---") else {
        return (Vec::new(), text);
    };
    let fields = rest[..end]
        .lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| {
            (
                k.trim().to_string(),
                v.trim().trim_matches(['"', '\'']).to_string(),
            )
        })
        .collect();
    let body = rest[end + 4..].trim_start_matches(['\r', '\n']);
    (fields, body)
}

fn field(fields: &[(String, String)], key: &str) -> String {
    fields
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
        .unwrap_or_default()
}

fn toml_string(text: &str, key: &str) -> Option<String> {
    for (i, line) in text.lines().enumerate() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if k.trim() != key {
            continue;
        }
        let v = v.trim_start();
        for quote in ["\"\"\"", "'''"] {
            if let Some(start) = v.strip_prefix(quote) {
                let rest: String = std::iter::once(start.to_string())
                    .chain(text.lines().skip(i + 1).map(str::to_string))
                    .collect::<Vec<_>>()
                    .join("\n");
                let end = rest.find(quote)?;
                return Some(rest[..end].trim_start_matches('\n').to_string());
            }
        }
        if let Some(start) = v.strip_prefix('"') {
            let end = start.rfind('"')?;
            return Some(
                start[..end]
                    .replace("\\n", "\n")
                    .replace("\\\"", "\"")
                    .replace("\\\\", "\\"),
            );
        }
        if let Some(start) = v.strip_prefix('\'') {
            let end = start.rfind('\'')?;
            return Some(start[..end].to_string());
        }
    }
    None
}

struct Parsed {
    description: String,
    hint: String,
    body: String,
}

fn parse(format: Format, text: &str) -> Parsed {
    match format {
        Format::Markdown => {
            let (fields, body) = front_matter(text);
            let mut description = field(&fields, "description");
            if description.is_empty() {
                description = body
                    .lines()
                    .map(|l| l.trim().trim_start_matches('#').trim())
                    .find(|l| !l.is_empty())
                    .unwrap_or_default()
                    .chars()
                    .take(120)
                    .collect();
            }
            Parsed {
                description,
                hint: field(&fields, "argument-hint"),
                body: body.to_string(),
            }
        }
        Format::Toml => Parsed {
            description: toml_string(text, "description").unwrap_or_default(),
            hint: String::new(),
            body: toml_string(text, "prompt").unwrap_or_default(),
        },
    }
}

fn files(source: &Source) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let ext = if source.format == Format::Toml {
        "toml"
    } else {
        "md"
    };
    walk(&source.dir, ext, 0, &mut out);
    out
}

pub fn list_in(llm: &str, home: &Path, project: Option<&Path>) -> Vec<AgentCommand> {
    let mut out: Vec<AgentCommand> = Vec::new();
    for source in sources(llm, home, project) {
        for file in files(&source) {
            let name = name_of(&source.dir, &file);
            if name.is_empty() || out.iter().any(|c| c.name == name) {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            let p = parse(source.format, &text);
            out.push(AgentCommand {
                name,
                description: p.description,
                hint: p.hint,
                project: source.project,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn fill(format: Format, body: &str, args: &str) -> String {
    let args = args.trim();
    match format {
        Format::Toml => {
            if body.contains("{{args}}") {
                body.replace("{{args}}", args)
            } else if args.is_empty() {
                body.to_string()
            } else {
                format!("{body}\n\n{args}")
            }
        }
        Format::Markdown => {
            let words: Vec<&str> = args.split_whitespace().collect();
            let mut out = body.replace("$ARGUMENTS", args);
            for i in (1..=9).rev() {
                out = out.replace(&format!("${i}"), words.get(i - 1).copied().unwrap_or(""));
            }
            if out == body && !args.is_empty() {
                out = format!("{body}\n\n{args}");
            }
            out
        }
    }
}

pub fn expand_in(
    llm: &str,
    home: &Path,
    project: Option<&Path>,
    name: &str,
    args: &str,
) -> Option<String> {
    for source in sources(llm, home, project) {
        for file in files(&source) {
            if name_of(&source.dir, &file) != name {
                continue;
            }
            let text = std::fs::read_to_string(&file).ok()?;
            let p = parse(source.format, &text);
            return Some(fill(source.format, p.body.trim(), args));
        }
    }
    None
}

pub fn list(llm: &str, project: Option<&Path>) -> Vec<AgentCommand> {
    list_in(llm, &dirs::home_dir().unwrap_or_default(), project)
}

pub fn expand(llm: &str, project: Option<&Path>, name: &str, args: &str) -> Option<String> {
    expand_in(
        llm,
        &dirs::home_dir().unwrap_or_default(),
        project,
        name,
        args,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("officellm-cmd-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn lists_and_expands_claude_commands_with_project_first() {
        let home = temp("t");
        let proj = temp("t");
        put(
            &home.as_path().join(".claude/commands/review.md"),
            "---\ndescription: Global review\nargument-hint: <file>\n---\nReview $ARGUMENTS carefully.",
        );
        put(
            &proj.as_path().join(".claude/commands/review.md"),
            "---\ndescription: Project review\n---\nReview $1 then $2.",
        );
        put(
            &home.as_path().join(".claude/commands/git/commit.md"),
            "# Write a commit message\nUse the diff.",
        );
        let all = list_in("claude", home.as_path(), Some(proj.as_path()));
        assert_eq!(
            all.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["git:commit", "review"]
        );
        let review = all.iter().find(|c| c.name == "review").unwrap();
        assert_eq!(review.description, "Project review");
        assert!(review.project);
        assert_eq!(all[0].description, "Write a commit message");
        assert_eq!(
            expand_in(
                "claude",
                home.as_path(),
                Some(proj.as_path()),
                "review",
                "a.tex b.tex"
            )
            .unwrap(),
            "Review a.tex then b.tex."
        );
        assert_eq!(
            expand_in("claude", home.as_path(), None, "review", "a.tex").unwrap(),
            "Review a.tex carefully."
        );
        assert_eq!(
            expand_in("claude", home.as_path(), None, "git:commit", "short").unwrap(),
            "# Write a commit message\nUse the diff.\n\nshort"
        );
        assert!(expand_in("claude", home.as_path(), None, "missing", "").is_none());
    }

    #[test]
    fn reads_gemini_toml_and_codex_prompts() {
        let home = temp("t");
        put(
            &home.as_path().join(".gemini/commands/fix.toml"),
            "description = \"Fix things\"\nprompt = \"\"\"\nFix {{args}} now.\n\"\"\"\n",
        );
        put(
            &home.as_path().join(".codex/prompts/plan.md"),
            "---\ndescription: Make a plan\n---\nPlan for $ARGUMENTS",
        );
        let g = list_in("gemini", home.as_path(), None);
        assert_eq!(g[0].name, "fix");
        assert_eq!(g[0].description, "Fix things");
        assert_eq!(
            expand_in("gemini", home.as_path(), None, "fix", "chapter 2").unwrap(),
            "Fix chapter 2 now."
        );
        assert_eq!(
            expand_in("codex", home.as_path(), None, "plan", "thesis").unwrap(),
            "Plan for thesis"
        );
        assert!(list_in("local", home.as_path(), None).is_empty());
    }
}
