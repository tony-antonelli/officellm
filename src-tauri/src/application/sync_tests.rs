use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::history::HistoryService;
use super::registry::Compilers;
use super::sync::SyncService;
use crate::domain::build::BuildState;
use crate::domain::chat::ChatEvent;
use crate::domain::history::{FileChange, FileMap, Origin};
use crate::domain::project::Manifest;
use crate::domain::sync::{
    Author, CloudProject, CloudVersion, Invite, Members, Role, SyncMeta, SyncPhase, MARK_LOCAL,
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
    seq: u64,
}

#[derive(Default)]
struct FakeCloud {
    s: Mutex<Server>,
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
        self.s
            .lock()
            .unwrap()
            .blobs
            .insert(hash.into(), bytes.to_vec());
        Ok(())
    }
    fn download(&self, _: &str, _: &str, hash: &str) -> CloudResult<Vec<u8>> {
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
    fn invite(&self, _: &str, _: &str, role: Role) -> CloudResult<Invite> {
        Ok(Invite {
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

fn device(cloud: &Arc<FakeCloud>, user: &str) -> Arc<SyncService> {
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
        Arc::new(Quiet),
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
    let db = b.accept("inv_x", &temp()).unwrap();
    (cloud, a, da, b, db)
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
fn same_line_edits_keep_the_later_writer() {
    let (cloud, a, da, b, db) = pair();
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
    assert!(st.conflicts.is_empty());
    assert!(st.message.contains("main.tex"));
    let want = DOC
        .replace("dong 3", "dong 3 B")
        .replace("dong 5", "dong 5 B");
    assert_eq!(read(&db, "main.tex"), want);
    assert!(!read(&db, "main.tex").contains(MARK_LOCAL));
    assert_eq!(cloud.s.lock().unwrap().seq, 3);
    a.sync(&da);
    assert_eq!(read(&da, "main.tex"), want);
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
    std::fs::write(da.join("main.tex"), DOC.replace("dong 3", "dong 3 A")).unwrap();
    a.sync(&da);
    std::fs::write(
        db.join("main.tex"),
        DOC.replace("dong 3", "dong 3 B")
            .replace("dong 1", "dong 1 B"),
    )
    .unwrap();
    b.sync(&db);
    assert_eq!(
        read(&db, "main.tex"),
        DOC.replace("dong 3", "dong 3 A")
            .replace("dong 1", "dong 1 B")
    );
}

#[test]
fn deletes_propagate_and_binary_overlaps_keep_the_later_writer() {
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
    assert_eq!(
        std::fs::read(da.join("anh.bin")).unwrap(),
        vec![0u8, 7, 7, 0]
    );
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
    assert_eq!(st.phase, SyncPhase::Idle);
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
    assert_eq!(read(&da, "tri-thuc/ma-nguon/src/app.rs"), "fn main() {}");
    assert!(!da.join("tri-thuc/ma-nguon/du-lieu.bin").exists());
    let m = store.load(&da).unwrap();
    assert!(m
        .truth
        .iter()
        .any(|t| t.id == "t-note" && t.path == note.to_string_lossy()));

    let b = device(&cloud, "binh");
    let db = b.accept("inv_x", &temp()).unwrap();
    let mb = store.load(&db).unwrap();
    assert_eq!(mb.truth.len(), 2);
    let shared = mb.truth.iter().find(|t| t.id == "t-code").unwrap();
    assert!(!shared.inactive);
    assert_eq!(
        Path::new(&shared.path),
        db.join("tri-thuc/ma-nguon").as_path()
    );
    let left = mb.truth.iter().find(|t| t.id == "t-note").unwrap();
    assert!(left.inactive && left.path.is_empty());
    assert_eq!(left.label, "ghi-chu.md");
    assert_eq!(read(&db, "tri-thuc/ma-nguon/src/app.rs"), "fn main() {}");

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
    let db = b.accept("inv_x", &temp()).unwrap();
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
    assert!(!da.join("tri-thuc/ma-nguon").exists());
    assert!(code.join("app.rs").is_file());
    let n = m.truth.iter().find(|t| t.id == "t-note").unwrap();
    assert_eq!(n.origin, note.to_string_lossy());
    assert_eq!(read(&da, "tri-thuc/ghi-chu.md"), "rieng");

    b.sync(&db);
    let mb = store.load(&db).unwrap();
    let bc = mb.truth.iter().find(|t| t.id == "t-code").unwrap();
    assert!(bc.inactive && bc.label == "ma-nguon");
    let bn = mb.truth.iter().find(|t| t.id == "t-note").unwrap();
    assert!(!bn.inactive && bn.origin.is_empty());
    assert_eq!(read(&db, "tri-thuc/ghi-chu.md"), "rieng");

    a.sync(&da);
    let m = store.load(&da).unwrap();
    assert_eq!(
        m.truth.iter().find(|t| t.id == "t-note").unwrap().origin,
        note.to_string_lossy()
    );
}

#[test]
fn share_refuses_over_the_limit() {
    let cloud = Arc::new(FakeCloud::default());
    let a = device(&cloud, "an");
    let da = project(DOC);
    let big = temp().join("lon.dat");
    std::fs::write(
        &big,
        vec![1u8; (crate::domain::sync::SHARE_LIMIT - 10) as usize],
    )
    .unwrap();
    let store = FsProjectStore::default();
    let mut m = store.load(&da).unwrap();
    m.truth.push(crate::domain::project::Truth {
        id: "t-big".into(),
        path: big.to_string_lossy().to_string(),
        ..Default::default()
    });
    store.save(&da, &m).unwrap();
    assert!(a.share(&da, &["t-big".into()]).is_err());
    assert!(store.read_sync_state(&da).is_none());
    assert_eq!(a.share(&da, &[]).unwrap().phase, SyncPhase::Idle);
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
    let db = b.accept(&inv.token, &temp()).unwrap();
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
    std::fs::write(db.join("main.tex"), DOC.replace("dong 3", "dong 3 B")).unwrap();
    b.sync(&db);
    assert!(read(&db, "main.tex").contains("dong 3 B"));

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
