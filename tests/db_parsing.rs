#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use flate2::Compression;
use flate2::write::GzEncoder;
use lzma_rust2::{XzOptions, XzWriter};
use ogive::db::local::parse_desc_content;
use ogive::db::sync::{SyncCodec, detect_codec, extract_pkg_name_from_dir, scan_sync_db};
use ogive::db::vercmp::{
    VersionOp, alpm_pkg_vercmp, parse_dep, parse_provision, satisfies_direct, satisfies_provision,
};
use ogive::db::{self, DbError, DbLoadOptions, InstallReason};

fn unique_temp_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("ogive-test-{label}-{pid}-{seq}"));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn build_tar_bytes(pkg_dirs: &[&str]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for dir in pkg_dirs {
        let mut dir_header = tar::Header::new_gnu();
        dir_header.set_entry_type(tar::EntryType::Directory);
        dir_header.set_size(0);
        dir_header.set_mode(0o755);
        dir_header.set_cksum();
        builder
            .append_data(&mut dir_header, format!("{dir}/"), std::io::empty())
            .expect("append dir header");

        let desc_body = b"%NAME%\nplaceholder\n";
        let mut file_header = tar::Header::new_gnu();
        file_header.set_entry_type(tar::EntryType::Regular);
        file_header.set_size(desc_body.len() as u64);
        file_header.set_mode(0o644);
        file_header.set_cksum();
        builder
            .append_data(&mut file_header, format!("{dir}/desc"), &desc_body[..])
            .expect("append desc header");
    }
    builder.into_inner().expect("finalize tar bytes")
}

#[test]
fn parse_local_fixture_reasons_metapackage_and_no_sync() {
    let fixture_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/basic");
    let raw = db::load(&DbLoadOptions {
        db_path: fixture_root,
        config_path: PathBuf::from("/nonexistent-unused"),
        load_sync: false,
    })
    .expect("load fixture without sync");

    assert_eq!(raw.warnings, Vec::<String>::new());
    assert_eq!(raw.packages.len(), 5);

    let by_name: HashMap<&str, _> = raw
        .packages
        .iter()
        .map(|pkg| (pkg.name.as_str(), pkg))
        .collect();

    let app_a = by_name["app-a"];
    assert_eq!(app_a.reason, InstallReason::Explicit);
    assert_eq!(app_a.size, 10_240);
    assert_eq!(app_a.repo, "unknown");
    assert_eq!(app_a.groups, vec!["desktop-apps"]);
    assert_eq!(app_a.depends, vec!["lib-shared>=2.0", "virtual-sh>=5.0"]);
    assert_eq!(app_a.optdepends.len(), 2);

    let lib_shared = by_name["lib-shared"];
    assert_eq!(lib_shared.reason, InstallReason::Dependency);
    assert_eq!(lib_shared.size, 4096);

    let meta = by_name["meta-pkg"];
    assert_eq!(meta.reason, InstallReason::Explicit);
    assert_eq!(meta.size, 0);

    let aur = by_name["aur-tool"];
    assert_eq!(aur.reason, InstallReason::Explicit);
    assert_eq!(aur.size, 512);
}

#[test]
fn malformed_desc_propagates_explicit_errors() {
    let dummy = Path::new("fake/desc");

    let missing_name = "%VERSION%\n1.0-1\n\n%SIZE%\n10\n";
    assert!(matches!(
        parse_desc_content(dummy, missing_name),
        Err(DbError::MalformedDesc { .. })
    ));

    let missing_version = "%NAME%\nfoo\n\n%SIZE%\n10\n";
    assert!(matches!(
        parse_desc_content(dummy, missing_version),
        Err(DbError::MalformedDesc { .. })
    ));

    let non_numeric_size = "%NAME%\nfoo\n\n%VERSION%\n1.0-1\n\n%SIZE%\nabc\n";
    assert!(matches!(
        parse_desc_content(dummy, non_numeric_size),
        Err(DbError::MalformedDesc { .. })
    ));

    let empty_size = "%NAME%\nfoo\n\n%VERSION%\n1.0-1\n\n%SIZE%\n\n%DESC%\nhi\n";
    assert!(matches!(
        parse_desc_content(dummy, empty_size),
        Err(DbError::MalformedDesc { .. })
    ));

    let invalid_reason = "%NAME%\nfoo\n\n%VERSION%\n1.0-1\n\n%REASON%\n2\n";
    assert!(matches!(
        parse_desc_content(dummy, invalid_reason),
        Err(DbError::MalformedDesc { .. })
    ));

    let outside_section = "orphan-line\n%NAME%\nfoo\n\n%VERSION%\n1.0-1\n";
    assert!(matches!(
        parse_desc_content(dummy, outside_section),
        Err(DbError::MalformedDesc { .. })
    ));

    // Missing desc inside a local package directory must be a hard error.
    let guard = TempDirGuard(unique_temp_dir("missing-desc"));
    fs::create_dir_all(guard.0.join("local/broken-1.0-1")).expect("create broken pkg dir");
    let res = db::load(&DbLoadOptions {
        db_path: guard.0.clone(),
        config_path: PathBuf::from("/nonexistent"),
        load_sync: false,
    });
    assert!(matches!(res, Err(DbError::LocalDescRead { .. })));
}

