use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;

use super::AppState;
use crate::application::sync::SyncService;
use crate::domain::blame::{BlameRange, TimelineEntry};
use crate::domain::history::{ChangedFile, FileDiff};
use crate::domain::sync::{
    CloudProject, CloudVersionInfo, Comment, EventPage, EventQuery, Invite, InviteInfo, Members,
    Page, Peer, Role, SharePreview, SyncStatus,
};
use crate::error::{AppError, AppResult};
use crate::infrastructure::packages::PackageHub;

async fn blocking<T: Send + 'static>(
    s: &State<'_, AppState>,
    f: impl FnOnce(Arc<SyncService>) -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    let svc = s.sync.clone();
    tauri::async_runtime::spawn_blocking(move || f(svc))
        .await
        .map_err(|e| AppError::msg(e.to_string()))?
}

#[tauri::command]
pub async fn sync_status(s: State<'_, AppState>, path: String) -> AppResult<SyncStatus> {
    blocking(&s, move |svc| Ok(svc.status(Path::new(&path)))).await
}

#[tauri::command]
pub async fn sync_link(s: State<'_, AppState>, path: String) -> AppResult<SyncStatus> {
    blocking(&s, move |svc| svc.link(Path::new(&path))).await
}

#[tauri::command]
pub async fn sync_preview(s: State<'_, AppState>, path: String) -> AppResult<SharePreview> {
    blocking(&s, move |svc| svc.preview(Path::new(&path))).await
}

#[tauri::command]
pub async fn sync_update_shared(
    s: State<'_, AppState>,
    path: String,
    include: Vec<String>,
) -> AppResult<SyncStatus> {
    blocking(&s, move |svc| {
        svc.ensure_ready(Path::new(&path))?;
        svc.update_shared(Path::new(&path), &include)
    })
    .await
}

#[tauri::command]
pub async fn sync_share(
    s: State<'_, AppState>,
    path: String,
    include: Vec<String>,
) -> AppResult<SyncStatus> {
    blocking(&s, move |svc| svc.share(Path::new(&path), &include)).await
}

#[tauri::command]
pub async fn sync_unlink(s: State<'_, AppState>, path: String) -> AppResult<SyncStatus> {
    blocking(&s, move |svc| svc.unlink(Path::new(&path))).await
}

#[tauri::command]
pub async fn sync_pause(s: State<'_, AppState>, path: String, on: bool) -> AppResult<SyncStatus> {
    blocking(&s, move |svc| svc.pause(Path::new(&path), on)).await
}

#[tauri::command]
pub async fn sync_now(s: State<'_, AppState>, path: String) -> AppResult<SyncStatus> {
    blocking(&s, move |svc| Ok(svc.sync(Path::new(&path)))).await
}

