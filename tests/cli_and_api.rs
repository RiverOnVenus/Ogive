#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ogive::db::DbLoadOptions;
use ogive::server::export::export_html;
use ogive::server::snapshot::{GraphApiPayload, GraphSnapshot};
use ogive::server::{AppState, bind_listener, build_router};
use serde_json::Value;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_ogive")
}

fn fixture_db() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/basic")
}

fn unique_temp_dir(label: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "ogive-api-test-{label}-{}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("mkdir dst");
    for entry in fs::read_dir(src).expect("read src") {
        let entry = entry.expect("entry");
        let target = dst.join(entry.file_name());
        if entry.file_type().expect("ft").is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy");
        }
    }
}

#[test]
fn orphan_list_excludes_optional_dependencies_by_default() {
    let db = unique_temp_dir("opt");
    let _guard = TempDirGuard(db.clone());
    copy_dir_recursive(&fixture_db(), &db);
    let package = db.join("local/opt-tool-1.0-1");
    fs::create_dir(&package).unwrap();
    fs::write(
        package.join("desc"),
        "%NAME%\nopt-tool\n\n%VERSION%\n1.0-1\n\n%SIZE%\n100\n\n%REASON%\n1\n\n",
    )
    .unwrap();
    let list = |flags: &[&str]| {
        let output = Command::new(bin_path())
            .arg("--dbpath")
            .arg(&db)
            .args(["--no-sync", "orphans", "--json"])
            .args(flags)
            .output()
            .unwrap();
        assert!(output.status.success(), "{:?}", output.stderr);
        serde_json::from_slice::<Vec<Value>>(&output.stdout).unwrap()
    };
    assert_eq!(list(&[]), Vec::<Value>::new());
    assert_eq!(list(&["--include-opt"]), Vec::<Value>::new());
    assert_eq!(list(&["--ignore-opt"])[0]["name"], "opt-tool");
}

#[test]
fn cli_subcommands_text_json_and_exit_codes() {
    let db = fixture_db();

    // 1. size --json
    let out = Command::new(bin_path())
        .args([
            "--dbpath",
            db.to_str().unwrap(),
            "--no-sync",
            "--json",
            "size",
            "--by",
            "exclusive",
        ])
        .output()
        .expect("run size --json");
    assert_eq!(out.status.code(), Some(0));
    let rows: Vec<Value> = serde_json::from_slice(&out.stdout).expect("valid json array");
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0]["name"], "app-a");
    assert_eq!(rows[0]["metrics"]["exclusive_size"], 10_240 + 2048);

    // 2. why --json
    let out = Command::new(bin_path())
        .args([
            "--dbpath",
            db.to_str().unwrap(),
            "--no-sync",
            "--json",
            "why",
            "lib-shared",
        ])
        .output()
        .expect("run why --json");
    assert_eq!(out.status.code(), Some(0));
    let why_json: Value = serde_json::from_slice(&out.stdout).expect("valid why json");
    assert_eq!(why_json["target"], "lib-shared");
    assert_eq!(why_json["is_explicit"], false);
    assert_eq!(why_json["paths"].as_array().unwrap().len(), 2);

    // 3. orphans --json (basic fixture has 0 orphans)
    let out = Command::new(bin_path())
        .args([
            "--dbpath",
            db.to_str().unwrap(),
            "--no-sync",
            "--json",
            "orphans",
        ])
        .output()
        .expect("run orphans --json");
    assert_eq!(out.status.code(), Some(0));
    let orphans: Vec<Value> = serde_json::from_slice(&out.stdout).expect("valid orphans json");
    assert_eq!(orphans, Vec::<Value>::new());

    // 4. whatif --json (removing app-a + meta-pkg reclaims bash-lite AND lib-shared)
    let out = Command::new(bin_path())
        .args([
            "--dbpath",
            db.to_str().unwrap(),
            "--no-sync",
            "--json",
            "whatif",
            "app-a",
            "meta-pkg",
        ])
        .output()
        .expect("run whatif --json");
    assert_eq!(out.status.code(), Some(0));
    let whatif_json: Value = serde_json::from_slice(&out.stdout).expect("valid whatif json");
    assert_eq!(whatif_json["total_reclaim_bytes"], 10_240 + 2048 + 4096);
    assert_eq!(
        whatif_json["suggested_command"],
        "pacman -Rs app-a meta-pkg"
    );

    // 5. Unknown package name exits with code 2.
    let out = Command::new(bin_path())
        .args([
            "--dbpath",
            db.to_str().unwrap(),
            "--no-sync",
            "why",
            "does-not-exist",
        ])
        .output()
        .expect("run why unknown");
    assert_eq!(out.status.code(), Some(2));

    // 6. Missing DB path exits with code 1.
    let out = Command::new(bin_path())
        .args(["--dbpath", "/nonexistent/ogive/db", "--no-sync", "orphans"])
        .output()
        .expect("run orphans bad db");
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn offline_html_export_escapes_script_tags_and_has_no_external_assets() {
    let guard = TempDirGuard(unique_temp_dir("export"));
    let out_html = guard.0.join("report.html");

    let snapshot = GraphSnapshot::build(&DbLoadOptions {
        db_path: fixture_db(),
        config_path: PathBuf::from("/nonexistent"),
        load_sync: false,
    })
    .expect("build snapshot");

    export_html(&snapshot, &out_html).expect("export html");
    let content = fs::read_to_string(&out_html).expect("read exported html");

    assert!(content.contains("window.__OGIVE_DATA__ = "));
    // Fixture app-a description contains literal "</script>", which must be escaped.
    assert!(content.contains("\\u003c/script\\u003e"));
    assert!(!content.contains("Sample explicit application </script>"));
    // Built CSS and JS assets must be inlined into the single HTML file.
    assert!(content.contains("<style>"));
    assert!(content.contains("<script type=\"module\">"));
    assert!(!content.contains("src=\"./assets/"));
    assert!(!content.contains("href=\"./assets/"));
    // Zero external network assets in exported HTML.
    assert!(!content.contains("src=\"http://"));
    assert!(!content.contains("src=\"https://"));
    assert!(!content.contains("href=\"http://"));
    assert!(!content.contains("href=\"https://"));
}

