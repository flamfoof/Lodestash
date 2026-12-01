//! `lodestash-mcp --http` driven as a host drives it: the built binary on an ephemeral loopback
//! port, one JSON-RPC request per HTTP POST.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::STEP;

pub const TOKEN: &str = "http-e2e-token-0123456789abcdefghijklmnop";

/// The binary with `--http 0`, its endpoint read from the one line it prints.
pub struct HttpMcp {
    child: Child,
    stdin: Option<ChildStdin>,
    pub port: u16,
}

impl HttpMcp {
    pub fn spawn(handshake: &Path, app: &Path, token: Option<&str>) -> Result<HttpMcp, Child> {
        HttpMcp::spawn_admitting(handshake, app, token, None)
    }

    /// [`Self::spawn`], admitting the agent destinations' own `destinations` too (ADR-0044), as
    /// the app hands them over: comma-separated in `LODESTASH_MCP_DESTINATION_TOKENS`.
    pub fn spawn_admitting(
        handshake: &Path,
        app: &Path,
        token: Option<&str>,
        destinations: Option<&str>,
    ) -> Result<HttpMcp, Child> {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_lodestash-mcp"));
        cmd.args(["--http", "0"])
            .env("LODESTASH_ENGINE_JSON", handshake)
            .env("LODESTASH_APP", app)
            .env_remove("LODESTASH_MCP_TOKEN")
            .env_remove("LODESTASH_MCP_DESTINATION_TOKENS")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(token) = token {
            cmd.env("LODESTASH_MCP_TOKEN", token);
        }
        if let Some(destinations) = destinations {
            cmd.env("LODESTASH_MCP_DESTINATION_TOKENS", destinations);
        }
        let mut child = cmd.spawn().expect("spawn lodestash-mcp --http");
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = BufReader::new(stdout).read_line(&mut line);
            let _ = tx.send(line);
        });
        let line = rx.recv_timeout(STEP).unwrap_or_default();
        let Some(port) = line
            .trim()
            .strip_prefix("http://127.0.0.1:")
            .and_then(|rest| rest.strip_suffix("/mcp"))
            .and_then(|port| port.parse().ok())
        else {
            return Err(child);
        };
        Ok(HttpMcp {
            stdin: child.stdin.take(),
            child,
            port,
        })
    }

    /// One JSON-RPC request over HTTP; the reply's JSON body.
    pub fn request(&self, id: i64, method: &str, params: Value) -> Value {
        let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.request_text(method, &body.to_string())
    }

    /// One JSON-RPC request whose body is `body` as written — for what `json!` cannot build (a
    /// repeated key): the HTTP status and the JSON body, if it had one. `method` decides the
    /// protocol-version header.
    pub fn request_raw(&self, method: &str, body: &str) -> (u16, Option<Value>) {
        let (status, json) = self.exchange(method, body);
        (status, serde_json::from_str(&json).ok())
    }

    /// One JSON-RPC request with `bearer` in place of the server's token: the HTTP status and the
    /// JSON body, if it had one.
    #[allow(dead_code)]
    pub fn request_as(
        &self,
        bearer: &str,
        id: i64,
        method: &str,
        params: Value,
    ) -> (u16, Option<Value>) {
        let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let (status, json) = self.exchange_as(bearer, method, &body.to_string());
        (status, serde_json::from_str(&json).ok())
    }

    fn request_text(&self, method: &str, body: &str) -> Value {
        let (status, json) = self.exchange(method, body);
        assert_eq!(status, 200, "{method}: {json}");
        serde_json::from_str(&json).unwrap_or_else(|e| panic!("{method}: {e}: {json}"))
    }

    fn exchange(&self, method: &str, body: &str) -> (u16, String) {
        self.exchange_as(TOKEN, method, body)
    }

    fn exchange_as(&self, bearer: &str, method: &str, body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(STEP)).unwrap();
        let version = if method == "initialize" {
            String::new()
        } else {
            "MCP-Protocol-Version: 2025-11-25\r\n".into()
        };
        write!(
            stream,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {bearer}\r\n\
             Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
             {version}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
            self.port,
            body.len()
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let status = answer
            .get(9..12)
            .and_then(|code| code.parse().ok())
            .unwrap_or_else(|| panic!("{method}: not HTTP: {answer}"));
        let json = answer.split_once("\r\n\r\n").map_or("", |(_, b)| b);
        (status, json.to_string())
    }

    /// Close stdin, as a parent that went away does; how long the process took to leave.
    pub fn close_and_time_exit(mut self) -> Option<Duration> {
        let start = Instant::now();
        drop(self.stdin.take());
        while start.elapsed() < STEP {
            if self.child.try_wait().unwrap().is_some() {
                return Some(start.elapsed());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }
}

impl Drop for HttpMcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
