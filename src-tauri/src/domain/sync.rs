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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Overlap {
    Markers,
    Local,
    Remote,
}

type Clash<'x> = dyn FnMut(&[&str], &[&str], &[&str]) -> String + 'x;

fn merge_seq(b: &[&str], l: &[&str], r: &[&str], clash: &mut Clash) -> String {
    let mut all: Vec<(bool, Hunk)> = hunks(b, l)
        .into_iter()
        .map(|h| (true, h))
        .chain(hunks(b, r).into_iter().map(|h| (false, h)))
        .collect();
    all.sort_by_key(|(_, h)| (h.start, h.end));
    let mut text = String::new();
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
        text.extend(b[pos..gs].iter().copied());
        let mine: Vec<&Hunk> = group.iter().filter(|(s, _)| *s).map(|(_, h)| h).collect();
        let theirs: Vec<&Hunk> = group.iter().filter(|(s, _)| !*s).map(|(_, h)| h).collect();
        let a = side_text(b, gs, ge, &mine);
        let c = side_text(b, gs, ge, &theirs);
        if theirs.is_empty() || a == c {
            text.extend(a);
        } else if mine.is_empty() {
            text.extend(c);
        } else {
            text.push_str(&clash(&b[gs..ge], &a, &c));
        }
        pos = ge;
        i = j;
    }
    text.extend(b[pos..].iter().copied());
    text
}