#[tauri::command]
pub async fn sync_watch(s: State<'_, AppState>, path: String) -> AppResult<()> {
    blocking(&s, move |svc| {
        svc.watch(Path::new(&path));
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn sync_poke(s: State<'_, AppState>, path: String) {
    s.sync.poke(Path::new(&path));
}

#[tauri::command]
pub async fn sync_focus(
    s: State<'_, AppState>,
    path: String,
    file: Option<String>,
    line: u64,
    page: Option<u64>,
) -> AppResult<()> {
    blocking(&s, move |svc| {
        svc.focus(Path::new(&path), file, line, page.unwrap_or(0));
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn sync_people(s: State<'_, AppState>, path: String) -> AppResult<Vec<Peer>> {
    blocking(&s, move |svc| Ok(svc.people(Path::new(&path)))).await
}

#[tauri::command]
pub async fn remote_open(s: State<'_, AppState>) -> AppResult<Option<serde_json::Value>> {
    let accounts = s.accounts.clone();
    super::off_ui(move || {
        let Some(token) = accounts.token() else {
            return Ok(None);
        };
        Ok(crate::infrastructure::cloud_api::HttpCloud::from_env().open_remote(&token)?)
    })
    .await
}

#[tauri::command]
pub async fn sync_cloud_list(s: State<'_, AppState>) -> AppResult<Vec<CloudProject>> {
    blocking(&s, |svc| svc.list()).await
}

#[tauri::command]
pub async fn sync_fork(s: State<'_, AppState>, path: String) -> AppResult<PathBuf> {
    blocking(&s, move |svc| svc.fork(Path::new(&path))).await
}

fn join(s: &AppState, hub: &Arc<PackageHub>, dir: PathBuf) -> PathBuf {
    let work = super::packages::adopt(s, hub, &dir).unwrap_or(dir);
    s.sync.join_in_background(work.clone());
    work
}

#[tauri::command]
pub async fn sync_clone(
    s: State<'_, AppState>,
    hub: State<'_, Arc<PackageHub>>,
    id: String,
    parent: String,
    key: String,
) -> AppResult<PathBuf> {
    let (s, hub) = (s.inner().clone(), hub.inner().clone());
    super::off_ui(move || {
        let dir = s.sync.begin_clone(&id, Path::new(&parent), &key)?;
        Ok(join(&s, &hub, dir))
    })
    .await
}

#[tauri::command]
pub async fn sync_accept(
    s: State<'_, AppState>,
    hub: State<'_, Arc<PackageHub>>,
    token: String,
    parent: String,
    key: String,
) -> AppResult<PathBuf> {
    let (s, hub) = (s.inner().clone(), hub.inner().clone());
    super::off_ui(move || {
        let dir = s.sync.begin_accept(&token, Path::new(&parent), &key)?;
        Ok(join(&s, &hub, dir))
    })
    .await
}

#[tauri::command]
pub async fn sync_versions(
    s: State<'_, AppState>,
    path: String,
    offset: usize,
    limit: usize,
) -> AppResult<Page<CloudVersionInfo>> {
    blocking(&s, move |svc| {
        svc.cloud_versions(Path::new(&path), offset, limit)
    })
    .await
}

#[tauri::command]
pub async fn sync_version_files(
    s: State<'_, AppState>,
    path: String,
    id: String,
) -> AppResult<Vec<ChangedFile>> {
    blocking(&s, move |svc| svc.cloud_files(Path::new(&path), &id)).await
}

#[tauri::command]
pub async fn sync_version_diff(
    s: State<'_, AppState>,
    path: String,
    id: String,
    file: String,
) -> AppResult<FileDiff> {
    blocking(&s, move |svc| svc.cloud_diff(Path::new(&path), &id, &file)).await
}

#[tauri::command]
pub async fn sync_version_restore(
    s: State<'_, AppState>,
    path: String,
    id: String,
    file: Option<String>,
) -> AppResult<()> {
    blocking(&s, move |svc| {
        svc.ensure_ready(Path::new(&path))?;
        svc.cloud_restore(Path::new(&path), &id, file.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn sync_blame(
    s: State<'_, AppState>,
    path: String,
    file: String,
) -> AppResult<Vec<BlameRange>> {
    blocking(&s, move |svc| svc.blame(Path::new(&path), &file)).await
}

#[tauri::command]
pub async fn sync_timeline(
    s: State<'_, AppState>,
    path: String,
    offset: usize,
    limit: usize,
) -> AppResult<Page<TimelineEntry>> {
    blocking(&s, move |svc| svc.timeline(Path::new(&path), offset, limit)).await
}

#[tauri::command]
pub async fn sync_events(
    s: State<'_, AppState>,
    path: String,
    before: Option<i64>,
    limit: Option<usize>,
    kind: Option<String>,
    actor: Option<String>,
) -> AppResult<EventPage> {
    blocking(&s, move |svc| {
        svc.events(
            Path::new(&path),
            &EventQuery {
                before,
                limit: limit.unwrap_or(50),
                kind,
                actor,
            },
        )
    })
    .await
}

#[tauri::command]
pub async fn sync_members(s: State<'_, AppState>, path: String) -> AppResult<Members> {
    blocking(&s, move |svc| svc.members(Path::new(&path))).await
}

#[tauri::command]
pub async fn sync_invite(s: State<'_, AppState>, path: String, role: Role) -> AppResult<Invite> {
    blocking(&s, move |svc| svc.invite(Path::new(&path), role)).await
}

#[tauri::command]
pub async fn sync_invitee(
    s: State<'_, AppState>,
    path: String,
    email: String,
) -> AppResult<serde_json::Value> {
    blocking(&s, move |svc| svc.invitee(Path::new(&path), &email)).await
}

#[tauri::command]
pub async fn sync_invite_email(
    s: State<'_, AppState>,
    path: String,
    email: String,
    role: Role,
) -> AppResult<serde_json::Value> {
    blocking(&s, move |svc| {
        svc.invite_email(Path::new(&path), &email, role)
    })
    .await
}

#[tauri::command]
pub async fn sync_invite_preview(
    s: State<'_, AppState>,
    token: String,
) -> AppResult<serde_json::Value> {
    blocking(&s, move |svc| svc.invite_preview(&token)).await
}

#[tauri::command]
pub async fn sync_set_role(
    s: State<'_, AppState>,
    path: String,
    user: String,
    role: Role,
) -> AppResult<Members> {
    blocking(&s, move |svc| svc.set_role(Path::new(&path), &user, role)).await
}

#[tauri::command]
pub async fn sync_remove_member(
    s: State<'_, AppState>,
    path: String,
    user: String,
) -> AppResult<Members> {
    blocking(&s, move |svc| svc.remove_member(Path::new(&path), &user)).await
}

#[tauri::command]
pub async fn sync_invites(s: State<'_, AppState>, path: String) -> AppResult<Vec<InviteInfo>> {
    blocking(&s, move |svc| svc.invites(Path::new(&path))).await
}

#[tauri::command]
pub async fn sync_revoke_invite(
    s: State<'_, AppState>,
    path: String,
    invite: String,
) -> AppResult<Vec<InviteInfo>> {
    blocking(&s, move |svc| svc.revoke_invite(Path::new(&path), &invite)).await
}

#[tauri::command]
pub async fn sync_seen(s: State<'_, AppState>, id: String) -> AppResult<()> {
    blocking(&s, move |svc| svc.seen(&id)).await
}

#[tauri::command]
pub async fn sync_comments(
    s: State<'_, AppState>,
    path: String,
    file: Option<String>,
) -> AppResult<Vec<Comment>> {
    blocking(&s, move |svc| {
        svc.comments(Path::new(&path), file.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn sync_comment_add(
    s: State<'_, AppState>,
    path: String,
    file: String,
    line: u64,
    quote: String,
    body: String,
) -> AppResult<Comment> {
    blocking(&s, move |svc| {
        svc.add_comment(Path::new(&path), &file, line, &quote, &body)
    })
    .await
}

#[tauri::command]
pub async fn sync_comment_edit(
    s: State<'_, AppState>,
    path: String,
    comment: String,
    body: Option<String>,
    resolved: Option<bool>,
) -> AppResult<Comment> {
    blocking(&s, move |svc| {
        svc.edit_comment(Path::new(&path), &comment, body.as_deref(), resolved)
    })
    .await
}

#[tauri::command]
pub async fn sync_comment_delete(
    s: State<'_, AppState>,
    path: String,
    comment: String,
) -> AppResult<()> {
    blocking(&s, move |svc| {
        svc.delete_comment(Path::new(&path), &comment)
    })
    .await
}

#[tauri::command]
pub async fn sync_comment_reply(
    s: State<'_, AppState>,
    path: String,
    parent: String,
    body: String,
) -> AppResult<Comment> {
    blocking(&s, move |svc| {
        svc.reply_comment(Path::new(&path), &parent, &body)
    })
    .await
}

#[tauri::command]
pub async fn sync_comment_react(
    s: State<'_, AppState>,
    path: String,
    comment: String,
    emoji: String,
) -> AppResult<Comment> {
    blocking(&s, move |svc| {
        svc.react_comment(Path::new(&path), &comment, &emoji)
    })
    .await
}

#[tauri::command]
pub async fn sync_notifications(s: State<'_, AppState>) -> AppResult<serde_json::Value> {
    blocking(&s, move |svc| svc.notifications()).await
}

#[tauri::command]
pub async fn sync_notifications_read(
    s: State<'_, AppState>,
    ids: Option<Vec<String>>,
) -> AppResult<()> {
    blocking(&s, move |svc| svc.read_notifications(ids.as_deref())).await
}

#[tauri::command]
pub async fn sync_notify_prefs(
    s: State<'_, AppState>,
    email: Option<bool>,
) -> AppResult<serde_json::Value> {
    blocking(&s, move |svc| svc.notify_prefs(email)).await
}

#[tauri::command]
pub fn pending_links() -> Vec<String> {
    crate::APP_LINKS
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
}

#[tauri::command]
pub async fn sync_link_share(s: State<'_, AppState>, path: String) -> AppResult<serde_json::Value> {
    blocking(&s, move |svc| svc.link_share(Path::new(&path))).await
}

#[tauri::command]
pub async fn sync_set_link_share(
    s: State<'_, AppState>,
    path: String,
    on: bool,
) -> AppResult<serde_json::Value> {
    blocking(&s, move |svc| svc.set_link_share(Path::new(&path), on)).await
}

#[tauri::command]
pub async fn share_access(s: State<'_, AppState>, token: String) -> AppResult<serde_json::Value> {
    blocking(&s, move |svc| svc.share_access(&token)).await
}

#[tauri::command]
pub async fn share_file(s: State<'_, AppState>, token: String) -> AppResult<tauri::ipc::Response> {
    let bytes = blocking(&s, move |svc| svc.share_file(&token)).await?;
    Ok(tauri::ipc::Response::new(bytes))
}
