use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::history::HistoryService;
use super::registry::Compilers;
use super::sync::SyncService;
use crate::domain::build::BuildState;
use crate::domain::chat::ChatEvent;
use crate::domain::history::{FileChange, FileMap, Origin};
use crate::domain::project::Manifest;
use crate::domain::sync::{
    Author, CloudProject, CloudVersion, Comment, Invite, InviteInfo, Limits, Members, Role,
    SyncMeta, SyncPhase,
};
use crate::infrastructure::fs_store::FsProjectStore;
use crate::infrastructure::history_store::FsHistoryStore;
use crate::ports::{
    CloudFail, CloudResult, EventSink, LiveConn, LiveEvent, ProjectCloud, ProjectStore,
};

#[derive(Default)]
struct Server {
    head: Option<String>,
    name: String,
    versions: HashMap<String, CloudVersion>,
    blobs: HashMap<String, Vec<u8>>,
    roles: HashMap<String, Role>,
    comments: Vec<Comment>,
    invites: Vec<InviteInfo>,
    seen: HashMap<String, u64>,
    seq: u64,
    limits: Option<Limits>,
    shared: bool,
    share_builds: Vec<(String, String)>,
}

#[derive(Default)]
struct FakeCloud {
    s: Mutex<Server>,
    uploads_down: AtomicBool,
    slow: AtomicBool,
    on_download: Mutex<Option<Box<dyn Fn() + Send>>>,
    flying: AtomicUsize,
    peak: AtomicUsize,
}

const ID: &str = "p1";

impl FakeCloud {
    fn project(&self, token: &str) -> CloudResult<CloudProject> {
        let s = self.s.lock().unwrap();
        let role = *s.roles.get(token).ok_or(CloudFail::NotFound)?;
        Ok(CloudProject {
            id: ID.into(),
            name: s.name.clone(),
            kind: "docs".into(),
            head: s.head.clone(),
            role,
            owner: None,
            updated_at: 0,
        })
    }
}

impl ProjectCloud for FakeCloud {
    fn create(&self, token: &str, name: &str, _: &str) -> CloudResult<CloudProject> {
        {
            let mut s = self.s.lock().unwrap();
            s.name = name.into();
            s.roles.insert(token.into(), Role::Owner);
        }
        self.project(token)
    }
    fn list(&self, token: &str) -> CloudResult<Vec<CloudProject>> {
        Ok(self.project(token).into_iter().collect())
    }
    fn head(&self, token: &str, _: &str) -> CloudResult<(CloudProject, Option<CloudVersion>)> {
        let p = self.project(token)?;
        let s = self.s.lock().unwrap();
        Ok((p, s.head.as_ref().map(|h| s.versions[h].clone())))
    }
    fn missing(&self, _: &str, _: &str, hashes: &[String]) -> CloudResult<Vec<String>> {
        let s = self.s.lock().unwrap();
        Ok(hashes
            .iter()
            .filter(|h| !s.blobs.contains_key(*h))
            .cloned()
            .collect())
    }
    fn upload(&self, token: &str, _: &str, hash: &str, bytes: &[u8]) -> CloudResult<()> {
        if !self.project(token)?.role.can_write() {
            return Err(CloudFail::Forbidden);
        }
        if self.uploads_down.load(Ordering::SeqCst) {
            return Err(CloudFail::Offline("down".into()));
        }
        let now = self.flying.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(now, Ordering::SeqCst);
        if self.slow.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        self.s
            .lock()
            .unwrap()
            .blobs
            .insert(hash.into(), bytes.to_vec());
        self.flying.fetch_sub(1, Ordering::SeqCst);
        Ok(())
    }
    fn download(&self, _: &str, _: &str, hash: &str) -> CloudResult<Vec<u8>> {
        if let Some(f) = self.on_download.lock().unwrap().take() {
            f();
        }
        self.s
            .lock()
            .unwrap()
            .blobs
            .get(hash)
            .cloned()
            .ok_or(CloudFail::NotFound)
    }
    fn commit(
        &self,
        token: &str,
        _: &str,
        parent: Option<&str>,
        message: &str,
        meta: &SyncMeta,
        files: &FileMap,
    ) -> CloudResult<CloudVersion> {
        if !self.project(token)?.role.can_write() {
            return Err(CloudFail::Forbidden);
        }
        let mut s = self.s.lock().unwrap();
        if s.head.as_deref() != parent {
            return Err(CloudFail::Conflict);
        }
        assert!(files.values().all(|h| s.blobs.contains_key(h)));
        s.seq += 1;
        let v = CloudVersion {
            id: format!("v{}", s.seq),
            parent: parent.map(String::from),
            author: Some(Author {
                id: token.into(),
                name: token.into(),
            }),
            message: message.into(),
            meta: meta.clone(),
            files: files.clone(),
            file_count: 0,
            created_at: s.seq,
        };
        s.versions.insert(v.id.clone(), v.clone());
        s.head = Some(v.id.clone());
        Ok(v)
    }
    fn limits(&self, _: &str, _: Option<&str>) -> CloudResult<Limits> {
        self.s
            .lock()
            .unwrap()
            .limits
            .ok_or(CloudFail::Other("old server".into()))
    }

    fn versions(&self, token: &str, _: &str, limit: usize) -> CloudResult<Vec<CloudVersion>> {
        self.project(token)?;
        let s = self.s.lock().unwrap();
        let mut all: Vec<CloudVersion> = s
            .versions
            .values()
            .map(|v| CloudVersion {
                files: FileMap::new(),
                file_count: v.files.len(),
                ..v.clone()
            })
            .collect();
        all.sort_by_key(|v| std::cmp::Reverse(v.created_at));
        all.truncate(limit);
        Ok(all)
    }
    fn version(&self, token: &str, _: &str, vid: &str) -> CloudResult<CloudVersion> {
        self.project(token)?;
        self.s
            .lock()
            .unwrap()
            .versions
            .get(vid)
            .cloned()
            .ok_or(CloudFail::NotFound)
    }
    fn members(&self, _: &str, _: &str) -> CloudResult<Members> {
        Err(CloudFail::Other("n/a".into()))
    }
    fn set_role(&self, _: &str, _: &str, _: &str, _: Role) -> CloudResult<()> {
        Ok(())
    }
    fn remove_member(&self, _: &str, _: &str, _: &str) -> CloudResult<()> {
        Ok(())
    }
    fn invite(&self, token: &str, _: &str, role: Role) -> CloudResult<Invite> {
        if self.project(token)?.role != Role::Owner {
            return Err(CloudFail::Forbidden);
        }
        let mut s = self.s.lock().unwrap();
        s.seq += 1;
        let at = s.seq;
        let id = format!("i{at}");
        s.invites.push(InviteInfo {
            id: id.clone(),
            role,
            uses: 0,
            created_by: token.into(),
            created_at: at,
            expires_at: 0,
            expired: false,
            email: None,
            accepted_at: None,
            invitee_name: None,
            invitee_avatar: None,
        });
        Ok(Invite {
            id,
            token: "inv_x".into(),
            role,
            expires_at: 0,
        })
    }
    fn accept(&self, token: &str, _: &str) -> CloudResult<CloudProject> {
        self.s
            .lock()
            .unwrap()
            .roles
            .insert(token.into(), Role::Editor);
        self.project(token)
    }

    fn invites(&self, token: &str, _: &str) -> CloudResult<Vec<InviteInfo>> {
        if self.project(token)?.role != Role::Owner {
            return Err(CloudFail::Forbidden);
        }
        Ok(self.s.lock().unwrap().invites.clone())
    }

    fn revoke_invite(&self, token: &str, _: &str, invite: &str) -> CloudResult<()> {
        if self.project(token)?.role != Role::Owner {
            return Err(CloudFail::Forbidden);
        }
        self.s.lock().unwrap().invites.retain(|i| i.id != invite);
        Ok(())
    }

    fn set_share(&self, _: &str, _: &str, on: bool) -> CloudResult<serde_json::Value> {
        self.s.lock().unwrap().shared = on;
        Ok(serde_json::json!({ "enabled": on }))
    }

    fn share(&self, _: &str, _: &str) -> CloudResult<serde_json::Value> {
        Ok(serde_json::json!({ "enabled": self.s.lock().unwrap().shared }))
    }

    fn upload_share_build(&self, _: &str, _: &str, kind: &str, bytes: &[u8]) -> CloudResult<()> {
        let mut s = self.s.lock().unwrap();
        if !s.shared {
            return Err(CloudFail::NotFound);
        }
        s.share_builds
            .push((kind.into(), String::from_utf8_lossy(bytes).into()));
        Ok(())
    }

    fn seen(&self, token: &str, _: &str) -> CloudResult<()> {
        self.project(token)?;
        self.s
            .lock()
            .unwrap()
            .seen
            .insert(token.into(), crate::shared::now_ms());
        Ok(())
    }

    fn comments(&self, token: &str, _: &str, path: Option<&str>) -> CloudResult<Vec<Comment>> {
        self.project(token)?;
        let s = self.s.lock().unwrap();
        Ok(s.comments
            .iter()
            .filter(|c| path.is_none_or(|p| c.path == p))
            .cloned()
            .collect())
    }

    fn add_comment(
        &self,
        token: &str,
        _: &str,
        path: &str,
        line: u64,
        quote: &str,
        body: &str,
    ) -> CloudResult<Comment> {
        let role = self.project(token)?.role;
        if !matches!(role, Role::Owner | Role::Editor | Role::Commenter) {
            return Err(CloudFail::Forbidden);
        }
        let mut s = self.s.lock().unwrap();
        s.seq += 1;
        let at = s.seq;
        let c = Comment {
            id: format!("c{at}"),
            author: Author {
                id: token.into(),
                name: token.into(),
            },
            parent_id: None,
            path: path.into(),
            line,
            quote: quote.into(),
            body: body.into(),
            mentions: vec![],
            reactions: vec![],
            resolved: false,
            created_at: at,
            updated_at: at,
        };
        s.comments.push(c.clone());
        Ok(c)
    }

    fn edit_comment(
        &self,
        token: &str,
        _: &str,
        cid: &str,
        body: Option<&str>,
        resolved: Option<bool>,
    ) -> CloudResult<Comment> {
        let role = self.project(token)?.role;
        if !matches!(role, Role::Owner | Role::Editor | Role::Commenter) {
            return Err(CloudFail::Forbidden);
        }
        let mut s = self.s.lock().unwrap();
        if !s.comments.iter().any(|c| c.id == cid) {
            return Err(CloudFail::NotFound);
        }
        if body.is_some()
            && s.comments
                .iter()
                .find(|c| c.id == cid)
                .is_some_and(|c| c.author.id != token)
        {
            return Err(CloudFail::Forbidden);
        }
        s.seq += 1;
        let at = s.seq;
        let c = s
            .comments
            .iter_mut()
            .find(|c| c.id == cid)
            .ok_or(CloudFail::NotFound)?;
        if let Some(b) = body {
            c.body = b.into();
        }
        if let Some(r) = resolved {
            c.resolved = r;
        }
        c.updated_at = at;
        Ok(c.clone())
    }

