//! The pinned downloads, against listeners the tests open on loopback — never the network.

use std::ffi::OsString;

use super::*;

/// A loopback server: every request is handed, with its path, to `respond`, which writes
/// what it likes to the connection. Returns the server's base URL and how many requests it
/// has seen. Its thread ends with the test process.
fn serve(
    respond: impl Fn(&str, &mut std::net::TcpStream) + Send + 'static,
) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                match stream.read(&mut byte) {
                    Ok(1) => head.push(byte[0]),
                    _ => break,
                }
            }
            count.fetch_add(1, Ordering::SeqCst);
            let request = String::from_utf8_lossy(&head).into_owned();
            let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
            respond(&path, &mut stream);
            let _ = stream.flush();
        }
    });
    (base, seen)
}

/// A whole `200` answer carrying `body`.
fn ok(body: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(body);
    out
}

/// A server that answers every request with `body`.
fn serving(body: Vec<u8>) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    serve(move |_, stream| {
        let _ = stream.write_all(&ok(&body));
    })
}

fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn sha512(bytes: &[u8]) -> String {
    hex(&Sha512::digest(bytes))
}

const QUICK: Patience = Patience {
    connect: std::time::Duration::from_secs(2),
    read: std::time::Duration::from_millis(400),
};

const MODEL: &[u8] = b"the model its publisher released";

fn progress() -> Arc<JobProgress> {
    Arc::new(JobProgress::default())
}

/// What is in `dir`, by name.
fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Review B14. Whatever bytes the address served were installed as the model and loaded.
/// Only the pinned bytes are: anything else is refused, and nothing is left behind — no
/// model, and no `.part` that a later run could mistake for one.
#[test]
fn bytes_that_are_not_the_pinned_ones_are_refused_and_nothing_is_installed() {
    let dir = tempfile::tempdir().expect("tmp");
    let (base, _) = serving(b"not the model anyone published!!".to_vec());
    let url = format!("{base}/m.onnx");
    let digest = sha256(MODEL);
    let pin = Pin {
        url: &url,
        dest: "m.onnx",
        size: MODEL.len() as u64,
        hash: Hash::Sha256(&digest),
    };
    assert_eq!(pin.size, 32, "same length, so only the digest can tell");

    let refused = fetch_all(dir.path(), &[pin], QUICK, &progress()).unwrap_err();

    assert!(refused.contains("not the pinned file"), "{refused}");
    assert_eq!(files(dir.path()), Vec::<String>::new());
}

#[test]
fn the_pinned_bytes_are_installed_and_a_second_run_downloads_nothing() {
    let dir = tempfile::tempdir().expect("tmp");
    let (base, requests) = serving(MODEL.to_vec());
    let url = format!("{base}/m.onnx");
    let digest = sha256(MODEL);
    let pin = Pin {
        url: &url,
        dest: "m.onnx",
        size: MODEL.len() as u64,
        hash: Hash::Sha256(&digest),
    };
    let p = progress();

    fetch_all(dir.path(), &[pin], QUICK, &p).expect("install");

    assert_eq!(
        std::fs::read(dir.path().join("m.onnx")).expect("model"),
        MODEL
    );
    assert_eq!(files(dir.path()), ["m.onnx"]);
    assert_eq!(p.done.load(Ordering::Relaxed), MODEL.len() as u64);
    // Already there and verified: no request, and it still counts toward the bar.
    fetch_all(dir.path(), &[pin], QUICK, &p).expect("resume");
    assert_eq!(requests.load(Ordering::SeqCst), 1);
}

/// A pin may state a SHA-512 (NuGet's algorithm): checked the same way, in that algorithm — a
/// file with the right SHA-256 but pinned by SHA-512 is judged by the SHA-512.
#[test]
fn a_sha512_pin_is_checked_in_its_own_algorithm() {
    let (base, _) = serving(MODEL.to_vec());
    let url = format!("{base}/m.onnx");
    let (right, wrong) = (sha512(MODEL), sha512(b"another file"));
    for (digest, installs) in [(&wrong, false), (&right, true)] {
        let dir = tempfile::tempdir().expect("tmp");
        let pin = Pin {
            url: &url,
            dest: "m.onnx",
            size: MODEL.len() as u64,
            hash: Hash::Sha512(digest),
        };
        let result = fetch_all(dir.path(), &[pin], QUICK, &progress());
        if installs {
            result.expect("the pinned bytes");
            assert_eq!(files(dir.path()), ["m.onnx"]);
        } else {
            let refused = result.unwrap_err();
            assert!(refused.contains("its sha512 is"), "{refused}");
            assert_eq!(files(dir.path()), Vec::<String>::new());
        }
    }
}

