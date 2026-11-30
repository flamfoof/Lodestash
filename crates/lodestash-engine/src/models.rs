//! In-app model manager (P4, AI-MODELS-BY-GPU.md "Download recommended models"): fetches the
//! SigLIP 2 search model into `<data>/Lodestash/models/siglip/` so Search-with-AI works with no
//! env vars or manual copying. Blocking download on a worker thread, reporting through the shared
//! [`JobProgress`] atomics the job tray already renders.
//!
//! ponytail: one hard-coded model (the CPU-tier default). GPU-tier selection + a model registry
//! arrive with the full P4 model-manager card; a stranger just needs "download and it works".

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use sha2::{Digest, Sha256, Sha512};

use crate::jobs::JobProgress;

/// One downloadable file, **pinned** (review B14): where it is — at an address that cannot come
/// to name other bytes — how long it is, and the digest it must have. A file that is not these
/// bytes is never installed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pin<'a> {
    /// An immutable address: a Hugging Face *revision* (a commit), never `main`; a NuGet package
    /// *version*, whose bytes the registry never lets be replaced.
    pub url: &'a str,
    /// The name it is installed under.
    pub dest: &'a str,
    pub size: u64,
    pub hash: Hash<'a>,
}

/// The digest a pinned file must have, in the algorithm its publisher states it in — Hugging
/// Face's LFS object ids are SHA-256, NuGet's package hash is SHA-512. Lowercase hex.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hash<'a> {
    Sha256(&'a str),
    Sha512(&'a str),
}

impl Hash<'_> {
    fn hex(&self) -> &str {
        match self {
            Hash::Sha256(hex) | Hash::Sha512(hex) => hex,
        }
    }

    fn algorithm(&self) -> &'static str {
        match self {
            Hash::Sha256(_) => "sha256",
            Hash::Sha512(_) => "sha512",
        }
    }

    fn hashing(&self) -> Hashing {
        match self {
            Hash::Sha256(_) => Hashing::Sha256(Sha256::new()),
            Hash::Sha512(_) => Hashing::Sha512(Sha512::new()),
        }
    }
}

/// A digest being computed in a [`Hash`]'s algorithm.
enum Hashing {
    Sha256(Sha256),
    Sha512(Sha512),
}

impl Hashing {
    fn update(&mut self, bytes: &[u8]) {
        match self {
            Hashing::Sha256(h) => h.update(bytes),
            Hashing::Sha512(h) => h.update(bytes),
        }
    }

    /// Lowercase hex.
    fn finish(self) -> String {
        match self {
            Hashing::Sha256(h) => hex(&h.finalize()),
            Hashing::Sha512(h) => hex(&h.finalize()),
        }
    }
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
        hash: Hash::Sha256("f2eb8ccfa3dc0b3761d9ea9a39554fe0f2be71b247ad7f68a80720ec88895650"),
    },
    Pin {
        url: hf!(
            "onnx-community/siglip2-base-patch16-256-ONNX",
            "d1114256522a37ffa257a0a58017348ab0058db2",
            "onnx/text_model_uint8.onnx"
        ),
        dest: "text.onnx",
        size: 283_438_275,
        hash: Hash::Sha256("8c6d2827118d6d0e50db7392588d73133c7d2147997da522a1b2d144df535aed"),
    },
    Pin {
        url: hf!(
            "onnx-community/siglip2-base-patch16-256-ONNX",
            "d1114256522a37ffa257a0a58017348ab0058db2",
            "tokenizer.json"
        ),
        dest: "tokenizer.json",
        size: 34_363_039,
        hash: Hash::Sha256("cb9140fae3ac5122c972d37adf83e1248471a38147ad76f8215c8872c6fd8322"),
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
        hash: Hash::Sha256("3fcff2c8824e7bcb83a983f2a49edab3b60cbcf4872ac70efee517355173bd1f"),
    },
    Pin {
        url: hf!(
            "Xenova/clap-htsat-unfused",
            "c28f2883575e590e04d3146ff0713c2448d691ba",
            "onnx/text_model_quantized.onnx"
        ),
        dest: "text.onnx",
        size: 126_603_263,
        hash: Hash::Sha256("1a3df8b197e249816e08415fd040434c44762b2eea7eb7bf8a48a0f0bf3c14e5"),
    },
    Pin {
        url: hf!(
            "Xenova/clap-htsat-unfused",
            "c28f2883575e590e04d3146ff0713c2448d691ba",
            "tokenizer.json"
        ),
        dest: "tokenizer.json",
        size: 2_108_774,
        hash: Hash::Sha256("dc239041d98de27ffc3975473a1a23e3db4c937b23c138c38bbc66588bd247e5"),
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
    fetch_all(&root.join("clap"), CLAP, Patience::DOWNLOAD, &progress)?;
    installed_now();
    Ok(())
}

