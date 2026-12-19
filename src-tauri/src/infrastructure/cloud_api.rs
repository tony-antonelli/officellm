use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

use crate::domain::account::Account;
use crate::domain::history::FileMap;
use crate::domain::plugin::MarketPlugin;
use crate::domain::skill::MarketSkill;
use crate::domain::sync::{
    CloudProject, CloudVersion, Comment, EventPage, EventQuery, Invite, InviteInfo, Limits,
    Members, Role, SyncMeta,
};
use crate::error::{AppError, AppResult};
use crate::ports::{
    CloudAuth, CloudFail, CloudResult, Exchanged, LiveConn, PluginArchive, PluginMarket,
    ProjectCloud, Remote, SkillArchive, SkillMarket,
};

const DEFAULT_API: &str = match option_env!("OFFICELLM_API") {
    Some(url) => url,
    None => "https://officellm-api-staging.ltanh-2604-47f.workers.dev",
};

pub fn api_base() -> String {
    std::env::var("OFFICELLM_API")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_API.to_string())
        .trim_end_matches('/')
        .to_string()
}

const ENCODING: &str = "x-blob-encoding";
const GZIP: &str = "gzip";
const MIN_PACK: usize = 512;

fn gzip(bytes: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write;
    if bytes.len() < MIN_PACK {
        return None;
    }
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(5));
    e.write_all(bytes).ok()?;
    let z = e.finish().ok()?;
    (z.len() * 10 < bytes.len() * 9).then_some(z)
}

fn gunzip(bytes: &[u8]) -> CloudResult<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(MAX_BLOB + 1)
        .read_to_end(&mut out)
        .map_err(|e| CloudFail::Other(e.to_string()))?;
    if out.len() as u64 > MAX_BLOB {
        return Err(CloudFail::Other("blob too large".into()));
    }
    Ok(out)
}

fn sha_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn decode_blob(body: Vec<u8>, packed: bool, hash: &str) -> CloudResult<Vec<u8>> {
    let gz = body.starts_with(&[0x1f, 0x8b]);
    if packed {
        let raw = gunzip(&body);
        if raw.as_ref().is_ok_and(|r| sha_hex(r) == hash) || sha_hex(&body) != hash {
            return raw;
        }
        return Ok(body);
    }
    if gz && sha_hex(&body) != hash {
        if let Ok(raw) = gunzip(&body) {
            if sha_hex(&raw) == hash {
                return Ok(raw);
            }
        }
    }
    Ok(body)
}

pub struct HttpCloud {
    base: String,
    agent: ureq::Agent,
    download: ureq::Agent,
    bulk: ureq::Agent,
}

const MAX_BLOB: u64 = 200 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct User {
    id: String,
    name: String,
    email: Option<String>,
    avatar_url: Option<String>,
}

impl From<User> for Account {
    fn from(u: User) -> Self {
        Account {
            id: u.id,
            name: u.name,
            email: u.email,
            avatar_url: u.avatar_url,
            provider: String::new(),
        }
    }
}

const MAX_ARCHIVE: u64 = 60 * 1024 * 1024;

const MAX_PLUGIN_ARCHIVE: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Deserialize)]
struct PluginList {
    plugins: Vec<MarketPlugin>,
}

#[derive(Deserialize)]
struct MarketList {
    skills: Vec<MarketSkill>,
}

#[derive(Deserialize)]
struct Providers {
    providers: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExchangeReply {
    token: String,
    expires_at: u64,
    user: User,
}

fn offline(e: ureq::Error) -> AppError {
    match e {
        ureq::Error::StatusCode(code) => AppError::msg(tr!(
            "OfficeLLM đang gặp sự cố (mã {}). Hãy thử lại sau ít phút.",
            "The OfficeLLM server returned error {}. Please try again.",
            code
        )),
        other => AppError::msg(tr!(
            "Không kết nối được OfficeLLM. Hãy kiểm tra mạng rồi thử lại. ({})",
            "Could not reach the OfficeLLM server ({}).",
            other
        )),
    }
}

impl HttpCloud {
    pub fn from_env() -> Self {
        let base = api_base();
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        let bulk = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_global(Some(Duration::from_secs(600)))
            .build()
            .into();
        let download = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            .build()
            .into();
        Self {
            base: base.trim_end_matches('/').to_string(),
            agent,
            bulk,
            download,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }
}

impl CloudAuth for HttpCloud {
    fn base_url(&self) -> String {
        self.base.clone()
    }

