//! `lodestash-mcp --http` as a client sees it: the built binary on an ephemeral loopback port,
//! forwarding to today's `/v1` router on a temp catalog through a temp `engine.json`. The tools
//! are stdio's, the app answers them, and the process leaves when its stdin closes. The door's
//! refusals (Host, Origin, token, size, versions) are `src/http.rs`'s in-process tests.

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

use common::{App, Mcp, STEP};
use serde_json::{json, Value};

const TOKEN: &str = "http-e2e-token-0123456789abcdefghijklmnop";

/// The binary with `--http 0`, its endpoint read from the one line it prints.
struct HttpMcp {
    child: Child,
    stdin: Option<ChildStdin>,
    port: u16,
}

impl HttpMcp {
    fn spawn(handshake: &Path, app: &Path, token: Option<&str>) -> Result<HttpMcp, Child> {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_lodestash-mcp"));
        cmd.args(["--http", "0"])
            .env("LODESTASH_ENGINE_JSON", handshake)
            .env("LODESTASH_APP", app)
            .env_remove("LODESTASH_MCP_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(token) = token {
            cmd.env("LODESTASH_MCP_TOKEN", token);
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
    fn request(&self, id: i64, method: &str, params: Value) -> Value {
        let body = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let body = body.to_string();
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream.set_read_timeout(Some(STEP)).unwrap();
        let version = if method == "initialize" {
            String::new()
        } else {
            "MCP-Protocol-Version: 2025-11-25\r\n".into()
        };
        write!(
            stream,
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {TOKEN}\r\n\
             Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
             {version}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
            self.port,
            body.len()
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 200"), "{method}: {answer}");
        let (_, json) = answer.split_once("\r\n\r\n").expect("a body");
        serde_json::from_str(json).unwrap_or_else(|e| panic!("{method}: {e}: {json}"))
    }

    /// Close stdin, as a parent that went away does; how long the process took to leave.
    fn close_and_time_exit(mut self) -> Option<Duration> {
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

fn names(list: &Value) -> Vec<String> {
    let mut names: Vec<String> = list["tools"]
        .as_array()
        .unwrap_or_else(|| panic!("no tools: {list}"))
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    names.sort();
    names
}

/// Same tools as stdio, answered by the app; `get_server_info` names the transport; no session.
#[test]
fn over_http_the_tools_are_stdios_and_the_app_answers_them() {
    let app = App::start();
    app.publish();
    let http = HttpMcp::spawn(&app.handshake, &app.no_app(), Some(TOKEN))
        .unwrap_or_else(|_| panic!("the server did not print its endpoint"));

    let init = http.request(
        1,
        "initialize",
        json!({"protocolVersion": "2025-11-25", "capabilities": {},
               "clientInfo": {"name": "http e2e", "version": "0"}}),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-11-25", "{init}");
    assert_eq!(init["result"]["serverInfo"]["name"], "lodestash");

    let over_http = names(&http.request(2, "tools/list", json!({}))["result"]);
    let mut stdio = Mcp::spawn(&app.handshake, &app.no_app());
    stdio.initialize();
    let over_stdio = names(&stdio.request("tools/list", json!({}))["result"]);
    assert_eq!(over_http, over_stdio, "one catalog, two transports");
    assert!(stdio.close().success());

    let found = http.request(
        3,
        "tools/call",
        json!({"name": "search_assets", "arguments": {"query": "mossy"}}),
    );
    let results = &found["result"]["structuredContent"]["results"];
    assert!(
        results
            .as_array()
            .is_some_and(|r| r.iter().any(|a| a["id"] == app.asset)),
        "the app's answer: {found}"
    );

    let info = http.request(
        4,
        "tools/call",
        json!({"name": "get_server_info", "arguments": {}}),
    );
    let mcp = &info["result"]["structuredContent"]["mcp"];
    assert_eq!(mcp["transport"], "http", "{info}");
    assert_eq!(mcp["port"], app.port, "forwarded to the app's port: {info}");

    let left = http.close_and_time_exit();
    assert!(left.is_some(), "the server outlived its stdin");
}

/// No token, or a weak one: the process exits with an error and prints no endpoint — nothing was
/// bound to print.
#[test]
fn refuses_to_start_without_a_strong_token() {
    let dir = tempfile::tempdir().unwrap();
    let handshake = dir.path().join("engine.json");
    let app = dir.path().join("no-such-app.exe");
    for token in [
        None,
        Some("short"),
        Some("has a space in it, so it is not a token"),
    ] {
        match HttpMcp::spawn(&handshake, &app, token) {
            Ok(_) => panic!("started with token {token:?}"),
            Err(mut child) => {
                let until = Instant::now() + STEP;
                let status = loop {
                    if let Some(status) = child.try_wait().unwrap() {
                        break status;
                    }
                    assert!(Instant::now() < until, "still running with token {token:?}");
                    std::thread::sleep(Duration::from_millis(20));
                };
                assert_eq!(status.code(), Some(2), "token {token:?}");
            }
        }
    }
}