    fn delete_comment(&self, token: &str, _: &str, cid: &str) -> CloudResult<()> {
        let role = self.project(token)?.role;
        let mut s = self.s.lock().unwrap();
        let c = s
            .comments
            .iter()
            .find(|c| c.id == cid)
            .ok_or(CloudFail::NotFound)?
            .clone();
        if c.author.id != token && role != Role::Owner {
            return Err(CloudFail::Forbidden);
        }
        s.comments.retain(|c| c.id != cid);
        Ok(())
    }
}

struct NoWatch;
struct NoGuard;
impl crate::ports::WatchGuard for NoGuard {}
impl crate::ports::FileWatcher for NoWatch {
    fn watch(
        &self,
        _: &Path,
        _: Box<dyn Fn(PathBuf) + Send>,
    ) -> crate::error::AppResult<Box<dyn crate::ports::WatchGuard>> {
        Ok(Box::new(NoGuard))
    }
}

struct Quiet;
impl EventSink for Quiet {
    fn chat(&self, _: &str, _: &ChatEvent) {}
    fn build(&self, _: &BuildState) {}
}

#[derive(Default)]
struct Steps(Mutex<Vec<crate::domain::sync::FetchProgress>>);
impl EventSink for Steps {
    fn chat(&self, _: &str, _: &ChatEvent) {}
    fn build(&self, _: &BuildState) {}
    fn fetch(&self, p: &crate::domain::sync::FetchProgress) {
        self.0.lock().unwrap().push(p.clone());
    }
}

fn device(cloud: &Arc<FakeCloud>, user: &str) -> Arc<SyncService> {
    device_with(cloud, user, Arc::new(Quiet))
}

fn device_with(cloud: &Arc<FakeCloud>, user: &str, sink: Arc<dyn EventSink>) -> Arc<SyncService> {
    let store: Arc<dyn ProjectStore> = Arc::new(FsProjectStore::default());
    let history = Arc::new(HistoryService::new(
        store.clone(),
        Arc::new(FsHistoryStore),
        Compilers::default(),
    ));
    let user = user.to_string();
    SyncService::new(
        store,
        Arc::new(FsHistoryStore),
        history,
        cloud.clone(),
        sink,
        Arc::new(move || Some(user.clone())),
        Arc::new(|_: &Path| false),
        Arc::new(NoWatch),
    )
}

