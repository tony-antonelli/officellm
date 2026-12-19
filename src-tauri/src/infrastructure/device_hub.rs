use std::io::Write;
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use super::cloud_api::api_base;
use super::live::socket_base;
use crate::application::remote_control::{HubConn, ResultFile, Seat};
use crate::error::{AppError, AppResult};
use crate::ports::{CloudFail, CloudResult};

const SIGNED_OUT: u16 = 4003;
const REPLACED: u16 = 4010;
const WRITE_WAIT: Duration = Duration::from_secs(20);

pub struct DeviceSocket {
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    wait: Duration,
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b == b'-' {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

pub fn device_url(base: &str, seat: &Seat) -> String {
    format!(
        "{}/v1/devices/live?role=device&id={}&name={}&os={}",
        socket_base(base),
        encode(&seat.id),
        encode(&seat.name),
        encode(&seat.os)
    )
}

pub fn dial(seat: &Seat, token: &str) -> CloudResult<Box<dyn HubConn>> {
    let mut req = device_url(&api_base(), seat)
        .into_client_request()
        .map_err(|e| CloudFail::Other(e.to_string()))?;
    let auth = HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|e| CloudFail::Other(e.to_string()))?;
    req.headers_mut().insert("authorization", auth);
    let (ws, _) = tungstenite::connect(req).map_err(|e| match e {
        tungstenite::Error::Http(r) if r.status().as_u16() == 401 => CloudFail::Unauthorized,
        other => CloudFail::Offline(other.to_string()),
    })?;
    let s = DeviceSocket {
        ws,
        wait: Duration::ZERO,
    };
    s.tcp()?
        .set_write_timeout(Some(WRITE_WAIT))
        .map_err(|e| CloudFail::Offline(e.to_string()))?;
    Ok(Box::new(s))
}

impl DeviceSocket {
    fn tcp(&self) -> CloudResult<&TcpStream> {
        match self.ws.get_ref() {
            MaybeTlsStream::Plain(s) => Ok(s),
            MaybeTlsStream::Rustls(s) => Ok(s.get_ref()),
            _ => Err(CloudFail::Other("unsupported stream".into())),
        }
    }

    fn patience(&mut self, wait: Duration) -> CloudResult<()> {
        if self.wait != wait {
            self.tcp()?
                .set_read_timeout(Some(wait))
                .map_err(|e| CloudFail::Offline(e.to_string()))?;
            self.wait = wait;
        }
        Ok(())
    }
}

impl Drop for DeviceSocket {
    fn drop(&mut self) {
        let _ = self.ws.close(None);
        let _ = self.ws.flush();
    }
}

impl HubConn for DeviceSocket {
    fn next(&mut self, wait: Duration) -> CloudResult<Option<String>> {
        self.patience(wait)?;
        match self.ws.read() {
            Ok(Message::Text(t)) => Ok(Some(t.as_str().to_string())),
            Ok(Message::Close(frame)) => Err(match frame.map(|f| u16::from(f.code)) {
                Some(SIGNED_OUT) => CloudFail::Unauthorized,
                Some(REPLACED) => CloudFail::Conflict,
                _ => CloudFail::Offline("closed".into()),
            }),
            Ok(_) => Ok(None),
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                Ok(None)
            }
            Err(e) => Err(CloudFail::Offline(e.to_string())),
        }
    }

    fn send(&mut self, text: &str) -> CloudResult<()> {
        self.ws
            .send(Message::text(text))
            .map_err(|e| CloudFail::Offline(e.to_string()))
    }
}

pub fn pack(kind: &str, dir: &Path, file: &Path) -> AppResult<ResultFile> {
    let raw = std::fs::read(file).map_err(|e| AppError::msg(e.to_string()))?;
    let (kind, raw) = match kind {
        "slides" => {
            let html = String::from_utf8_lossy(&raw);
            (
                "slides",
                super::slides::inline_assets(dir, &html).into_bytes(),
            )
        }
        "reels" => ("reel", raw),
        "sheets" => ("sheet", raw),
        _ => ("pdf", raw),
    };
    let mut zip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    zip.write_all(&raw)
        .map_err(|e| AppError::msg(e.to_string()))?;
    let bytes = zip.finish().map_err(|e| AppError::msg(e.to_string()))?;
    Ok(ResultFile { kind, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_the_device_address() {
        let seat = Seat {
            id: "a-1".into(),
            name: "Máy & tôi".into(),
            os: "macos".into(),
        };
        assert_eq!(
            device_url("https://api.x.dev", &seat),
            "wss://api.x.dev/v1/devices/live?role=device&id=a-1&name=M%C3%A1y%20%26%20t%C3%B4i&os=macos"
        );
    }
}