/// A file that is already there is trusted only if it is the pinned one — and one that is
/// not is reported, never deleted: it may be a model the person put there on purpose.
#[test]
fn a_file_already_there_that_is_not_the_pinned_one_is_reported_and_left_alone() {
    let dir = tempfile::tempdir().expect("tmp");
    std::fs::write(dir.path().join("m.onnx"), b"someone else's model").expect("write");
    let (base, requests) = serving(MODEL.to_vec());
    let url = format!("{base}/m.onnx");
    let digest = sha256(MODEL);
    let pin = Pin {
        url: &url,
        dest: "m.onnx",
        size: MODEL.len() as u64,
        hash: Hash::Sha256(&digest),
    };

    let refused = fetch_all(dir.path(), &[pin], QUICK, &progress()).unwrap_err();

    assert!(refused.contains("remove the models"), "{refused}");
    assert_eq!(
        std::fs::read(dir.path().join("m.onnx")).expect("still there"),
        b"someone else's model"
    );
    assert_eq!(
        requests.load(Ordering::SeqCst),
        0,
        "nothing was fetched over it"
    );
}

#[test]
fn a_short_or_a_long_transfer_is_refused() {
    let digest = sha256(MODEL);
    for (body, why) in [
        (&MODEL[..10], "truncated"),
        (
            b"the model its publisher released, and then some".as_slice(),
            "longer",
        ),
    ] {
        let dir = tempfile::tempdir().expect("tmp");
        let (base, _) = serving(body.to_vec());
        let url = format!("{base}/m.onnx");
        let pin = Pin {
            url: &url,
            dest: "m.onnx",
            size: MODEL.len() as u64,
            hash: Hash::Sha256(&digest),
        };
        let refused = fetch_all(dir.path(), &[pin], QUICK, &progress()).unwrap_err();
        assert!(refused.contains(why), "{refused}");
        assert_eq!(files(dir.path()), Vec::<String>::new(), "{why}");
    }
}

/// A server that stops sending ends the download as an error inside the read timeout — it
/// used to hold the download, and its row in the tray, for as long as the server liked.
#[test]
fn a_server_that_stops_sending_ends_in_an_error_not_a_hang() {
    let dir = tempfile::tempdir().expect("tmp");
    let (base, _) = serve(|_, stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 32\r\n\r\nthe mod");
        let _ = stream.flush();
        // Hold the connection open and say nothing more.
        std::thread::sleep(std::time::Duration::from_secs(3));
    });
    let url = format!("{base}/m.onnx");
    let digest = sha256(MODEL);
    let pin = Pin {
        url: &url,
        dest: "m.onnx",
        size: MODEL.len() as u64,
        hash: Hash::Sha256(&digest),
    };
    let started = std::time::Instant::now();

    let refused = fetch_all(dir.path(), &[pin], QUICK, &progress()).unwrap_err();

    assert!(
        started.elapsed() < std::time::Duration::from_secs(2),
        "the download waited {:?} on a silent server",
        started.elapsed()
    );
    assert!(refused.starts_with("read m.onnx"), "{refused}");
    assert_eq!(files(dir.path()), Vec::<String>::new());
}

/// A zip holding `members`, built with the crate that reads it.
fn archive(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in members {
        zip.start_file(*name, options).expect("member");
        zip.write_all(bytes).expect("bytes");
    }
    zip.finish().expect("zip").into_inner()
}

const RUNTIME: &[u8] = b"the win-x64 runtime";
const PROVIDERS: &[u8] = b"its providers";