fn temp() -> PathBuf {
    let d = std::env::temp_dir().join(format!("officellm-sync-{}", crate::shared::new_id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn project(main: &str) -> PathBuf {
    let dir = temp().join("Đồ án");
    std::fs::create_dir_all(&dir).unwrap();
    let m = Manifest::new(
        "Đồ án".into(),
        "docs".into(),
        String::new(),
        String::new(),
        "main.tex".into(),
        crate::shared::new_id(),
        1,
    );
    FsProjectStore::default().save(&dir, &m).unwrap();
    std::fs::write(dir.join("main.tex"), main).unwrap();
    dir
}

fn read(dir: &Path, rel: &str) -> String {
    std::fs::read_to_string(dir.join(rel)).unwrap()
}

const DOC: &str = "dong 1\ndong 2\ndong 3\ndong 4\ndong 5\n";

fn pair() -> (
    Arc<FakeCloud>,
    Arc<SyncService>,
    PathBuf,
    Arc<SyncService>,
    PathBuf,
) {
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let da = project(DOC);
    assert_eq!(a.link(&da).unwrap().phase, SyncPhase::Idle);
    let b = device(&cloud, "binh");
    let db = b.accept("inv_x", &temp(), "t").unwrap();
    (cloud, a, da, b, db)
}

#[test]
fn share_limits_come_from_the_server() {
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let dir = project(DOC);
    let fallback = a.preview(&dir).unwrap();
    assert_eq!(
        (fallback.limit, fallback.resource_limit),
        (
            Limits::default().project_bytes,
            Limits::default().resource_bytes
        )
    );
    let gb = 1024 * 1024 * 1024;
    cloud.s.lock().unwrap().limits = Some(Limits {
        project_bytes: gb,
        resource_bytes: gb,
    });
    let b = device(&cloud, "binh");
    let raised = b.preview(&dir).unwrap();
    assert_eq!((raised.limit, raised.resource_limit), (gb, gb));
    cloud.s.lock().unwrap().limits = Some(Limits {
        project_bytes: 1,
        resource_bytes: 1,
    });
    let small = device(&cloud, "chi");
    let err = small.share(&dir, &[]).unwrap_err().to_string();
    assert!(err.contains("MB"), "{err}");
}

#[test]
fn link_then_clone_reproduces_files_and_name() {
    let (cloud, _a, _da, _b, db) = pair();
    assert_eq!(read(&db, "main.tex"), DOC);
    assert!(db.ends_with("Đồ án"));
    let m = FsProjectStore::default().load(&db).unwrap();
    assert_eq!(m.name, "Đồ án");
    assert_eq!(cloud.s.lock().unwrap().seq, 1);
}

#[test]
fn joining_by_invite_reports_each_step() {
    use crate::domain::sync::FetchStage;
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let da = project(DOC);
    std::fs::write(da.join("ref.bib"), "@book{x}\n").unwrap();
    a.link(&da).unwrap();
    let steps = Arc::new(Steps::default());
    let b = device_with(&cloud, "binh", steps.clone());
    let db = b.accept("inv_x", &temp(), "k1").unwrap();
    assert_eq!(read(&db, "ref.bib"), "@book{x}\n");
    let got = steps.0.lock().unwrap().clone();
    assert!(got.iter().all(|p| p.key == "k1"));
    let mut order: Vec<FetchStage> = got.iter().map(|p| p.stage).collect();
    order.dedup();
    assert_eq!(
        order,
        [
            FetchStage::Invite,
            FetchStage::Project,
            FetchStage::Prepare,
            FetchStage::Done
        ]
    );
}

#[test]
fn a_failed_download_keeps_the_manifest_and_resumes() {
    let (cloud, _a, _da) = rich_project();
    let b = device(&cloud, "binh");
    let kept = cloud.s.lock().unwrap().blobs.clone();
    cloud.s.lock().unwrap().blobs.clear();
    let db = b.begin_accept("inv_x", &temp(), "k").unwrap();
    assert!(b.joining(&db));
    assert_ne!(b.sync(&db).phase, SyncPhase::Idle);
    assert!(b.joining(&db));
    assert!(b.ensure_ready(&db).is_err());
    let m = FsProjectStore::default().load(&db).unwrap();
    assert_eq!(m.truth.len(), 2);
    cloud.s.lock().unwrap().blobs = kept;
    assert_eq!(b.sync(&db).phase, SyncPhase::Idle);
    assert!(!b.joining(&db));
    assert!(b.ensure_ready(&db).is_ok());
    assert_eq!(
        read(&db, ".claude/plugins/uml/plugin.json"),
        "{\"name\":\"uml\",\"api\":1}"
    );
}

#[test]
fn edits_on_different_lines_merge_on_both_devices() {
    let (_cloud, a, da, b, db) = pair();
    std::fs::write(da.join("main.tex"), DOC.replace("dong 1", "dong 1 A")).unwrap();
    std::fs::write(db.join("main.tex"), DOC.replace("dong 5", "dong 5 B")).unwrap();
    std::fs::write(db.join("hinh.txt"), "moi").unwrap();
    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    assert_eq!(b.sync(&db).phase, SyncPhase::Idle);
    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    let want = DOC
        .replace("dong 1", "dong 1 A")
        .replace("dong 5", "dong 5 B");
    assert_eq!(read(&da, "main.tex"), want);
    assert_eq!(read(&db, "main.tex"), want);
    assert_eq!(read(&da, "hinh.txt"), "moi");
}

#[test]
fn edits_to_the_same_line_keep_both_peoples_words() {
    let (_cloud, a, da, b, db) = pair();
    std::fs::write(da.join("main.tex"), DOC.replace("dong 3", "dong 3 A")).unwrap();
    a.sync(&da);
    std::fs::write(
        db.join("main.tex"),
        DOC.replace("dong 3", "dong 3 B")
            .replace("dong 5", "dong 5 B"),
    )
    .unwrap();
    let st = b.sync(&db);
    assert_eq!(st.phase, SyncPhase::Idle);
    assert!(st.message.is_empty());
    let got = read(&db, "main.tex");
    assert!(got.contains("dong 3 B A") && got.contains("dong 5 B"));
    a.sync(&da);
    assert_eq!(read(&da, "main.tex"), got);
}

#[test]
fn paragraphs_added_at_the_same_place_all_survive() {
    let (_cloud, a, da, b, db) = pair();
    std::fs::write(da.join("main.tex"), format!("{DOC}doan cua An\n")).unwrap();
    std::fs::write(db.join("main.tex"), format!("{DOC}doan cua Binh\n")).unwrap();
    a.sync(&da);
    assert!(b.sync(&db).message.is_empty());
    a.sync(&da);
    for d in [&da, &db] {
        let got = read(d, "main.tex");
        assert!(got.contains("doan cua An") && got.contains("doan cua Binh"));
    }
}

#[test]
fn rewriting_the_same_words_keeps_the_other_version_as_a_copy() {
    let (_cloud, a, da, b, db) = pair();
    std::fs::write(da.join("main.tex"), DOC.replace("dong 3", "cau cua An")).unwrap();
    a.sync(&da);
    std::fs::write(db.join("main.tex"), DOC.replace("dong 3", "cau cua Binh")).unwrap();
    let st = b.sync(&db);
    assert_eq!(st.phase, SyncPhase::Idle);
    assert!(st.message.contains("main (an).tex"));
    a.sync(&da);
    for d in [&da, &db] {
        assert_eq!(read(d, "main.tex"), DOC.replace("dong 3", "cau cua Binh"));
        assert_eq!(
            read(d, "main (an).tex"),
            DOC.replace("dong 3", "cau cua An")
        );
    }
}

#[test]
fn typing_while_changes_arrive_is_not_overwritten() {
    let (cloud, a, da, b, db) = pair();
    std::fs::write(da.join("main.tex"), DOC.replace("dong 1", "dong 1 A")).unwrap();
    a.sync(&da);
    let file = db.join("main.tex");
    *cloud.on_download.lock().unwrap() = Some(Box::new(move || {
        std::fs::write(&file, DOC.replace("dong 5", "dong 5 dang go")).unwrap();
    }));
    b.sync(&db);
    let want = DOC
        .replace("dong 1", "dong 1 A")
        .replace("dong 5", "dong 5 dang go");
    assert_eq!(read(&db, "main.tex"), want);
    b.sync(&db);
    a.sync(&da);
    assert_eq!(read(&da, "main.tex"), want);
}

#[test]
fn a_file_typed_into_while_it_is_deleted_elsewhere_stays() {
    let (cloud, a, da, b, db) = pair();
    std::fs::write(da.join("phu.tex"), "x\n").unwrap();
    a.sync(&da);
    b.sync(&db);
    std::fs::remove_file(da.join("phu.tex")).unwrap();
    std::fs::write(da.join("main.tex"), DOC.replace("dong 1", "dong 1 A")).unwrap();
    a.sync(&da);
    let file = db.join("phu.tex");
    *cloud.on_download.lock().unwrap() = Some(Box::new(move || {
        std::fs::write(&file, "x\ndang go\n").unwrap();
    }));
    b.sync(&db);
    assert_eq!(read(&db, "phu.tex"), "x\ndang go\n");
}

#[test]
fn saving_an_old_copy_keeps_what_arrived_meanwhile() {
    use super::projects::save_merged;
    let (_cloud, a, da, b, db) = pair();
    let store = FsProjectStore::default();
    let opened = read(&db, "main.tex");
    std::fs::write(da.join("main.tex"), DOC.replace("dong 1", "dong 1 A")).unwrap();
    a.sync(&da);
    b.sync(&db);
    let typed = opened.replace("dong 5", "dong 5 B");
    let saved = save_merged(&store, &db, "main.tex", &typed, Some(&opened)).unwrap();
    let want = DOC
        .replace("dong 1", "dong 1 A")
        .replace("dong 5", "dong 5 B");
    assert_eq!((saved.text.as_str(), saved.merged), (want.as_str(), true));
    assert_eq!(read(&db, "main.tex"), want);
    b.sync(&db);
    a.sync(&da);
    assert_eq!(read(&da, "main.tex"), want);
    let plain = save_merged(&store, &db, "main.tex", "x\n", None).unwrap();
    assert_eq!((plain.text.as_str(), plain.merged), ("x\n", false));
}

#[test]
fn reordering_an_old_deck_keeps_a_slide_that_arrived_meanwhile() {
    use super::projects::save_merged;
    let (a, da, b, db) = deck_pair();
    let opened = read(&db, "deck.json");
    std::fs::write(da.join("slides/03-an.html"), "<h1>An</h1>\n").unwrap();
    std::fs::write(
        da.join("deck.json"),
        deck(&["slides/01.html", "slides/02.html", "slides/03-an.html"]),
    )
    .unwrap();
    a.sync(&da);
    b.sync(&db);
    let mine = deck(&["slides/02.html", "slides/01.html"]);
    save_merged(
        &FsProjectStore::default(),
        &db,
        "deck.json",
        &mine,
        Some(&opened),
    )
    .unwrap();
    assert_eq!(
        slides_of(&db),
        vec!["slides/02.html", "slides/01.html", "slides/03-an.html"]
    );
}

fn deck(slides: &[&str]) -> String {
    format!(
        "{}\n",
        serde_json::to_string_pretty(&serde_json::json!({ "title": "T", "slides": slides }))
            .unwrap()
    )
}

fn slides_of(dir: &Path) -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(&read(dir, "deck.json")).unwrap();
    v["slides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_string())
        .collect()
}

fn deck_pair() -> (Arc<SyncService>, PathBuf, Arc<SyncService>, PathBuf) {
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let da = project(DOC);
    let mut m = FsProjectStore::default().load(&da).unwrap();
    m.main = "deck.json".into();
    FsProjectStore::default().save(&da, &m).unwrap();
    std::fs::create_dir_all(da.join("slides")).unwrap();
    std::fs::write(da.join("slides/01.html"), "<h1>Mot</h1>\n<p>noi dung</p>\n").unwrap();
    std::fs::write(da.join("slides/02.html"), "<h1>Hai</h1>\n").unwrap();
    std::fs::write(
        da.join("deck.json"),
        deck(&["slides/01.html", "slides/02.html"]),
    )
    .unwrap();
    assert_eq!(a.link(&da).unwrap().phase, SyncPhase::Idle);
    let b = device(&cloud, "binh");
    let db = b.accept("inv_x", &temp(), "t").unwrap();
    (a, da, b, db)
}

#[test]
fn slides_added_by_two_people_all_stay_in_the_deck() {
    let (a, da, b, db) = deck_pair();
    std::fs::write(da.join("slides/03-an.html"), "<h1>An</h1>\n").unwrap();
    std::fs::write(
        da.join("deck.json"),
        deck(&["slides/01.html", "slides/02.html", "slides/03-an.html"]),
    )
    .unwrap();
    std::fs::write(db.join("slides/03-binh.html"), "<h1>Binh</h1>\n").unwrap();
    std::fs::write(
        db.join("deck.json"),
        deck(&["slides/01.html", "slides/03-binh.html", "slides/02.html"]),
    )
    .unwrap();
    a.sync(&da);
    b.sync(&db);
    a.sync(&da);
    let want = vec![
        "slides/01.html",
        "slides/03-binh.html",
        "slides/02.html",
        "slides/03-an.html",
    ];
    assert_eq!(slides_of(&da), want);
    assert_eq!(slides_of(&db), want);
}

#[test]
fn a_slide_two_people_rewrote_appears_twice_instead_of_losing_one() {
    let (a, da, b, db) = deck_pair();
    std::fs::write(
        da.join("slides/01.html"),
        "<h1>Mot</h1>\n<p>ban cua An</p>\n",
    )
    .unwrap();
    a.sync(&da);
    std::fs::write(
        db.join("slides/01.html"),
        "<h1>Mot</h1>\n<p>ban cua Binh</p>\n",
    )
    .unwrap();
    b.sync(&db);
    a.sync(&da);
    let want = vec!["slides/01.html", "slides/01 (an).html", "slides/02.html"];
    for d in [&da, &db] {
        assert_eq!(slides_of(d), want);
        assert!(read(d, "slides/01.html").contains("ban cua Binh"));
        assert!(read(d, "slides/01 (an).html").contains("ban cua An"));
    }
}

#[test]
fn viewer_takes_the_cloud_side_of_overlaps() {
    let (cloud, a, da, b, db) = pair();
    cloud
        .s
        .lock()
        .unwrap()
        .roles
        .insert("binh".into(), Role::Viewer);
    std::fs::write(da.join("main.tex"), DOC.replace("dong 3", "cau cua An")).unwrap();
    a.sync(&da);
    std::fs::write(
        db.join("main.tex"),
        DOC.replace("dong 3", "cau cua Binh")
            .replace("dong 1", "dong 1 B"),
    )
    .unwrap();
    b.sync(&db);
    assert_eq!(
        read(&db, "main.tex"),
        DOC.replace("dong 3", "cau cua An")
            .replace("dong 1", "dong 1 B")
    );
}

#[test]
fn deletes_propagate_and_binary_overlaps_keep_both_files() {
    let (_cloud, a, da, b, db) = pair();
    std::fs::write(da.join("anh.bin"), [0u8, 1, 2, 0]).unwrap();
    a.sync(&da);
    b.sync(&db);
    std::fs::write(da.join("anh.bin"), [0u8, 9, 9, 0]).unwrap();
    std::fs::write(db.join("anh.bin"), [0u8, 7, 7, 0]).unwrap();
    std::fs::remove_file(da.join("main.tex")).unwrap();
    a.sync(&da);
    let st = b.sync(&db);
    assert_eq!(st.phase, SyncPhase::Idle);
    assert!(!db.join("main.tex").exists());
    assert_eq!(
        std::fs::read(db.join("anh.bin")).unwrap(),
        vec![0u8, 7, 7, 0]
    );
    a.sync(&da);
    for d in [&da, &db] {
        assert_eq!(
            std::fs::read(d.join("anh.bin")).unwrap(),
            vec![0u8, 7, 7, 0]
        );
        assert_eq!(
            std::fs::read(d.join("anh (an).bin")).unwrap(),
            vec![0u8, 9, 9, 0]
        );
    }
}

#[test]
fn viewer_does_not_push() {
    let (cloud, a, da, _b, _db) = pair();
    cloud
        .s
        .lock()
        .unwrap()
        .roles
        .insert("an".into(), Role::Viewer);
    std::fs::write(da.join("main.tex"), "doi\n").unwrap();
    let st = a.sync(&da);
    assert_eq!(st.phase, SyncPhase::ReadOnly);
    assert_eq!(st.role, Some(Role::Viewer));
    assert!(!st.message.is_empty());
    assert_eq!(cloud.s.lock().unwrap().seq, 1);
}

#[test]
fn downloaded_blobs_are_verified() {
    let (cloud, a, da, b, db) = pair();
    std::fs::write(da.join("main.tex"), "moi\n").unwrap();
    a.sync(&da);
    let h: String = Sha256::digest(b"moi\n")
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    cloud.s.lock().unwrap().blobs.insert(h, b"hong".to_vec());
    assert_eq!(b.sync(&db).phase, SyncPhase::Error);
    assert_eq!(read(&db, "main.tex"), DOC);
}

#[test]
fn share_copies_picked_external_truth_and_keeps_paths_portable() {
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let da = project(DOC);
    let outside = temp();
    let code = outside.join("ma-nguon");
    std::fs::create_dir_all(code.join("node_modules/x")).unwrap();
    std::fs::create_dir_all(code.join("src")).unwrap();
    std::fs::write(code.join(".gitignore"), "*.bin\n").unwrap();
    std::fs::write(code.join("src/app.rs"), "fn main() {}").unwrap();
    std::fs::write(code.join("du-lieu.bin"), vec![0u8; 1000]).unwrap();
    std::fs::write(code.join("node_modules/x/i.js"), "x").unwrap();
    let note = outside.join("ghi-chu.md");
    std::fs::write(&note, "rieng").unwrap();
    let store = FsProjectStore::default();
    let mut m = store.load(&da).unwrap();
    for (id, p, kind) in [
        ("t-code", &code, crate::domain::project::EntryKind::Folder),
        ("t-note", &note, crate::domain::project::EntryKind::File),
    ] {
        m.truth.push(crate::domain::project::Truth {
            id: id.into(),
            kind,
            path: p.to_string_lossy().to_string(),
            ..Default::default()
        });
    }
    store.save(&da, &m).unwrap();

    let pv = a.preview(&da).unwrap();
    let code_item = pv.external.iter().find(|e| e.id == "t-code").unwrap();
    assert_eq!((code_item.files, code_item.bytes), (1, 12));
    assert_eq!(pv.external.len(), 2);

    assert_eq!(
        a.share(&da, &["t-code".into()]).unwrap().phase,
        SyncPhase::Idle
    );
    assert_eq!(read(&da, "sources/ma-nguon/src/app.rs"), "fn main() {}");
    assert!(!da.join("sources/ma-nguon/du-lieu.bin").exists());
    let m = store.load(&da).unwrap();
    assert!(m
        .truth
        .iter()
        .any(|t| t.id == "t-note" && t.path == note.to_string_lossy()));

    let b = device(&cloud, "binh");
    let db = b.accept("inv_x", &temp(), "t").unwrap();
    let mb = store.load(&db).unwrap();
    assert_eq!(mb.truth.len(), 2);
    let shared = mb.truth.iter().find(|t| t.id == "t-code").unwrap();
    assert!(!shared.inactive);
    assert_eq!(
        Path::new(&shared.path),
        db.join("sources/ma-nguon").as_path()
    );
    let left = mb.truth.iter().find(|t| t.id == "t-note").unwrap();
    assert!(left.inactive && left.path.is_empty());
    assert_eq!(left.label, "ghi-chu.md");
    assert_eq!(read(&db, "sources/ma-nguon/src/app.rs"), "fn main() {}");

    let mine = outside.join("ghi-chu-binh.md");
    std::fs::write(&mine, "cua binh").unwrap();
    std::fs::write(db.join("main.tex"), "b\n").unwrap();
    b.sync(&db);
    a.sync(&da);
    let m = store.load(&da).unwrap();
    assert_eq!(m.truth.len(), 2);
    let note_a = m.truth.iter().find(|t| t.id == "t-note").unwrap();
    assert!(!note_a.inactive && note_a.path == note.to_string_lossy());

    let mut mb = store.load(&db).unwrap();
    mb.apply(crate::domain::project::Change::AttachTruth {
        id: "t-note".into(),
        path: mine.to_string_lossy().to_string(),
        kind: crate::domain::project::EntryKind::File,
    });
    store.save(&db, &mb).unwrap();
    b.sync(&db);
    a.sync(&da);
    b.sync(&db);
    let mb = store.load(&db).unwrap();
    let attached = mb.truth.iter().find(|t| t.id == "t-note").unwrap();
    assert!(!attached.inactive && attached.path == mine.to_string_lossy());
    let m = store.load(&da).unwrap();
    assert_eq!(
        m.truth.iter().find(|t| t.id == "t-note").unwrap().path,
        note.to_string_lossy()
    );
    assert_eq!(read(&da, "main.tex"), "b\n");
}

#[test]
fn shared_knowledge_can_change_after_sharing() {
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let da = project(DOC);
    let outside = temp();
    let code = outside.join("ma-nguon");
    std::fs::create_dir_all(&code).unwrap();
    std::fs::write(code.join("app.rs"), "fn main() {}").unwrap();
    let note = outside.join("ghi-chu.md");
    std::fs::write(&note, "rieng").unwrap();
    let store = FsProjectStore::default();
    let mut m = store.load(&da).unwrap();
    for (id, p, kind) in [
        ("t-code", &code, crate::domain::project::EntryKind::Folder),
        ("t-note", &note, crate::domain::project::EntryKind::File),
    ] {
        m.truth.push(crate::domain::project::Truth {
            id: id.into(),
            kind,
            path: p.to_string_lossy().to_string(),
            ..Default::default()
        });
    }
    store.save(&da, &m).unwrap();
    a.share(&da, &["t-code".into()]).unwrap();

    let pv = a.preview(&da).unwrap();
    let shared = pv.external.iter().find(|e| e.id == "t-code").unwrap();
    assert!(shared.shared && shared.path == code.to_string_lossy() && shared.bytes == 12);
    assert!(
        !pv.external
            .iter()
            .find(|e| e.id == "t-note")
            .unwrap()
            .shared
    );

    let b = device(&cloud, "binh");
    let db = b.accept("inv_x", &temp(), "t").unwrap();
    assert!(store
        .load(&db)
        .unwrap()
        .truth
        .iter()
        .all(|t| t.origin.is_empty()));

    a.update_shared(&da, &["t-note".into()]).unwrap();
    let m = store.load(&da).unwrap();
    let c = m.truth.iter().find(|t| t.id == "t-code").unwrap();
    assert!(c.path == code.to_string_lossy() && c.origin.is_empty());
    assert!(!da.join("sources/ma-nguon").exists());
    assert!(code.join("app.rs").is_file());
    let n = m.truth.iter().find(|t| t.id == "t-note").unwrap();
    assert_eq!(n.origin, note.to_string_lossy());
    assert_eq!(read(&da, "sources/ghi-chu.md"), "rieng");

    b.sync(&db);
    let mb = store.load(&db).unwrap();
    let bc = mb.truth.iter().find(|t| t.id == "t-code").unwrap();
    assert!(bc.inactive && bc.label == "ma-nguon");
    let bn = mb.truth.iter().find(|t| t.id == "t-note").unwrap();
    assert!(!bn.inactive && bn.origin.is_empty());
    assert_eq!(read(&db, "sources/ghi-chu.md"), "rieng");

    a.sync(&da);
    let m = store.load(&da).unwrap();
    assert_eq!(
        m.truth.iter().find(|t| t.id == "t-note").unwrap().origin,
        note.to_string_lossy()
    );
}

fn sized(name: &str, bytes: u64) -> PathBuf {
    let p = temp().join(name);
    std::fs::File::create(&p).unwrap().set_len(bytes).unwrap();
    p
}

fn attach(da: &Path, id: &str, path: &Path) {
    let store = FsProjectStore::default();
    let mut m = store.load(da).unwrap();
    m.truth.push(crate::domain::project::Truth {
        id: id.into(),
        path: path.to_string_lossy().to_string(),
        ..Default::default()
    });
    store.save(da, &m).unwrap();
}

#[test]
fn share_refuses_over_the_limit() {
    use crate::domain::sync::{RESOURCE_LIMIT, SHARE_LIMIT};
    assert_eq!(SHARE_LIMIT, 200 * 1024 * 1024);
    assert_eq!(RESOURCE_LIMIT, 100 * 1024 * 1024);
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let da = project(DOC);
    let folder = temp().join("tai-lieu");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["a.dat", "b.dat"] {
        std::fs::File::create(folder.join(name))
            .unwrap()
            .set_len(RESOURCE_LIMIT / 2 + 1024)
            .unwrap();
    }
    attach(&da, "t-big", &folder);
    let ok_a = temp().join("vua-a");
    let ok_b = temp().join("vua-b");
    for d in [&ok_a, &ok_b] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::File::create(d.join("x.dat"))
            .unwrap()
            .set_len(RESOURCE_LIMIT * 3 / 5)
            .unwrap();
    }
    attach(&da, "t-ok-a", &ok_a);
    attach(&da, "t-ok-b", &ok_b);
    let preview = a.preview(&da).unwrap();
    assert_eq!(
        (preview.limit, preview.resource_limit),
        (SHARE_LIMIT, RESOURCE_LIMIT)
    );
    assert!(a.share(&da, &["t-big".into()]).is_err());
    assert!(FsProjectStore::default().read_sync_state(&da).is_none());
    assert_eq!(
        a.share(&da, &["t-ok-a".into(), "t-ok-b".into()])
            .unwrap()
            .phase,
        SyncPhase::Idle
    );
    let da = project(DOC);
    assert_eq!(a.share(&da, &[]).unwrap().phase, SyncPhase::Idle);
}

#[test]
fn own_files_and_resources_together_stay_under_the_project_limit() {
    use crate::domain::sync::{RESOURCE_LIMIT, SHARE_LIMIT};
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let da = project(DOC);
    for name in ["video-1.dat", "video-2.dat"] {
        std::fs::File::create(da.join(name))
            .unwrap()
            .set_len((SHARE_LIMIT - RESOURCE_LIMIT) / 2 + 1024)
            .unwrap();
    }
    attach(&da, "t-mid", &sized("vua.dat", RESOURCE_LIMIT - 1024));
    let err = a.share(&da, &["t-mid".into()]).unwrap_err().to_string();
    assert!(err.contains("200"), "{err}");
}

#[test]
#[ignore]
fn e2e_against_local_worker() {
    let tokens: Vec<String> = std::env::var("OFFICELLM_E2E_TOKENS")
        .expect("OFFICELLM_E2E_TOKENS=an,binh")
        .split(',')
        .map(String::from)
        .collect();
    let cloud: Arc<dyn ProjectCloud> =
        Arc::new(crate::infrastructure::cloud_api::HttpCloud::from_env());
    let dev = |token: &str| {
        let store: Arc<dyn ProjectStore> = Arc::new(FsProjectStore::default());
        let history = Arc::new(HistoryService::new(
            store.clone(),
            Arc::new(FsHistoryStore),
            Compilers::default(),
        ));
        let token = token.to_string();
        SyncService::new(
            store,
            Arc::new(FsHistoryStore),
            history,
            cloud.clone(),
            Arc::new(Quiet),
            Arc::new(move || Some(token.clone())),
            Arc::new(|_: &Path| false),
            Arc::new(NoWatch),
        )
    };
    let (a, b) = (dev(&tokens[0]), dev(&tokens[1]));
    let da = project(DOC);
    std::fs::write(da.join("anh.bin"), [0u8, 1, 2, 3]).unwrap();
    let long = "\\section{Dai}\n".repeat(3000);
    std::fs::write(da.join("dai.tex"), &long).unwrap();
    let st = a.share(&da, &[]).unwrap();
    assert_eq!(st.phase, SyncPhase::Idle, "{}", st.message);
    assert_eq!(st.role, Some(Role::Owner));
    let id = st.cloud_id.clone().unwrap();
    let inv = a.invite(&da, Role::Editor).unwrap();
    let db = b.accept(&inv.token, &temp(), "t").unwrap();
    let mut la = cloud.live(&tokens[0], &id, "an").unwrap();
    let mut lb = cloud.live(&tokens[1], &id, "binh").unwrap();
    let until = |c: &mut Box<dyn LiveConn>, hit: &dyn Fn(&LiveEvent) -> bool| {
        (0..20).any(|_| matches!(c.next(), Ok(e) if hit(&e)))
    };
    assert!(until(
        &mut la,
        &|e| matches!(e, LiveEvent::Presence(p) if p.iter().any(|x| x.device == "binh"))
    ));
    lb.send(r#"{"type":"focus","file":"main.tex"}"#).unwrap();
    assert!(until(&mut la, &|e| matches!(e, LiveEvent::Presence(p)
        if p.iter().any(|x| x.device == "binh" && x.file.as_deref() == Some("main.tex")))));
    assert_eq!(read(&db, "main.tex"), DOC);
    assert_eq!(read(&db, "dai.tex"), long);
    assert_eq!(
        std::fs::read(db.join("anh.bin")).unwrap(),
        vec![0u8, 1, 2, 3]
    );

    std::fs::write(da.join("main.tex"), DOC.replace("dong 1", "dong 1 A")).unwrap();
    std::fs::write(db.join("main.tex"), DOC.replace("dong 5", "dong 5 B")).unwrap();
    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    assert!(until(
        &mut lb,
        &|e| matches!(e, LiveEvent::Head { author: Some(w), .. } if !w.name.is_empty())
    ));
    drop(lb);
    assert!(until(
        &mut la,
        &|e| matches!(e, LiveEvent::Presence(p) if p.iter().all(|x| x.device != "binh"))
    ));
    let st = b.sync(&db);
    assert_eq!(st.phase, SyncPhase::Idle, "{}", st.message);
    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    let want = DOC
        .replace("dong 1", "dong 1 A")
        .replace("dong 5", "dong 5 B");
    assert_eq!(read(&da, "main.tex"), want);

    std::fs::write(da.join("main.tex"), "x A\n").unwrap();
    std::fs::write(db.join("main.tex"), "x B\n").unwrap();
    a.sync(&da);
    assert_eq!(b.sync(&db).phase, SyncPhase::Idle);
    assert_eq!(read(&db, "main.tex"), "x B\n");

    let m = a.members(&da).unwrap();
    assert_eq!(m.members.len(), 2);
    let m = a.set_role(&da, &m.members[1].id, Role::Viewer).unwrap();
    assert_eq!(m.members[1].role, Role::Viewer);
    assert!(a
        .list()
        .unwrap()
        .iter()
        .any(|p| Some(&p.id) == st.cloud_id.as_ref()));
    a.unlink(&da).unwrap();
    assert_eq!(a.status(&da).phase, SyncPhase::Off);
}

fn local_history(dir: &Path) -> Vec<crate::domain::history::VersionSummary> {
    HistoryService::new(
        Arc::new(FsProjectStore::default()),
        Arc::new(FsHistoryStore),
        Compilers::default(),
    )
    .list(dir)
}

#[test]
fn pulled_changes_are_credited_to_their_author() {
    let (_cloud, a, da, b, db) = pair();
    std::fs::write(da.join("main.tex"), DOC.replace("dong 2", "dong 2 A")).unwrap();
    a.sync(&da);
    b.sync(&db);
    let pulled = local_history(&db)
        .into_iter()
        .find(|v| v.origin == Origin::Sync)
        .unwrap();
    assert_eq!(pulled.author.unwrap().name, "an");
}

#[test]
fn checkpoints_name_the_signed_in_author_only_for_shared_projects() {
    let (_cloud, _a, da, _b, _db) = pair();
    let alone = project(DOC);
    let store: Arc<dyn ProjectStore> = Arc::new(FsProjectStore::default());
    let h = HistoryService::new(
        store.clone(),
        Arc::new(FsHistoryStore),
        Compilers::default(),
    );
    h.set_author(Arc::new(move |dir: &Path| {
        store.read_sync_state(dir)?;
        Some(Author {
            id: "u1".into(),
            name: "An".into(),
        })
    }));
    let cp = |label: &'static str| super::history::Checkpoint {
        origin: Origin::Manual,
        label,
        conv: None,
        author: None,
    };
    let shared = h.checkpoint(&da, cp("chia sẻ")).unwrap().unwrap();
    assert_eq!(shared.author.unwrap().name, "An");
    let own = h.checkpoint(&alone, cp("riêng")).unwrap().unwrap();
    assert!(own.author.is_none());
}

#[test]
fn an_overlapped_edit_can_be_taken_back_from_cloud_history() {
    let (_cloud, a, da, b, db) = pair();
    let theirs = DOC.replace("dong 3", "dong 3 A");
    std::fs::write(da.join("main.tex"), &theirs).unwrap();
    a.sync(&da);
    std::fs::write(db.join("main.tex"), DOC.replace("dong 3", "dong ba B")).unwrap();
    b.sync(&db);
    assert!(read(&db, "main.tex").contains("dong ba B"));

    let versions = b.cloud_versions(&db, 0, 50).unwrap().items;
    assert!(versions[0].current);
    assert_eq!(versions[0].author.as_ref().unwrap().name, "binh");
    let other = versions
        .iter()
        .find(|v| {
            v.author.as_ref().is_some_and(|x| x.name == "an") && v.file_count > 0 && !v.current
        })
        .unwrap();
    let files = b.cloud_files(&db, &other.id).unwrap();
    assert!(files
        .iter()
        .any(|f| f.path == "main.tex" && f.change == FileChange::Modified));
    let d = b.cloud_diff(&db, &other.id, "main.tex").unwrap();
    assert_eq!((d.added, d.removed), (1, 1));

    b.cloud_restore(&db, &other.id, Some("main.tex")).unwrap();
    assert_eq!(read(&db, "main.tex"), theirs);
    let last = local_history(&db).into_iter().next().unwrap();
    assert_eq!(last.origin, Origin::Restore);
    assert!(last.label.contains("an"));
    assert!(b.cloud_files(&db, "nope").is_err());
}

#[test]
fn blame_and_timeline_follow_who_changed_what() {
    let (_cloud, a, da, b, db) = pair();
    std::fs::write(da.join("main.tex"), DOC.replace("dong 2", "dong 2 A")).unwrap();
    a.sync(&da);
    b.sync(&db);
    std::fs::write(
        db.join("main.tex"),
        DOC.replace("dong 2", "dong 2 A")
            .replace("dong 4", "dong 4 B"),
    )
    .unwrap();
    b.sync(&db);
    std::fs::write(
        db.join("main.tex"),
        format!("{}dong 6 B\n", read(&db, "main.tex")),
    )
    .unwrap();

    let r = b.blame(&db, "main.tex").unwrap();
    let at = |line: usize| {
        let x = r.iter().find(|x| x.start <= line && line <= x.end).unwrap();
        x.stamp
            .author
            .as_ref()
            .map(|a| a.name.clone())
            .unwrap_or_default()
    };
    assert_eq!(at(1), "an");
    assert_eq!(at(2), "an");
    assert_eq!(at(4), "binh");
    assert_eq!(at(6), "");
    assert!(r.iter().any(|x| x.stamp.version.is_none() && x.start == 6));

    let page = b.timeline(&db, 0, 10).unwrap();
    assert!(!page.more);
    let t = page.items;
    assert_eq!(t.len(), 3);
    assert!(t[0].current);
    assert_eq!(t[0].author.as_ref().unwrap().name, "binh");
    assert_eq!(t[0].parent.as_deref(), Some(t[1].id.as_str()));
    let f = &t[0].files[0];
    assert_eq!((f.path.as_str(), f.added, f.removed), ("main.tex", 1, 1));
    assert_eq!(f.first_line, Some(4));
    assert!(f.preview.iter().any(|l| l.text.contains("dong 4 B")));
    assert_eq!(t[1].author.as_ref().unwrap().name, "an");
}

#[test]
fn timeline_and_cloud_history_load_in_pages() {
    let (_cloud, a, da, _b, _db) = pair();
    for i in 0..5 {
        std::fs::write(da.join("main.tex"), format!("{DOC}them {i}\n")).unwrap();
        a.sync(&da);
    }
    let first = a.timeline(&da, 0, 4).unwrap();
    assert_eq!(first.items.len(), 4);
    assert!(first.more);
    assert!(first.items[0].current);
    let rest = a.timeline(&da, 4, 4).unwrap();
    assert_eq!(rest.items.len(), 2);
    assert!(!rest.more);
    let ids: std::collections::HashSet<_> = first
        .items
        .iter()
        .chain(&rest.items)
        .map(|e| e.id.clone())
        .collect();
    assert_eq!(ids.len(), 6);
    assert!(rest
        .items
        .last()
        .unwrap()
        .files
        .iter()
        .any(|f| f.change == FileChange::Added));
    let v = a.cloud_versions(&da, 5, 5).unwrap();
    assert_eq!((v.items.len(), v.more), (1, false));
}

#[test]
fn blame_skips_versions_the_server_pruned() {
    let (cloud, a, da, _b, _db) = pair();
    std::fs::write(da.join("main.tex"), DOC.replace("dong 1", "dong 1 x")).unwrap();
    a.sync(&da);
    std::fs::write(
        da.join("main.tex"),
        DOC.replace("dong 1", "dong 1 x")
            .replace("dong 5", "dong 5 y"),
    )
    .unwrap();
    a.sync(&da);
    cloud.s.lock().unwrap().versions.remove("v2");
    let r = a.blame(&da, "main.tex").unwrap();
    let version = |line: usize| {
        r.iter()
            .find(|x| x.start <= line && line <= x.end)
            .and_then(|x| x.stamp.version.clone())
    };
    assert_eq!(version(5).as_deref(), Some("v3"));
    assert_eq!(version(1).as_deref(), Some("v3"));
    assert_eq!(version(2).as_deref(), Some("v1"));
}

const PNG_1X1: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

#[test]
fn a_cloned_project_builds_its_pdf() {
    use crate::ports::DocumentCompiler;
    use base64::Engine;
    if crate::infrastructure::system::which("tectonic").is_none() {
        return;
    }
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let da = project("\\documentclass{article}\n\\usepackage{graphicx}\n\\graphicspath{{hinh/}}\n\\begin{document}\n\\input{chuong/mot}\n\\includegraphics[width=1cm]{cham}\n\\end{document}\n");
    std::fs::create_dir_all(da.join("chuong")).unwrap();
    std::fs::write(da.join("chuong/mot.tex"), "Xin chao.\n").unwrap();
    std::fs::create_dir_all(da.join("hinh")).unwrap();
    let png = base64::engine::general_purpose::STANDARD
        .decode(PNG_1X1)
        .unwrap();
    std::fs::write(da.join("hinh/cham.png"), &png).unwrap();
    a.link(&da).unwrap();
    let b = device(&cloud, "binh");
    let db = b.accept("inv_x", &temp(), "k").unwrap();
    assert_eq!(std::fs::read(db.join("hinh/cham.png")).unwrap(), png);
    let m = FsProjectStore::default().load(&db).unwrap();
    let compiler = crate::infrastructure::tectonic::TectonicCompiler;
    let out = compiler.compile(&db, &m);
    assert!(out.ok, "{:?}\n{}", out.errors, out.log);
    assert!(compiler.output(&db, &m).is_file());
}

#[test]
fn each_machine_keeps_its_own_agents_guide() {
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let da = project(DOC);
    std::fs::write(da.join("AGENTS.md"), "guide of an: C:\\Users\\an\\src\n").unwrap();
    a.link(&da).unwrap();
    let b = device(&cloud, "binh");
    let db = b.accept("inv_x", &temp(), "k").unwrap();
    assert!(!db.join("AGENTS.md").exists());
    let seq = cloud.s.lock().unwrap().seq;
    std::fs::write(db.join("AGENTS.md"), "guide of binh: /Users/binh/src\n").unwrap();
    assert_eq!(b.sync(&db).phase, SyncPhase::Idle);
    std::fs::write(da.join("AGENTS.md"), "guide of an, rewritten\n").unwrap();
    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    assert_eq!(cloud.s.lock().unwrap().seq, seq);
    assert_eq!(read(&da, "AGENTS.md"), "guide of an, rewritten\n");
    assert_eq!(read(&db, "AGENTS.md"), "guide of binh: /Users/binh/src\n");
}

#[test]
fn rewriting_the_agents_guide_does_not_wake_sync() {
    let root = Path::new("/p");
    assert!(!super::sync::relevant(root, Path::new("/p/AGENTS.md")));
    assert!(super::sync::relevant(
        root,
        Path::new("/p/chuong/AGENTS.md")
    ));
    assert!(super::sync::relevant(root, Path::new("/p/main.tex")));
    assert!(!super::sync::relevant(root, Path::new("/p/build/main.pdf")));
    assert!(super::sync::relevant(
        root,
        Path::new("/p/.claude/plugins/uml/plugin.json")
    ));
    assert!(!super::sync::relevant(
        root,
        Path::new("/p/.claude/plugins/uml/bin/java")
    ));
    assert!(!super::sync::relevant(
        root,
        Path::new("/p/.claude/plugins/uml/platforms/windows-x86_64/bin/java.exe")
    ));
}

#[derive(Default)]
struct Moves(Mutex<Vec<crate::domain::sync::Transfer>>);
impl EventSink for Moves {
    fn chat(&self, _: &str, _: &ChatEvent) {}
    fn build(&self, _: &BuildState) {}
    fn transfer(&self, t: &crate::domain::sync::Transfer) {
        self.0.lock().unwrap().push(t.clone());
    }
}

#[test]
fn adding_knowledge_to_a_shared_project_reports_what_moves() {
    use crate::domain::sync::TransferKind;
    let cloud = Arc::new(FakeCloud::default());
    let up = Arc::new(Moves::default());
    let a = device_with(&cloud, "an", up.clone());
    let da = project(DOC);
    a.link(&da).unwrap();
    let down = Arc::new(Moves::default());
    let b = device_with(&cloud, "binh", down.clone());
    let db = b.accept("inv_x", &temp(), "k").unwrap();
    down.0.lock().unwrap().clear();

    let folder = temp().join("Tai lieu");
    std::fs::create_dir_all(&folder).unwrap();
    for (name, body) in [("a.md", "mot"), ("b.md", "hai"), ("c.md", "ba")] {
        std::fs::write(folder.join(name), body).unwrap();
    }
    attach(&da, "t-new", &folder);
    up.0.lock().unwrap().clear();
    a.update_shared(&da, &["t-new".into()]).unwrap();
    let sent = up.0.lock().unwrap().clone();
    let copies: Vec<&crate::domain::sync::Transfer> = sent
        .iter()
        .filter(|t| t.kind == TransferKind::Copy)
        .collect();
    assert_eq!(copies.len(), 3);
    assert!(copies
        .iter()
        .all(|t| t.item.as_deref() == Some("t-new") && t.total == 3));
    let uploads: Vec<&str> = sent
        .iter()
        .filter(|t| t.kind == TransferKind::Upload && !t.path.is_empty())
        .map(|t| t.path.as_str())
        .collect();
    assert!(
        uploads.iter().any(|p| p.starts_with("sources/Tai lieu/")),
        "{uploads:?}"
    );
    assert_eq!(sent.last().unwrap().kind, TransferKind::Idle);
    assert!(sent.iter().all(|t| t.project == da.to_string_lossy()));

    b.sync(&db);
    let got = down.0.lock().unwrap().clone();
    let downloads: Vec<(&str, usize, usize)> = got
        .iter()
        .filter(|t| t.kind == TransferKind::Download)
        .map(|t| (t.path.as_str(), t.done, t.total))
        .collect();
    assert!(downloads.len() >= 3, "{downloads:?}");
    assert!(
        downloads
            .iter()
            .filter(|(p, _, _)| p.starts_with("sources/Tai lieu/"))
            .count()
            >= 3
    );
    assert_eq!(got.last().unwrap().kind, TransferKind::Idle);
    assert_eq!(read(&db, "sources/Tai lieu/b.md"), "hai");
}

fn folder_of(n: usize) -> PathBuf {
    let folder = temp().join("Kho");
    std::fs::create_dir_all(&folder).unwrap();
    for i in 0..n {
        std::fs::write(folder.join(format!("{i}.md")), format!("tep {i}")).unwrap();
    }
    folder
}

#[test]
fn heavy_knowledge_is_announced_before_its_files_arrive() {
    let (cloud, a, da, b, db) = pair();
    attach(&da, "t-kho", &folder_of(14));
    cloud.uploads_down.store(true, Ordering::SeqCst);
    assert_eq!(
        a.update_shared(&da, &["t-kho".into()]).unwrap().phase,
        SyncPhase::Offline
    );
    let announced = {
        let s = cloud.s.lock().unwrap();
        s.versions[s.head.as_ref().unwrap()].clone()
    };
    assert_eq!(announced.meta.incoming.len(), 1);
    assert_eq!(announced.meta.incoming[0].path, "sources/Kho");
    assert_eq!(announced.meta.incoming[0].files, 14);
    assert!(announced.files.keys().all(|p| !p.starts_with("sources/")));
    assert!(announced.meta.truth.iter().any(|t| t.id == "t-kho"));

    let waiting = b.sync(&db);
    assert_eq!(waiting.incoming.len(), 1);
    assert_eq!(waiting.incoming[0].files, 14);
    let mb = FsProjectStore::default().load(&db).unwrap();
    assert!(mb.truth.iter().any(|t| t.id == "t-kho"));
    assert!(!db.join("sources/Kho/0.md").exists());

    cloud.uploads_down.store(false, Ordering::SeqCst);
    cloud.slow.store(true, Ordering::SeqCst);
    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    assert!(cloud.peak.load(Ordering::SeqCst) > 1);
    let done = b.sync(&db);
    assert!(done.incoming.is_empty());
    assert_eq!(read(&db, "sources/Kho/13.md"), "tep 13");
    let s = cloud.s.lock().unwrap();
    assert!(s.versions[s.head.as_ref().unwrap()]
        .meta
        .incoming
        .is_empty());
}

#[test]
fn small_changes_go_up_in_one_version() {
    let (cloud, a, da, _, _) = pair();
    let before = cloud.s.lock().unwrap().seq;
    std::fs::write(da.join("main.tex"), "moi\n").unwrap();
    a.sync(&da);
    let s = cloud.s.lock().unwrap();
    assert_eq!(s.seq, before + 1);
    assert!(s.versions[s.head.as_ref().unwrap()]
        .meta
        .incoming
        .is_empty());
}

#[test]
fn knowledge_an_editor_adds_is_shared_automatically() {
    let (_, a, da, b, db) = pair();
    let folder = folder_of(3);
    attach(&db, "t-binh", &folder);
    assert_eq!(b.sync(&db).phase, SyncPhase::Idle);
    assert_eq!(read(&db, "sources/Kho/2.md"), "tep 2");
    let mb = FsProjectStore::default().load(&db).unwrap();
    let t = mb.truth.iter().find(|t| t.id == "t-binh").unwrap();
    assert_eq!(Path::new(&t.path), db.join("sources/Kho").as_path());
    assert_eq!(t.origin, folder.to_string_lossy());
    a.sync(&da);
    assert_eq!(read(&da, "sources/Kho/0.md"), "tep 0");
    let ma = FsProjectStore::default().load(&da).unwrap();
    assert!(ma.truth.iter().any(|t| t.id == "t-binh" && !t.inactive));
}

#[test]
fn knowledge_left_out_on_purpose_stays_out() {
    let (cloud, a, da, _, _) = pair();
    attach(&da, "t-kho", &folder_of(2));
    a.update_shared(&da, &[]).unwrap();
    a.sync(&da);
    assert!(!da.join("sources").exists());
    let s = cloud.s.lock().unwrap();
    assert!(s.versions[s.head.as_ref().unwrap()]
        .files
        .keys()
        .all(|p| !p.starts_with("sources/")));
}

#[test]
fn a_viewer_without_changes_stays_in_sync() {
    let (cloud, _, _, b, db) = pair();
    cloud
        .s
        .lock()
        .unwrap()
        .roles
        .insert("binh".into(), Role::Viewer);
    assert_eq!(b.sync(&db).phase, SyncPhase::Idle);
}

#[test]
fn an_editor_cut_to_viewer_sees_edits_blocked_and_can_fork() {
    let (cloud, a, da, b, db) = pair();
    let note = temp().join("ghi-chu.md");
    std::fs::write(&note, "ngoai").unwrap();
    attach(&db, "t-own", &note);
    b.sync(&db);
    cloud
        .s
        .lock()
        .unwrap()
        .roles
        .insert("binh".into(), Role::Viewer);
    std::fs::write(db.join("main.tex"), "ban cua binh\n").unwrap();
    let st = b.sync(&db);
    assert_eq!(st.phase, SyncPhase::ReadOnly);
    assert!(!st.message.is_empty());
    let before = cloud.s.lock().unwrap().seq;

    let mine = b.fork(&db).unwrap();
    assert_ne!(mine, db);
    assert_eq!(read(&mine, "main.tex"), "ban cua binh\n");
    assert_eq!(read(&mine, "sources/ghi-chu.md"), "ngoai");
    assert!(!mine.join(".officellm/sync.json").exists());
    assert!(!mine.join(".officellm/history").exists());
    let store = FsProjectStore::default();
    let (old, new) = (store.load(&db).unwrap(), store.load(&mine).unwrap());
    assert_ne!(old.id, new.id);
    assert_ne!(old.name, new.name);
    let t = new.truth.iter().find(|t| t.id == "t-own").unwrap();
    assert_eq!(
        Path::new(&t.path),
        mine.join("sources/ghi-chu.md").as_path()
    );
    assert_eq!(b.status(&mine).phase, SyncPhase::Off);
    assert_eq!(read(&db, "main.tex"), "ban cua binh\n");
    assert_eq!(cloud.s.lock().unwrap().seq, before);
    a.sync(&da);
    assert_eq!(read(&da, "main.tex"), DOC);
}

#[test]
fn reordered_knowledge_does_not_bounce_between_machines() {
    let (cloud, a, da, b, db) = pair();
    let outside = temp();
    let note = outside.join("ghi-chu.md");
    std::fs::write(&note, "a").unwrap();
    let doc = outside.join("tai-lieu.md");
    std::fs::write(&doc, "b").unwrap();
    attach(&da, "t-note", &note);
    attach(&da, "t-doc", &doc);
    a.update_shared(&da, &["t-doc".into()]).unwrap();
    b.sync(&db);
    let mine = temp().join("cua-binh.md");
    std::fs::write(&mine, "c").unwrap();
    let store = FsProjectStore::default();
    let mut mb = store.load(&db).unwrap();
    mb.apply(crate::domain::project::Change::AttachTruth {
        id: "t-note".into(),
        path: mine.to_string_lossy().to_string(),
        kind: crate::domain::project::EntryKind::File,
    });
    store.save(&db, &mb).unwrap();
    for _ in 0..3 {
        b.sync(&db);
        a.sync(&da);
    }
    let settled = cloud.s.lock().unwrap().seq;
    for _ in 0..4 {
        b.sync(&db);
        a.sync(&da);
    }
    assert_eq!(cloud.s.lock().unwrap().seq, settled);
}

fn rich_project() -> (Arc<FakeCloud>, Arc<SyncService>, PathBuf) {
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let da = project(DOC);
    for (p, body) in [
        (
            ".claude/skills/ky-nang-a/SKILL.md",
            "---\nname: ky-nang-a\n---\n",
        ),
        (
            ".claude/skills/ky-nang-b/SKILL.md",
            "---\nname: ky-nang-b\n---\n",
        ),
        (
            ".claude/plugins/uml/plugin.json",
            "{\"name\":\"uml\",\"api\":1}",
        ),
        (".claude/plugins/uml/scripts/run.mjs", "console.log(1)"),
        (".claude/plugins/uml/bin/tool", "chi o may An"),
        (
            ".claude/plugins/uml/platforms/windows-x86_64/bin/tool.exe",
            "ban Windows",
        ),
        ("hinh/so-do.png", "png"),
    ] {
        let f = da.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, body).unwrap();
    }
    attach(&da, "t-x", &folder_of(3));
    let note = temp().join("rieng.md");
    std::fs::write(&note, "chi o may An").unwrap();
    attach(&da, "t-rieng", &note);
    assert_eq!(a.link(&da).unwrap().phase, SyncPhase::Idle);
    a.update_shared(&da, &["t-x".into()]).unwrap();
    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    (cloud, a, da)
}

fn head_of(cloud: &FakeCloud) -> CloudVersion {
    let s = cloud.s.lock().unwrap();
    s.versions[s.head.as_ref().unwrap()].clone()
}

fn everything_is_there(cloud: &FakeCloud) {
    let v = head_of(cloud);
    for p in [
        "main.tex",
        ".claude/skills/ky-nang-a/SKILL.md",
        ".claude/skills/ky-nang-b/SKILL.md",
        ".claude/plugins/uml/plugin.json",
        ".claude/plugins/uml/scripts/run.mjs",
        "hinh/so-do.png",
        "sources/Kho/2.md",
    ] {
        assert!(
            v.files.contains_key(p),
            "{p} missing from {:?}",
            v.files.keys()
        );
    }
    assert!(!v.files.contains_key(".claude/plugins/uml/bin/tool"));
    assert!(!v.files.keys().any(|k| k.contains("/platforms/")));
    let ids: Vec<&str> = v.meta.truth.iter().map(|t| t.id.as_str()).collect();
    assert!(ids.contains(&"t-x") && ids.contains(&"t-rieng"), "{ids:?}");
}

#[test]
fn a_new_member_never_uploads_an_empty_project_over_the_team() {
    let (cloud, a, da) = rich_project();
    everything_is_there(&cloud);
    let before = cloud.s.lock().unwrap().seq;

    let b = device(&cloud, "binh");
    let db = b.accept("inv_x", &temp(), "k").unwrap();
    assert_eq!(b.sync(&db).phase, SyncPhase::Idle);
    assert_eq!(cloud.s.lock().unwrap().seq, before);
    everything_is_there(&cloud);
    assert_eq!(
        read(&db, ".claude/plugins/uml/scripts/run.mjs"),
        "console.log(1)"
    );
    assert_eq!(read(&db, "sources/Kho/1.md"), "tep 1");

    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    everything_is_there(&cloud);
    assert_eq!(
        read(&da, ".claude/skills/ky-nang-b/SKILL.md"),
        "---\nname: ky-nang-b\n---\n"
    );
    let ma = FsProjectStore::default().load(&da).unwrap();
    assert_eq!(ma.truth.len(), 2);
}

#[test]
fn the_manifest_arrives_before_any_file() {
    let (cloud, _a, _da) = rich_project();
    let b = device(&cloud, "binh");
    let db = b.begin_accept("inv_x", &temp(), "k").unwrap();
    let m = FsProjectStore::default().load(&db).unwrap();
    let ids: Vec<&str> = m.truth.iter().map(|t| t.id.as_str()).collect();
    assert!(ids.contains(&"t-x") && ids.contains(&"t-rieng"), "{ids:?}");
    assert!(!db.join("main.tex").exists());
    let st = b.status(&db);
    assert!(st.joining);
}

#[test]
fn a_joining_member_never_pushes_even_after_local_edits() {
    let (cloud, _a, _da) = rich_project();
    let before = cloud.s.lock().unwrap().seq;
    let b = device(&cloud, "binh");
    let db = b.begin_accept("inv_x", &temp(), "k").unwrap();
    std::fs::write(db.join("main.tex"), "cua Binh").unwrap();
    std::fs::write(db.join("moi.tex"), "moi").unwrap();
    assert_eq!(b.sync(&db).phase, SyncPhase::Idle);
    assert_eq!(cloud.s.lock().unwrap().seq, before);
    assert_eq!(read(&db, "main.tex"), DOC);
    everything_is_there(&cloud);
}

#[test]
fn an_emptied_folder_is_refused_instead_of_pushed() {
    let (cloud, _a, _da) = rich_project();
    let b = device(&cloud, "binh");
    let db = b.accept("inv_x", &temp(), "k").unwrap();
    let before = cloud.s.lock().unwrap().seq;
    for e in std::fs::read_dir(&db).unwrap() {
        let p = e.unwrap().path();
        if p.file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with('.'))
            && !p.ends_with(".claude")
        {
            continue;
        }
        if p.is_dir() {
            std::fs::remove_dir_all(&p).unwrap();
        } else if !p.ends_with("officellm.json") {
            std::fs::remove_file(&p).unwrap();
        }
    }
    assert_eq!(b.sync(&db).phase, SyncPhase::Error);
    assert_eq!(cloud.s.lock().unwrap().seq, before);
    everything_is_there(&cloud);
}

