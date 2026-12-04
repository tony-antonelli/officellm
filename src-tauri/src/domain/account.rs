use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Google,
    Github,
}

impl Provider {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "google" => Some(Self::Google),
            "github" => Some(Self::Github),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Google => "google",
            Self::Github => "github",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub name: String,
    pub email: Option<String>,
    pub avatar_url: Option<String>,
    pub provider: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub account: Account,
    pub token: String,
    pub expires_at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountState {
    pub onboarded: bool,
    pub account: Option<Account>,
    pub server: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Callback {
    pub code: Option<String>,
    pub state: String,
    pub error: Option<String>,
}

pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (percent_decode(k), percent_decode(v))
        })
        .collect()
}

fn hex(c: &u8) -> Option<u8> {
    (*c as char).to_digit(16).map(|d| d as u8)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' => match (b.get(i + 1).and_then(hex), b.get(i + 2).and_then(hex)) {
                (Some(h), Some(l)) => {
                    out.push(h << 4 | l);
                    i += 2;
                }
                _ => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn callback_from_target(target: &str) -> Option<Callback> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/callback" {
        return None;
    }
    let mut cb = Callback::default();
    for (k, v) in parse_query(query) {
        match k.as_str() {
            "code" => cb.code = Some(v),
            "state" => cb.state = v,
            "error" => cb.error = Some(v),
            _ => {}
        }
    }
    Some(cb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_matches_rfc7636_example() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn parses_callback_targets() {
        let cases = [
            (
                "/callback?code=abc&state=s1",
                Some(Callback {
                    code: Some("abc".into()),
                    state: "s1".into(),
                    error: None,
                }),
            ),
            (
                "/callback?error=denied&state=s%2D2",
                Some(Callback {
                    code: None,
                    state: "s-2".into(),
                    error: Some("denied".into()),
                }),
            ),
            ("/favicon.ico", None),
            ("/callback", Some(Callback::default())),
        ];
        for (target, want) in cases {
            assert_eq!(callback_from_target(target), want, "target {target}");
        }
    }

    #[test]
    fn decodes_percent_and_plus() {
        assert_eq!(
            parse_query("a=x+y&b=%E1%BB%87&c=%zz"),
            vec![
                ("a".into(), "x y".into()),
                ("b".into(), "ệ".into()),
                ("c".into(), "%zz".into()),
            ]
        );
    }

    #[test]
    fn provider_round_trip() {
        for p in [Provider::Google, Provider::Github] {
            assert_eq!(Provider::parse(p.as_str()), Some(p));
        }
        assert_eq!(Provider::parse("facebook"), None);
    }
}
