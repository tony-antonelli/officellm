use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;

use crate::error::{AppError, AppResult};

const FEED: &str = "https://download.officellm.vn/version.json";
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Deserialize)]
struct Feed {
    latest: String,
    #[serde(default)]
    versions: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    version: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    files: HashMap<String, FileRef>,
}

#[derive(Deserialize)]
struct FileRef {
    name: String,
    url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub version: String,
    pub current: String,
    pub notes: String,
    pub name: String,
    pub url: String,
    pub size: u64,
}

pub fn platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "macos-aarch64",
        ("macos", _) => "macos-x86_64",
        ("windows", "aarch64") => "windows-aarch64",
        ("windows", _) => "windows-x86_64",
        (_, "aarch64") => "linux-aarch64",
        _ => "linux-x86_64",
    }
}

fn parts(v: &str) -> Vec<u64> {
    v.trim_start_matches('v')
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

pub fn newer(candidate: &str, current: &str) -> bool {
    let (a, b) = (parts(candidate), parts(current));
    let n = a.len().max(b.len());
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    (0..n)
        .map(|i| at(&a, i).cmp(&at(&b, i)))
        .find(|o| o.is_ne())
        .is_some_and(|o| o.is_gt())
}

pub fn pick(text: &str, current: &str, platform: &str) -> Option<Download> {
    let feed: Feed = serde_json::from_str(text).ok()?;
    let entry = feed
        .versions
        .into_iter()
        .filter(|e| e.files.contains_key(platform) && newer(&e.version, current))
        .max_by(|a, b| parts(&a.version).cmp(&parts(&b.version)))?;
    if newer(&entry.version, &feed.latest) {
        return None;
    }
    let file = entry.files.get(platform)?;
    Some(Download {
        version: entry.version.clone(),
        current: current.to_string(),
        notes: entry.notes.clone(),
        name: file.name.clone(),
        url: file.url.clone(),
        size: file.size,
    })
}

pub fn latest(current: &str) -> AppResult<Option<Download>> {
    let url = std::env::var("OFFICELLM_DOWNLOAD_FEED").unwrap_or_else(|_| FEED.to_string());
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .build()
        .into();
    let text = agent
        .get(&url)
        .call()
        .map_err(|e| AppError::msg(e.to_string()))?
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_string()
        .map_err(|e| AppError::msg(e.to_string()))?;
    Ok(pick(&text, current, platform()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED_JSON: &str = r#"{
      "latest": "0.1.7",
      "versions": [
        { "version": "0.1.7", "notes": "n7", "files": {
            "macos-aarch64": { "name": "a.dmg", "url": "https://x/a.dmg", "size": 5 } } },
        { "version": "0.1.6", "files": {
            "macos-aarch64": { "name": "b.dmg", "url": "https://x/b.dmg" },
            "windows-x86_64": { "name": "b.exe", "url": "https://x/b.exe" } } }
      ]
    }"#;

    #[test]
    fn picks_the_newest_build_for_this_platform() {
        let mac = pick(FEED_JSON, "0.1.5", "macos-aarch64").unwrap();
        assert_eq!(
            (mac.version.as_str(), mac.url.as_str()),
            ("0.1.7", "https://x/a.dmg")
        );
        let win = pick(FEED_JSON, "0.1.5", "windows-x86_64").unwrap();
        assert_eq!(win.version, "0.1.6");
        assert!(pick(FEED_JSON, "0.1.7", "macos-aarch64").is_none());
        assert!(pick(FEED_JSON, "0.1.6", "windows-x86_64").is_none());
        assert!(pick(FEED_JSON, "0.1.5", "linux-x86_64").is_none());
        assert!(pick("not json", "0.1.5", "macos-aarch64").is_none());
    }

    #[test]
    fn compares_versions_by_number() {
        assert!(newer("0.1.10", "0.1.9"));
        assert!(newer("1.0", "0.9.9"));
        assert!(!newer("0.1.7", "0.1.7+20261206"));
        assert!(!newer("0.1.6", "0.1.7"));
    }
}