    fn providers(&self) -> AppResult<Vec<String>> {
        let mut r = self
            .agent
            .get(self.url("/auth/providers"))
            .call()
            .map_err(offline)?;
        Ok(r.body_mut()
            .read_json::<Providers>()
            .map_err(offline)?
            .providers)
    }

    fn exchange(&self, code: &str, verifier: &str, device: &str) -> AppResult<Exchanged> {
        let reply: ExchangeReply = match self
            .agent
            .post(self.url("/auth/exchange"))
            .send_json(json!({ "code": code, "verifier": verifier, "device": device }))
        {
            Ok(mut r) => r.body_mut().read_json().map_err(offline)?,
            Err(ureq::Error::StatusCode(400)) => {
                return Err(tr!(
                    "Phiên đăng nhập đã hết hạn. Hãy đăng nhập lại.",
                    "The sign-in code expired. Please sign in again."
                )
                .into())
            }
            Err(e) => return Err(offline(e)),
        };
        Ok(Exchanged {
            token: reply.token,
            expires_at: reply.expires_at,
            account: reply.user.into(),
        })
    }

    fn me(&self, token: &str) -> AppResult<Remote<Account>> {
        match self
            .agent
            .get(self.url("/v1/me"))
            .header("authorization", &format!("Bearer {token}"))
            .call()
        {
            Ok(mut r) => Ok(Remote::Ok(
                r.body_mut().read_json::<User>().map_err(offline)?.into(),
            )),
            Err(ureq::Error::StatusCode(401)) => Ok(Remote::Unauthorized),
            Err(e) => Err(offline(e)),
        }
    }

    fn logout(&self, token: &str) -> AppResult<()> {
        match self
            .agent
            .post(self.url("/auth/logout"))
            .header("authorization", &format!("Bearer {token}"))
            .send_empty()
        {
            Ok(_) | Err(ureq::Error::StatusCode(401)) => Ok(()),
            Err(e) => Err(offline(e)),
        }
    }
}

impl SkillMarket for HttpCloud {
    fn list(&self, query: &str) -> AppResult<Vec<MarketSkill>> {
        let mut req = self
            .agent
            .get(self.url("/v1/market/skills"))
            .header(LANG_HEADER, crate::shared::language());
        if !query.trim().is_empty() {
            req = req.query("q", query.trim());
        }
        let mut r = req.call().map_err(offline)?;
        Ok(r.body_mut()
            .read_json::<MarketList>()
            .map_err(offline)?
            .skills)
    }

    fn archive(&self, id: &str) -> AppResult<SkillArchive> {
        let path = format!("/v1/market/skills/{}/archive", urlencoding_path(id));
        let mut r = match self.agent.get(self.url(&path)).call() {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(404)) => {
                return Err(tr!(
                    "Kỹ năng này không còn trong Kho kỹ năng.",
                    "This skill is no longer on the Market."
                )
                .into())
            }
            Err(e) => return Err(offline(e)),
        };
        let header = |name: &str| {
            r.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string()
        };
        let version = header("x-skill-version");
        let sha256 = header("x-skill-sha256");
        let bytes = r
            .body_mut()
            .with_config()
            .limit(MAX_ARCHIVE)
            .read_to_vec()
            .map_err(offline)?;
        Ok(SkillArchive {
            bytes,
            version,
            sha256,
        })
    }
}

impl PluginMarket for HttpCloud {
    fn list(&self, query: &str, platform: &str) -> AppResult<Vec<MarketPlugin>> {
        let mut req = self
            .agent
            .get(self.url("/v1/market/plugins"))
            .header(LANG_HEADER, crate::shared::language())
            .query("platform", platform);
        if !query.trim().is_empty() {
            req = req.query("q", query.trim());
        }
        let mut r = req.call().map_err(offline)?;
        Ok(r.body_mut()
            .read_json::<PluginList>()
            .map_err(offline)?
            .plugins)
    }