#[test]
fn removed_knowledge_leaves_the_cloud_and_every_member() {
    let (cloud, a, da) = rich_project();
    let b = device(&cloud, "binh");
    let db = b.accept("inv_x", &temp(), "k").unwrap();
    assert_eq!(read(&db, "sources/Kho/1.md"), "tep 1");

    let store = FsProjectStore::default();
    let mut m = store.load(&da).unwrap();
    let kho = m.truth.iter().find(|t| t.id == "t-x").unwrap().path.clone();
    std::fs::remove_dir_all(&kho).unwrap();
    m.truth.retain(|t| t.id != "t-x");
    store.save(&da, &m).unwrap();
    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    let head = head_of(&cloud);
    assert!(
        head.files.keys().all(|p| !p.starts_with("sources/Kho/")),
        "{:?}",
        head.files.keys()
    );
    assert!(head.meta.truth.iter().all(|t| t.id != "t-x"));

    assert_eq!(b.sync(&db).phase, SyncPhase::Idle);
    assert!(!db.join("sources/Kho").exists());
    let mb = store.load(&db).unwrap();
    assert!(mb.truth.iter().all(|t| t.id != "t-x"));
    assert_eq!(read(&db, "main.tex"), DOC);
}

#[test]
fn comments_travel_between_devices_and_keep_their_author() {
    let (cloud, a, da, b, db) = pair();
    a.add_comment(&da, "main.tex", 3, "dong 3", "Chỗ này cần ví dụ.")
        .expect("commenter-side owners can comment");
    let seen = b.comments(&db, None).unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].line, 3);
    assert_eq!(seen[0].author.name, "an");
    assert_eq!(seen[0].quote, "dong 3");
    assert_eq!(b.comments(&db, Some("khac.tex")).unwrap().len(), 0);
    assert_eq!(b.comments(&db, Some("main.tex")).unwrap().len(), 1);
    assert!(cloud.s.lock().unwrap().comments.len() == 1);
}