fn send_http(addr: std::net::SocketAddr, request: &str) -> (u16, String, String) {
    let mut stream = TcpStream::connect(addr).expect("connect test server");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("set timeout");
    stream.write_all(request.as_bytes()).expect("write req");
    stream.flush().expect("flush req");

    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read resp");

    let (head, body) = response
        .split_once("\r\n\r\n")
        .expect("http header/body separator");
    let status_line = head.lines().next().expect("status line");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse()
        .expect("parse status");
    (status, head.to_owned(), body.to_owned())
}

fn http_get(addr: std::net::SocketAddr, path: &str) -> (u16, String, String) {
    send_http(
        addr,
        &format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"),
    )
}

fn http_post_json(addr: std::net::SocketAddr, path: &str, body: &str) -> (u16, String, String) {
    send_http(
        addr,
        &format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ),
    )
}

#[test]
fn nosave_is_opt_in_and_does_not_change_removal_sets() {
    for (options, expected) in [("", "-Rcs"), ("--nosave", "-Rcns")] {
        let mut command = Command::new(bin_path());
        command.arg("--dbpath").arg(fixture_db()).args([
            "--no-sync",
            "--json",
            "whatif",
            "--cascade",
        ]);
        if !options.is_empty() {
            command.arg(options);
        }
        let output = command.arg("lib-shared").output().unwrap();
        assert!(output.status.success());
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            result["suggested_command"],
            format!("pacman {expected} lib-shared")
        );
        assert_eq!(result["total_reclaim_bytes"], 16_384);
    }
}

fn check_virtual_shell(payload: &GraphApiPayload) {
    let shell = payload
        .virtual_dependencies
        .iter()
        .find(|item| item.requirement == "virtual-sh>=5.0")
        .unwrap();
    assert_eq!(payload.nodes[shell.source.index()].name, "app-a");
    assert_eq!(shell.providers.len(), 1);
    assert_eq!(payload.nodes[shell.providers[0].index()].name, "bash-lite");
}