    fn archive(&self, id: &str, platform: &str) -> AppResult<PluginArchive> {
        self.archive_with(id, platform, &|_, _| {})
    }

    fn archive_with(
        &self,
        id: &str,
        platform: &str,
        progress: &dyn Fn(u64, u64),
    ) -> AppResult<PluginArchive> {
        let path = format!("/v1/market/plugins/{}/archive", urlencoding_path(id));
        let mut r = match self
            .download
            .get(self.url(&path))
            .query("platform", platform)
            .call()
        {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(404)) => {
                return Err(tr!(
                    "Plugin này không còn trong Kho hoặc chưa có bản cho máy này ({}).",
                    "This plugin is not on the Market or has no build for this machine ({}).",
                    platform
                )
                .into())
            }
            Err(e) => return Err(offline(e)),
        };
        let header = |name: &str| {
            r.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string()
        };
        let version = header("x-plugin-version");
        let sha256 = header("x-plugin-sha256");
        let platform = header("x-plugin-platform");
        let total = header("content-length").parse::<u64>().unwrap_or(0);
        let mut body = r
            .body_mut()
            .with_config()
            .limit(MAX_PLUGIN_ARCHIVE)
            .reader();
        let mut bytes = Vec::with_capacity(total as usize);
        let mut chunk = vec![0u8; 256 * 1024];
        progress(0, total);
        loop {
            let n = std::io::Read::read(&mut body, &mut chunk)
                .map_err(|e| offline(ureq::Error::Io(e)))?;
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..n]);
            progress(bytes.len() as u64, total);
        }
        Ok(PluginArchive {
            bytes,
            version,
            sha256,
            platform,
        })
    }
}

