//! The byte routes (v2 plan Task 3.4): `/v1/assets/{id}/thumb|preview|mesh|slottex/{slot}|file`,
//! streamed, one `Range`, an `ETag`, and the byte-release gate for agents only.

mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use common::{sign_in, Fixture, HOST};
use tower::ServiceExt;

/// A 1×1 RGBA PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

const BIG: usize = 20 << 20;

/// A library on disk: `big.bin` (20 MiB, a counting pattern), `dot.png`, a material and a model
/// with a stored vector preview. Ids by name.
fn library() -> (Fixture, std::collections::HashMap<String, i64>) {
    let f = Fixture::new(|cat, root| {
        let lib = root.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        let big: Vec<u8> = (0..BIG).map(|i| (i % 251) as u8).collect();
        std::fs::write(lib.join("big.bin"), big).unwrap();
        std::fs::write(lib.join("dot.png"), PNG).unwrap();
        std::fs::write(lib.join("ball.mat"), b"material").unwrap();
        std::fs::write(lib.join("rock.fbx"), b"not really a model").unwrap();
        let src = cat
            .upsert_import_source("Lib", &lib.to_string_lossy(), "folder")
            .unwrap();
        cat.record_crawl(
            src,
            None,
            &[
                common::rec("big.bin", "image"),
                common::rec("dot.png", "image"),
                common::rec("ball.mat", "material"),
                common::rec("rock.fbx", "model_3d"),
            ],
        )
        .unwrap();
    });
    let ids = names(&f);
    lodestash_core::catalog::Catalog::open(&f.cfg.catalog)
        .unwrap()
        .set_vector_preview(
            ids["rock.fbx"],
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256"><path d="M10.0 10.0 L50.0 10.0 L50.0 50.0 Z"/></svg>"#,
            1,
            "k",
        )
        .unwrap();
    (f, ids)
}

fn names(f: &Fixture) -> std::collections::HashMap<String, i64> {
    let cat = lodestash_core::catalog::Catalog::open(&f.cfg.catalog).unwrap();
    let ids = cat.recent_asset_ids(100).unwrap();
    cat.asset_summaries(&ids)
        .unwrap()
        .into_iter()
        .map(|r| (r.name, r.id))
        .collect()
}

struct Answer {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Vec<u8>,
}

