use serde::Deserialize;
use std::net::TcpStream;
use std::time::Duration;
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::domain::sync::{Author, Peer};
use crate::ports::{CloudFail, CloudResult, LiveConn, LiveEvent};

const TICK: Duration = Duration::from_secs(1);
const REMOVED: u16 = 4003;

pub struct WsLive {
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Wire {
    Head {
        head: String,
        #[serde(default)]
        author: Option<Author>,
    },
    Presence {
        people: Vec<Peer>,
    },
}

pub fn socket_base(base: &str) -> String {
    if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        base.to_string()
    }
}

pub fn ws_url(base: &str, id: &str, device: &str) -> String {
    let base = socket_base(base);
    let device: String = device
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    format!("{base}/v1/projects/{id}/live?device={device}")
}

fn status_fail(code: u16) -> CloudFail {
    match code {
        401 => CloudFail::Unauthorized,
        403 => CloudFail::Forbidden,
        404 | 410 => CloudFail::NotFound,
        _ => CloudFail::Other(format!("live {code}")),
    }
}

fn parse(text: &str) -> Option<LiveEvent> {
    match serde_json::from_str::<Wire>(text).ok()? {
        Wire::Head { head, author } => Some(LiveEvent::Head { head, author }),
        Wire::Presence { people } => Some(LiveEvent::Presence(people)),
    }
}

impl WsLive {
    pub fn connect(url: &str, token: &str) -> CloudResult<Self> {
        let mut req = url
            .into_client_request()
            .map_err(|e| CloudFail::Other(e.to_string()))?;
        let auth = HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|e| CloudFail::Other(e.to_string()))?;
        req.headers_mut().insert("authorization", auth);
        let (ws, _) = tungstenite::connect(req).map_err(|e| match e {
            tungstenite::Error::Http(r) => status_fail(r.status().as_u16()),
            other => CloudFail::Offline(other.to_string()),
        })?;
        let tcp = match ws.get_ref() {
            MaybeTlsStream::Plain(s) => s,
            MaybeTlsStream::Rustls(s) => s.get_ref(),
            _ => return Err(CloudFail::Other("unsupported stream".into())),
        };
        tcp.set_read_timeout(Some(TICK))
            .map_err(|e| CloudFail::Offline(e.to_string()))?;
        Ok(Self { ws })
    }
}

impl Drop for WsLive {
    fn drop(&mut self) {
        let _ = self.ws.close(None);
        let _ = self.ws.flush();
    }
}

impl LiveConn for WsLive {
    fn next(&mut self) -> CloudResult<LiveEvent> {
        loop {
            match self.ws.read() {
                Ok(Message::Text(t)) => {
                    if let Some(ev) = parse(t.as_str()) {
                        return Ok(ev);
                    }
                }
                Ok(Message::Close(frame)) => {
                    let removed = frame.is_some_and(|f| f.code == CloseCode::from(REMOVED));
                    return Err(if removed {
                        CloudFail::Forbidden
                    } else {
                        CloudFail::Offline("closed".into())
                    });
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return Ok(LiveEvent::Tick)
                }
                Err(e) => return Err(CloudFail::Offline(e.to_string())),
            }
        }
    }

    fn send(&mut self, text: &str) -> CloudResult<()> {
        self.ws
            .send(Message::text(text))
            .map_err(|e| CloudFail::Offline(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_socket_urls_and_parses_messages() {
        assert_eq!(
            ws_url("https://api.x.dev", "p1", "macos laptop"),
            "wss://api.x.dev/v1/projects/p1/live?device=macos-laptop"
        );
        assert_eq!(
            ws_url("http://127.0.0.1:8787", "p", "m"),
            "ws://127.0.0.1:8787/v1/projects/p/live?device=m"
        );
        assert_eq!(
            parse(r#"{"type":"head","head":"v2","author":{"id":"u","name":"An"}}"#),
            Some(LiveEvent::Head {
                head: "v2".into(),
                author: Some(Author {
                    id: "u".into(),
                    name: "An".into()
                })
            })
        );
        match parse(
            r#"{"type":"presence","people":[{"id":"u","name":"An","avatarUrl":null,"device":"mac","file":"a.tex","since":1}]}"#,
        ) {
            Some(LiveEvent::Presence(p)) => assert_eq!(p[0].file.as_deref(), Some("a.tex")),
            other => panic!("{other:?}"),
        }
        assert_eq!(parse("pong"), None);
    }
}