#[test]
fn viewers_read_comments_but_cannot_write_them() {
    let (cloud, _a, _da, b, db) = pair();
    cloud
        .s
        .lock()
        .unwrap()
        .roles
        .insert("binh".into(), Role::Viewer);
    assert!(b.add_comment(&db, "main.tex", 1, "", "x").is_err());
    assert!(b.seen(ID).is_ok());
    assert_eq!(b.comments(&db, None).unwrap().len(), 0);

    cloud
        .s
        .lock()
        .unwrap()
        .roles
        .insert("binh".into(), Role::Commenter);
    assert!(b.add_comment(&db, "main.tex", 1, "", "Góp ý").is_ok());
    assert_eq!(b.comments(&db, None).unwrap().len(), 1);
}

#[test]
fn only_the_author_edits_a_comment_and_the_owner_may_still_delete_it() {
    let (cloud, a, da, b, db) = pair();
    let mine = b
        .add_comment(&db, "main.tex", 2, "dong 2", "Bản nháp")
        .unwrap();
    assert!(a
        .edit_comment(&da, &mine.id, Some("viết lại"), None)
        .is_err());
    assert!(!a.comments(&da, None).unwrap()[0].body.is_empty());
    assert!(a.edit_comment(&da, &mine.id, None, Some(true)).is_ok());
    assert!(a.comments(&da, None).unwrap()[0].resolved);
    assert!(a.delete_comment(&da, &mine.id).is_ok());
    assert!(cloud.s.lock().unwrap().comments.is_empty());
    assert!(b.delete_comment(&db, &mine.id).is_err());
}