#[test]
fn vercmp_matches_libalpm_edge_cases() {
    let cases = [
        ("1.0a", "1.0", Ordering::Less),
        ("1.0.a", "1.0", Ordering::Greater),
        ("1.0_a", "1.0", Ordering::Greater),
        ("1a1", "1a", Ordering::Greater),
        ("1..0", "1.0", Ordering::Greater),
        ("1.0-2", "1.0", Ordering::Equal),
        ("1.0-1", "1.0-2", Ordering::Less),
        ("1:1.0", "2.0", Ordering::Greater),
        ("0:1.0-1", "1.0-1", Ordering::Equal),
        ("1.02", "1.2", Ordering::Equal),
        ("1.0a", "1.01", Ordering::Less),
        ("20260817.0-2", "20260817.0-1", Ordering::Greater),
    ];

    for (a, b, expected) in cases {
        assert_eq!(alpm_pkg_vercmp(a, b), expected, "{a} vs {b}");
        assert_eq!(alpm_pkg_vercmp(b, a), expected.reverse(), "{b} vs {a}");
    }
}

#[test]
fn dep_parsing_optdepends_and_versioned_provides() {
    let opt = parse_dep("elfutils=0.197: for translations", true);
    assert_eq!(opt.name, "elfutils");
    assert_eq!(opt.op, Some((VersionOp::Eq, "0.197")));

    let epoch_opt = parse_dep("epoch-dep>=1:2.0: epoch optional dependency", true);
    assert_eq!(epoch_opt.name, "epoch-dep");
    assert_eq!(epoch_opt.op, Some((VersionOp::Ge, "1:2.0")));
    assert!(satisfies_direct("epoch-dep", "1:2.0-3", &epoch_opt));
    assert!(!satisfies_direct("epoch-dep", "9.9-1", &epoch_opt));

    let req = parse_dep("virtual-sh>=5.0", false);
    let versioned_prov = parse_provision("virtual-sh=5.2");
    let unversioned_prov = parse_provision("virtual-sh");
    assert!(satisfies_provision(&versioned_prov, &req));
    // In ALPM, an unversioned provides entry never satisfies a versioned constraint.
    assert!(!satisfies_provision(&unversioned_prov, &req));

    let unversioned_req = parse_dep("sh", false);
    assert!(satisfies_provision(
        &parse_provision("sh"),
        &unversioned_req
    ));
}

#[test]
fn sync_db_mixed_codecs_include_glob_priority_and_warnings() {
    let guard = TempDirGuard(unique_temp_dir("sync-mixed"));
    let db_dir = guard.0.join("db");
    let sync_dir = db_dir.join("sync");
    let conf_d = guard.0.join("pacman.d");
    fs::create_dir_all(&sync_dir).expect("create sync dir");
    fs::create_dir_all(&conf_d).expect("create pacman.d");

    // Copy basic local fixture into temp db_dir/local.
    let fixture_local =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/basic/local");
    copy_dir_recursive(&fixture_local, &db_dir.join("local"));

    // 1. Plain tar for repo-plain (highest priority, claims app-a).
    let plain_tar = build_tar_bytes(&["app-a-1.0-1", "bash-lite-5.2-1"]);
    fs::write(sync_dir.join("repo-plain.db"), &plain_tar).expect("write plain tar");
    assert_eq!(detect_codec(&plain_tar[..6]), SyncCodec::PlainTar);

    // 2. Gzip tar for repo-gz (also lists app-a, plus lib-shared -> app-a must stay repo-plain).
    let gz_tar = build_tar_bytes(&["app-a-1.0-1", "lib-shared-2.1-1"]);
    {
        let file = File::create(sync_dir.join("repo-gz.db")).expect("create gz");
        let mut enc = GzEncoder::new(file, Compression::fast());
        enc.write_all(&gz_tar).expect("write gz");
        enc.finish().expect("finish gz");
    }

    // 3. XZ tar for repo-xz (claims meta-pkg).
    let xz_tar = build_tar_bytes(&["meta-pkg-1.0-1"]);
    {
        let file = File::create(sync_dir.join("repo-xz.db")).expect("create xz");
        let mut enc = XzWriter::new(file, XzOptions::default()).expect("xz writer");
        enc.write_all(&xz_tar).expect("write xz");
        enc.finish().expect("finish xz");
    }

    // 4. Corrupt gzip archive for repo-corrupt (must produce warning naming path and gzip).
    fs::write(
        sync_dir.join("repo-corrupt.db"),
        [0x1f, 0x8b, 0x08, 0xff, 0x00, 0x01],
    )
    .expect("write corrupt gz");

    // 5. Missing archive for repo-missing (must produce warning).

    // Include file declaring repo-xz and repo-corrupt and repo-missing.
    let inc_path = conf_d.join("10-extra.conf");
    fs::write(
        &inc_path,
        "[repo-xz]\nServer = https://example.invalid\n\n[repo-corrupt]\n\n[repo-missing]\n",
    )
    .expect("write included conf");

    let conf_path = guard.0.join("pacman.conf");
    fs::write(
        &conf_path,
        format!(
            "[options]\nHoldPkg = pacman\n\n[repo-plain]\n\n[repo-gz]\n\nInclude = {}/*.conf\n",
            conf_d.display()
        ),
    )
    .expect("write pacman.conf");

    let raw = db::load(&DbLoadOptions {
        db_path: db_dir,
        config_path: conf_path,
        load_sync: true,
    })
    .expect("load with mixed sync dbs");

    let repo_map: HashMap<&str, &str> = raw
        .packages
        .iter()
        .map(|p| (p.name.as_str(), p.repo.as_str()))
        .collect();

    assert_eq!(repo_map["app-a"], "repo-plain");
    assert_eq!(repo_map["bash-lite"], "repo-plain");
    assert_eq!(repo_map["lib-shared"], "repo-gz");
    assert_eq!(repo_map["meta-pkg"], "repo-xz");
    assert_eq!(repo_map["aur-tool"], "local");

    assert_eq!(raw.warnings.len(), 2, "warnings: {:?}", raw.warnings);
    assert!(
        raw.warnings
            .iter()
            .any(|w| w.contains("repo-corrupt.db") && w.contains("gzip")),
        "expected corrupt gzip warning, got {:?}",
        raw.warnings
    );
    assert!(
        raw.warnings
            .iter()
            .any(|w| w.contains("repo-missing") && w.contains("missing")),
        "expected missing sync db warning, got {:?}",
        raw.warnings
    );
}

