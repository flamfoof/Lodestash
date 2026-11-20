//! In-app model manager (P4, AI-MODELS-BY-GPU.md "Download recommended models"): fetches the
//! SigLIP 2 search model into `<data>/Lodestash/models/siglip/` so Search-with-AI works with no
//! env vars or manual copying. Blocking download on a worker thread, reporting through the shared
//! [`JobProgress`] atomics the job tray already renders.
//!
//! ponytail: one hard-coded model (the CPU-tier default). GPU-tier selection + a model registry
//! arrive with the full P4 model-manager card; a stranger just needs "download and it works".

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::jobs::JobProgress;

/// One downloadable file, **pinned** (review B14): where it is — at an address that cannot come
/// to name other bytes — how long it is, and the SHA-256 it must have. A file that is not these
/// bytes is never installed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pin<'a> {
    /// An immutable address: a Hugging Face *revision* (a commit), never `main`.
    pub url: &'a str,
    /// The name it is installed under.
    pub dest: &'a str,
    pub size: u64,
    /// Lowercase hex.
    pub sha256: &'a str,
}

/// A file of a Hugging Face repository at one revision.
macro_rules! hf {
    ($repo:literal, $rev:literal, $path:literal) => {
        concat!(
            "https://huggingface.co/",
            $repo,
            "/resolve/",
            $rev,
            "/",
            $path
        )
    };
}

/// SigLIP 2 base, uint8 towers — the CPU-tier default (vision 90 MB, text 270 MB).
///
/// Revision `d1114256522a37ffa257a0a58017348ab0058db2` of
/// `onnx-community/siglip2-base-patch16-256-ONNX` (the head of `main` on 2026-11-20, last changed
/// 2025-02-21). Sizes and digests are the repository's own Git-LFS object ids as its API reported
/// them that day (`/api/models/<repo>/tree/<rev>`): an LFS oid *is* the SHA-256 of the file.
/// `AI-MODELS-BY-GPU.md` records how to check them again.
const SIGLIP: &[Pin<'static>] = &[
    Pin {
        url: hf!(
            "onnx-community/siglip2-base-patch16-256-ONNX",
            "d1114256522a37ffa257a0a58017348ab0058db2",
            "onnx/vision_model_uint8.onnx"
        ),
        dest: "vision.onnx",
        size: 94_737_653,
        sha256: "f2eb8ccfa3dc0b3761d9ea9a39554fe0f2be71b247ad7f68a80720ec88895650",
    },
    Pin {
        url: hf!(
            "onnx-community/siglip2-base-patch16-256-ONNX",
            "d1114256522a37ffa257a0a58017348ab0058db2",
            "onnx/text_model_uint8.onnx"
        ),
        dest: "text.onnx",
        size: 283_438_275,
        sha256: "8c6d2827118d6d0e50db7392588d73133c7d2147997da522a1b2d144df535aed",
    },
    Pin {
        url: hf!(
            "onnx-community/siglip2-base-patch16-256-ONNX",
            "d1114256522a37ffa257a0a58017348ab0058db2",
            "tokenizer.json"
        ),
        dest: "tokenizer.json",
        size: 34_363_039,
        sha256: "cb9140fae3ac5122c972d37adf83e1248471a38147ad76f8215c8872c6fd8322",
    },
];

/// How much a set of pins downloads, for the progress bar.
fn total(pins: &[Pin<'_>]) -> u64 {
    pins.iter().map(|p| p.size).sum()
}

/// How long a download waits: to connect, and for the next bytes once connected. A server that
/// stops sending used to hold the download — and its tray row — for ever.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Patience {
    pub connect: std::time::Duration,
    pub read: std::time::Duration,
}

impl Patience {
    const DOWNLOAD: Patience = Patience {
        connect: std::time::Duration::from_secs(15),
        read: std::time::Duration::from_secs(60),
    };
}

/// The folder to load models from (and download them into) instead of the app's own.
pub const MODELS_DIR_ENV: &str = "LODESTASH_MODELS_DIR";

/// The overrides that make this process another profile than the person's app (a test, the web
/// gate, a fixture catalog) — `LODESTASH_CATALOG` and the config and cache directories.
const PROFILE_ENVS: [&str; 3] = [
    "LODESTASH_CATALOG",
    crate::paths::CONFIG_DIR_ENV,
    crate::paths::CACHE_DIR_ENV,
];

