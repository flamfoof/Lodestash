//! A panic leaves its record in the log file before the process goes on (or ends): the message,
//! the thread, where it happened and a backtrace. Its own test binary, because `init` installs the
//! process's subscriber and panic hook.

use lodestash_log::{init, is_log_file, Process};

#[test]
fn a_panic_is_written_to_the_file_with_its_location() {
    let dir = tempfile::tempdir().unwrap();
    let logs = dir.path().join("logs");
    let logging = init(Process::Mcp, "info", Some(logs.clone()));
    assert_eq!(logging.dir.as_deref(), Some(logs.as_path()));
    assert_eq!(logging.problem, None);

    let line = line!() + 3;
    let joined = std::thread::Builder::new()
        .name("worker-7".into())
        .spawn(|| panic!("the catalog vanished; token=abc123"))
        .unwrap()
        .join();
    assert!(joined.is_err());

    let file = std::fs::read_dir(&logs)
        .unwrap()
        .map(|e| e.unwrap())
        .find(|e| is_log_file(Process::Mcp, e.file_name().to_str().unwrap()))
        .expect("a lodestash-mcp log file");
    let text = std::fs::read_to_string(file.path()).unwrap();
    assert!(text.contains("lodestash-mcp started"), "{text}");
    assert!(
        text.contains("panic: the catalog vanished; token=[redacted]"),
        "{text}"
    );
    assert!(text.contains("worker-7"), "{text}");
    assert!(
        text.contains(&format!("panic_record.rs:{line}:")),
        "the location is in the record:\n{text}"
    );
    assert!(text.contains("backtrace:"), "{text}");
    assert!(!text.contains("abc123"), "{text}");
}
