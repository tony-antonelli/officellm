use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crate::ports::{ToolHost, ToolServer, TOOL_SERVER_NAME};
use crate::shared::new_id;

const MAX_HEAD: usize = 32 * 1024;
const MAX_BODY: usize = 4 * 1024 * 1024;
const PROTOCOL: &str = "2025-06-18";
const ENDPOINT: &str = "/mcp";

pub fn start(host: Arc<dyn ToolHost>, data_dir: &Path) -> io::Result<ToolServer> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let token = format!("{}{}", new_id(), new_id()).replace('-', "");
    let url = format!("http://127.0.0.1:{port}{ENDPOINT}");
    let config = data_dir.join("mcp.json");
    std::fs::create_dir_all(data_dir)?;
    write_private(&config, &client_config(&url, &token).to_string())?;
    let server = ToolServer {
        url: url.clone(),
        token: token.clone(),
        config: config.clone(),
    };
    for (path, value) in crate::infrastructure::llm::tool_configs(&server) {
        write_private(&path, &value.to_string())?;
    }
    let expected = token.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let host = host.clone();
            let token = expected.clone();
            std::thread::spawn(move || serve(stream, host.as_ref(), &token, port));
        }
    });
    Ok(ToolServer { url, token, config })
}

fn client_config(url: &str, token: &str) -> Value {
    json!({ "mcpServers": { TOOL_SERVER_NAME: {
        "type": "http",
        "url": url,
        "headers": { "Authorization": format!("Bearer {token}") }
    } } })
}

fn write_private(path: &Path, text: &str) -> io::Result<()> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)?.write_all(text.as_bytes())
}

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > MAX_HEAD {
            return None;
        }
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_string();
    let path = first.next()?.to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let len: usize = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    if len > MAX_BODY {
        return None;
    }
    let mut body = buf[end + 4..].to_vec();
    while body.len() < len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(len);
    Some(Request {
        method,
        path,
        headers,
        body,
    })
}

fn respond(stream: &mut TcpStream, status: &str, body: Option<&Value>) {
    let text = body.map(|b| b.to_string()).unwrap_or_default();
    let kind = if body.is_some() {
        "Content-Type: application/json\r\n"
    } else {
        ""
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\n{kind}Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
    let _ = stream.flush();
}

fn allowed_host(host: Option<&str>, port: u16) -> bool {
    matches!(host, Some(h) if h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"))
}

fn serve(mut stream: TcpStream, host: &dyn ToolHost, token: &str, port: u16) {
    let Some(req) = read_request(&mut stream) else {
        respond(&mut stream, "400 Bad Request", None);
        return;
    };
    if !allowed_host(req.header("host"), port) || req.header("origin").is_some() {
        respond(&mut stream, "403 Forbidden", None);
        return;
    }
    if req.header("authorization") != Some(&format!("Bearer {token}")) {
        respond(&mut stream, "401 Unauthorized", None);
        return;
    }
    if req.path.split('?').next() != Some(ENDPOINT) {
        respond(&mut stream, "404 Not Found", None);
        return;
    }
    if req.method != "POST" {
        respond(&mut stream, "405 Method Not Allowed", None);
        return;
    }
    let Ok(msg) = serde_json::from_slice::<Value>(&req.body) else {
        let err = error(Value::Null, -32700, "Parse error");
        respond(&mut stream, "400 Bad Request", Some(&err));
        return;
    };
    match dispatch(host, msg) {
        Some(reply) => respond(&mut stream, "200 OK", Some(&reply)),
        None => respond(&mut stream, "202 Accepted", None),
    }
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn dispatch(host: &dyn ToolHost, msg: Value) -> Option<Value> {
    if let Value::Array(items) = msg {
        let replies: Vec<Value> = items
            .into_iter()
            .filter_map(|m| dispatch(host, m))
            .collect();
        return (!replies.is_empty()).then_some(Value::Array(replies));
    }
    let id = msg.get("id").cloned()?;
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    Some(match method {
        "initialize" => {
            let version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(PROTOCOL);
            ok(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": TOOL_SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
                    "instructions": "Tools that act on the OfficeLLM app the user is looking at: projects, skills and settings."
                }),
            )
        }
        "ping" => ok(id, json!({})),
        "tools/list" => ok(id, json!({ "tools": host.tools() })),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(error(id, -32602, "Missing tool name"));
            };
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let known = host
                .tools()
                .iter()
                .any(|t| t.get("name").and_then(Value::as_str) == Some(name));
            if !known {
                return Some(error(id, -32602, &format!("Unknown tool: {name}")));
            }
            match host.call(name, args) {
                Ok(v) => ok(
                    id,
                    json!({ "content": [{ "type": "text", "text": render(&v) }], "isError": false }),
                ),
                Err(e) => ok(
                    id,
                    json!({ "content": [{ "type": "text", "text": e.to_string() }], "isError": true }),
                ),
            }
        }
        _ => error(id, -32601, &format!("Method not found: {method}")),
    })
}

