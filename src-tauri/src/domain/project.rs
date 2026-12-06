use serde::{Deserialize, Serialize};

pub const DEFAULT_KIND: &str = "docs";
pub const ASSISTANT_KIND: &str = "assistant";
pub const DEFAULT_MAIN: &str = "main.tex";
pub const MANIFEST_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    #[default]
    File,
    Folder,
    Project,
}

#[derive(Serialize, Deserialize, Clone, Copy, Default, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum ResourceKind {
    Image,
    Link,
    #[default]
    File,
}

impl ResourceKind {
    const IMAGE_EXT: [&'static str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "pdf", "eps"];

    pub fn from_extension(ext: &str) -> Self {
        if Self::IMAGE_EXT.contains(&ext.to_lowercase().as_str()) {
            Self::Image
        } else {
            Self::File
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Truth {
    pub id: String,
    pub path: String,
    pub kind: EntryKind,
    pub description: String,
    pub added: u64,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub inactive: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub origin: String,
}

impl Truth {
    pub fn name(&self) -> String {
        if self.label.is_empty() {
            std::path::Path::new(&self.path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        } else {
            self.label.clone()
        }
    }

    pub fn same_source(&self, other: &Truth) -> bool {
        let name = self.name();
        self.kind == other.kind
            && !name.trim().is_empty()
            && name.trim().to_lowercase() == other.name().trim().to_lowercase()
    }

    pub fn unshared(&self) -> Truth {
        Truth {
            path: String::new(),
            inactive: true,
            label: self.name(),
            origin: String::new(),
            ..self.clone()
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Resource {
    pub id: String,
    pub kind: ResourceKind,
    pub path: String,
    pub url: String,
    pub title: String,
    pub description: String,
    pub added: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub origin: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub purpose: String,
    pub llm: String,
    pub session_id: String,
    pub created: u64,
    pub updated: u64,
    pub pinned: bool,
    pub archived: bool,
    pub last: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub learn: bool,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Suggestion {
    pub kind: String,
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Manifest {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub kind: String,
    pub llm: String,
    pub template: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub doc_types: Vec<String>,
    pub main: String,
    pub created: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<Suggestion>,
    #[serde(skip_serializing_if = "is_zero")]
    pub suggested: u64,
    pub truth: Vec<Truth>,
    pub resources: Vec<Resource>,
    pub conversations: Vec<Conversation>,
}

#[derive(Debug, Clone)]
pub enum Change {
    Rename(String),
    SetDescription(String),
    SetSuggestions {
        list: Vec<Suggestion>,
        at: u64,
    },
    DropSuggestion {
        kind: String,
        id: String,
    },
    SetLlm(String),
    AddTruth(Vec<Truth>),
    UpdateTruth {
        id: String,
        description: String,
    },
    RemoveTruth(String),
    AttachTruth {
        id: String,
        path: String,
        kind: EntryKind,
    },
    AddResources(Vec<Resource>),
    UpdateResource {
        id: String,
        title: String,
        description: String,
    },
    RemoveResource(String),
    AddConversation(Conversation),
    UpdateConversation {
        id: String,
        title: Option<String>,
        pinned: Option<bool>,
        archived: Option<bool>,
    },
    RecordActivity {
        id: String,
        at: u64,
        last: Option<String>,
    },
    DeleteConversation(String),
}

impl Manifest {
    pub fn new(
        name: String,
        kind: String,
        llm: String,
        template: String,
        main: String,
        id: String,
        now: u64,
    ) -> Self {
        Self {
            version: MANIFEST_VERSION,
            id,
            name,
            kind: if kind.is_empty() {
                DEFAULT_KIND.into()
            } else {
                kind
            },
            llm,
            template,
            main: if main.is_empty() {
                DEFAULT_MAIN.into()
            } else {
                main
            },
            created: now,
            ..Default::default()
        }
    }

    pub fn kind(&self) -> &str {
        if self.kind.is_empty() {
            DEFAULT_KIND
        } else {
            &self.kind
        }
    }

    pub fn main_file(&self) -> &str {
        if self.main.is_empty() {
            DEFAULT_MAIN
        } else {
            &self.main
        }
    }

    pub fn conversation(&self, id: &str) -> Option<&Conversation> {
        self.conversations.iter().find(|c| c.id == id)
    }

    fn conversation_mut(&mut self, id: &str) -> Option<&mut Conversation> {
        self.conversations.iter_mut().find(|c| c.id == id)
    }

    pub fn apply(&mut self, change: Change) {
        match change {
            Change::Rename(name) => self.name = name,
            Change::SetDescription(text) => {
                if text != self.description {
                    self.suggested = 0;
                }
                self.description = text;
            }
            Change::SetSuggestions { list, at } => {
                self.suggestions = list;
                self.suggested = at;
            }
            Change::DropSuggestion { kind, id } => {
                self.suggestions.retain(|s| !(s.kind == kind && s.id == id))
            }
            Change::SetLlm(llm) => self.llm = llm,
            Change::AddTruth(items) => {
                for t in items {
                    if !self.truth.iter().any(|x| x.path == t.path) {
                        self.truth.push(t);
                    }
                }
            }
            Change::UpdateTruth { id, description } => {
                if let Some(t) = self.truth.iter_mut().find(|t| t.id == id) {
                    t.description = description;
                }
            }
            Change::RemoveTruth(id) => self.truth.retain(|t| t.id != id),
            Change::AttachTruth { id, path, kind } => {
                if let Some(t) = self.truth.iter_mut().find(|t| t.id == id) {
                    t.path = path;
                    t.kind = kind;
                    t.inactive = false;
                }
            }
            Change::AddResources(items) => self.resources.extend(items),
            Change::UpdateResource {
                id,
                title,
                description,
            } => {
                if let Some(r) = self.resources.iter_mut().find(|r| r.id == id) {
                    r.title = title;
                    r.description = description;
                }
            }
            Change::RemoveResource(id) => self.resources.retain(|r| r.id != id),
            Change::AddConversation(c) => self.conversations.insert(0, c),
            Change::UpdateConversation {
                id,
                title,
                pinned,
                archived,
            } => {
                if let Some(c) = self.conversation_mut(&id) {
                    if let Some(t) = title {
                        c.title = t;
                    }
                    if let Some(p) = pinned {
                        c.pinned = p;
                    }
                    if let Some(a) = archived {
                        c.archived = a;
                    }
                }
            }
            Change::RecordActivity { id, at, last } => {
                if let Some(c) = self.conversation_mut(&id) {
                    c.updated = at;
                    if let Some(l) = last.filter(|l| !l.is_empty()) {
                        c.last = l;
                    }
                }
            }
            Change::DeleteConversation(id) => self.conversations.retain(|c| c.id != id),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn truth(path: &str) -> Truth {
        Truth {
            id: path.into(),
            path: path.into(),
            ..Default::default()
        }
    }

    #[test]
    fn add_truth_skips_duplicate_paths() {
        let mut m = Manifest::default();
        m.apply(Change::AddTruth(vec![truth("/a"), truth("/b")]));
        m.apply(Change::AddTruth(vec![truth("/a")]));
        assert_eq!(m.truth.len(), 2);
    }

    #[test]
    fn record_activity_keeps_last_when_empty() {
        let mut m = Manifest::default();
        m.apply(Change::AddConversation(Conversation {
            id: "c".into(),
            last: "cũ".into(),
            ..Default::default()
        }));
        m.apply(Change::RecordActivity {
            id: "c".into(),
            at: 5,
            last: Some(String::new()),
        });
        let c = m.conversation("c").unwrap();
        assert_eq!((c.updated, c.last.as_str()), (5, "cũ"));
    }

    #[test]
    fn defaults() {
        let m = Manifest::new(
            "A".into(),
            String::new(),
            "claude".into(),
            String::new(),
            String::new(),
            "id".into(),
            1,
        );
        assert_eq!((m.kind(), m.main_file()), (DEFAULT_KIND, DEFAULT_MAIN));
    }

    #[test]
    fn resource_kind_from_extension() {
        let cases = [
            ("PNG", ResourceKind::Image),
            ("pdf", ResourceKind::Image),
            ("csv", ResourceKind::File),
        ];
        for (ext, want) in cases {
            assert_eq!(ResourceKind::from_extension(ext), want, "ext {ext}");
        }
    }
}