/// Where the models are, decided from the environment `var` reads and the OS data directory.
///
/// `LODESTASH_MODELS_DIR` names it outright. Otherwise the person's own profile uses
/// `<data>/Lodestash/models`, and **an overridden profile has no models**: a process pointed at
/// another catalog, config or cache must not read (or download into, or remove) the real
/// profile's models unless it is told to — and a test's result must not depend on what the
/// machine happens to have installed.
pub fn models_root_from(
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
    data_dir: Option<PathBuf>,
) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty());
    if let Some(dir) = set(MODELS_DIR_ENV) {
        return Some(PathBuf::from(dir));
    }
    if PROFILE_ENVS.iter().any(|name| set(name).is_some()) {
        return None;
    }
    Some(data_dir?.join("Lodestash").join("models"))
}

/// Why a download has nowhere to go.
const NO_MODELS_DIR: &str = "there is no models folder: this profile is not the app's own and \
                             LODESTASH_MODELS_DIR names none";

/// Is this process on another profile than the person's app — pointed at another catalog,
/// config or cache by an override?
pub(crate) fn profile_overridden() -> bool {
    PROFILE_ENVS
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
}

/// [`models_root_from`] for this process.
pub fn models_root() -> Option<PathBuf> {
    models_root_from(|name| std::env::var_os(name), dirs::data_dir())
}

pub fn siglip_dir() -> Option<PathBuf> {
    Some(models_root()?.join("siglip"))
}

/// CLAP (audio↔text) lives beside SigLIP; separate model, separate vector space.
pub fn clap_dir() -> Option<PathBuf> {
    Some(models_root()?.join("clap"))
}

/// CLAP (HTSAT, unfused), quantized towers (~33 MB + ~121 MB).
///
/// Revision `c28f2883575e590e04d3146ff0713c2448d691ba` of `Xenova/clap-htsat-unfused` (the head of
/// `main` on 2026-11-20, last changed 2024-10-08). The towers' digests are the repository's LFS
/// object ids; `tokenizer.json` is a plain Git file there, so its digest was computed from the
/// file as served at that revision.
const CLAP: &[Pin<'static>] = &[
    Pin {
        url: hf!(
            "Xenova/clap-htsat-unfused",
            "c28f2883575e590e04d3146ff0713c2448d691ba",
            "onnx/audio_model_quantized.onnx"
        ),
        dest: "audio.onnx",
        size: 34_301_667,
        sha256: "3fcff2c8824e7bcb83a983f2a49edab3b60cbcf4872ac70efee517355173bd1f",
    },
    Pin {
        url: hf!(
            "Xenova/clap-htsat-unfused",
            "c28f2883575e590e04d3146ff0713c2448d691ba",
            "onnx/text_model_quantized.onnx"
        ),
        dest: "text.onnx",
        size: 126_603_263,
        sha256: "1a3df8b197e249816e08415fd040434c44762b2eea7eb7bf8a48a0f0bf3c14e5",
    },
    Pin {
        url: hf!(
            "Xenova/clap-htsat-unfused",
            "c28f2883575e590e04d3146ff0713c2448d691ba",
            "tokenizer.json"
        ),
        dest: "tokenizer.json",
        size: 2_108_774,
        sha256: "dc239041d98de27ffc3975473a1a23e3db4c937b23c138c38bbc66588bd247e5",
    },
];

pub fn clap_installed() -> bool {
    models_root().is_some_and(|root| clap_installed_in(&root))
}

/// Are CLAP's files in the models folder `root`?
pub fn clap_installed_in(root: &Path) -> bool {
    let dir = root.join("clap");
    CLAP.iter().all(|pin| dir.join(pin.dest).exists())
}

/// Download the CLAP towers + tokenizer. Same streaming/`.part`/resume rules as SigLIP.
pub fn download_clap(progress: Arc<JobProgress>) -> Result<(), String> {
    download_clap_into(&models_root().ok_or(NO_MODELS_DIR)?, progress)
}

/// [`download_clap`] into the models folder `root`.
pub fn download_clap_into(root: &Path, progress: Arc<JobProgress>) -> Result<(), String> {
    progress.total.fetch_add(total(CLAP), Ordering::Relaxed);
    fetch_all(&root.join("clap"), CLAP, Patience::DOWNLOAD, &progress)
}

// ── ONNX Runtime (the native dll `ort` dlopens) ─────────────────────────────────────────────
//
// The version is *strict*: `ort 2.0.0-rc.10` binds ORT **1.22.x** — a mismatch makes ort panic
// (caught in `*::load`). The runtime lives in a writable data dir and `ORT_DYLIB_PATH` points at
// it (set in main), so a stock install needs neither a system-wide runtime nor a bundled one.