/// `GET uri` with the session cookie (`Some`) or the bearer token, and extra headers.
async fn get(f: &Fixture, uri: &str, cookie: Option<&str>, extra: &[(&str, &str)]) -> Answer {
    let mut b = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header(header::HOST, HOST);
    b = match cookie {
        Some(c) => b.header(header::COOKIE, c),
        None => b.header(header::AUTHORIZATION, format!("Bearer {}", f.token())),
    };
    for (k, v) in extra {
        b = b.header(*k, *v);
    }
    let res = f
        .app()
        .oneshot(b.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let headers = res.headers().clone();
    let body = axum::body::to_bytes(res.into_body(), BIG + 1024)
        .await
        .unwrap()
        .to_vec();
    Answer {
        status,
        headers,
        body,
    }
}

fn header_of(a: &Answer, name: header::HeaderName) -> &str {
    a.headers
        .get(&name)
        .map(|v| v.to_str().unwrap())
        .unwrap_or_else(|| panic!("no {name} header"))
}

/// `Range: bytes=0-9` is `206` with exactly those ten bytes and their `Content-Range`; no `Range`
/// on a 20 MiB file is `200` with all of it (review U11 — it used to answer the first 8 MiB as a
/// 206 nobody asked for); a range past the end is `416`.
#[tokio::test]
async fn one_range_is_206_and_no_range_is_the_whole_file() {
    let (f, ids) = library();
    let cookie = sign_in(&f).await;
    let uri = format!("/v1/assets/{}/file", ids["big.bin"]);

    let ten = get(&f, &uri, Some(&cookie), &[("range", "bytes=0-9")]).await;
    assert_eq!(ten.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(ten.body, (0..10).collect::<Vec<u8>>());
    assert_eq!(
        header_of(&ten, header::CONTENT_RANGE),
        format!("bytes 0-9/{BIG}")
    );
    assert_eq!(header_of(&ten, header::CONTENT_LENGTH), "10");

    let tail = get(&f, &uri, Some(&cookie), &[("range", "bytes=-3")]).await;
    assert_eq!(tail.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(tail.body.len(), 3);
    assert_eq!(
        header_of(&tail, header::CONTENT_RANGE),
        format!("bytes {}-{}/{BIG}", BIG - 3, BIG - 1)
    );

    let whole = get(&f, &uri, Some(&cookie), &[]).await;
    assert_eq!(whole.status, StatusCode::OK);
    assert_eq!(whole.body.len(), BIG);
    assert_eq!(whole.body[BIG - 1], ((BIG - 1) % 251) as u8);
    assert_eq!(header_of(&whole, header::CONTENT_LENGTH), BIG.to_string());
    assert_eq!(header_of(&whole, header::ACCEPT_RANGES), "bytes");

    let past = get(
        &f,
        &uri,
        Some(&cookie),
        &[("range", &format!("bytes={BIG}-"))],
    )
    .await;
    assert_eq!(past.status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(
        header_of(&past, header::CONTENT_RANGE),
        format!("bytes */{BIG}")
    );

    // Two ranges are not served: the whole file, as if none was asked for.
    let two = get(&f, &uri, Some(&cookie), &[("range", "bytes=0-1,5-6")]).await;
    assert_eq!((two.status, two.body.len()), (StatusCode::OK, BIG));
}

/// The `ETag` names the served bytes: asked again with it, the answer is `304` and no body; an
/// `If-Range` that does not match it serves the whole file rather than a range of other bytes.
#[tokio::test]
async fn the_etag_answers_304_and_guards_a_range() {
    let (f, ids) = library();
    let cookie = sign_in(&f).await;
    for uri in [
        format!("/v1/assets/{}/file", ids["dot.png"]),
        format!("/v1/assets/{}/thumb", ids["dot.png"]),
    ] {
        let first = get(&f, &uri, Some(&cookie), &[]).await;
        assert_eq!(first.status, StatusCode::OK, "{uri}");
        let tag = header_of(&first, header::ETAG).to_string();
        assert!(tag.starts_with('"') && tag.ends_with('"'), "{tag}");

        let again = get(&f, &uri, Some(&cookie), &[("if-none-match", &tag)]).await;
        assert_eq!(again.status, StatusCode::NOT_MODIFIED, "{uri}");
        assert!(again.body.is_empty());
        assert_eq!(header_of(&again, header::ETAG), tag);

        let other = get(&f, &uri, Some(&cookie), &[("if-none-match", "\"other\"")]).await;
        assert_eq!(other.status, StatusCode::OK, "{uri}");

        let stale = get(
            &f,
            &uri,
            Some(&cookie),
            &[("range", "bytes=0-1"), ("if-range", "\"stale\"")],
        )
        .await;
        assert_eq!(stale.status, StatusCode::OK, "{uri}");
        assert_eq!(stale.body, first.body);
    }
}

/// Each byte route answers what it is: a PNG thumbnail for an image, a model's vector preview as
/// SVG, the material's shader ball as LSM1 — and every answer says it must not run as a page.
#[tokio::test]
async fn each_byte_route_answers_its_media() {
    let (f, ids) = library();
    let cookie = sign_in(&f).await;

    let thumb = get(
        &f,
        &format!("/v1/assets/{}/thumb", ids["dot.png"]),
        Some(&cookie),
        &[],
    )
    .await;
    assert_eq!(thumb.status, StatusCode::OK);
    assert_eq!(header_of(&thumb, header::CONTENT_TYPE), "image/png");
    assert!(thumb.body.starts_with(&PNG[..8]));
    assert!(header_of(&thumb, header::CONTENT_SECURITY_POLICY).contains("sandbox"));
    assert_eq!(header_of(&thumb, header::X_CONTENT_TYPE_OPTIONS), "nosniff");

    let svg = get(
        &f,
        &format!("/v1/assets/{}/thumb", ids["rock.fbx"]),
        Some(&cookie),
        &[],
    )
    .await;
    assert_eq!(svg.status, StatusCode::OK);
    assert_eq!(header_of(&svg, header::CONTENT_TYPE), "image/svg+xml");
    assert!(String::from_utf8_lossy(&svg.body).contains("<svg"));

    let ball = get(
        &f,
        &format!("/v1/assets/{}/mesh", ids["ball.mat"]),
        Some(&cookie),
        &[],
    )
    .await;
    assert_eq!(ball.status, StatusCode::OK);
    assert!(ball.body.starts_with(b"LSM1"));

    // A model that does not parse has nothing to show — said, not a server error.
    let broken = get(
        &f,
        &format!("/v1/assets/{}/mesh", ids["rock.fbx"]),
        Some(&cookie),
        &[],
    )
    .await;
    assert_eq!(broken.status, StatusCode::NOT_FOUND);

    let missing = get(&f, "/v1/assets/99999/thumb", Some(&cookie), &[]).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
}

/// An agent receives bytes only when Settings releases them — on every byte route — and the person
/// at the machine always does.
#[tokio::test]
async fn an_agent_needs_byte_release_and_the_person_does_not() {
    let (f, ids) = library();
    let cookie = sign_in(&f).await;
    let png = ids["dot.png"];
    let routes = [
        format!("/v1/assets/{png}/file"),
        format!("/v1/assets/{png}/thumb"),
        format!("/v1/assets/{png}/preview"),
        format!("/v1/assets/{}/mesh", ids["ball.mat"]),
        format!("/v1/assets/{}/slottex/0", ids["rock.fbx"]),
    ];
    f.release_bytes(false);
    for uri in &routes {
        let a = get(&f, uri, None, &[]).await;
        assert_eq!(a.status, StatusCode::FORBIDDEN, "{uri}");
        assert!(
            String::from_utf8_lossy(&a.body).contains("bytes_not_released"),
            "{uri}"
        );
        let p = get(&f, uri, Some(&cookie), &[]).await;
        assert_ne!(
            p.status,
            StatusCode::FORBIDDEN,
            "{uri}: the person was refused"
        );
    }
    f.release_bytes(true);
    let a = get(&f, &routes[0], None, &[]).await;
    assert_eq!((a.status, a.body.as_slice()), (StatusCode::OK, PNG));
}

/// A Removed asset is no longer listed (ADR-0027), so its bytes are not an agent's to read even
/// with bytes released (review-fixes-1 #6): every byte route answers `not_found`, as for an id
/// that never existed. The person's Trash still draws it — thumbnail and viewer.
#[tokio::test]
async fn a_removed_asset_is_not_found_by_an_agent_and_still_drawn_for_the_person() {
    let (f, ids) = library();
    let cookie = sign_in(&f).await;
    let (png, mat, fbx) = (ids["dot.png"], ids["ball.mat"], ids["rock.fbx"]);
    rusqlite::Connection::open(&f.cfg.catalog)
        .unwrap()
        .execute(
            "UPDATE asset SET deleted_at = 1 WHERE id IN (?1, ?2, ?3)",
            [png, mat, fbx],
        )
        .unwrap();
    f.release_bytes(true);
    let routes = [
        format!("/v1/assets/{png}/file"),
        format!("/v1/assets/{png}/thumb"),
        format!("/v1/assets/{png}/preview"),
        format!("/v1/assets/{mat}/mesh"),
        format!("/v1/assets/{fbx}/thumb"),
        format!("/v1/assets/{fbx}/slottex/0"),
    ];
    for uri in &routes {
        let a = get(&f, uri, None, &[]).await;
        assert_eq!(a.status, StatusCode::NOT_FOUND, "{uri}: served to an agent");
    }
    for uri in [
        format!("/v1/assets/{png}/thumb"),
        format!("/v1/assets/{mat}/mesh"),
        format!("/v1/assets/{fbx}/thumb"),
    ] {
        let p = get(&f, &uri, Some(&cookie), &[]).await;
        assert_eq!(
            p.status,
            StatusCode::OK,
            "{uri}: the person's Trash lost it"
        );
    }
}

/// An in-pack asset's bytes come out of its `.unitypackage` — verified against the archive, with a
/// range — and nothing is extracted: no workspace file, the catalog still says the asset is in its
/// pack.
#[tokio::test]
async fn an_in_pack_asset_streams_from_its_archive_without_extraction() {
    let f = Fixture::empty();
    let guid = "0123456789abcdef0123456789abcdef";
    let payload: Vec<u8> = (0..100_000u32).map(|i| (i % 253) as u8).collect();
    let pack = f.dir.path().join("Pack.unitypackage");
    {
        let gz = flate2::write::GzEncoder::new(
            std::fs::File::create(&pack).unwrap(),
            flate2::Compression::default(),
        );
        let mut tar = tar::Builder::new(gz);
        for (name, bytes) in [
            (format!("{guid}/asset"), payload.as_slice()),
            (format!("{guid}/pathname"), b"Assets/Sfx/Hit.wav".as_slice()),
        ] {
            let mut h = tar::Header::new_gnu();
            h.set_size(bytes.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            tar.append_data(&mut h, name, bytes).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();
    }
    rusqlite::Connection::open(&f.cfg.catalog)
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO import_source (id, uuid, name, root_path, kind) VALUES (1, 's', 's', '/nowhere', 'folder');
             INSERT INTO package (id, uuid, source_id, package_path, name) VALUES (10, 'p', 1, '{}', 'Pack');
             INSERT INTO package_entry (id, package_id, guid, pathname, tar_offset, size_bytes)
                 VALUES (100, 10, '{guid}', 'Assets/Sfx/Hit.wav', 512, {len});
             INSERT INTO asset (id, uuid, source_id, media_type_id, package_id, name, created_at, updated_at)
                 VALUES (1, 'a', 1, (SELECT id FROM media_type WHERE code = 'audio'), 10, 'Hit', 0, 0);
             INSERT INTO asset_file (id, asset_id, rel_path, ext, size_bytes, mtime, package_entry_id, workspace_rel)
                 VALUES (1, 1, 'Hit.wav', 'wav', {len}, 0, 100, NULL);
             UPDATE asset SET primary_file_id = 1 WHERE id = 1;",
            pack.to_string_lossy().replace('\'', "''"),
            len = payload.len(),
        ))
        .unwrap();
    let cookie = sign_in(&f).await;

    let whole = get(&f, "/v1/assets/1/file", Some(&cookie), &[]).await;
    assert_eq!(
        whole.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&whole.body)
    );
    assert_eq!(whole.body, payload);
    assert_eq!(header_of(&whole, header::CONTENT_TYPE), "audio/wav");

    let range = get(
        &f,
        "/v1/assets/1/file",
        Some(&cookie),
        &[("range", "bytes=1000-1009")],
    )
    .await;
    assert_eq!(range.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(range.body, payload[1000..1010]);

    // The pack browser's ▶ (`package_entry_audio`): the entry's own bytes, typed, with a range —
    // the person's only.
    let entry = format!("/v1/packages/10/entries/{guid}/audio");
    let sound = get(&f, &entry, Some(&cookie), &[]).await;
    assert_eq!(
        sound.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&sound.body)
    );
    assert_eq!(sound.body, payload);
    assert_eq!(header_of(&sound, header::CONTENT_TYPE), "audio/wav");
    assert_eq!(header_of(&sound, header::ACCEPT_RANGES), "bytes");
    let part = get(&f, &entry, Some(&cookie), &[("range", "bytes=-16")]).await;
    assert_eq!(part.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.body, payload[payload.len() - 16..]);
    assert_eq!(
        header_of(&part, header::CONTENT_RANGE),
        format!(
            "bytes {}-{}/{}",
            payload.len() - 16,
            payload.len() - 1,
            payload.len()
        )
    );
    let agent = get(&f, &entry, None, &[]).await;
    assert_eq!(agent.status, StatusCode::FORBIDDEN, "the app's own route");

    let workspace_rel: Option<String> = rusqlite::Connection::open(&f.cfg.catalog)
        .unwrap()
        .query_row(
            "SELECT workspace_rel FROM asset_file WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        workspace_rel, None,
        "the catalog says it is still in its pack"
    );
    let extracted = walk(&f.cfg.workspace_dir);
    assert!(extracted.is_empty(), "files were extracted: {extracted:?}");
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    rd.flatten()
        .flat_map(|e| {
            let p = e.path();
            if p.is_dir() {
                walk(&p)
            } else {
                vec![p]
            }
        })
        .collect()
}

/// The byte answer's range rule, case by case.
#[test]
fn the_range_header_is_read_as_rfc_9110_says() {
    use lodestash_api::routes::ByteRange::{self, *};
    let r = |h: &str| ByteRange::parse(h, 100);
    assert_eq!(r("bytes=0-9"), Span(0, 9));
    assert_eq!(r("bytes=90-999"), Span(90, 99));
    assert_eq!(r("bytes=10-"), Span(10, 99));
    assert_eq!(r("bytes=-20"), Span(80, 99));
    assert_eq!(r("bytes=-500"), Span(0, 99));
    assert_eq!(r("bytes=100-"), Unsatisfiable);
    assert_eq!(r("bytes=-0"), Unsatisfiable);
    assert_eq!(r("bytes=5-1"), Whole);
    assert_eq!(r("bytes=0-1,4-5"), Whole);
    assert_eq!(r("items=0-1"), Whole);
    assert_eq!(r("bytes=x-"), Whole);
    assert_eq!(ByteRange::parse("bytes=0-", 0), Unsatisfiable);
}