#[test]
fn http_server_endpoints_errors_and_mtime_reload() {
    let guard = TempDirGuard(unique_temp_dir("http"));
    let db_copy = guard.0.join("db");
    copy_dir_recursive(&fixture_db(), &db_copy);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("build tokio runtime");

    let state = AppState::initialize(DbLoadOptions {
        db_path: db_copy.clone(),
        config_path: PathBuf::from("/nonexistent"),
        load_sync: false,
    })
    .expect("init state");
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();

    let (addr, server_handle) = rt.block_on(async move {
        let (listener, local_addr) = bind_listener("127.0.0.1", 0).await.expect("bind port 0");
        let router = build_router(state);
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router)
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await;
        });
        (local_addr, handle)
    });

    // 1. GET /api/graph
    let (status, headers, body) = http_get(addr, "/api/graph");
    assert_eq!(status, 200);
    assert!(headers.to_ascii_lowercase().contains("application/json"));
    let payload: GraphApiPayload = serde_json::from_str(&body).expect("parse GraphApiPayload");
    assert_eq!(payload.schema_version, 2);
    check_virtual_shell(&payload);
    assert_eq!(payload.summary.total_packages, 5);

    let app_a_id = payload
        .nodes
        .iter()
        .find(|n| n.name == "app-a")
        .expect("app-a")
        .id
        .0;

    // 2. POST /api/whatif valid and 400 invalid JSON
    let (status, _, body) = http_post_json(
        addr,
        "/api/whatif",
        &format!(
            r#"{{"snapshot_id":"{}","targets":[{app_a_id}],"cascade":false,"nosave":true}}"#,
            payload.snapshot_id
        ),
    );
    assert_eq!(status, 200);
    let whatif_resp: Value = serde_json::from_str(&body).expect("parse whatif");
    assert_eq!(whatif_resp["total_reclaim_bytes"], 10_240 + 2048);
    assert_eq!(whatif_resp["suggested_command"], "pacman -Rns app-a");
    assert_eq!(
        http_post_json(addr, "/api/whatif", r#"{"targets":[0]}"#).0,
        400
    );

    let (status, _, body) = http_post_json(addr, "/api/whatif", "{not valid json");
    assert_eq!(status, 400);
    let err_json: Value = serde_json::from_str(&body).expect("parse 400");
    assert_eq!(err_json["error"]["kind"], "invalid_request");

    // 3. GET /api/trace/lib-shared and 404 unknown package
    let (status, _, body) = http_get(addr, "/api/trace/lib-shared");
    assert_eq!(status, 200);
    let trace_json: Value = serde_json::from_str(&body).expect("parse trace");
    assert_eq!(trace_json["paths"].as_array().unwrap().len(), 2);

    let (status, _, body) = http_get(addr, "/api/trace/missing-pkg");
    assert_eq!(status, 404);
    let err_404: Value = serde_json::from_str(&body).expect("parse 404");
    assert_eq!(err_404["error"]["kind"], "not_found");

    // 4. Modify temp local DB (mtime change) and verify automatic refresh on GET /api/graph.
    std::thread::sleep(Duration::from_millis(20));
    let new_pkg_dir = db_copy.join("local/new-pkg-1.0-1");
    fs::create_dir_all(&new_pkg_dir).expect("mkdir new-pkg");
    fs::write(
        new_pkg_dir.join("desc"),
        "%NAME%\nnew-pkg\n\n%VERSION%\n1.0-1\n\n%SIZE%\n128\n",
    )
    .expect("write new-pkg desc");

    let (status, _, body) = http_get(addr, "/api/graph");
    assert_eq!(status, 200);
    let updated: GraphApiPayload = serde_json::from_str(&body).expect("parse refreshed payload");
    assert_eq!(updated.summary.total_packages, 6);
    assert_ne!(updated.snapshot_id, payload.snapshot_id);
    assert_stale_requests_rejected(addr, &payload.snapshot_id);

    // 5. POST /api/reload
    let (status, _, body) = http_post_json(addr, "/api/reload", "");
    assert_eq!(status, 200);
    let reload_json: Value = serde_json::from_str(&body).expect("parse reload");
    assert_eq!(reload_json["reloaded"], true);
    assert_eq!(reload_json["summary"]["total_packages"], 6);

    let _ = tx.send(());
    rt.block_on(async {
        let _ = server_handle.await;
    });
}

fn assert_stale_requests_rejected(addr: std::net::SocketAddr, id: &str) {
    let body = format!(r#"{{"snapshot_id":"{id}","targets":[0]}}"#);
    assert_eq!(http_post_json(addr, "/api/whatif", &body).0, 409);
    assert_eq!(
        http_get(addr, &format!("/api/trace/app-a?snapshot_id={id}")).0,
        409
    );
}

#[test]
#[ignore = "opt-in read-only cold-start performance benchmark against live /var/lib/pacman"]
fn host_cold_start_and_cached_latency_benchmark() {
    let options = DbLoadOptions {
        db_path: PathBuf::from("/var/lib/pacman"),
        config_path: PathBuf::from("/etc/pacman.conf"),
        load_sync: true,
    };

    let start = Instant::now();
    let state = AppState::initialize(options).expect("build full host snapshot");
    let cold_elapsed = start.elapsed();

    let snapshot = state.current_cached();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio rt");

    let cache_start = Instant::now();
    let (cached, reloaded) = rt
        .block_on(state.get_or_refresh(false))
        .expect("cached refresh");
    let cache_elapsed = cache_start.elapsed();

    eprintln!(
        "host snapshot: packages={}, edges={}, json_bytes={}, cold_start={:?}, cached_hit={:?} (reloaded={reloaded})",
        snapshot.payload.summary.total_packages,
        snapshot.payload.edges.len(),
        cached.pre_serialized_json.len(),
        cold_elapsed,
        cache_elapsed
    );

    assert!(!reloaded);
    assert!(
        cold_elapsed < Duration::from_millis(300),
        "cold start {cold_elapsed:?} exceeded 300ms budget"
    );
    assert!(
        cache_elapsed < Duration::from_millis(5),
        "cached response {cache_elapsed:?} exceeded 5ms budget"
    );
}