const ORT_VERSION: &str = "1.22.0";

/// The runtime's release archive, pinned — **or nothing, and then it is not downloaded.**
///
/// This is code that is loaded into the process, so of everything here it is the file that most
/// needs a pin (review B14), and it has none: on 2026-11-20 the archive this build used to fetch
/// (`github.com/microsoft/onnxruntime/releases/download/v1.22.0/onnxruntime-win-x64-1.22.0.zip`)
/// answered 404, as did the repository, so there was no file to take a digest of and no publisher
/// digest to copy. A download that cannot be checked is not made: [`download_ort`] refuses and
/// says how to install the runtime by hand. Filling this in — the archive's address, size and
/// SHA-256, and [`ORT_DLLS`]' digests — switches the download back on.
const ORT_ARCHIVE: Option<Pin<'static>> = None;

/// The files taken out of the archive, each with the SHA-256 it must have: `(name, sha256)`.
/// Checked again after extraction — the archive's digest says the archive is the published one,
/// these say the right members were taken from it.
const ORT_DLLS: &[(&str, &str)] = &[];

pub fn runtime_dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("Lodestash").join("runtime"))
}

/// Path the app points `ORT_DYLIB_PATH` at.
pub fn ort_dll_path() -> Option<PathBuf> {
    Some(runtime_dir()?.join("onnxruntime.dll"))
}

pub fn ort_installed() -> bool {
    ort_dll_path().is_some_and(|p| p.exists())
}

/// Download + extract the ONNX Runtime dll — when this build has a pin for it ([`ORT_ARCHIVE`]).
/// Windows-x64 only (the release archive is platform-specific); other platforms get an
/// instructive error and use the manual path.
pub fn download_ort(progress: Arc<JobProgress>) -> Result<(), String> {
    if std::env::consts::OS != "windows" || std::env::consts::ARCH != "x86_64" {
        return Err(format!(
            "auto-download is win-x64 only; install ONNX Runtime {ORT_VERSION} manually (AI-MODELS-BY-GPU.md)"
        ));
    }
    let Some(archive) = ORT_ARCHIVE else {
        return Err(format!(
            "this build has no verified source for ONNX Runtime {ORT_VERSION}, and it does not \
             download code it cannot check — install it manually (AI-MODELS-BY-GPU.md, \
             \"ONNX Runtime\") or point ORT_DYLIB_PATH at an onnxruntime.dll you trust"
        ));
    };
    let dir = runtime_dir().ok_or("no data directory")?;
    install_runtime(&dir, archive, ORT_DLLS, Patience::DOWNLOAD, &progress)?;
    if !ort_installed() {
        return Err("onnxruntime.dll not found in the release archive".into());
    }
    Ok(())
}

/// Fetch the pinned `archive` into `dir` and take `dlls` out of it, each checked against its
/// own digest before it is given its name. Nothing unverified is left under a name anything
/// loads: the archive and every member land as `.part` first.
fn install_runtime(
    dir: &Path,
    archive: Pin<'_>,
    dlls: &[(&str, &str)],
    patience: Patience,
    progress: &Arc<JobProgress>,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("create runtime dir: {e}"))?;
    progress.total.fetch_add(archive.size, Ordering::Relaxed);
    // The archive is only ever a `.part`: it is deleted once its members are out.
    let zip_path = dir.join(format!("{}.part", archive.dest));
    fetch_pinned(&archive, &zip_path, patience, progress)?;
    let result = extract_pinned(dir, &zip_path, dlls);
    let _ = std::fs::remove_file(&zip_path);
    result
}

/// Take `dlls` out of the archive at `zip_path` by basename (ignoring the archive's directory
/// prefix), refusing any whose bytes are not the pinned ones.
fn extract_pinned(dir: &Path, zip_path: &Path, dlls: &[(&str, &str)]) -> Result<(), String> {
    let mut taken = Vec::new();
    let verified = take_pinned(dir, zip_path, dlls, &mut taken);
    if verified.is_err() {
        // One member failed: the ones already taken out go too. Nothing half-installed.
        for (tmp, _) in &taken {
            let _ = std::fs::remove_file(tmp);
        }
        return verified;
    }
    // All of them verified: only now does any of them get the name that is loaded.
    for (tmp, out) in taken {
        std::fs::rename(&tmp, &out).map_err(|e| format!("finalize {}: {e}", out.display()))?;
    }
    Ok(())
}