/// A package shaped like `Microsoft.ML.OnnxRuntime`'s `.nupkg`: the NuGet bookkeeping, and an
/// `onnxruntime.dll` for **every** Windows architecture — the win-arm64 one first, so a lookup by
/// file name alone would take the wrong one.
fn nupkg() -> Vec<u8> {
    archive(&[
        ("_rels/.rels", b"<Relationships/>"),
        ("Microsoft.ML.OnnxRuntime.nuspec", b"<package/>"),
        ("LICENSE", b"MIT"),
        (
            "runtimes/win-arm64/native/onnxruntime.dll",
            b"the arm64 one",
        ),
        (
            "runtimes/win-arm64/native/onnxruntime_providers_shared.dll",
            b"arm64 providers",
        ),
        ("runtimes/win-x64/native/onnxruntime.dll", RUNTIME),
        (
            "runtimes/win-x64/native/onnxruntime.lib",
            b"an import library",
        ),
        (
            "runtimes/win-x64/native/onnxruntime_providers_shared.dll",
            PROVIDERS,
        ),
        ("runtimes/win-x86/native/onnxruntime.dll", b"the x86 one"),
        ("runtimes/linux-x64/native/libonnxruntime.so", b"elf"),
        ("[Content_Types].xml", b"<Types/>"),
    ])
}

/// The two win-x64 members of [`nupkg`], pinned.
fn members(runtime: &str, providers: &str) -> [Member<'static>; 2] {
    let leak = |s: &str| -> &'static str { Box::leak(s.to_string().into_boxed_str()) };
    [
        Member {
            path: "runtimes/win-x64/native/onnxruntime.dll",
            size: RUNTIME.len() as u64,
            sha256: leak(runtime),
        },
        Member {
            path: "runtimes/win-x64/native/onnxruntime_providers_shared.dll",
            size: PROVIDERS.len() as u64,
            sha256: leak(providers),
        },
    ]
}

/// The runtime is code loaded into the process, so it is pinned twice: the package (by the
/// SHA-512 NuGet states), and each dll taken out of it, by its whole path. A dll that is not its
/// pinned bytes installs nothing at all; the other architectures' dlls of the same name are never
/// taken; the bar counts the package.
#[test]
fn the_runtime_is_installed_only_from_the_pinned_package_and_the_pinned_dlls() {
    let zip = nupkg();
    let (base, _) = serving(zip.clone());
    let url = format!("{base}/microsoft.ml.onnxruntime.1.22.1.nupkg");
    let digest = sha512(&zip);
    let pin = Pin {
        url: &url,
        dest: "microsoft.ml.onnxruntime.1.22.1.nupkg",
        size: zip.len() as u64,
        hash: Hash::Sha512(&digest),
    };
    let (runtime, providers) = (sha256(RUNTIME), sha256(PROVIDERS));
    let good = members(&runtime, &providers);

    // One dll is not what was pinned: neither is installed.
    let dir = tempfile::tempdir().expect("tmp");
    let tampered = members(&runtime, &runtime);
    let refused = install_runtime(dir.path(), pin, &tampered, QUICK, &progress()).unwrap_err();
    assert!(refused.contains("not the pinned file"), "{refused}");
    assert_eq!(files(dir.path()), Vec::<String>::new());

    // The package is not what was pinned: it is not even opened.
    let other = sha512(b"another package");
    let wrong = Pin {
        hash: Hash::Sha512(&other),
        ..pin
    };
    let refused = install_runtime(dir.path(), wrong, &good, QUICK, &progress()).unwrap_err();
    assert!(refused.contains("its sha512 is"), "{refused}");
    assert_eq!(files(dir.path()), Vec::<String>::new());

    // A pinned member the package does not hold: nothing.
    let mut absent = good;
    absent[1].path = "runtimes/win-x64/native/not_in_the_package.dll";
    let refused = install_runtime(dir.path(), pin, &absent, QUICK, &progress()).unwrap_err();
    assert!(refused.contains("every pinned file"), "{refused}");
    assert_eq!(files(dir.path()), Vec::<String>::new());

    // Both as pinned: the two win-x64 dlls, and nothing else — not the package, not the other
    // architectures' dlls of the same name, not the import library.
    let p = progress();
    install_runtime(dir.path(), pin, &good, QUICK, &p).expect("install");
    assert_eq!(
        files(dir.path()),
        ["onnxruntime.dll", "onnxruntime_providers_shared.dll"]
    );
    assert_eq!(
        std::fs::read(dir.path().join("onnxruntime.dll")).expect("dll"),
        RUNTIME
    );
    assert_eq!(p.total.load(Ordering::Relaxed), zip.len() as u64);
    assert_eq!(p.done.load(Ordering::Relaxed), zip.len() as u64);
}