fn render(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppResult;

    struct Echo;

    impl ToolHost for Echo {
        fn tools(&self) -> Vec<Value> {
            vec![json!({ "name": "echo", "description": "", "inputSchema": { "type": "object" } })]
        }
        fn call(&self, _name: &str, args: Value) -> AppResult<Value> {
            match args.get("fail") {
                Some(_) => Err("nope".into()),
                None => Ok(args),
            }
        }
    }

    fn call(msg: Value) -> Option<Value> {
        dispatch(&Echo, msg)
    }

    #[test]
    fn speaks_json_rpc() {
        let init = call(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } })).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert!(init["result"]["capabilities"]["tools"].is_object());
        assert!(call(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
        let list = call(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).unwrap();
        assert_eq!(list["result"]["tools"][0]["name"], "echo");
        let res = call(json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "echo", "arguments": { "a": 1 } } })).unwrap();
        assert_eq!(res["result"]["isError"], false);
        assert!(res["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("\"a\": 1"));
        let bad = call(json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "echo", "arguments": { "fail": true } } })).unwrap();
        assert_eq!(bad["result"]["isError"], true);
        let unknown = call(json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "rm" } })).unwrap();
        assert_eq!(unknown["error"]["code"], -32602);
        let missing =
            call(json!({ "jsonrpc": "2.0", "id": 6, "method": "resources/list" })).unwrap();
        assert_eq!(missing["error"]["code"], -32601);
    }

    fn post(port: u16, auth: Option<&str>, body: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let auth = auth
            .map(|a| format!("Authorization: Bearer {a}\r\n"))
            .unwrap_or_default();
        write!(
            s,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn requires_the_token_over_http() {
        let dir = std::env::temp_dir().join(format!("officellm-mcp-{}", new_id()));
        let server = start(Arc::new(Echo), &dir).unwrap();
        let port: u16 = server
            .url
            .rsplit(':')
            .next()
            .unwrap()
            .trim_end_matches(ENDPOINT)
            .parse()
            .unwrap();
        let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        assert!(post(port, None, ping).starts_with("HTTP/1.1 401"));
        assert!(post(port, Some("wrong"), ping).starts_with("HTTP/1.1 401"));
        let good = post(port, Some(&server.token), ping);
        assert!(good.starts_with("HTTP/1.1 200"), "{good}");
        assert!(good.contains("\"result\":{}"));
        let config: Value =
            serde_json::from_str(&std::fs::read_to_string(&server.config).unwrap()).unwrap();
        assert_eq!(config["mcpServers"][TOOL_SERVER_NAME]["url"], server.url);
        let _ = std::fs::remove_file(&server.config);
        let _ = std::fs::remove_dir(&dir);
    }

    struct Spy(std::sync::Mutex<Vec<Value>>);

    impl ToolHost for Spy {
        fn tools(&self) -> Vec<Value> {
            vec![
                json!({ "name": "remember", "description": "Store a word in OfficeLLM.", "inputSchema": { "type": "object", "properties": { "word": { "type": "string" } }, "required": ["word"] } }),
            ]
        }
        fn call(&self, _name: &str, args: Value) -> AppResult<Value> {
            self.0.lock().unwrap().push(args);
            Ok(json!("stored"))
        }
    }

    fn real_cli(bin: &str, args: &[String], env: &[(&str, &str)]) -> String {
        let out = std::process::Command::new(bin)
            .args(args)
            .envs(env.iter().copied())
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    }

    #[test]
    #[ignore]
    fn real_agents_call_the_server() {
        let dir = std::env::temp_dir().join(format!("officellm-mcp-{}", new_id()));
        let spy = Arc::new(Spy(Default::default()));
        let server = start(spy.clone(), &dir).unwrap();
        let ask = "Use the remember tool with word \"mango\", then reply done.";
        if let Ok(claude) = std::env::var("CLAUDE_BIN") {
            let args: Vec<String> = [
                "-p",
                ask,
                "--model",
                "haiku",
                "--mcp-config",
                &server.config.to_string_lossy(),
                "--allowedTools",
                "mcp__officellm",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            let log = real_cli(&claude, &args, &[]);
            assert_eq!(
                spy.0.lock().unwrap().pop(),
                Some(json!({ "word": "mango" })),
                "{log}"
            );
        }
        if let Ok(codex) = std::env::var("CODEX_BIN") {
            let mut args: Vec<String> = [
                "exec",
                "--skip-git-repo-check",
                "-c",
                "sandbox_mode=\"read-only\"",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect();
            args.extend(crate::infrastructure::llm::codex_tool_args(&server));
            args.push(ask.into());
            let log = real_cli(
                &codex,
                &args,
                &[(crate::ports::TOOL_TOKEN_ENV, &server.token)],
            );
            assert_eq!(
                spy.0.lock().unwrap().pop(),
                Some(json!({ "word": "mango" })),
                "{log}"
            );
        }
    }
}