/// Write each of `dlls` found in the archive to a `.part` beside its name, verified, and list
/// them in `taken` as `(part, name)`. `Err` on the first that is not its pinned bytes, or when
/// one is missing.
fn take_pinned(
    dir: &Path,
    zip_path: &Path,
    dlls: &[(&str, &str)],
    taken: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<(), String> {
    let zf = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(zf).map_err(|e| format!("open zip: {e}"))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().rsplit('/').next().unwrap_or("").to_string();
        let Some((_, sha256)) = dlls.iter().find(|(dll, _)| *dll == name) else {
            continue;
        };
        let tmp = dir.join(format!("{name}.part"));
        let mut w = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        taken.push((tmp.clone(), dir.join(&name)));
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = entry
                .read(&mut buf)
                .map_err(|e| format!("extract {name}: {e}"))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            w.write_all(&buf[..n])
                .map_err(|e| format!("extract {name}: {e}"))?;
        }
        drop(w);
        let got = hex(&hasher.finalize());
        if got != *sha256 {
            return Err(format!(
                "{name} in the runtime archive is not the pinned file (sha256 {got}); nothing \
                 was installed"
            ));
        }
    }
    if taken.len() != dlls.len() {
        return Err("the runtime archive does not hold every pinned file".into());
    }
    Ok(())
}

/// Point `ort` at the downloaded runtime, unless the user already set `ORT_DYLIB_PATH`. Safe to
/// call before the first embedder load (ort reads the var when it first dlopens).
///
/// The dll is used as it is found. It is checked when it is **installed** ([`extract_pinned`]);
/// one already on disk is a file in the person's own profile, like the app itself.
pub fn apply_ort_dylib_env() {
    if std::env::var_os("ORT_DYLIB_PATH").is_some() {
        return; // respect an explicit override
    }
    if let Some(p) = ort_dll_path() {
        if p.exists() {
            std::env::set_var("ORT_DYLIB_PATH", p);
        }
    }
}

/// Are all three SigLIP files already on disk?
pub fn siglip_installed() -> bool {
    models_root().is_some_and(|root| siglip_installed_in(&root))
}

/// Are SigLIP's files in the models folder `root`?
pub fn siglip_installed_in(root: &Path) -> bool {
    let dir = root.join("siglip");
    SIGLIP.iter().all(|pin| dir.join(pin.dest).exists())
}

/// Download the SigLIP files into the models dir, streaming each to a `.part` and renaming on
/// completion (so a crash never leaves a half-file that looks installed). Cooperative cancel via
/// `progress.cancelled`. Runs on a worker thread; `progress` is shared with the job tray.
pub fn download_siglip(progress: Arc<JobProgress>) -> Result<(), String> {
    download_siglip_into(&models_root().ok_or(NO_MODELS_DIR)?, progress)
}

