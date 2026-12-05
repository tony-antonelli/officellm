use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use super::Step;
use crate::error::{AppError, AppResult};
use crate::ports::{TurnHandle, TurnSink};
use crate::shared::tail;

const STDERR_TAIL: usize = 4000;
const POLL: Duration = Duration::from_millis(50);

pub struct Proc {
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    stdout: ChildStdout,
    stderr: JoinHandle<String>,
}

pub fn spawn(bin: &Path, args: &[String], dir: &Path, env: &[(String, String)]) -> AppResult<Proc> {
    let name = bin
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut child = super::super::system::command(bin)
        .args(args)
        .current_dir(dir)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            AppError::msg(tr!(
                "Không chạy được {}: {}",
                "Could not run {}: {}",
                name,
                e
            ))
        })?;
    let stdout = child.stdout.take().ok_or(tr!(
        "Không nhận được phản hồi từ AI",
        "Could not read stdout"
    ))?;
    let mut err = child.stderr.take();
    let stderr = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_string(&mut s);
        }
        tail(&s, STDERR_TAIL)
    });
    let stdin = child.stdin.take();
    Ok(Proc {
        child: Arc::new(Mutex::new(child)),
        stdin: Arc::new(Mutex::new(stdin)),
        stdout,
        stderr,
    })
}

fn write_line(stdin: &Mutex<Option<ChildStdin>>, v: &Value) -> AppResult<()> {
    if let Some(si) = stdin.lock().unwrap().as_mut() {
        writeln!(si, "{v}")?;
    }
    Ok(())
}

pub struct ProcHandle {
    child: Arc<Mutex<Child>>,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    reply: Option<fn(&str, bool, &Value) -> Value>,
}

impl TurnHandle for ProcHandle {
    fn stop(&self) {
        self.stdin.lock().unwrap().take();
        let _ = self.child.lock().unwrap().kill();
    }

    fn answer_permission(&self, request_id: &str, allow: bool, input: &Value) -> AppResult<()> {
        let reply = self.reply.ok_or(tr!(
            "AI này không cần xin phép.",
            "This LLM does not ask for permission."
        ))?;
        write_line(&self.stdin, &reply(request_id, allow, input))
    }
}

impl Proc {
    pub fn send(&self, data: &str, close: bool) -> AppResult<()> {
        let mut g = self.stdin.lock().unwrap();
        if let Some(si) = g.as_mut() {
            si.write_all(data.as_bytes())?;
        }
        if close {
            g.take();
        }
        Ok(())
    }

    pub fn run<P>(
        self,
        sink: Arc<dyn TurnSink>,
        reply: Option<fn(&str, bool, &Value) -> Value>,
        mut parse: P,
    ) -> Box<dyn TurnHandle>
    where
        P: FnMut(&Value, &dyn TurnSink) -> Vec<Step> + Send + 'static,
    {
        let handle = ProcHandle {
            child: self.child.clone(),
            stdin: self.stdin.clone(),
            reply,
        };
        let Proc {
            child,
            stdin,
            stdout,
            stderr,
        } = self;
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                for step in parse(&v, sink.as_ref()) {
                    match step {
                        Step::Event(ev) => sink.event(ev),
                        Step::Write(msg) => {
                            let _ = write_line(&stdin, &msg);
                        }
                        Step::CloseInput => {
                            stdin.lock().unwrap().take();
                        }
                    }
                }
            }
            let code = wait(&child);
            let err = stderr.join().unwrap_or_default();
            sink.finish(code, err);
        });
        Box::new(handle)
    }
}

fn wait(child: &Mutex<Child>) -> Option<i32> {
    loop {
        match child.lock().unwrap().try_wait() {
            Ok(Some(s)) => return s.code(),
            Ok(None) => {}
            Err(_) => return None,
        }
        std::thread::sleep(POLL);
    }
}