/// A runtime already in the folder: the pinned one is not downloaded again; any other — one the
/// person installed by hand — is reported and left alone, and nothing is fetched over it.
#[test]
fn a_runtime_already_there_is_kept_only_if_it_is_the_pinned_one() {
    let zip = nupkg();
    let (base, requests) = serving(zip.clone());
    let url = format!("{base}/ort.nupkg");
    let digest = sha512(&zip);
    let pin = Pin {
        url: &url,
        dest: "ort.nupkg",
        size: zip.len() as u64,
        hash: Hash::Sha512(&digest),
    };
    let (runtime, providers) = (sha256(RUNTIME), sha256(PROVIDERS));
    let good = members(&runtime, &providers);

    let dir = tempfile::tempdir().expect("tmp");
    std::fs::write(
        dir.path().join("onnxruntime.dll"),
        b"a 1.22.0 from elsewhere",
    )
    .unwrap();
    let refused = install_runtime(dir.path(), pin, &good, QUICK, &progress()).unwrap_err();
    assert!(refused.contains("left alone"), "{refused}");
    assert_eq!(
        std::fs::read(dir.path().join("onnxruntime.dll")).unwrap(),
        b"a 1.22.0 from elsewhere"
    );
    assert_eq!(files(dir.path()), ["onnxruntime.dll"]);
    assert_eq!(requests.load(Ordering::SeqCst), 0);

    // Half there (the pinned dll, no providers): the package is fetched for the missing one only.
    let dir = tempfile::tempdir().expect("tmp");
    std::fs::write(dir.path().join("onnxruntime.dll"), RUNTIME).unwrap();
    install_runtime(dir.path(), pin, &good, QUICK, &progress()).expect("the missing one");
    assert_eq!(
        files(dir.path()),
        ["onnxruntime.dll", "onnxruntime_providers_shared.dll"]
    );
    assert_eq!(requests.load(Ordering::SeqCst), 1);

    // All there and pinned: no request, and the bar is full.
    let p = progress();
    install_runtime(dir.path(), pin, &good, QUICK, &p).expect("already installed");
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    assert_eq!(
        p.done.load(Ordering::Relaxed),
        p.total.load(Ordering::Relaxed)
    );
}

/// A cancel during the package's download leaves nothing behind.
#[test]
fn a_cancelled_runtime_download_leaves_nothing() {
    let zip = nupkg();
    let (base, _) = serving(zip.clone());
    let url = format!("{base}/ort.nupkg");
    let digest = sha512(&zip);
    let pin = Pin {
        url: &url,
        dest: "ort.nupkg",
        size: zip.len() as u64,
        hash: Hash::Sha512(&digest),
    };
    let (runtime, providers) = (sha256(RUNTIME), sha256(PROVIDERS));
    let dir = tempfile::tempdir().expect("tmp");
    let p = progress();
    p.cancelled.store(true, Ordering::Relaxed);
    let refused =
        install_runtime(dir.path(), pin, &members(&runtime, &providers), QUICK, &p).unwrap_err();
    assert_eq!(refused, "cancelled");
    assert_eq!(files(dir.path()), Vec::<String>::new());
}

/// Standard base64 (RFC 4648, padded) — to hold a hex digest to the registry's own statement.
fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn unhex(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex"))
        .collect()
}