/// [`download_siglip`] into the models folder `root`.
pub fn download_siglip_into(root: &Path, progress: Arc<JobProgress>) -> Result<(), String> {
    progress.total.fetch_add(total(SIGLIP), Ordering::Relaxed);
    fetch_all(&root.join("siglip"), SIGLIP, Patience::DOWNLOAD, &progress)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The SHA-256 of the file at `path`, lowercase hex.
fn sha256_of(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

/// Install each pinned file into `dir`. A file already there counts as installed **only if it is
/// the pinned one** — which makes an interrupted install resumable without trusting whatever a
/// name happens to hold: a file that is something else is reported, and left alone (it may be a
/// model the person put there on purpose; Remove models is how it goes). Cooperative cancel via
/// `progress.cancelled`. Shared by every model download.
fn fetch_all(
    dir: &Path,
    pins: &[Pin<'_>],
    patience: Patience,
    progress: &Arc<JobProgress>,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("create models dir: {e}"))?;
    for pin in pins {
        if progress.is_cancelled() {
            return Err("cancelled".into());
        }
        let final_path = dir.join(pin.dest);
        if final_path.exists() {
            let got = sha256_of(&final_path).map_err(|e| format!("read {}: {e}", pin.dest))?;
            if got != pin.sha256 {
                return Err(format!(
                    "{} is already there and is not the file this build downloads (sha256 \
                     {got}) — remove the models and download again",
                    final_path.display()
                ));
            }
            progress.done.fetch_add(pin.size, Ordering::Relaxed);
            continue;
        }
        let tmp = dir.join(format!("{}.part", pin.dest));
        fetch_pinned(pin, &tmp, patience, progress)?;
        std::fs::rename(&tmp, &final_path).map_err(|e| format!("finalize {}: {e}", pin.dest))?;
    }
    Ok(())
}

/// Stream `pin` to `tmp`, hashing as it goes, and keep the file **only if it is the pinned one**:
/// the right length and the right SHA-256. Anything else — other bytes at the address, a
/// truncated transfer, a server that stops sending — deletes `tmp` and is an error. The caller
/// renames a file that passed.
fn fetch_pinned(
    pin: &Pin<'_>,
    tmp: &Path,
    patience: Patience,
    progress: &Arc<JobProgress>,
) -> Result<(), String> {
    let dest = pin.dest;
    lodestash_ai::outbound::begin(pin.url)?;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(patience.connect)
        .timeout_read(patience.read)
        .build();
    let resp = agent
        .get(pin.url)
        .call()
        .map_err(|e| format!("GET {dest}: {e}"))?;
    let mut file = std::fs::File::create(tmp).map_err(|e| format!("create {dest}: {e}"))?;
    let refuse = |why: String| {
        let _ = std::fs::remove_file(tmp);
        Err(why)
    };
    let mut reader = resp.into_reader();
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut written: u64 = 0;
    loop {
        if progress.is_cancelled() {
            drop(file);
            return refuse("cancelled".into());
        }
        let n = match reader.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                drop(file);
                return refuse(format!("read {dest}: {e}"));
            }
        };
        if n == 0 {
            break;
        }
        written += n as u64;
        // More than was pinned is already not the pinned file: stop before filling the disk.
        if written > pin.size {
            drop(file);
            return refuse(format!(
                "{dest} is longer than the pinned file ({} bytes); nothing was installed",
                pin.size
            ));
        }
        hasher.update(&buf[..n]);
        if let Err(e) = file.write_all(&buf[..n]) {
            drop(file);
            return refuse(format!("write {dest}: {e}"));
        }
        progress.done.fetch_add(n as u64, Ordering::Relaxed);
    }
    let flushed = file.flush();
    drop(file);
    if let Err(e) = flushed {
        return refuse(e.to_string());
    }
    if written != pin.size {
        return refuse(format!(
            "{dest} download truncated ({written} of {} bytes) — check the connection and retry",
            pin.size
        ));
    }
    let got = hex(&hasher.finalize());
    if got != pin.sha256 {
        return refuse(format!(
            "{dest} is not the pinned file: its sha256 is {got}, not {} — nothing was installed",
            pin.sha256
        ));
    }
    Ok(())
}

/// Delete the SigLIP and CLAP model directories so a corrupt or partial install can be re-fetched
/// (the ONNX Runtime dll is left in place — it is reused and rarely the problem). Missing dirs are
/// not an error. Returns the first delete error, if any.
pub fn remove_models() -> Result<(), String> {
    match models_root() {
        Some(root) => remove_models_in(&root),
        None => Ok(()),
    }
}

