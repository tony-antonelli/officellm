use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::domain::catalog::{Access, TurnOptions};
use crate::domain::chat::ChatEvent;
use crate::domain::plugin::MarketPlugin;
use crate::domain::project::Suggestion;
use crate::domain::skill::MarketSkill;
use crate::error::{AppError, AppResult};
use crate::ports::{AgentRuntime, TurnHandle, TurnRequest, TurnSink};

pub const MAX_CANDIDATES: usize = 80;
pub const MAX_SUGGESTIONS: usize = 5;
pub const REASON_TEMPLATE: &str = "template";
const TIMEOUT: Duration = Duration::from_secs(120);
const SUMMARY_MAX: usize = 160;

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub kind: &'static str,
    pub id: String,
    pub title: String,
    pub summary: String,
}

fn short(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= SUMMARY_MAX {
        return s;
    }
    let mut out: String = s.chars().take(SUMMARY_MAX - 1).collect();
    out.push('…');
    out
}

fn fits_doc_types(own: &[String], project: &[String]) -> bool {
    own.is_empty() || project.is_empty() || own.iter().any(|d| project.contains(d))
}

pub fn candidates(
    skills: Vec<MarketSkill>,
    plugins: Vec<MarketPlugin>,
    doc_types: &[String],
    installed: &HashSet<(String, String)>,
) -> Vec<Candidate> {
    let skill_items = skills
        .into_iter()
        .filter(|s| fits_doc_types(&s.doc_types, doc_types))
        .filter(|s| !installed.contains(&("skill".to_string(), s.id.clone())))
        .map(|s| Candidate {
            kind: "skill",
            summary: short(if s.summary.is_empty() {
                &s.description
            } else {
                &s.summary
            }),
            id: s.id,
            title: s.title,
        });
    let plugin_items = plugins
        .into_iter()
        .filter(|p| !installed.contains(&("plugin".to_string(), p.id.clone())))
        .map(|p| Candidate {
            kind: "plugin",
            summary: short(if p.summary.is_empty() {
                &p.description
            } else {
                &p.summary
            }),
            id: p.id,
            title: p.title,
        });
    skill_items
        .chain(plugin_items)
        .take(MAX_CANDIDATES)
        .collect()
}

pub fn prompt(description: &str, kind: &str, doc_types: &[String], list: &[Candidate]) -> String {
    let mut s = String::from(
        "You pick add-ons for a writing project in OfficeLLM. Do not use any tools and do not read or write files. Answer with JSON only.\n\n",
    );
    s.push_str(&format!("Project type: {kind}"));
    if !doc_types.is_empty() {
        s.push_str(&format!(" ({})", doc_types.join(", ")));
    }
    s.push_str("\nProject description, written by the user:\n<<<\n");
    s.push_str(description.trim());
    s.push_str("\n>>>\n\nAvailable add-ons, one per line as kind | id | title | summary:\n");
    for c in list {
        s.push_str(&format!(
            "{} | {} | {} | {}\n",
            c.kind, c.id, c.title, c.summary
        ));
    }
    s.push_str(&format!(
        "\nChoose at most {MAX_SUGGESTIONS} add-ons that clearly help with this project, best first. Choose none rather than a weak match. Reply with a JSON array and nothing else, for example:\n[{{\"kind\": \"skill\", \"id\": \"example-id\", \"why\": \"one short sentence in the language of the description\"}}]\n"
    ));
    s
}

#[derive(Deserialize)]
struct Pick {
    #[serde(default)]
    kind: String,
    id: String,
    #[serde(default)]
    why: String,
}

fn json_array(text: &str) -> Option<Vec<Pick>> {
    let start = text.find('[')?;
    let end = text.rfind(']')?;
    if end < start {
        return None;
    }
    serde_json::from_str(&text[start..=end]).ok()
}

pub fn parse(answer: &str, list: &[Candidate]) -> Vec<Suggestion> {
    let Some(picks) = json_array(answer) else {
        return Vec::new();
    };
    let mut out: Vec<Suggestion> = Vec::new();
    for p in picks {
        let found = list
            .iter()
            .find(|c| c.id == p.id && (p.kind.is_empty() || p.kind == c.kind));
        let Some(c) = found else { continue };
        if out.iter().any(|s| s.kind == c.kind && s.id == c.id) {
            continue;
        }
        out.push(Suggestion {
            kind: c.kind.into(),
            id: c.id.clone(),
            title: c.title.clone(),
            reason: short(&p.why),
        });
        if out.len() == MAX_SUGGESTIONS {
            break;
        }
    }
    out
}

pub fn merge(current: &[Suggestion], fresh: Vec<Suggestion>) -> Vec<Suggestion> {
    let mut out: Vec<Suggestion> = current
        .iter()
        .filter(|s| s.reason == REASON_TEMPLATE)
        .cloned()
        .collect();
    for s in fresh {
        if !out.iter().any(|x| x.kind == s.kind && x.id == s.id) {
            out.push(s);
        }
    }
    out
}

struct Collector {
    text: Mutex<String>,
    deltas: Mutex<String>,
    done: Mutex<Option<mpsc::Sender<Option<String>>>>,
    handle: Mutex<Option<Box<dyn TurnHandle>>>,
}

impl Collector {
    fn finish_with(&self, err: Option<String>) {
        if let Some(tx) = self.done.lock().unwrap().take() {
            let _ = tx.send(err);
        }
    }
}