fn urlencoding_path(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn fail(e: ureq::Error) -> CloudFail {
    match e {
        ureq::Error::StatusCode(401) => CloudFail::Unauthorized,
        ureq::Error::StatusCode(403) => CloudFail::Forbidden,
        ureq::Error::StatusCode(404) | ureq::Error::StatusCode(410) => CloudFail::NotFound,
        ureq::Error::StatusCode(409) => CloudFail::Conflict,
        ureq::Error::StatusCode(code) => CloudFail::Other(tr!(
            "OfficeLLM đang gặp sự cố (mã {}). Hãy thử lại sau ít phút.",
            "The OfficeLLM server returned error {}.",
            code
        )),
        other => CloudFail::Offline(other.to_string()),
    }
}

const LANG_HEADER: &str = "x-officellm-lang";

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[derive(Deserialize)]
struct ProjectList {
    projects: Vec<CloudProject>,
}

#[derive(Deserialize)]
struct VersionsReply {
    versions: Vec<CloudVersion>,
}

#[derive(Deserialize)]
struct HeadReply {
    project: CloudProject,
    head: Option<CloudVersion>,
}

#[derive(Deserialize)]
struct Missing {
    missing: Vec<String>,
}

#[derive(Deserialize)]
struct CommentsReply {
    comments: Vec<Comment>,
}

#[derive(Deserialize)]
struct InvitesReply {
    invites: Vec<InviteInfo>,
}

impl HttpCloud {
    pub fn open_remote(&self, token: &str) -> CloudResult<Option<serde_json::Value>> {
        match self.send_json(token, "POST", "/v1/remote", serde_json::json!({})) {
            Ok(room) => Ok(Some(room)),
            Err(CloudFail::Unauthorized) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn get_json<T: serde::de::DeserializeOwned>(&self, token: &str, path: &str) -> CloudResult<T> {
        let mut r = self
            .agent
            .get(self.url(path))
            .header("authorization", &bearer(token))
            .call()
            .map_err(fail)?;
        r.body_mut()
            .with_config()
            .limit(MAX_BLOB)
            .read_json()
            .map_err(fail)
    }

    fn send_json<T: serde::de::DeserializeOwned>(
        &self,
        token: &str,
        method: &str,
        path: &str,
        body: serde_json::Value,
    ) -> CloudResult<T> {
        let url = self.url(path);
        let auth = bearer(token);
        let res = match method {
            "PATCH" => self
                .agent
                .patch(&url)
                .header("authorization", &auth)
                .send_json(body),
            _ => self
                .agent
                .post(&url)
                .header("authorization", &auth)
                .send_json(body),
        };
        res.map_err(fail)?.body_mut().read_json().map_err(fail)
    }
}

impl ProjectCloud for HttpCloud {
    fn create(&self, token: &str, name: &str, kind: &str) -> CloudResult<CloudProject> {
        self.send_json(
            token,
            "POST",
            "/v1/projects",
            json!({ "name": name, "kind": kind }),
        )
    }

    fn list(&self, token: &str) -> CloudResult<Vec<CloudProject>> {
        Ok(self
            .get_json::<ProjectList>(token, "/v1/projects")?
            .projects)
    }

    fn head(&self, token: &str, id: &str) -> CloudResult<(CloudProject, Option<CloudVersion>)> {
        let r: HeadReply = self.get_json(token, &format!("/v1/projects/{id}/head"))?;
        Ok((r.project, r.head))
    }

    fn limits(&self, token: &str, project: Option<&str>) -> CloudResult<Limits> {
        match project {
            Some(id) => self.get_json(token, &format!("/v1/projects/{id}/limits")),
            None => self.get_json(token, "/v1/me/limits"),
        }
    }

    fn versions(&self, token: &str, id: &str, limit: usize) -> CloudResult<Vec<CloudVersion>> {
        let r: VersionsReply =
            self.get_json(token, &format!("/v1/projects/{id}/versions?limit={limit}"))?;
        Ok(r.versions)
    }

    fn version(&self, token: &str, id: &str, vid: &str) -> CloudResult<CloudVersion> {
        self.get_json(token, &format!("/v1/projects/{id}/versions/{vid}"))
    }

    fn missing(&self, token: &str, id: &str, hashes: &[String]) -> CloudResult<Vec<String>> {
        let mut out = vec![];
        for part in hashes.chunks(900) {
            let r: Missing = self.send_json(
                token,
                "POST",
                &format!("/v1/projects/{id}/blobs/missing"),
                json!({ "hashes": part }),
            )?;
            out.extend(r.missing);
        }
        Ok(out)
    }

    fn upload(&self, token: &str, id: &str, hash: &str, bytes: &[u8]) -> CloudResult<()> {
        let req = self
            .bulk
            .put(self.url(&format!("/v1/projects/{id}/blobs/{hash}")))
            .header("authorization", &bearer(token))
            .header("content-type", "application/octet-stream");
        match gzip(bytes) {
            Some(z) => req.header(ENCODING, GZIP).send(&z[..]),
            None => req.send(bytes),
        }
        .map_err(fail)?;
        Ok(())
    }

    fn download(&self, token: &str, id: &str, hash: &str) -> CloudResult<Vec<u8>> {
        let mut r = self
            .bulk
            .get(self.url(&format!("/v1/projects/{id}/blobs/{hash}")))
            .header("authorization", &bearer(token))
            .call()
            .map_err(fail)?;
        let packed = r.headers().get(ENCODING).is_some_and(|v| v == GZIP);
        let body = r
            .body_mut()
            .with_config()
            .limit(MAX_BLOB)
            .read_to_vec()
            .map_err(fail)?;
        decode_blob(body, packed, hash)
    }

    fn commit(
        &self,
        token: &str,
        id: &str,
        parent: Option<&str>,
        message: &str,
        meta: &SyncMeta,
        files: &FileMap,
    ) -> CloudResult<CloudVersion> {
        self.send_json(
            token,
            "POST",
            &format!("/v1/projects/{id}/versions"),
            json!({ "parent": parent, "message": message, "meta": meta, "files": files }),
        )
    }

    fn members(&self, token: &str, id: &str) -> CloudResult<Members> {
        self.get_json(token, &format!("/v1/projects/{id}/members"))
    }

    fn events(&self, token: &str, id: &str, q: &EventQuery) -> CloudResult<EventPage> {
        let mut path = format!("/v1/projects/{id}/events?limit={}", q.limit.clamp(1, 200));
        if let Some(b) = q.before {
            path.push_str(&format!("&before={b}"));
        }
        for (k, v) in [("kind", &q.kind), ("actor", &q.actor)] {
            if let Some(v) = v.as_deref().filter(|v| !v.is_empty()) {
                let safe: String = v
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c))
                    .collect();
                path.push_str(&format!("&{k}={safe}"));
            }
        }
        self.get_json(token, &path)
    }

    fn set_role(&self, token: &str, id: &str, user: &str, role: Role) -> CloudResult<()> {
        self.send_json::<serde_json::Value>(
            token,
            "PATCH",
            &format!("/v1/projects/{id}/members/{user}"),
            json!({ "role": role }),
        )?;
        Ok(())
    }

    fn remove_member(&self, token: &str, id: &str, user: &str) -> CloudResult<()> {
        self.agent
            .delete(self.url(&format!("/v1/projects/{id}/members/{user}")))
            .header("authorization", &bearer(token))
            .call()
            .map_err(fail)?;
        Ok(())
    }

    fn invite(&self, token: &str, id: &str, role: Role) -> CloudResult<Invite> {
        self.send_json(
            token,
            "POST",
            &format!("/v1/projects/{id}/invites"),
            json!({ "role": role }),
        )
    }

    fn live(&self, token: &str, id: &str, device: &str) -> CloudResult<Box<dyn LiveConn>> {
        let url = super::live::ws_url(&self.base, id, device);
        Ok(Box::new(super::live::WsLive::connect(&url, token)?))
    }

    fn accept(&self, token: &str, invite: &str) -> CloudResult<CloudProject> {
        self.send_json(
            token,
            "POST",
            "/v1/invites/accept",
            json!({ "token": invite }),
        )
    }

    fn invites(&self, token: &str, id: &str) -> CloudResult<Vec<InviteInfo>> {
        Ok(self
            .get_json::<InvitesReply>(token, &format!("/v1/projects/{id}/invites"))?
            .invites)
    }

    fn invitee(&self, token: &str, id: &str, email: &str) -> CloudResult<serde_json::Value> {
        self.get_json(
            token,
            &format!(
                "/v1/projects/{id}/invitee?email={}",
                urlencoding_path(email)
            ),
        )
    }

    fn invite_email(
        &self,
        token: &str,
        id: &str,
        email: &str,
        role: Role,
    ) -> CloudResult<serde_json::Value> {
        self.send_json(
            token,
            "POST",
            &format!("/v1/projects/{id}/invites/email"),
            json!({ "email": email, "role": role }),
        )
    }

    fn invite_preview(&self, token: &str, invite: &str) -> CloudResult<serde_json::Value> {
        self.send_json(
            token,
            "POST",
            "/v1/invites/preview",
            json!({ "token": invite }),
        )
    }

    fn revoke_invite(&self, token: &str, id: &str, invite: &str) -> CloudResult<()> {
        self.agent
            .delete(self.url(&format!("/v1/projects/{id}/invites/{invite}")))
            .header("authorization", &bearer(token))
            .call()
            .map_err(fail)?;
        Ok(())
    }

    fn share(&self, token: &str, id: &str) -> CloudResult<serde_json::Value> {
        self.get_json(token, &format!("/v1/projects/{id}/share"))
    }

    fn set_share(&self, token: &str, id: &str, on: bool) -> CloudResult<serde_json::Value> {
        if on {
            return self.send_json(
                token,
                "POST",
                &format!("/v1/projects/{id}/share"),
                json!({}),
            );
        }
        self.agent
            .delete(self.url(&format!("/v1/projects/{id}/share")))
            .header("authorization", &bearer(token))
            .call()
            .map_err(fail)?
            .body_mut()
            .read_json()
            .map_err(fail)
    }

    fn upload_share_build(
        &self,
        token: &str,
        id: &str,
        kind: &str,
        bytes: &[u8],
    ) -> CloudResult<()> {
        self.bulk
            .put(self.url(&format!("/v1/projects/{id}/share/build?kind={kind}")))
            .header("authorization", &bearer(token))
            .header("content-type", "application/octet-stream")
            .send(bytes)
            .map_err(fail)?;
        Ok(())
    }

    fn shared_access(&self, token: &str, share: &str) -> CloudResult<serde_json::Value> {
        self.get_json(token, &format!("/v1/shared/{}/access", urlencode(share)))
    }

    fn shared_file(&self, share: &str) -> CloudResult<Vec<u8>> {
        self.bulk
            .get(self.url(&format!("/v1/shared/{}/file", urlencode(share))))
            .call()
            .map_err(fail)?
            .body_mut()
            .with_config()
            .limit(MAX_BLOB)
            .read_to_vec()
            .map_err(fail)
    }

    fn seen(&self, token: &str, id: &str) -> CloudResult<()> {
        self.send_json::<serde_json::Value>(
            token,
            "POST",
            &format!("/v1/projects/{id}/seen"),
            json!({}),
        )?;
        Ok(())
    }

    fn comments(&self, token: &str, id: &str, path: Option<&str>) -> CloudResult<Vec<Comment>> {
        let query = path.map_or(String::new(), |p| format!("?path={}", urlencode(p)));
        Ok(self
            .get_json::<CommentsReply>(token, &format!("/v1/projects/{id}/comments{query}"))?
            .comments)
    }

    fn add_comment(
        &self,
        token: &str,
        id: &str,
        path: &str,
        line: u64,
        quote: &str,
        body: &str,
    ) -> CloudResult<Comment> {
        self.send_json(
            token,
            "POST",
            &format!("/v1/projects/{id}/comments"),
            json!({ "path": path, "line": line, "quote": quote, "body": body }),
        )
    }

    fn edit_comment(
        &self,
        token: &str,
        id: &str,
        cid: &str,
        body: Option<&str>,
        resolved: Option<bool>,
    ) -> CloudResult<Comment> {
        let mut payload = serde_json::Map::new();
        if let Some(b) = body {
            payload.insert("body".into(), json!(b));
        }
        if let Some(r) = resolved {
            payload.insert("resolved".into(), json!(r));
        }
        self.send_json(
            token,
            "PATCH",
            &format!("/v1/projects/{id}/comments/{cid}"),
            serde_json::Value::Object(payload),
        )
    }

    fn delete_comment(&self, token: &str, id: &str, cid: &str) -> CloudResult<()> {
        self.agent
            .delete(self.url(&format!("/v1/projects/{id}/comments/{cid}")))
            .header("authorization", &bearer(token))
            .call()
            .map_err(fail)?;
        Ok(())
    }

    fn reply_comment(
        &self,
        token: &str,
        id: &str,
        parent: &str,
        body: &str,
    ) -> CloudResult<Comment> {
        self.send_json(
            token,
            "POST",
            &format!("/v1/projects/{id}/comments"),
            json!({ "parentId": parent, "body": body }),
        )
    }

    fn react_comment(&self, token: &str, id: &str, cid: &str, emoji: &str) -> CloudResult<Comment> {
        self.send_json(
            token,
            "POST",
            &format!("/v1/projects/{id}/comments/{cid}/reactions"),
            json!({ "emoji": emoji }),
        )
    }

    fn notifications(&self, token: &str) -> CloudResult<serde_json::Value> {
        self.get_json(token, "/v1/notifications")
    }

    fn read_notifications(&self, token: &str, ids: Option<&[String]>) -> CloudResult<()> {
        let body = ids.map_or(json!({}), |ids| json!({ "ids": ids }));
        self.send_json::<serde_json::Value>(token, "POST", "/v1/notifications/read", body)?;
        Ok(())
    }

    fn notify_prefs(&self, token: &str, email: Option<bool>) -> CloudResult<serde_json::Value> {
        match email {
            Some(e) => self.send_json(
                token,
                "PUT",
                "/v1/notifications/prefs",
                json!({ "email": e }),
            ),
            None => self.get_json(token, "/v1/notifications/prefs"),
        }
    }
}

impl crate::ports::CatalogSource for HttpCloud {
    fn catalog(&self) -> AppResult<crate::domain::catalog::RemoteCatalog> {
        let mut r = self
            .agent
            .get(self.url("/v1/market/catalog"))
            .header(LANG_HEADER, crate::shared::language())
            .call()
            .map_err(offline)?;
        r.body_mut().read_json().map_err(offline)
    }

    fn template_archive(&self, id: &str) -> AppResult<SkillArchive> {
        let path = format!("/v1/market/templates/{}/archive", urlencoding_path(id));
        let mut r = match self
            .agent
            .get(self.url(&path))
            .header(LANG_HEADER, crate::shared::language())
            .call()
        {
            Ok(r) => r,
            Err(ureq::Error::StatusCode(404)) => {
                return Err(tr!(
                    "Mẫu này không còn nữa.",
                    "This template is no longer on the server."
                )
                .into())
            }
            Err(e) => return Err(offline(e)),
        };
        let header = |name: &str| {
            r.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string()
        };
        let version = header("x-template-version");
        let sha256 = header("x-template-sha256");
        let bytes = r
            .body_mut()
            .with_config()
            .limit(MAX_ARCHIVE)
            .read_to_vec()
            .map_err(offline)?;
        Ok(SkillArchive {
            bytes,
            version,
            sha256,
        })
    }

    fn template_preview(
        &self,
        id: &str,
    ) -> AppResult<Option<crate::domain::catalog::TemplatePreview>> {
        let path = format!("/v1/market/templates/{}/preview", urlencoding_path(id));
        match self
            .agent
            .get(self.url(&path))
            .header(LANG_HEADER, crate::shared::language())
            .call()
        {
            Ok(mut r) => r.body_mut().read_json().map(Some).map_err(offline),
            Err(ureq::Error::StatusCode(404)) => Ok(None),
            Err(e) => Err(offline(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_blobs_whatever_the_encoding_header_says() {
        let text = "\\section{A}\n".repeat(400).into_bytes();
        let h = sha_hex(&text);
        let z = gzip(&text).unwrap();
        let cases = [
            ("gzip with header", z.clone(), true),
            ("gzip without header", z.clone(), false),
            ("raw with header", text.clone(), true),
            ("raw without header", text.clone(), false),
        ];
        for (name, body, packed) in cases {
            assert_eq!(decode_blob(body, packed, &h).unwrap(), text, "{name}");
        }
        let gz_file = z.clone();
        let gz_hash = sha_hex(&gz_file);
        assert_eq!(
            decode_blob(gz_file.clone(), false, &gz_hash).unwrap(),
            gz_file
        );
        assert!(decode_blob(b"not gzip".to_vec(), true, &h).is_err());
        assert_ne!(
            sha_hex(&decode_blob(b"other".to_vec(), false, &h).unwrap()),
            h
        );
    }

    #[test]
    fn packs_only_when_it_pays_off() {
        let text = "\\section{A}\n".repeat(400);
        let z = gzip(text.as_bytes()).unwrap();
        assert!(z.len() < text.len() / 4);
        assert_eq!(gunzip(&z).unwrap(), text.as_bytes());
        assert!(gzip(b"short").is_none());
        use sha2::{Digest, Sha256};
        let noise: Vec<u8> = (0..128u32)
            .flat_map(|i| Sha256::digest(i.to_le_bytes()).to_vec())
            .collect();
        assert!(gzip(&noise).is_none());
        assert!(gunzip(b"not gzip").is_err());
    }
}
