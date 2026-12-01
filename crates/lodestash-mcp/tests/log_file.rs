//! `lodestash-mcp` keeps its own daily log file beside the app's (release review M8) — and never
//! writes a log line to stdout, which is its MCP channel.

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn the_server_logs_to_its_file_and_stderr_and_never_to_stdout() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    let mut child = Command::new(env!("CARGO_BIN_EXE_lodestash-mcp"))
        .env("LODESTASH_ENGINE_JSON", dir.path().join("engine.json"))
        .env("LODESTASH_APP", dir.path().join("no-app"))
        .env("LODESTASH_LOGS_DIR", &logs)
        .env("RUST_LOG", "trace")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn lodestash-mcp");
    // stdin is closed from the start: the server leaves at once.
    let until = Instant::now() + Duration::from_secs(5);
    while child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < until, "lodestash-mcp did not leave");
        std::thread::sleep(Duration::from_millis(50));
    }
    let (mut out, mut err) = (String::new(), String::new());
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    assert!(out.is_empty(), "a log line on the MCP channel: {out}");
    assert!(err.contains("lodestash-mcp started"), "{err}");

    let file = std::fs::read_dir(&logs)
        .unwrap()
        .map(|e| e.unwrap())
        .find(|e| {
            let name = e.file_name().into_string().unwrap();
            name.starts_with("lodestash-mcp.") && name.ends_with(".log")
        })
        .expect("a lodestash-mcp log file");
    let text = std::fs::read_to_string(file.path()).unwrap();
    assert!(text.contains("lodestash-mcp started"), "{text}");
}