#[test]
fn the_owner_lists_and_revokes_invite_codes() {
    let (cloud, a, da, b, db) = pair();
    let made = a.invite(&da, Role::Commenter).unwrap();
    let listed = a.invites(&da).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, made.id);
    assert_eq!(listed[0].role, Role::Commenter);
    assert!(b.invites(&db).is_err());
    assert!(b.revoke_invite(&db, &made.id).is_err());
    assert!(a.revoke_invite(&da, &made.id).unwrap().is_empty());
    assert!(cloud.s.lock().unwrap().invites.is_empty());
}

#[test]
fn marking_a_project_seen_records_the_moment() {
    let (cloud, a, da, b, db) = pair();
    assert!(a.seen(ID).is_ok());
    let _ = (&da, &db);
    assert!(cloud.s.lock().unwrap().seen.contains_key("an"));
    assert!(b.seen(ID).is_ok());
}

#[test]
fn an_older_app_that_cannot_see_plugins_does_not_delete_them() {
    use crate::ports::ProjectCloud;
    let (cloud, a, da) = rich_project();
    let plugin = ".claude/plugins/uml/plugin.json";
    assert!(head_of(&cloud).files.contains_key(plugin));
    cloud
        .s
        .lock()
        .unwrap()
        .roles
        .insert("cu".into(), Role::Editor);

    let head = head_of(&cloud);
    let mut files = head.files.clone();
    files.retain(|p, _| !p.starts_with(".claude/plugins/"));
    let mut meta = head.meta.clone();
    meta.format = 0;
    cloud
        .commit("cu", "", Some(&head.id), "", &meta, &files)
        .unwrap();
    let after_old = cloud.s.lock().unwrap().seq;

    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    assert_eq!(read(&da, plugin), "{\"name\":\"uml\",\"api\":1}");
    assert_eq!(
        read(&da, ".claude/plugins/uml/scripts/run.mjs"),
        "console.log(1)"
    );
    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    assert_eq!(cloud.s.lock().unwrap().seq, after_old);

    std::fs::write(da.join("main.tex"), "sua tiep").unwrap();
    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    assert!(head_of(&cloud).files.contains_key(plugin));
    assert_eq!(
        head_of(&cloud).meta.format,
        crate::domain::sync::SYNC_FORMAT
    );
}