impl TurnSink for Collector {
    fn event(&self, ev: ChatEvent) {
        match ev {
            ChatEvent::Assistant { text } => {
                let mut t = self.text.lock().unwrap();
                t.push_str(&text);
                t.push('\n');
            }
            ChatEvent::TextDelta { text } => self.deltas.lock().unwrap().push_str(&text),
            ChatEvent::Permission { .. } | ChatEvent::Tool { .. } => {
                if let Some(h) = self.handle.lock().unwrap().as_ref() {
                    h.stop();
                }
            }
            _ => {}
        }
    }

    fn auto_allow(&self, _tool: &str, _input: &Value) -> bool {
        false
    }

    fn finish(&self, code: Option<i32>, stderr: String) {
        let failed = code.is_some_and(|c| c != 0) && !stderr.trim().is_empty();
        self.finish_with(failed.then(|| stderr.trim().to_string()));
    }
}

pub fn ask(runtime: &Arc<dyn AgentRuntime>, text: String) -> AppResult<String> {
    let dir = std::env::temp_dir().join(format!("officellm-suggest-{}", crate::shared::new_id()));
    std::fs::create_dir_all(&dir)?;
    let (tx, rx) = mpsc::channel();
    let sink = Arc::new(Collector {
        text: Mutex::new(String::new()),
        deltas: Mutex::new(String::new()),
        done: Mutex::new(Some(tx)),
        handle: Mutex::new(None),
    });
    let turn = TurnRequest {
        dir: dir.clone(),
        session: String::new(),
        text,
        files: Vec::new(),
        extra_dirs: Vec::new(),
        system_note: String::new(),
        env: Vec::new(),
        options: TurnOptions {
            access: Some(Access::Plan),
            ..TurnOptions::default()
        },
        tools: None,
        learn: false,
    };
    let result = runtime.start(turn, sink.clone()).and_then(|h| {
        *sink.handle.lock().unwrap() = Some(h);
        match rx.recv_timeout(TIMEOUT) {
            Ok(None) => Ok(()),
            Ok(Some(err)) => Err(AppError::msg(err)),
            Err(_) => {
                if let Some(h) = sink.handle.lock().unwrap().as_ref() {
                    h.stop();
                }
                Err(AppError::msg(tr!(
                    "AI trả lời quá lâu, chưa gợi ý được.",
                    "The AI took too long to answer."
                )))
            }
        }
    });
    let _ = std::fs::remove_dir_all(&dir);
    result?;
    let text = sink.text.lock().unwrap().clone();
    Ok(if text.trim().is_empty() {
        sink.deltas.lock().unwrap().clone()
    } else {
        text
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(id: &str, docs: &[&str]) -> MarketSkill {
        MarketSkill {
            id: id.into(),
            title: id.to_uppercase(),
            summary: format!("{id} summary"),
            doc_types: docs.iter().map(|d| d.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn candidates_skip_installed_and_other_doc_types() {
        let installed: HashSet<(String, String)> = [("skill".to_string(), "done".to_string())]
            .into_iter()
            .collect();
        let list = candidates(
            vec![
                skill("any", &[]),
                skill("thesis", &["thesis"]),
                skill("talk", &["talk"]),
                skill("done", &[]),
            ],
            vec![MarketPlugin {
                id: "uml".into(),
                title: "UML".into(),
                ..Default::default()
            }],
            &["thesis".to_string()],
            &installed,
        );
        let ids: Vec<&str> = list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["any", "thesis", "uml"]);
    }

    #[test]
    fn parse_keeps_only_known_ids_in_order() {
        let list = vec![
            Candidate {
                kind: "skill",
                id: "a".into(),
                title: "A".into(),
                summary: String::new(),
            },
            Candidate {
                kind: "plugin",
                id: "b".into(),
                title: "B".into(),
                summary: String::new(),
            },
        ];
        let answer = "Here you go:\n```json\n[{\"kind\":\"plugin\",\"id\":\"b\",\"why\":\"diagrams\"},{\"id\":\"zzz\"},{\"kind\":\"skill\",\"id\":\"a\"},{\"id\":\"a\"}]\n```";
        let got = parse(answer, &list);
        assert_eq!(
            got.iter()
                .map(|s| (s.kind.as_str(), s.id.as_str()))
                .collect::<Vec<_>>(),
            vec![("plugin", "b"), ("skill", "a")]
        );
        assert_eq!(got[0].reason, "diagrams");
        assert!(parse("no json here", &list).is_empty());
    }

    #[test]
    fn merge_keeps_template_skills_and_replaces_old_llm_picks() {
        let current = vec![
            Suggestion {
                kind: "skill".into(),
                id: "t".into(),
                title: "T".into(),
                reason: REASON_TEMPLATE.into(),
            },
            Suggestion {
                kind: "skill".into(),
                id: "old".into(),
                title: "O".into(),
                reason: "x".into(),
            },
        ];
        let fresh = vec![
            Suggestion {
                kind: "skill".into(),
                id: "t".into(),
                title: "T".into(),
                reason: "y".into(),
            },
            Suggestion {
                kind: "plugin".into(),
                id: "n".into(),
                title: "N".into(),
                reason: "z".into(),
            },
        ];
        let got: Vec<String> = merge(&current, fresh).into_iter().map(|s| s.id).collect();
        assert_eq!(got, vec!["t", "n"]);
    }

    #[test]
    fn prompt_lists_every_candidate() {
        let list = vec![Candidate {
            kind: "skill",
            id: "a".into(),
            title: "A".into(),
            summary: "does a".into(),
        }];
        let p = prompt("Đồ án về IoT", "docs", &["thesis".into()], &list);
        assert!(p.contains("skill | a | A | does a"));
        assert!(p.contains("Đồ án về IoT"));
        assert!(p.contains("docs (thesis)"));
    }
}