fn words(text: &str) -> Vec<&str> {
    let class = |c: char| {
        if c.is_alphanumeric() || c == '_' {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    };
    let mut out = vec![];
    let mut start = 0;
    let mut prev: Option<u8> = None;
    for (i, c) in text.char_indices() {
        let k = class(c);
        if prev.is_some_and(|p| p != k || k == 2) {
            out.push(&text[start..i]);
            start = i;
        }
        prev = Some(k);
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

fn ends_line(lines: &[&str]) -> bool {
    lines.last().is_none_or(|l| l.ends_with('\n'))
}

fn both(a: &[&str], c: &[&str]) -> String {
    let mut out = a.concat();
    if !a.is_empty() && !ends_line(a) {
        out.push('\n');
    }
    out.push_str(&c.concat());
    out
}

pub fn merge_with(base: &str, local: &str, remote: &str, overlap: Overlap) -> (String, bool) {
    let b: Vec<&str> = base.split_inclusive('\n').collect();
    let l: Vec<&str> = local.split_inclusive('\n').collect();
    let r: Vec<&str> = remote.split_inclusive('\n').collect();
    let mut conflict = false;
    let text = merge_seq(&b, &l, &r, &mut |region, a, c| {
        if region.is_empty() {
            return both(a, c);
        }
        let (rt, at, ct) = (region.concat(), a.concat(), c.concat());
        let mut clashed = false;
        let fine = merge_seq(&words(&rt), &words(&at), &words(&ct), &mut |wr, wa, wc| {
            if wr.is_empty() {
                return [wa.concat(), wc.concat()].concat();
            }
            clashed = true;
            if overlap == Overlap::Remote { wc } else { wa }.concat()
        });
        if !clashed {
            return fine;
        }
        conflict = true;
        if overlap != Overlap::Markers {
            return fine;
        }
        let mut out = String::new();
        for (mark, side) in [(MARK_LOCAL, &at), (MARK_SPLIT, &ct)] {
            out.push_str(mark);
            out.push('\n');
            out.push_str(side);
            if !side.is_empty() && !side.ends_with('\n') {
                out.push('\n');
            }
        }
        out.push_str(MARK_REMOTE);
        out.push('\n');
        out
    });
    (text, conflict)
}

use serde_json::Value;

fn scalars(v: &[Value]) -> bool {
    v.iter().all(|x| !x.is_object() && !x.is_array())
}

fn ids(v: &[Value]) -> Option<Vec<&str>> {
    let out: Option<Vec<&str>> = v.iter().map(|x| x.get("id")?.as_str()).collect();
    let out = out?;
    let unique: std::collections::HashSet<&&str> = out.iter().collect();
    (unique.len() == out.len()).then_some(out)
}

fn refs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

fn merge_order(b: &[String], l: &[String], r: &[String]) -> Vec<String> {
    let lines = |v: &[String]| v.iter().map(|x| format!("{x}\n")).collect::<Vec<_>>();
    let (bl, ll, rl) = (lines(b), lines(l), lines(r));
    let merged = merge_seq(&refs(&bl), &refs(&ll), &refs(&rl), &mut |old, a, c| {
        let mut out = String::new();
        for x in a {
            if c.contains(x) || !old.contains(x) {
                out.push_str(x);
            }
        }
        for x in c {
            if !a.contains(x) && !old.contains(x) {
                out.push_str(x);
            }
        }
        out
    });
    let mut seen = std::collections::HashSet::new();
    merged
        .lines()
        .filter(|x| seen.insert(x.to_string()))
        .map(str::to_string)
        .collect()
}

fn find(v: &[Value], at: &[&str], k: &str) -> Option<Value> {
    at.iter().position(|x| *x == k).map(|i| v[i].clone())
}

fn merge_value(b: Option<&Value>, l: &Value, r: &Value, lost: &mut bool) -> Value {
    if l == r || Some(r) == b {
        return l.clone();
    }
    if Some(l) == b {
        return r.clone();
    }
    match (l, r) {
        (Value::Object(lo), Value::Object(ro)) => {
            let bo = b.and_then(Value::as_object);
            let mut out = serde_json::Map::new();
            for (k, lv) in lo {
                let bv = bo.and_then(|o| o.get(k));
                match ro.get(k) {
                    Some(rv) => {
                        out.insert(k.clone(), merge_value(bv, lv, rv, lost));
                    }
                    None if bv == Some(lv) => {}
                    None => {
                        out.insert(k.clone(), lv.clone());
                    }
                }
            }
            for (k, rv) in ro {
                if lo.contains_key(k) {
                    continue;
                }
                if bo.and_then(|o| o.get(k)) != Some(rv) {
                    out.insert(k.clone(), rv.clone());
                }
            }
            Value::Object(out)
        }
        (Value::Array(la), Value::Array(ra)) => {
            let empty = vec![];
            let ba = b.and_then(Value::as_array).unwrap_or(&empty);
            if scalars(la) && scalars(ra) && scalars(ba) {
                let keys = |v: &[Value]| v.iter().map(Value::to_string).collect::<Vec<_>>();
                return Value::Array(
                    merge_order(&keys(ba), &keys(la), &keys(ra))
                        .iter()
                        .filter_map(|k| serde_json::from_str(k).ok())
                        .collect(),
                );
            }
            if let (Some(bi), Some(li), Some(ri)) = (ids(ba), ids(la), ids(ra)) {
                let own = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
                let mut order = merge_order(&own(&bi), &own(&li), &own(&ri));
                for (side, at) in [(la, &li), (ra, &ri)] {
                    for (i, k) in at.iter().enumerate() {
                        if order.iter().any(|o| o == k)
                            || find(ba, &bi, k).as_ref() == Some(&side[i])
                        {
                            continue;
                        }
                        let after = at[..i]
                            .iter()
                            .rev()
                            .find_map(|p| order.iter().position(|o| o == p));
                        order.insert(after.map_or(0, |p| p + 1), k.to_string());
                    }
                }
                return Value::Array(
                    order
                        .iter()
                        .filter_map(|k| {
                            let bv = find(ba, &bi, k);
                            match (find(la, &li, k), find(ra, &ri, k)) {
                                (Some(x), Some(y)) => Some(merge_value(bv.as_ref(), &x, &y, lost)),
                                (Some(x), None) => (bv.as_ref() != Some(&x)).then_some(x),
                                (None, Some(y)) => (bv.as_ref() != Some(&y)).then_some(y),
                                (None, None) => None,
                            }
                        })
                        .collect(),
                );
            }
            *lost = true;
            l.clone()
        }
        _ => {
            *lost = true;
            l.clone()
        }
    }
}

pub fn merge_json(
    base: &str,
    local: &str,
    remote: &str,
    overlap: Overlap,
) -> Option<(String, bool)> {
    let b: Option<Value> = serde_json::from_str(base).ok();
    let l: Value = serde_json::from_str(local).ok()?;
    let r: Value = serde_json::from_str(remote).ok()?;
    let mut lost = false;
    let merged = if overlap == Overlap::Remote {
        merge_value(b.as_ref(), &r, &l, &mut lost)
    } else {
        merge_value(b.as_ref(), &l, &r, &mut lost)
    };
    let mut text = serde_json::to_string_pretty(&merged).ok()?;
    text.push('\n');
    Some((text, lost))
}

pub fn merge_file(
    path: &str,
    base: &str,
    local: &str,
    remote: &str,
    overlap: Overlap,
) -> (String, bool) {
    if path.ends_with(".json") && overlap != Overlap::Markers {
        if let Some(out) = merge_json(base, local, remote, overlap) {
            return out;
        }
    }
    merge_with(base, local, remote, overlap)
}

pub fn copy_name(path: &str, who: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let (dir, name) = path.rsplit_once('/').map_or(("", path), |(d, n)| (d, n));
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let who: String = who
        .chars()
        .filter(|c| {
            !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()
        })
        .collect();
    let who = who.trim();
    for n in 1.. {
        let tail = if n == 1 {
            String::new()
        } else {
            format!(" {n}")
        };
        let file = format!("{stem} ({who}{tail}){ext}");
        let full = if dir.is_empty() {
            file
        } else {
            format!("{dir}/{file}")
        };
        if !taken(&full) {
            return full;
        }
    }
    unreachable!()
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
    fn additions_at_the_same_place_are_both_kept() {
        let base = "mo dau\n";
        let (merged, lost) = merge_with(
            base,
            "mo dau\ndoan cua An\n",
            "mo dau\ndoan cua Binh\n",
            Overlap::Local,
        );
        assert_eq!(merged, "mo dau\ndoan cua An\ndoan cua Binh\n");
        assert!(!lost);
        let (merged, lost) = merge_with("a", "a\nAn", "a\nBinh", Overlap::Local);
        assert_eq!(merged, "a\nAn\nBinh");
        assert!(!lost);
    }

    #[test]
    fn edits_in_one_long_paragraph_merge_by_word() {
        let base = "<p>Cau mot ve an toan. Cau hai ve chi phi. Cau ba ve ke hoach.</p>\n";
        let local = base.replace("an toan", "an toan lao dong");
        let remote = base.replace("ke hoach", "ke hoach quy 3");
        let (merged, lost) = merge_with(base, &local, &remote, Overlap::Local);
        assert_eq!(
            merged,
            "<p>Cau mot ve an toan lao dong. Cau hai ve chi phi. Cau ba ve ke hoach quy 3.</p>\n"
        );
        assert!(!lost);
        let (merged, lost) = merge_with(
            base,
            &base.replace("chi phi", "ngan sach"),
            &base.replace("chi phi", "gia thanh"),
            Overlap::Local,
        );
        assert!(lost);
        assert!(merged.contains("ngan sach") && !merged.contains("gia thanh"));
        let (merged, _) = merge_with(
            base,
            &base.replace("chi phi", "ngan sach"),
            &base.replace("chi phi", "gia thanh"),
            Overlap::Markers,
        );
        assert!(
            has_markers(&merged) && merged.contains("gia thanh") && merged.contains("ngan sach")
        );
    }

    #[test]
    fn a_deck_keeps_slides_added_on_both_sides() {
        let deck = |slides: &[&str], extra: &str| {
            format!(
                "{{\n  \"title\": \"T\",\n  \"slides\": {}{extra}\n}}\n",
                serde_json::to_string(slides).unwrap()
            )
        };
        let base = deck(&["s/1.html", "s/2.html", "s/3.html"], "");
        let local = deck(&["s/1.html", "s/an.html", "s/2.html", "s/3.html"], "");
        let remote = deck(
            &["s/1.html", "s/3.html", "s/binh.html"],
            ",\n  \"hidden\": [\"s/3.html\"]",
        );
        let (merged, lost) = merge_file("deck.json", &base, &local, &remote, Overlap::Local);
        let v: serde_json::Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(
            v["slides"],
            serde_json::json!(["s/1.html", "s/an.html", "s/3.html", "s/binh.html"])
        );
        assert_eq!(v["hidden"], serde_json::json!(["s/3.html"]));
        assert!(!lost);
        let (merged, lost) = merge_file(
            "deck.json",
            &base,
            &base.replace("\"T\"", "\"An\""),
            &base.replace("\"T\"", "\"Binh\""),
            Overlap::Local,
        );
        assert!(lost && merged.contains("\"An\""));
        let both_append = merge_file(
            "deck.json",
            &base,
            &deck(&["s/1.html", "s/2.html", "s/3.html", "s/an.html"], ""),
            &deck(&["s/1.html", "s/2.html", "s/3.html", "s/binh.html"], ""),
            Overlap::Local,
        );
        let v: serde_json::Value = serde_json::from_str(&both_append.0).unwrap();
        assert_eq!(v["slides"].as_array().unwrap().len(), 5);
        assert!(!both_append.1);
    }

    #[test]
    fn lists_of_objects_merge_by_id() {
        let base = r#"{"sheets":[{"id":"a","name":"A"},{"id":"b","name":"B"}]}"#;
        let local =
            r#"{"sheets":[{"id":"a","name":"A2"},{"id":"b","name":"B"},{"id":"c","name":"C"}]}"#;
        let remote = r#"{"sheets":[{"id":"b","name":"B","file":"b.csv"},{"id":"d","name":"D"}]}"#;
        let (merged, lost) = merge_json(base, local, remote, Overlap::Local).unwrap();
        let v: serde_json::Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(
            v["sheets"],
            serde_json::json!([
                {"id":"a","name":"A2"},
                {"id":"b","name":"B","file":"b.csv"},
                {"id":"c","name":"C"},
                {"id":"d","name":"D"}
            ])
        );
        assert!(!lost);
    }

    #[test]
    fn copies_get_a_free_name_next_to_the_file() {
        let taken = |p: &str| p == "slides/01-mo (An).html";
        assert_eq!(copy_name("main.tex", "An", &|_| false), "main (An).tex");
        assert_eq!(
            copy_name("slides/01-mo.html", "An", &taken),
            "slides/01-mo (An 2).html"
        );
        assert_eq!(copy_name("LICENSE", "a/b:c", &|_| false), "LICENSE (abc)");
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