#[test]
fn a_current_app_can_still_remove_a_plugin_for_everyone() {
    let (cloud, a, da) = rich_project();
    let b = device(&cloud, "binh");
    let db = b.accept("inv_x", &temp(), "k").unwrap();
    assert_eq!(
        read(&db, ".claude/plugins/uml/plugin.json"),
        "{\"name\":\"uml\",\"api\":1}"
    );
    std::fs::remove_dir_all(da.join(".claude/plugins/uml")).unwrap();
    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    assert_eq!(b.sync(&db).phase, SyncPhase::Idle);
    assert!(!db.join(".claude/plugins/uml/plugin.json").exists());
}

#[test]
fn a_lost_shared_folder_comes_back_from_the_cloud() {
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let da = project(DOC);
    let code = temp().join("ma-nguon");
    std::fs::create_dir_all(code.join("src")).unwrap();
    std::fs::write(code.join("src/app.rs"), "fn main() {}").unwrap();
    let store = FsProjectStore::default();
    let mut m = store.load(&da).unwrap();
    m.truth.push(crate::domain::project::Truth {
        id: "t-code".into(),
        kind: crate::domain::project::EntryKind::Folder,
        path: code.to_string_lossy().to_string(),
        ..Default::default()
    });
    store.save(&da, &m).unwrap();
    assert_eq!(
        a.share(&da, &["t-code".into()]).unwrap().phase,
        SyncPhase::Idle
    );
    assert_eq!(read(&da, "sources/ma-nguon/src/app.rs"), "fn main() {}");

    std::fs::remove_dir_all(da.join("sources/ma-nguon")).unwrap();
    std::fs::write(da.join("main.tex"), "moi\n").unwrap();
    assert_eq!(a.sync(&da).phase, SyncPhase::Idle);
    assert_eq!(read(&da, "sources/ma-nguon/src/app.rs"), "fn main() {}");

    let b = device(&cloud, "binh");
    let db = b.accept("inv_x", &temp(), "t").unwrap();
    assert_eq!(read(&db, "sources/ma-nguon/src/app.rs"), "fn main() {}");
    assert_eq!(read(&db, "main.tex"), "moi\n");
}