// ── ONNX Runtime (the native dll `ort` dlopens) ─────────────────────────────────────────────
//
// The version is *strict*: `ort 2.0.0-rc.10` binds ORT **1.22.x** (`ort_sys::ORT_API_VERSION` is
// 22; an older minor makes ort panic, caught in `*::load`). The runtime lives in a writable data
// dir and `ORT_DYLIB_PATH` points at it (set in main), so a stock install needs neither a
// system-wide runtime nor a bundled one. One installed while the app runs is bound to `ort` before
// anything asks it for a runtime (`use_runtime_in`, `lodestash_ai::runtime`).

const ORT_VERSION: &str = "1.22.1";

/// Microsoft's `Microsoft.ML.OnnxRuntime` 1.22.1 package from NuGet (owner decision 2026-11-23),
/// at the registry's flat-container address: a published version's bytes can never be replaced,
/// so the address is immutable. The package carries every platform (121 MB for a 12 MB DLL) —
/// the accepted cost of a source with a publisher's digest.
///
/// The SHA-512 is the registry's own `packageHash` (catalog entry
/// `catalog0/data/2025.07.01.16.38.17/microsoft.ml.onnxruntime.1.22.1.json`, read 2026-11-23),
/// stated there in base64 (`ORT_NUGET_PACKAGE_HASH`, verbatim) and written here in hex; a test holds the
/// two to each other. `packageSize` is the size. `AI-MODELS-BY-GPU.md` records how to check them.
const ORT_ARCHIVE: Pin<'static> = Pin {
    url: "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.22.1/microsoft.ml.onnxruntime.1.22.1.nupkg",
    dest: "microsoft.ml.onnxruntime.1.22.1.nupkg",
    size: 121_496_950,
    hash: Hash::Sha512(
        "79ac46790976666ac2cc05ee2297555400f7b8b6185fb7dbb2776b0d86fb0a08\
         928531dda92a39e9efda2081568937c1fe6f5495bc45bba9529e0b470c92980e",
    ),
};

/// The registry's `packageHash` for [`ORT_ARCHIVE`], verbatim (base64 of the SHA-512).
#[cfg(test)]
const ORT_NUGET_PACKAGE_HASH: &str =
    "eaxGeQl2ZmrCzAXuIpdVVAD3uLYYX7fbsndrDYb7CgiShTHdqSo56e/aIIFWiTfB/m9UlbxFu6lSngtHDJKYDg==";

/// One file taken out of a pinned archive: its path inside the archive, its length and the SHA-256
/// it must have. It is installed under the path's last segment.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Member<'a> {
    pub path: &'a str,
    pub size: u64,
    pub sha256: &'a str,
}

impl Member<'_> {
    fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(self.path)
    }
}

/// The files taken out of the package for win-x64. Checked again after extraction — the archive's
/// digest says the archive is the published one, these say the right members were taken from it.
/// Matched by their **whole path**: the package holds an `onnxruntime.dll` for win-arm64 and
/// win-x86 too. The digests were computed from the members of the package downloaded once
/// (2026-11-23) and verified against [`ORT_ARCHIVE`]'s SHA-512; both DLLs carry Microsoft's
/// Authenticode signature, and the runtime reports version `1.22.20250627.2.89746dc`.
const ORT_DLLS: &[Member<'static>] = &[
    Member {
        path: "runtimes/win-x64/native/onnxruntime.dll",
        size: 12_416_032,
        sha256: "7788f3f38e9a339003f7d7e1bf47f928287cf409bb5273273149e1282fbf503f",
    },
    Member {
        path: "runtimes/win-x64/native/onnxruntime_providers_shared.dll",
        size: 22_048,
        sha256: "7a71dbee513692aeb0bd2346a50ae0edd28c8b34defc17254605a29e81c60569",
    },
];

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

