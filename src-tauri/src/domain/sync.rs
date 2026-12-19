use serde::{Deserialize, Serialize};
use similar::{capture_diff_slices, Algorithm, DiffOp};
use std::collections::HashMap;

use super::history::FileMap;
use super::project::{EntryKind, Resource, Truth};

pub const SHARE_LIMIT: u64 = 200 * 1024 * 1024;
pub const RESOURCE_LIMIT: u64 = 100 * 1024 * 1024;
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub project_bytes: u64,
    pub resource_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            project_bytes: SHARE_LIMIT,
            resource_bytes: RESOURCE_LIMIT,
        }
    }
}

pub const LOCAL_ONLY: [&str; 1] = ["AGENTS.md"];
pub const SHARED_DIR: &str = "sources";
pub const LEGACY_SHARED_DIR: &str = "tri-thuc";

pub const MARK_LOCAL: &str = "<<<<<<< bản trên máy này";
pub const MARK_SPLIT: &str = "=======";
pub const MARK_REMOTE: &str = ">>>>>>> bản trên cloud";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Editor,
    Commenter,
    #[default]
    Viewer,
}

impl Role {
    pub fn can_write(self) -> bool {
        matches!(self, Role::Owner | Role::Editor)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncMeta {
    pub name: String,
    pub kind: String,
    pub main: String,
    pub template: String,
    pub truth: Vec<Truth>,
    pub resources: Vec<Resource>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub incoming: Vec<Incoming>,
    pub format: u32,
}

pub const SYNC_FORMAT: u32 = 2;

impl SyncMeta {
    pub fn canonical(mut self) -> Self {
        sort_truth(&mut self.truth);
        self.resources
            .sort_by(|a, b| (a.added, &a.id).cmp(&(b.added, &b.id)));
        self
    }

    pub fn same_as(&self, other: &SyncMeta) -> bool {
        let norm = |m: &SyncMeta| {
            SyncMeta {
                format: SYNC_FORMAT,
                incoming: vec![],
                ..m.clone()
            }
            .canonical()
        };
        norm(self) == norm(other)
    }
}

pub fn sort_truth(truth: &mut [Truth]) {
    truth.sort_by(|a, b| (a.added, &a.id).cmp(&(b.added, &b.id)));
}

pub fn fold_same_name(own: &mut [Truth], incoming: Vec<Truth>) -> Vec<Truth> {
    let placeholder = |t: &Truth| t.inactive && t.path.is_empty();
    let mut dropped: Vec<String> = vec![];
    for o in own.iter_mut().filter(|o| !o.inactive) {
        let twins: Vec<&Truth> = incoming
            .iter()
            .filter(|p| placeholder(p) && p.id != o.id && o.same_source(p))
            .collect();
        let Some(first) = twins.iter().min_by(|a, b| a.id.cmp(&b.id)) else {
            continue;
        };
        dropped.extend(twins.iter().map(|p| p.id.clone()));
        if first.id < o.id {
            o.id = first.id.clone();
            o.added = first.added;
            o.label = first.label.clone();
            if !first.description.trim().is_empty() {
                o.description = first.description.clone();
            }
        }
    }
    let mut kept: Vec<Truth> = vec![];
    for t in incoming {
        if dropped.contains(&t.id) {
            continue;
        }
        if placeholder(&t) {
            if let Some(i) = kept
                .iter()
                .position(|k| placeholder(k) && k.same_source(&t))
            {
                if t.id < kept[i].id {
                    kept[i] = t;
                }
                continue;
            }
        }
        kept.push(t);
    }
    kept
}

pub fn unseen_by_legacy(path: &str) -> bool {
    path.starts_with(".claude/plugins/")
}

pub fn shield_from_legacy(remote: &mut CloudVersion, base: &FileMap) {
    if remote.meta.format >= SYNC_FORMAT {
        return;
    }
    remote.files.retain(|p, _| !unseen_by_legacy(p));
    for (p, h) in base {
        if unseen_by_legacy(p) {
            remote.files.insert(p.clone(), h.clone());
        }
    }
    remote.meta.format = SYNC_FORMAT;
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Incoming {
    pub path: String,
    pub files: usize,
    pub bytes: u64,
}

pub const INCOMING_MAX: usize = 200;

pub fn incoming_group(path: &str) -> String {
    let mut parts = path.splitn(3, '/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(root), Some(name), Some(_)) if root == SHARED_DIR || root == LEGACY_SHARED_DIR => {
            format!("{root}/{name}")
        }
        _ => path.to_string(),
    }
}

pub fn summarize_incoming(files: &[(String, u64)]) -> Vec<Incoming> {
    let mut groups: std::collections::BTreeMap<String, Incoming> = Default::default();
    for (path, bytes) in files {
        let g = incoming_group(path);
        let e = groups.entry(g.clone()).or_insert_with(|| Incoming {
            path: g,
            ..Default::default()
        });
        e.files += 1;
        e.bytes += bytes;
    }
    let mut out: Vec<Incoming> = groups.into_values().collect();
    out.sort_by_key(|i| std::cmp::Reverse(i.bytes));
    out.truncate(INCOMING_MAX);
    out
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncState {
    pub cloud_id: String,
    pub role: Role,
    pub base: Option<String>,
    pub base_files: FileMap,
    pub base_meta: Option<SyncMeta>,
    pub conflicts: Vec<String>,
    pub last_sync: u64,
    pub incoming: Vec<Incoming>,
    pub outside_seen: Option<Vec<String>>,
    pub joining: bool,
    pub share_hash: Option<String>,
    pub paused: bool,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncPhase {
    Off,
    SignedOut,
    Idle,
    Syncing,
    Offline,
    Conflict,
    ReadOnly,
    Paused,
    Error,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TransferKind {
    Remove,
    Copy,
    Upload,
    Download,
    Idle,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub project: String,
    pub kind: TransferKind,
    pub item: Option<String>,
    pub path: String,
    pub done: usize,
    pub total: usize,
    pub bytes: u64,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FetchStage {
    Invite,
    Project,
    Prepare,
    Done,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FetchProgress {
    pub key: String,
    pub stage: FetchStage,
    pub name: String,
    pub done: usize,
    pub total: usize,
    pub bytes: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub project: String,
    pub phase: SyncPhase,
    pub cloud_id: Option<String>,
    pub role: Option<Role>,
    pub last_sync: u64,
    pub conflicts: Vec<String>,
    pub message: String,
    pub incoming: Vec<Incoming>,
    pub joining: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CloudProject {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub head: Option<String>,
    pub role: Role,
    #[serde(default)]
    pub owner: Option<String>,
    pub updated_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Author {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CloudVersion {
    pub id: String,
    pub parent: Option<String>,
    pub author: Option<Author>,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub meta: SyncMeta,
    #[serde(default)]
    pub files: FileMap,
    #[serde(default)]
    pub file_count: usize,
    pub created_at: u64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub more: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CloudVersionInfo {
    pub id: String,
    pub at: u64,
    pub author: Option<Author>,
    pub message: String,
    pub file_count: usize,
    pub current: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub file: Option<String>,
    #[serde(default)]
    pub line: u64,
    #[serde(default)]
    pub page: u64,
    #[serde(default)]
    pub since: u64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Presence {
    pub project: String,
    pub people: Vec<Peer>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: String,
    pub name: String,
    pub email: Option<String>,
    pub avatar_url: Option<String>,
    pub role: Role,
    pub added_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectEvent {
    pub id: i64,
    pub at: u64,
    pub actor: Option<Author>,
    pub kind: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub detail: serde_json::Value,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct EventPage {
    pub events: Vec<ProjectEvent>,
    pub more: bool,
}

#[derive(Default, Clone, Debug)]
pub struct EventQuery {
    pub before: Option<i64>,
    pub limit: usize,
    pub kind: Option<String>,
    pub actor: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Members {
    pub role: Role,
    pub members: Vec<Member>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    #[serde(default)]
    pub id: String,
    pub token: String,
    pub role: Role,
    pub expires_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct InviteInfo {
    pub id: String,
    pub role: Role,
    pub uses: u64,
    #[serde(default)]
    pub created_by: String,
    pub created_at: u64,
    pub expires_at: u64,
    pub expired: bool,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub accepted_at: Option<u64>,
    #[serde(default)]
    pub invitee_name: Option<String>,
    #[serde(default)]
    pub invitee_avatar: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub author: Author,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub path: String,
    pub line: u64,
    #[serde(default)]
    pub quote: String,
    pub body: String,
    #[serde(default)]
    pub mentions: Vec<Mention>,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    pub resolved: bool,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Mention {
    pub kind: String,
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Reaction {
    pub emoji: String,
    pub count: u64,
    pub mine: bool,
    #[serde(default)]
    pub users: Vec<Author>,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ExternalSource {
    Truth,
    Resource,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExternalItem {
    pub id: String,
    pub source: ExternalSource,
    pub name: String,
    pub path: String,
    pub kind: EntryKind,
    pub exists: bool,
    pub files: u64,
    pub bytes: u64,
    pub shared: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SharePreview {
    pub files: u64,
    pub bytes: u64,
    pub limit: u64,
    pub resource_limit: u64,
    pub external: Vec<ExternalItem>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PathPlan {
    Keep,
    Take(String),
    Delete,
    Merge,
}

pub fn plan_path(
    base: Option<&String>,
    local: Option<&String>,
    remote: Option<&String>,
) -> PathPlan {
    if local == remote || remote == base {
        return PathPlan::Keep;
    }
    if local == base {
        return match remote {
            Some(h) => PathPlan::Take(h.clone()),
            None => PathPlan::Delete,
        };
    }
    match (local, remote) {
        (None, Some(h)) => PathPlan::Take(h.clone()),
        (Some(_), None) => PathPlan::Keep,
        _ => PathPlan::Merge,
    }
}

struct Hunk<'a> {
    start: usize,
    end: usize,
    lines: Vec<&'a str>,
}

fn hunks<'a>(base: &[&'a str], other: &[&'a str]) -> Vec<Hunk<'a>> {
    let mut out: Vec<Hunk<'a>> = vec![];
    for op in capture_diff_slices(Algorithm::Myers, base, other) {
        let (start, end, lines) = match op {
            DiffOp::Equal { .. } => continue,
            DiffOp::Delete {
                old_index, old_len, ..
            } => (old_index, old_index + old_len, vec![]),
            DiffOp::Insert {
                old_index,
                new_index,
                new_len,
            } => (
                old_index,
                old_index,
                other[new_index..new_index + new_len].to_vec(),
            ),
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => (
                old_index,
                old_index + old_len,
                other[new_index..new_index + new_len].to_vec(),
            ),
        };
        match out.last_mut() {
            Some(prev) if prev.end == start => {
                prev.end = end;
                prev.lines.extend(lines);
            }
            _ => out.push(Hunk { start, end, lines }),
        }
    }
    out
}

fn side_text<'a>(base: &[&'a str], from: usize, to: usize, side: &[&Hunk<'a>]) -> Vec<&'a str> {
    let mut out = vec![];
    let mut pos = from;
    for h in side {
        out.extend_from_slice(&base[pos..h.start]);
        out.extend_from_slice(&h.lines);
        pos = h.end;
    }
    out.extend_from_slice(&base[pos..to]);
    out
}

fn push_block(out: &mut String, lines: &[&str]) {
    for l in lines {
        out.push_str(l);
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Overlap {
    Markers,
    Local,
    Remote,
}

pub fn merge_with(base: &str, local: &str, remote: &str, overlap: Overlap) -> (String, bool) {
    let b: Vec<&str> = base.split_inclusive('\n').collect();
    let l: Vec<&str> = local.split_inclusive('\n').collect();
    let r: Vec<&str> = remote.split_inclusive('\n').collect();
    let mut all: Vec<(bool, Hunk)> = hunks(&b, &l)
        .into_iter()
        .map(|h| (true, h))
        .chain(hunks(&b, &r).into_iter().map(|h| (false, h)))
        .collect();
    all.sort_by_key(|(_, h)| (h.start, h.end));

    let mut out: Vec<&str> = vec![];
    let mut text = String::new();
    let mut conflict = false;
    let mut pos = 0;
    let mut i = 0;
    while i < all.len() {
        let (gs, mut ge) = (all[i].1.start, all[i].1.end);
        let mut j = i + 1;
        while j < all.len() && all[j].1.start <= ge {
            ge = ge.max(all[j].1.end);
            j += 1;
        }
        let group = &all[i..j];
        out.extend_from_slice(&b[pos..gs]);
        let mine: Vec<&Hunk> = group.iter().filter(|(s, _)| *s).map(|(_, h)| h).collect();
        let theirs: Vec<&Hunk> = group.iter().filter(|(s, _)| !*s).map(|(_, h)| h).collect();
        let a = side_text(&b, gs, ge, &mine);
        let c = side_text(&b, gs, ge, &theirs);
        if theirs.is_empty() || a == c {
            out.extend(a);
        } else if mine.is_empty() {
            out.extend(c);
        } else if overlap != Overlap::Markers {
            conflict = true;
            out.extend(if overlap == Overlap::Local { a } else { c });
        } else {
            conflict = true;
            push_block(&mut text, &out);
            out.clear();
            text.push_str(MARK_LOCAL);
            text.push('\n');
            push_block(&mut text, &a);
            text.push_str(MARK_SPLIT);
            text.push('\n');
            push_block(&mut text, &c);
            text.push_str(MARK_REMOTE);
            text.push('\n');
        }
        pos = ge;
        i = j;
    }
    out.extend_from_slice(&b[pos..]);
    for l in out {
        text.push_str(l);
    }
    (text, conflict)
}

pub fn has_markers(text: &str) -> bool {
    let mut open = false;
    for l in text.lines() {
        if l.starts_with("<<<<<<< ") {
            open = true;
        } else if open && l.starts_with(">>>>>>> ") {
            return true;
        }
    }
    false
}

fn pick<T: PartialEq + Clone>(base: Option<&T>, local: &T, remote: &T) -> T {
    if Some(local) == base {
        remote.clone()
    } else {
        local.clone()
    }
}

fn merge_by_id<T: PartialEq + Clone>(
    base: &[T],
    local: &[T],
    remote: &[T],
    id: fn(&T) -> &str,
) -> Vec<T> {
    let b: HashMap<&str, &T> = base.iter().map(|x| (id(x), x)).collect();
    let r: HashMap<&str, &T> = remote.iter().map(|x| (id(x), x)).collect();
    let mut out = vec![];
    for l in local {
        let k = id(l);
        match (b.get(k), r.get(k)) {
            (bb, Some(rr)) => out.push(pick(bb.copied(), l, *rr)),
            (Some(bb), None) if *bb == l => {}
            _ => out.push(l.clone()),
        }
    }
    let l: HashMap<&str, &T> = local.iter().map(|x| (id(x), x)).collect();
    for rr in remote {
        let k = id(rr);
        if l.contains_key(k) {
            continue;
        }
        match b.get(k) {
            Some(bb) if *bb == rr => {}
            _ => out.push(rr.clone()),
        }
    }
    out
}

pub fn merge_meta(base: Option<&SyncMeta>, local: &SyncMeta, remote: &SyncMeta) -> SyncMeta {
    let empty = SyncMeta::default();
    let b = base.unwrap_or(&empty);
    let has = base.is_some();
    SyncMeta {
        name: pick(has.then_some(&b.name), &local.name, &remote.name),
        kind: pick(has.then_some(&b.kind), &local.kind, &remote.kind),
        main: pick(has.then_some(&b.main), &local.main, &remote.main),
        template: pick(
            has.then_some(&b.template),
            &local.template,
            &remote.template,
        ),
        truth: merge_by_id(&b.truth, &local.truth, &remote.truth, |t| &t.id),
        resources: merge_by_id(&b.resources, &local.resources, &remote.resources, |r| &r.id),
        incoming: vec![],
        format: SYNC_FORMAT,
    }
    .canonical()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn truth(id: &str, path: &str, label: &str, added: u64) -> Truth {
        Truth {
            id: id.into(),
            path: path.into(),
            kind: EntryKind::Folder,
            label: label.into(),
            inactive: path.is_empty(),
            added,
            ..Default::default()
        }
    }

    #[test]
    fn placeholders_fold_into_the_local_source_with_the_same_name() {
        let mut own = vec![truth("t-m", "/Users/x/refs/tham-khao", "", 5)];
        let incoming = vec![
            truth("t-c", "", "Tham-Khao", 2),
            truth("t-z", "", "tham-khao", 9),
            truth("t-p", "", "Paper", 3),
            truth("t-q", "", "Paper", 1),
            truth("t-s", "sources/x", "", 4),
        ];
        let kept = fold_same_name(&mut own, incoming);
        assert_eq!(own[0].id, "t-c");
        assert_eq!(own[0].path, "/Users/x/refs/tham-khao");
        assert_eq!(own[0].added, 2);
        let ids: Vec<&str> = kept.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["t-p", "t-s"]);
    }

    #[test]
    fn meta_order_does_not_count_as_a_change() {
        let a = SyncMeta {
            truth: vec![truth("t-2", "", "b", 2), truth("t-1", "", "a", 1)],
            ..Default::default()
        };
        let b = SyncMeta {
            truth: vec![truth("t-1", "", "a", 1), truth("t-2", "", "b", 2)],
            format: SYNC_FORMAT,
            ..Default::default()
        };
        assert!(a.same_as(&b));
        assert_eq!(a.canonical().truth[0].id, "t-1");
    }

    fn s(x: &str) -> Option<String> {
        Some(x.to_string())
    }

    #[test]
    fn overlapping_edits_can_prefer_one_side() {
        let base = "a\nb\nc\n";
        let local = "a\nB local\nc\n";
        let remote = "a\nB remote\nc\nd\n";
        assert_eq!(
            merge_with(base, local, remote, Overlap::Local),
            ("a\nB local\nc\nd\n".to_string(), true)
        );
        assert_eq!(
            merge_with(base, local, remote, Overlap::Remote),
            ("a\nB remote\nc\nd\n".to_string(), true)
        );
        assert_eq!(
            merge_with(
                "a\nb\nc\nd\ne\n",
                "a\nb\nc\nd\nE\n",
                "a\nB\nc\nd\ne\n",
                Overlap::Local
            ),
            ("a\nB\nc\nd\nE\n".to_string(), false)
        );
    }

    #[test]
    fn plans_each_path_like_a_three_way_merge() {
        let (a, b, c) = (s("a"), s("b"), s("c"));
        assert_eq!(
            plan_path(a.as_ref(), a.as_ref(), b.as_ref()),
            PathPlan::Take("b".into())
        );
        assert_eq!(
            plan_path(a.as_ref(), b.as_ref(), a.as_ref()),
            PathPlan::Keep
        );
        assert_eq!(
            plan_path(a.as_ref(), b.as_ref(), b.as_ref()),
            PathPlan::Keep
        );
        assert_eq!(plan_path(a.as_ref(), a.as_ref(), None), PathPlan::Delete);
        assert_eq!(
            plan_path(a.as_ref(), None, b.as_ref()),
            PathPlan::Take("b".into())
        );
        assert_eq!(plan_path(a.as_ref(), b.as_ref(), None), PathPlan::Keep);
        assert_eq!(
            plan_path(a.as_ref(), b.as_ref(), c.as_ref()),
            PathPlan::Merge
        );
        assert_eq!(plan_path(None, b.as_ref(), c.as_ref()), PathPlan::Merge);
        assert_eq!(
            plan_path(None, None, c.as_ref()),
            PathPlan::Take("c".into())
        );
    }

    #[test]
    fn merges_edits_in_different_places() {
        let base = "a\nb\nc\nd\ne\n";
        let local = "A\nb\nc\nd\ne\n";
        let remote = "a\nb\nc\nd\nE\nf\n";
        assert_eq!(
            merge_with(base, local, remote, Overlap::Markers),
            ("A\nb\nc\nd\nE\nf\n".into(), false)
        );
    }

    #[test]
    fn same_edit_on_both_sides_is_not_a_conflict() {
        let (merged, conflict) = merge_with("a\nb\n", "a\nB\n", "a\nB\n", Overlap::Markers);
        assert_eq!((merged.as_str(), conflict), ("a\nB\n", false));
    }

    #[test]
    fn overlapping_edits_get_markers() {
        let (merged, conflict) = merge_with(
            "a\nb\nc\n",
            "a\nmine\nc\n",
            "a\ntheirs\nc\n",
            Overlap::Markers,
        );
        assert!(conflict);
        assert_eq!(
            merged,
            format!("a\n{MARK_LOCAL}\nmine\n{MARK_SPLIT}\ntheirs\n{MARK_REMOTE}\nc\n")
        );
        assert!(has_markers(&merged));
        assert!(!has_markers("<<<<<<< chỉ một dòng\n"));
    }

    #[test]
    fn insertions_on_both_sides_and_missing_final_newline() {
        let (merged, conflict) = merge_with("a\nb", "x\na\nb", "a\nb\ny", Overlap::Markers);
        assert!(!conflict);
        assert_eq!(merged, "x\na\nb\ny");
    }

    #[test]
    fn merges_metadata_lists_by_id() {
        let t = |id: &str, d: &str| Truth {
            id: id.into(),
            description: d.into(),
            ..Default::default()
        };
        let base = SyncMeta {
            name: "A".into(),
            truth: vec![t("1", ""), t("2", "")],
            ..Default::default()
        };
        let local = SyncMeta {
            name: "A".into(),
            truth: vec![t("1", "sửa ở máy"), t("3", "")],
            ..Default::default()
        };
        let remote = SyncMeta {
            name: "B".into(),
            truth: vec![t("1", ""), t("2", ""), t("4", "")],
            ..Default::default()
        };
        let m = merge_meta(Some(&base), &local, &remote);
        assert_eq!(m.name, "B");
        let got: Vec<(&str, &str)> = m
            .truth
            .iter()
            .map(|x| (x.id.as_str(), x.description.as_str()))
            .collect();
        assert_eq!(got, vec![("1", "sửa ở máy"), ("3", ""), ("4", "")]);
    }
}