#[test]
fn scan_zstd_fixture_and_extract_hyphenated_pkg_names() {
    assert_eq!(
        extract_pkg_name_from_dir("64gram-desktop-bin-1:1.2.15-1"),
        Some("64gram-desktop-bin")
    );
    assert_eq!(extract_pkg_name_from_dir("7zip-26.06-1"), Some("7zip"));
    assert_eq!(extract_pkg_name_from_dir("badname"), None);

    let zstd_fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/basic/sync/zstd-sample.db");
    let members = scan_sync_db("zstd-sample", &zstd_fixture).expect("scan zstd fixture");
    assert!(members.contains("app-a"));
    assert!(members.contains("lib-shared"));
    assert_eq!(members.len(), 2);
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("mkdir dst");
    for entry in fs::read_dir(src).expect("read src") {
        let entry = entry.expect("dir entry");
        let target = dst.join(entry.file_name());
        if entry.file_type().expect("ft").is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy file");
        }
    }
}

#[test]
#[ignore = "opt-in read-only parity check against live /var/lib/pacman"]
fn host_pacman_read_only_parity_and_speed() {
    use std::process::Command;
    use std::time::Instant;

    let start = Instant::now();
    let raw = db::load(&DbLoadOptions {
        db_path: PathBuf::from("/var/lib/pacman"),
        config_path: PathBuf::from("/etc/pacman.conf"),
        load_sync: true,
    })
    .expect("load host pacman db");
    let elapsed = start.elapsed();

    let all_out = Command::new("pacman")
        .arg("-Qq")
        .output()
        .expect("run pacman -Qq");
    let explicit_out = Command::new("pacman")
        .arg("-Qeq")
        .output()
        .expect("run pacman -Qeq");
    let foreign_out = Command::new("pacman")
        .arg("-Qmq")
        .output()
        .expect("run pacman -Qmq");

    let host_total = String::from_utf8_lossy(&all_out.stdout).lines().count();
    let host_explicit = String::from_utf8_lossy(&explicit_out.stdout)
        .lines()
        .count();
    let host_foreign = String::from_utf8_lossy(&foreign_out.stdout).lines().count();

    let parsed_explicit = raw
        .packages
        .iter()
        .filter(|p| p.reason == InstallReason::Explicit)
        .count();
    let parsed_local = raw.packages.iter().filter(|p| p.repo == "local").count();

    eprintln!(
        "host parity: total={} (pacman {}), explicit={} (pacman {}), local={} (pacman -Qm {}), warnings={}, elapsed={:?}",
        raw.packages.len(),
        host_total,
        parsed_explicit,
        host_explicit,
        parsed_local,
        host_foreign,
        raw.warnings.len(),
        elapsed
    );

    assert_eq!(raw.packages.len(), host_total);
    assert_eq!(parsed_explicit, host_explicit);
    assert_eq!(parsed_local, host_foreign);
    assert!(raw.warnings.is_empty(), "warnings: {:?}", raw.warnings);
}