/// [`remove_models`] in the models folder `root`: its `siglip` and `clap` folders, nothing else.
pub fn remove_models_in(root: &Path) -> Result<(), String> {
    for dir in [root.join("siglip"), root.join("clap")] {
        if dir.exists() {
            std::fs::remove_dir_all(&dir).map_err(|e| format!("remove {}: {e}", dir.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
    fn serving(body: &'static [u8]) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
        serve(move |_, stream| {
            let _ = stream.write_all(&ok(body));
        })
    }

    fn sha256(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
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
        let (base, _) = serving(b"not the model anyone published!!");
        let url = format!("{base}/m.onnx");
        let pin = Pin {
            url: &url,
            dest: "m.onnx",
            size: MODEL.len() as u64,
            sha256: &sha256(MODEL),
        };
        assert_eq!(pin.size, 32, "same length, so only the digest can tell");

        let refused = fetch_all(dir.path(), &[pin], QUICK, &progress()).unwrap_err();

        assert!(refused.contains("not the pinned file"), "{refused}");
        assert_eq!(files(dir.path()), Vec::<String>::new());
    }

    #[test]
    fn the_pinned_bytes_are_installed_and_a_second_run_downloads_nothing() {
        let dir = tempfile::tempdir().expect("tmp");
        let (base, requests) = serving(MODEL);
        let url = format!("{base}/m.onnx");
        let digest = sha256(MODEL);
        let pin = Pin {
            url: &url,
            dest: "m.onnx",
            size: MODEL.len() as u64,
            sha256: &digest,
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

    /// A file that is already there is trusted only if it is the pinned one — and one that is
    /// not is reported, never deleted: it may be a model the person put there on purpose.
    #[test]
    fn a_file_already_there_that_is_not_the_pinned_one_is_reported_and_left_alone() {
        let dir = tempfile::tempdir().expect("tmp");
        std::fs::write(dir.path().join("m.onnx"), b"someone else's model").expect("write");
        let (base, requests) = serving(MODEL);
        let url = format!("{base}/m.onnx");
        let digest = sha256(MODEL);
        let pin = Pin {
            url: &url,
            dest: "m.onnx",
            size: MODEL.len() as u64,
            sha256: &digest,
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
            let body = body.to_vec();
            let (base, _) = serve(move |_, stream| {
                let _ = stream.write_all(&ok(&body));
            });
            let url = format!("{base}/m.onnx");
            let pin = Pin {
                url: &url,
                dest: "m.onnx",
                size: MODEL.len() as u64,
                sha256: &digest,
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
            sha256: &digest,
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

    /// A release archive holding `members`, built with the crate that reads it.
    fn archive(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, bytes) in members {
            zip.start_file(*name, options).expect("member");
            zip.write_all(bytes).expect("bytes");
        }
        zip.finish().expect("zip").into_inner()
    }

    /// The runtime is code loaded into the process, so it is pinned twice: the archive, and each
    /// dll taken out of it. A dll that is not its pinned bytes installs nothing at all.
    #[test]
    fn the_runtime_is_installed_only_from_the_pinned_archive_and_the_pinned_dlls() {
        let zip = archive(&[
            ("onnxruntime-win-x64/lib/onnxruntime.dll", b"the runtime"),
            (
                "onnxruntime-win-x64/lib/onnxruntime_providers_shared.dll",
                b"its providers",
            ),
            ("onnxruntime-win-x64/README.md", b"read me"),
        ]);
        let leaked: &'static [u8] = Box::leak(zip.clone().into_boxed_slice());
        let (base, _) = serving(leaked);
        let url = format!("{base}/ort.zip");
        let digest = sha256(&zip);
        let pin = Pin {
            url: &url,
            dest: "onnxruntime.zip",
            size: zip.len() as u64,
            sha256: &digest,
        };
        let (runtime, providers) = (sha256(b"the runtime"), sha256(b"its providers"));
        let good = [
            ("onnxruntime.dll", runtime.as_str()),
            ("onnxruntime_providers_shared.dll", providers.as_str()),
        ];

        // One dll is not what was pinned: neither is installed.
        let dir = tempfile::tempdir().expect("tmp");
        let tampered = [
            good[0],
            ("onnxruntime_providers_shared.dll", runtime.as_str()),
        ];
        let refused = install_runtime(dir.path(), pin, &tampered, QUICK, &progress()).unwrap_err();
        assert!(refused.contains("not the pinned file"), "{refused}");
        assert_eq!(files(dir.path()), Vec::<String>::new());

        // The archive is not what was pinned: it is not even opened.
        let other = sha256(b"another archive");
        let wrong = Pin {
            sha256: &other,
            ..pin
        };
        let refused = install_runtime(dir.path(), wrong, &good, QUICK, &progress()).unwrap_err();
        assert!(refused.contains("not the pinned file"), "{refused}");
        assert_eq!(files(dir.path()), Vec::<String>::new());

        // Both as pinned: the two dlls, and nothing else — not the archive, not the README.
        install_runtime(dir.path(), pin, &good, QUICK, &progress()).expect("install");
        assert_eq!(
            files(dir.path()),
            ["onnxruntime.dll", "onnxruntime_providers_shared.dll"]
        );
        assert_eq!(
            std::fs::read(dir.path().join("onnxruntime.dll")).expect("dll"),
            b"the runtime"
        );
    }

    /// The pins this build ships: every address names a revision (never a branch), every digest
    /// is a SHA-256 — and a runtime with no pin is refused before anything is asked of anyone.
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
            assert!(
                pin.sha256.len() == 64
                    && pin
                        .sha256
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
                "{}: {}",
                pin.dest,
                pin.sha256
            );
            assert!(pin.size > 0);
        }
        assert_eq!(total(SIGLIP), 412_538_967);
        assert_eq!(total(CLAP), 163_013_704);
        if ORT_ARCHIVE.is_none() {
            let refused = download_ort(progress()).unwrap_err();
            assert!(refused.contains("manually"), "{refused}");
        }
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
}
