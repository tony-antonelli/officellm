use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use crate::domain::account::{callback_from_target, Callback};
use crate::error::{AppError, AppResult};
use crate::ports::{PendingRedirect, RedirectListener};

const WAIT: Duration = Duration::from_secs(300);
const POLL: Duration = Duration::from_millis(100);
const MAX_REQUEST: usize = 8 * 1024;

pub struct LoopbackListener;

struct Pending {
    listener: TcpListener,
    port: u16,
    timeout: Duration,
}

impl RedirectListener for LoopbackListener {
    fn bind(&self) -> AppResult<Box<dyn PendingRedirect>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        Ok(Box::new(Pending {
            listener,
            port,
            timeout: WAIT,
        }))
    }
}

fn read_target(stream: &mut TcpStream) -> Option<String> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < MAX_REQUEST {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let text = String::from_utf8_lossy(&buf);
    let mut parts = text.lines().next()?.split_whitespace();
    (parts.next()? == "GET").then(|| parts.next().map(str::to_string))?
}

fn page(ok: bool, app_link: bool) -> String {
    let (title, body) = if ok {
        (
            tr!("Đã đăng nhập OfficeLLM", "Signed in to OfficeLLM"),
            tr!(
                "Đang mở lại ứng dụng. Bạn có thể đóng tab này.",
                "Taking you back to the app. You can close this tab."
            ),
        )
    } else {
        (
            tr!("Chưa đăng nhập được", "Sign-in did not finish"),
            tr!(
                "Quay lại OfficeLLM để thử lại.",
                "Return to OfficeLLM to try again."
            ),
        )
    };
    let open = if app_link {
        let link = format!("{}://signed-in", crate::SCHEME);
        format!(
            "<p><a href=\"{link}\" style=\"display:inline-block;margin-top:8px;padding:9px 18px;border-radius:8px;background:#1a62d6;color:#fff;text-decoration:none;font-weight:550\">{}</a></p><script>location.href=\"{link}\"</script>",
            tr!("Mở OfficeLLM", "Open OfficeLLM")
        )
    } else {
        String::new()
    };
    format!(
        "<!doctype html><meta charset=\"utf-8\"><title>{title}</title><body style=\"font:15px -apple-system,system-ui;margin:18vh auto;max-width:420px;color:#1f2328;text-align:center\"><h2>{title}</h2><p style=\"color:#57606a\">{body}</p>{open}</body>"
    )
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\ncache-control: no-store\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.flush();
}

impl PendingRedirect for Pending {
    fn port(&self) -> u16 {
        self.port
    }

    fn wait(&self, stop: &dyn Fn() -> bool) -> AppResult<Callback> {
        let deadline = Instant::now() + self.timeout;
        loop {
            if stop() {
                return Err(tr!("Đã huỷ đăng nhập.", "Sign-in cancelled.").into());
            }
            if Instant::now() >= deadline {
                return Err(tr!(
                    "Quá thời gian đăng nhập. Hãy thử lại.",
                    "Timed out waiting for sign-in. Please try again."
                )
                .into());
            }
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let cb = read_target(&mut stream).and_then(|t| callback_from_target(&t));
                    match cb {
                        Some(cb) => {
                            respond(
                                &mut stream,
                                "200 OK",
                                &page(cb.code.is_some(), !cfg!(debug_assertions)),
                            );
                            return Ok(cb);
                        }
                        None => respond(&mut stream, "404 Not Found", ""),
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(POLL),
                Err(e) => return Err(AppError::msg(e.to_string())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(port: u16, target: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn ignores_other_paths_and_returns_the_callback() {
        let pending = LoopbackListener.bind().unwrap();
        let port = pending.port();
        let client = std::thread::spawn(move || {
            let miss = get(port, "/favicon.ico");
            let hit = get(port, "/callback?code=c1&state=s1");
            (miss, hit)
        });
        let cb = pending.wait(&|| false).unwrap();
        let (miss, hit) = client.join().unwrap();
        assert!(miss.starts_with("HTTP/1.1 404"));
        assert!(hit.starts_with("HTTP/1.1 200"));
        assert_eq!(cb.code.as_deref(), Some("c1"));
        assert_eq!(cb.state, "s1");
    }

    #[test]
    fn page_links_back_to_the_app_only_when_asked() {
        assert!(page(true, true).contains("officellm-dev://signed-in"));
        assert!(!page(true, false).contains("officellm-dev://signed-in"));
    }

    #[test]
    fn stops_when_asked_and_on_timeout() {
        let pending = LoopbackListener.bind().unwrap();
        assert!(pending.wait(&|| true).is_err());
        let quick = Pending {
            listener: TcpListener::bind("127.0.0.1:0").unwrap(),
            port: 0,
            timeout: Duration::from_millis(50),
        };
        quick.listener.set_nonblocking(true).unwrap();
        assert!(quick.wait(&|| false).is_err());
    }
}