/// Where this process may install the runtime: the person's own profile's runtime folder, on
/// win-x64. The package pinned here holds other platforms' runtimes too, but this app is built
/// and tested for win-x64 only (its DLL names, `ORT_DYLIB_PATH`); elsewhere the runtime is
/// installed by hand. A process on another profile (a test, the web gate, a fixture) never
/// writes into the person's.
fn ort_target(
    os: &str,
    arch: &str,
    overridden: bool,
    runtime_dir: Option<PathBuf>,
) -> Result<PathBuf, String> {
    if os != "windows" || arch != "x86_64" {
        return Err(format!(
            "auto-download is win-x64 only; install ONNX Runtime {ORT_VERSION} manually \
             (AI-MODELS-BY-GPU.md, \"ONNX Runtime\") or point ORT_DYLIB_PATH at one you trust"
        ));
    }
    if overridden {
        return Err(
            "this profile is not the app's own, and the runtime is installed only into \
                    the person's own profile"
                .into(),
        );
    }
    runtime_dir.ok_or_else(|| "no data directory".to_string())
}

/// Download the pinned NuGet package ([`ORT_ARCHIVE`]) and install the runtime's DLLs from it
/// ([`ORT_DLLS`]): the package's SHA-512 first, then each DLL's SHA-256, and nothing gets the
/// name that is loaded until every one has passed. Then it is the runtime this process loads
/// ([`use_runtime_in`]) — no restart.
pub fn download_ort(progress: Arc<JobProgress>) -> Result<(), String> {
    let dir = ort_target(
        std::env::consts::OS,
        std::env::consts::ARCH,
        profile_overridden(),
        runtime_dir(),
    )?;
    install_runtime(&dir, ORT_ARCHIVE, ORT_DLLS, Patience::DOWNLOAD, &progress)?;
    use_runtime_in(&dir)
}

/// After a verified install into `dir`: make its runtime the one `ort` loads in this process, and
/// tell the embedders' holders to try again ([`installs`]).
///
/// Before this, nothing had been let ask `ort` for a runtime (`lodestash_ai::runtime::ready`), so
/// `ort` has not fixed its path yet and the binding takes. `ORT_DYLIB_PATH`, or a runtime beside
/// the executable, is `ort`'s own choice and is left alone. If another runtime was already bound
/// in this process, `ort` keeps it: that is an `Err` that says to restart — said, not silent.
pub fn use_runtime_in(dir: &Path) -> Result<(), String> {
    use lodestash_ai::runtime::{bind, Binding};
    let dll = dir.join(lodestash_ai::runtime::DLL_NAME);
    match bind(&dll) {
        Binding::Bound | Binding::AlreadyBound => {
            tracing::info!(dll = %dll.display(), "ONNX Runtime installed and in use");
        }
        Binding::ChosenElsewhere => {
            tracing::info!(
                dll = %dll.display(),
                "ONNX Runtime installed; this process loads the one ORT_DYLIB_PATH or the app's \
                 own folder names"
            );
        }
        Binding::RestartNeeded(other) => {
            return Err(format!(
                "the ONNX Runtime is installed, and is used from the next start: this process \
                 already loads {} — restart Lodestash to use it",
                other.display()
            ));
        }
    }
    installed_now();
    Ok(())
}