fn lower_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The pins this build ships: every model address names a revision (never a branch), every digest
/// is a whole one; the runtime is NuGet's 1.22.x package at its version's own address, pinned by
/// the very SHA-512 the registry states, and its dlls are the win-x64 ones.
#[test]
fn every_shipped_pin_names_an_immutable_address_and_a_digest() {
    for pin in SIGLIP.iter().chain(CLAP) {
        let (_, rest) = pin.url.split_once("/resolve/").expect("a resolve URL");
        let revision = rest.split('/').next().expect("revision");
        assert!(
            revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit()),
            "{} is not pinned to a commit: {revision}",
            pin.dest
        );
        assert!(pin.url.starts_with("https://"), "{}", pin.url);
        let Hash::Sha256(digest) = pin.hash else {
            panic!("{}: Hugging Face states SHA-256", pin.dest)
        };
        assert!(lower_hex(digest, 64), "{}: {digest}", pin.dest);
        assert!(pin.size > 0);
    }
    assert_eq!(total(SIGLIP), 412_538_967);
    assert_eq!(total(CLAP), 163_013_704);

    assert!(ORT_VERSION.starts_with("1.22."), "ort binds ORT 1.22.x");
    assert_eq!(
        ORT_ARCHIVE.url,
        format!(
            "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/{v}/\
             microsoft.ml.onnxruntime.{v}.nupkg",
            v = ORT_VERSION
        )
    );
    let Hash::Sha512(digest) = ORT_ARCHIVE.hash else {
        panic!("NuGet states SHA-512")
    };
    assert!(lower_hex(digest, 128), "{digest}");
    assert_eq!(base64(&unhex(digest)), ORT_NUGET_PACKAGE_HASH);
    assert_eq!(ORT_ARCHIVE.size, 121_496_950);
    let names: Vec<&str> = ORT_DLLS.iter().map(Member::name).collect();
    assert_eq!(
        names,
        ["onnxruntime.dll", "onnxruntime_providers_shared.dll"]
    );
    for member in ORT_DLLS {
        assert!(
            member.path.starts_with("runtimes/win-x64/native/"),
            "{}",
            member.path
        );
        assert!(lower_hex(member.sha256, 64), "{}", member.path);
        assert!(member.size > 0 && member.size < ORT_ARCHIVE.size);
    }
}

#[test]
fn base64_is_the_registrys_encoding() {
    assert_eq!(base64(b""), "");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(base64(b"foo"), "Zm9v");
    assert_eq!(base64(b"foobar"), "Zm9vYmFy");
}

/// The runtime goes only into the person's own profile, and only on win-x64 (the platform this
/// app builds for); anywhere else the answer says how to install it by hand.
#[test]
fn the_runtime_is_installed_only_into_the_persons_own_profile_on_win_x64() {
    let dir = || Some(PathBuf::from("D:/data/Lodestash/runtime"));
    assert_eq!(
        ort_target("windows", "x86_64", false, dir()),
        Ok(PathBuf::from("D:/data/Lodestash/runtime"))
    );
    let overridden = ort_target("windows", "x86_64", true, dir()).unwrap_err();
    assert!(overridden.contains("not the app's own"), "{overridden}");
    for (os, arch) in [
        ("linux", "x86_64"),
        ("macos", "aarch64"),
        ("windows", "aarch64"),
    ] {
        let refused = ort_target(os, arch, false, dir()).unwrap_err();
        assert!(refused.contains("manually"), "{os}/{arch}: {refused}");
    }
    assert!(ort_target("windows", "x86_64", false, None).is_err());
}

fn root(env: &[(&str, &str)]) -> Option<PathBuf> {
    models_root_from(
        |name| {
            env.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(v))
        },
        Some(PathBuf::from("D:/data")),
    )
}

/// The person's own profile reads its own models; a process pointed at another catalog,
/// config or cache reads none — unless it is told where they are.
#[test]
fn an_overridden_profile_has_no_models_unless_told_where_they_are() {
    assert_eq!(root(&[]), Some(PathBuf::from("D:/data/Lodestash/models")));
    for name in [
        "LODESTASH_CATALOG",
        "LODESTASH_CONFIG_DIR",
        "LODESTASH_CACHE_DIR",
    ] {
        assert_eq!(root(&[(name, "T:/tmp/x")]), None, "{name}");
        assert_eq!(
            root(&[(name, "T:/tmp/x"), (MODELS_DIR_ENV, "T:/models")]),
            Some(PathBuf::from("T:/models")),
            "{name}, with the models named"
        );
        assert_eq!(
            root(&[(name, "")]),
            Some(PathBuf::from("D:/data/Lodestash/models")),
            "an empty {name} is not an override"
        );
    }
    assert_eq!(
        root(&[(MODELS_DIR_ENV, "E:/models")]),
        Some(PathBuf::from("E:/models"))
    );
    assert_eq!(models_root_from(|_| None, None), None, "no data directory");
}
