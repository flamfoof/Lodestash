//! Which files of the built web UI (`web/dist`) a release build carries.
//!
//! Compiled twice: by `build.rs`, which embeds what [`shipped_files`] returns, and by this crate's
//! tests, which hold the rule to its promise. The crate itself never calls it: by the time it
//! runs, the choice has been made.
//!
//! `web/dist` holds more than the app. Vite builds the design specimens as a second entry
//! (`gallery.html` and its `assets/gallery-*` bundle, drawn on the prototype's fixture library),
//! and writes a source map beside every script. Both are for the people building Lodestash: the
//! contract gate serves `web/dist` itself to read the gallery, and a debug build serves the
//! directory from disk, maps included. Neither belongs in the shipped binary, which would
//! otherwise answer `/gallery.html` and carry the maps' megabytes for nobody.

use std::path::Path;

/// Is `rel` (a path under `web/dist`, `/`-separated) part of the app a release serves?
pub fn is_shipped(rel: &str) -> bool {
    let dev_only =
        rel == "gallery.html" || rel.starts_with("assets/gallery-") || rel.ends_with(".map");
    !dev_only
}

/// Every shipped file under `dist`, sorted: its name under `dist` (`/`-separated) and its
/// absolute path. A directory that cannot be read holds nothing.
pub fn shipped_files(dist: &Path) -> Vec<(String, String)> {
    let mut files = Vec::new();
    walk(dist, dist, &mut files);
    files.sort();
    files
}

fn walk(root: &Path, dir: &Path, files: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(root, &path, files);
        } else if let Ok(rel) = path.strip_prefix(root) {
            let rel = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if is_shipped(&rel) {
                let abs = std::fs::canonicalize(&path).unwrap_or(path);
                files.push((rel, abs.to_string_lossy().into_owned()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names Vite writes today (`web/vite.config.ts`: two entries, `sourcemap: true`).
    const DIST: &[&str] = &[
        "index.html",
        "gallery.html",
        "icons.svg",
        "fonts/Inter.ttf",
        "fonts/Inter-OFL.txt",
        "assets/main-BrRzdZwe.js",
        "assets/main-BrRzdZwe.js.map",
        "assets/main-DyIQagf3.css",
        "assets/Viewer3D-Br18myIQ.js",
        "assets/Viewer3D-Br18myIQ.js.map",
        "assets/gallery-DaL9NX3b.js",
        "assets/gallery-DaL9NX3b.js.map",
        "assets/gallery-Ci3CYSaC.css",
    ];

    /// The walk `build.rs` runs, on a directory shaped like a real build: the app's files are
    /// taken, the gallery and every source map are left.
    #[test]
    fn a_release_embeds_the_app_and_neither_the_gallery_nor_a_source_map() {
        let dir = tempfile::tempdir().unwrap();
        for name in DIST {
            let path = name
                .split('/')
                .fold(dir.path().to_path_buf(), |p, seg| p.join(seg));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, name.as_bytes()).unwrap();
        }

        let shipped = shipped_files(dir.path());
        let names: Vec<&str> = shipped.iter().map(|(rel, _)| rel.as_str()).collect();
        assert_eq!(
            names,
            [
                "assets/Viewer3D-Br18myIQ.js",
                "assets/main-BrRzdZwe.js",
                "assets/main-DyIQagf3.css",
                "fonts/Inter-OFL.txt",
                "fonts/Inter.ttf",
                "icons.svg",
                "index.html",
            ]
        );
        for (rel, abs) in &shipped {
            assert_eq!(std::fs::read(abs).unwrap(), rel.as_bytes(), "{rel}");
        }
        assert!(shipped_files(&dir.path().join("absent")).is_empty());
    }

    /// The rule names the gallery's own files, not everything with the word in it: a product
    /// chunk Vite happened to call `gallery` elsewhere would still ship.
    #[test]
    fn only_the_gallery_entry_and_its_bundle_are_dev_only() {
        for dev in [
            "gallery.html",
            "assets/gallery-abc.js",
            "assets/gallery-abc.css",
            "assets/main-abc.js.map",
            "x.map",
        ] {
            assert!(!is_shipped(dev), "{dev}");
        }
        for app in [
            "index.html",
            "assets/main-abc.js",
            "assets/ImageGallery-abc.js",
            "docs/gallery.html",
            "fonts/Inter.ttf",
            "sitemap",
        ] {
            assert!(is_shipped(app), "{app}");
        }
    }
}