/// Fetch the pinned `archive` into `dir` and take `members` out of it, each checked against its
/// own digest before it is given its name. Nothing unverified is left under a name anything
/// loads: the archive and every member land as `.part` first.
///
/// A member already in `dir` counts as installed **only if it is the pinned one**; one that is
/// not (a runtime the person put there by hand, say) is reported and left alone. When every
/// member is already there and pinned, nothing is downloaded.
fn install_runtime(
    dir: &Path,
    archive: Pin<'_>,
    members: &[Member<'_>],
    patience: Patience,
    progress: &Arc<JobProgress>,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("create runtime dir: {e}"))?;
    let mut missing = Vec::new();
    for member in members {
        let path = dir.join(member.name());
        if !path.exists() {
            missing.push(*member);
            continue;
        }
        let got = sha256_of(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        if got != member.sha256 {
            return Err(format!(
                "{} is already there and is not the ONNX Runtime {ORT_VERSION} this build \
                 installs (sha256 {got}) — it was left alone; remove it to download the pinned \
                 one, or keep using it",
                path.display()
            ));
        }
    }
    progress.total.fetch_add(archive.size, Ordering::Relaxed);
    if missing.is_empty() {
        progress.done.fetch_add(archive.size, Ordering::Relaxed);
        return Ok(());
    }
    // The archive is only ever a `.part`: it is deleted once its members are out.
    let zip_path = dir.join(format!("{}.part", archive.dest));
    fetch_pinned(&archive, &zip_path, patience, progress)?;
    let result = extract_pinned(dir, &zip_path, &missing, progress);
    let _ = std::fs::remove_file(&zip_path);
    result
}

/// Take `members` out of the archive at `zip_path` by their whole path, refusing any whose bytes
/// are not the pinned ones.
fn extract_pinned(
    dir: &Path,
    zip_path: &Path,
    members: &[Member<'_>],
    progress: &JobProgress,
) -> Result<(), String> {
    let mut taken = Vec::new();
    let verified = take_pinned(dir, zip_path, members, progress, &mut taken);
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

/// Write each of `members` found in the archive to a `.part` beside its name, verified, and list
/// them in `taken` as `(part, name)`. `Err` on the first that is not its pinned bytes (or longer
/// than them), on a member the archive holds twice, and when one is missing.
fn take_pinned(
    dir: &Path,
    zip_path: &Path,
    members: &[Member<'_>],
    progress: &JobProgress,
    taken: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<(), String> {
    let zf = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(zf).map_err(|e| format!("open zip: {e}"))?;
    let mut found = vec![false; members.len()];
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(at) = members.iter().position(|m| m.path == entry.name()) else {
            continue;
        };
        let member = members[at];
        let name = member.name();
        if std::mem::replace(&mut found[at], true) {
            return Err(format!("the runtime archive holds {} twice", member.path));
        }
        let tmp = dir.join(format!("{name}.part"));
        let mut w = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        taken.push((tmp.clone(), dir.join(name)));
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        let mut written: u64 = 0;
        loop {
            if progress.is_cancelled() {
                return Err("cancelled".into());
            }
            let n = entry
                .read(&mut buf)
                .map_err(|e| format!("extract {name}: {e}"))?;
            if n == 0 {
                break;
            }
            written += n as u64;
            if written > member.size {
                return Err(format!(
                    "{name} in the runtime archive is longer than the pinned file; nothing was \
                     installed"
                ));
            }
            hasher.update(&buf[..n]);
            w.write_all(&buf[..n])
                .map_err(|e| format!("extract {name}: {e}"))?;
        }
        drop(w);
        let got = hex(&hasher.finalize());
        if written != member.size || got != member.sha256 {
            return Err(format!(
                "{name} in the runtime archive is not the pinned file (sha256 {got}); nothing \
                 was installed"
            ));
        }
    }
    if found.contains(&false) {
        return Err("the runtime archive does not hold every pinned file".into());
    }
    Ok(())
}

/// Point `ort` at the downloaded runtime, unless the user already set `ORT_DYLIB_PATH`. Safe to
/// call before the first embedder load (ort reads the var when it first dlopens). This is the
/// start-up half; a runtime installed while the app runs is bound by [`use_runtime_in`].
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
    fetch_all(&root.join("siglip"), SIGLIP, Patience::DOWNLOAD, &progress)?;
    installed_now();
    Ok(())
}

// ── Installs while the app runs ─────────────────────────────────────────────────────────────

/// How many installs this process has finished: a model, or the runtime. The embedders' holders
/// ([`crate::appraise::query_spaces`], the writer's idle lane) remember the count they last
/// resolved at, and try again as soon as it moves — so a model or a runtime downloaded from
/// Settings is used without a restart, and without waiting out a remembered miss.
static INSTALLS: AtomicU64 = AtomicU64::new(0);

/// [`INSTALLS`] now.
pub fn installs() -> u64 {
    INSTALLS.load(Ordering::Acquire)
}

pub(crate) fn installed_now() {
    INSTALLS.fetch_add(1, Ordering::AcqRel);
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The SHA-256 of the file at `path`, lowercase hex.
fn sha256_of(path: &Path) -> std::io::Result<String> {
    digest_of(path, Hash::Sha256(""))
}

/// The digest of the file at `path` in `like`'s algorithm, lowercase hex.
fn digest_of(path: &Path, like: Hash<'_>) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = like.hashing();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finish())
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
            let got =
                digest_of(&final_path, pin.hash).map_err(|e| format!("read {}: {e}", pin.dest))?;
            if got != pin.hash.hex() {
                return Err(format!(
                    "{} is already there and is not the file this build downloads ({} {got}) — \
                     remove the models and download again",
                    final_path.display(),
                    pin.hash.algorithm()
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
/// the right length and the right digest. Anything else — other bytes at the address, a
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
    let mut hasher = pin.hash.hashing();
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
    let got = hasher.finish();
    if got != pin.hash.hex() {
        return refuse(format!(
            "{dest} is not the pinned file: its {} is {got}, not {} — nothing was installed",
            pin.hash.algorithm(),
            pin.hash.hex()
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
mod tests;