#[test]
fn the_same_knowledge_attached_on_two_machines_stays_one_row() {
    let (cloud, a, da, b, db) = pair();
    let mine_a = temp().join("tham-khao.md");
    std::fs::write(&mine_a, "ban cua an").unwrap();
    let mine_b = temp().join("Tham-Khao.md");
    std::fs::write(&mine_b, "ban cua binh").unwrap();
    attach(&da, "t-zz-an", &mine_a);
    a.update_shared(&da, &[]).unwrap();
    attach(&db, "t-aa-binh", &mine_b);
    b.update_shared(&db, &[]).unwrap();
    for _ in 0..3 {
        a.sync(&da);
        b.sync(&db);
    }
    let store = FsProjectStore::default();
    for (dir, path) in [(&da, &mine_a), (&db, &mine_b)] {
        let m = store.load(dir).unwrap();
        let rows: Vec<_> = m
            .truth
            .iter()
            .filter(|t| t.name().eq_ignore_ascii_case("tham-khao.md"))
            .collect();
        assert_eq!(rows.len(), 1, "{:?}", m.truth);
        assert_eq!(rows[0].id, "t-aa-binh");
        assert!(!rows[0].inactive);
        assert_eq!(Path::new(&rows[0].path), path.as_path());
    }
    let settled = cloud.s.lock().unwrap().seq;
    for _ in 0..4 {
        a.sync(&da);
        b.sync(&db);
    }
    assert_eq!(cloud.s.lock().unwrap().seq, settled);
    let head = head_of(&cloud);
    assert_eq!(head.meta.truth.len(), 1, "{:?}", head.meta.truth);
}

#[test]
fn different_knowledge_order_on_each_machine_makes_no_new_versions() {
    let (cloud, a, da, b, db) = pair();
    let outside = temp();
    for (i, name) in ["mot.md", "hai.md", "ba.md"].iter().enumerate() {
        let p = outside.join(name);
        std::fs::write(&p, name).unwrap();
        let store = FsProjectStore::default();
        let mut m = store.load(&da).unwrap();
        m.truth.push(crate::domain::project::Truth {
            id: format!("t-{i}"),
            path: p.to_string_lossy().to_string(),
            added: 10 - i as u64,
            ..Default::default()
        });
        store.save(&da, &m).unwrap();
    }
    a.update_shared(&da, &["t-1".into()]).unwrap();
    for _ in 0..3 {
        a.sync(&da);
        b.sync(&db);
    }
    let settled = cloud.s.lock().unwrap().seq;
    for _ in 0..4 {
        b.sync(&db);
        a.sync(&da);
    }
    assert_eq!(cloud.s.lock().unwrap().seq, settled);
}

#[test]
fn twins_left_by_an_older_version_fold_on_the_next_sync() {
    let (_, a, da, _, _) = pair();
    let mine = temp().join("tham-khao");
    std::fs::create_dir_all(&mine).unwrap();
    let store = FsProjectStore::default();
    let mut m = store.load(&da).unwrap();
    for t in [
        crate::domain::project::Truth {
            id: "t-mine".into(),
            kind: crate::domain::project::EntryKind::Folder,
            path: mine.to_string_lossy().to_string(),
            description: "cua toi".into(),
            ..Default::default()
        },
        crate::domain::project::Truth {
            id: "t-from-binh".into(),
            kind: crate::domain::project::EntryKind::Folder,
            label: "tham-khao".into(),
            inactive: true,
            ..Default::default()
        },
    ] {
        m.truth.push(t);
    }
    store.save(&da, &m).unwrap();
    a.update_shared(&da, &[]).unwrap();
    a.sync(&da);
    let m = store.load(&da).unwrap();
    assert_eq!(m.truth.len(), 1, "{:?}", m.truth);
    assert_eq!(m.truth[0].id, "t-from-binh");
    assert!(!m.truth[0].inactive);
    assert_eq!(Path::new(&m.truth[0].path), mine.as_path());
    assert_eq!(m.truth[0].description, "cua toi");
}

#[test]
fn link_sharing_uploads_the_latest_build_once_per_change() {
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let dir = project(DOC);
    a.link(&dir).unwrap();
    std::fs::create_dir_all(dir.join("build")).unwrap();
    std::fs::write(dir.join("build/main.pdf"), "pdf v1").unwrap();
    assert_eq!(a.sync(&dir).phase, SyncPhase::Idle);
    assert!(cloud.s.lock().unwrap().share_builds.is_empty());

    a.set_link_share(&dir, true).unwrap();
    assert_eq!(
        cloud.s.lock().unwrap().share_builds,
        [("pdf".to_string(), "pdf v1".to_string())]
    );
    a.sync(&dir);
    assert_eq!(cloud.s.lock().unwrap().share_builds.len(), 1);

    std::fs::write(dir.join("build/main.pdf"), "pdf v2").unwrap();
    a.sync(&dir);
    let builds = cloud.s.lock().unwrap().share_builds.clone();
    assert_eq!(builds.last().unwrap().1, "pdf v2");
    assert_eq!(builds.len(), 2);
}

#[test]
fn paused_sync_keeps_the_link_and_resumes() {
    let (_cloud, a, da, b, db) = pair();
    let cloud = a.status(&da).cloud_id;
    assert_eq!(a.pause(&da, true).unwrap().phase, SyncPhase::Paused);
    std::fs::write(da.join("main.tex"), "paused edit\n").unwrap();
    assert_eq!(a.sync(&da).phase, SyncPhase::Paused);
    assert_eq!(a.status(&da).cloud_id, cloud);
    b.sync(&db);
    assert_ne!(read(&db, "main.tex"), "paused edit\n");
    assert_eq!(a.pause(&da, false).unwrap().phase, SyncPhase::Idle);
    b.sync(&db);
    assert_eq!(read(&db, "main.tex"), "paused edit\n");
}
