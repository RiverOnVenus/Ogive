use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use flate2::read::GzDecoder;
use lzma_rust2::XzReader;
use rayon::prelude::*;
use ruzstd::decoding::StreamingDecoder;

use super::FastMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncCodec {
    Gzip,
    Zstd,
    Xz,
    PlainTar,
}

impl SyncCodec {
    fn as_str(self) -> &'static str {
        match self {
            Self::Gzip => "gzip",
            Self::Zstd => "zstd",
            Self::Xz => "xz",
            Self::PlainTar => "tar",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileFingerprint {
    path: PathBuf,
    mtime: Option<SystemTime>,
    len: Option<u64>,
}

impl FileFingerprint {
    fn capture(path: &Path) -> Self {
        match fs::metadata(path) {
            Ok(meta) => Self {
                path: path.to_path_buf(),
                mtime: meta.modified().ok(),
                len: Some(meta.len()),
            },
            Err(_) => Self {
                path: path.to_path_buf(),
                mtime: None,
                len: None,
            },
        }
    }
}

/// Long-lived cache for server reloads when `/var/lib/pacman/local` changes but
/// `pacman.conf` and `sync/*.db` archives have identical metadata fingerprints.
#[derive(Debug, Default)]
pub(crate) struct SyncRepoCache {
    config_fingerprints: Vec<FileFingerprint>,
    repo_order: Vec<String>,
    config_warnings: Vec<String>,
    repo_entries: Vec<(FileFingerprint, Result<HashSet<String>, String>)>,
    memberships: Vec<(String, HashSet<String>)>,
    warnings: Vec<String>,
}

impl SyncRepoCache {
    pub(crate) fn load_or_refresh(
        &mut self,
        db_path: &Path,
        config_path: &Path,
    ) -> (&[(String, HashSet<String>)], Vec<String>) {
        let config_valid = !self.config_fingerprints.is_empty()
            && self
                .config_fingerprints
                .iter()
                .all(|fp| FileFingerprint::capture(&fp.path) == *fp);

        let sync_dir = db_path.join("sync");
        if config_valid {
            let sync_valid = self.repo_entries.len() == self.repo_order.len()
                && self
                    .repo_entries
                    .iter()
                    .all(|(fp, _)| FileFingerprint::capture(&fp.path) == *fp);
            if sync_valid {
                return (&self.memberships, self.warnings.clone());
            }
        } else {
            let (repos, conf_warnings, conf_paths) = parse_pacman_conf_with_files(config_path);
            self.config_fingerprints = conf_paths
                .iter()
                .map(|p| FileFingerprint::capture(p))
                .collect();
            self.repo_order = repos;
            self.config_warnings = conf_warnings;
            self.repo_entries.clear();
        }

        let prev_by_path: FastMap<PathBuf, (FileFingerprint, Result<HashSet<String>, String>)> =
            self.repo_entries
                .drain(..)
                .map(|(fp, res)| (fp.path.clone(), (fp, res)))
                .collect();

        let results: Vec<(String, FileFingerprint, Result<HashSet<String>, String>)> = self
            .repo_order
            .par_iter()
            .map(|repo| {
                let archive_path = sync_dir.join(format!("{repo}.db"));
                let fp = FileFingerprint::capture(&archive_path);
                if let Some((prev_fp, prev_res)) = prev_by_path.get(&archive_path)
                    && *prev_fp == fp
                {
                    return (repo.clone(), fp, prev_res.clone());
                }
                let scanned = scan_sync_db(repo, &archive_path);
                (repo.clone(), fp, scanned)
            })
            .collect();

        self.memberships.clear();
        self.warnings.clear();
        self.warnings.extend(self.config_warnings.iter().cloned());
        self.repo_entries.reserve(results.len());

        for (repo, fp, res) in results {
            match &res {
                Ok(set) => self.memberships.push((repo, set.clone())),
                Err(warning) => self.warnings.push(warning.clone()),
            }
            self.repo_entries.push((fp, res));
        }

        (&self.memberships, self.warnings.clone())
    }
}

pub fn load_repo_memberships(
    db_path: &Path,
    config_path: &Path,
) -> (Vec<(String, HashSet<String>)>, Vec<String>) {
    let (repos, mut warnings) = parse_pacman_conf(config_path);
    let sync_dir = db_path.join("sync");

    let results: Vec<(String, Result<HashSet<String>, String>)> = repos
        .into_par_iter()
        .map(|repo| {
            let archive_path = sync_dir.join(format!("{repo}.db"));
            let scanned = scan_sync_db(&repo, &archive_path);
            (repo, scanned)
        })
        .collect();

    let mut memberships = Vec::with_capacity(results.len());
    for (repo, result) in results {
        match result {
            Ok(set) => memberships.push((repo, set)),
            Err(warning) => warnings.push(warning),
        }
    }

    (memberships, warnings)
}

pub(crate) fn load_repo_masks_for_installed(
    db_path: &Path,
    config_path: &Path,
    installed_idx: &FastMap<&str, usize>,
    installed_len: usize,
) -> (Vec<(String, Vec<u64>)>, Vec<String>) {
    let (repos, mut warnings) = parse_pacman_conf(config_path);
    let sync_dir = db_path.join("sync");
    let words = installed_len.div_ceil(64);

    let results: Vec<(String, Result<Vec<u64>, String>)> = repos
        .into_par_iter()
        .map(|repo| {
            let archive_path = sync_dir.join(format!("{repo}.db"));
            let mut bits = vec![0u64; words];
            let scanned = scan_sync_db_with_sink(&repo, &archive_path, |pkg_name| {
                if let Some(&idx) = installed_idx.get(pkg_name) {
                    bits[idx / 64] |= 1u64 << (idx % 64);
                }
            })
            .map(|()| bits);
            (repo, scanned)
        })
        .collect();

    let mut memberships = Vec::with_capacity(results.len());
    for (repo, result) in results {
        match result {
            Ok(bits) => memberships.push((repo, bits)),
            Err(warning) => warnings.push(warning),
        }
    }

    (memberships, warnings)
}

pub fn parse_pacman_conf(config_path: &Path) -> (Vec<String>, Vec<String>) {
    let (repos, warnings, _) = parse_pacman_conf_with_files(config_path);
    (repos, warnings)
}

fn parse_pacman_conf_with_files(config_path: &Path) -> (Vec<String>, Vec<String>, Vec<PathBuf>) {
    let mut repos = Vec::new();
    let mut seen_repos = HashSet::new();
    let mut visited_files = HashSet::new();
    let mut touched_files = Vec::new();
    let mut warnings = Vec::new();

    parse_conf_recursive(
        config_path,
        &mut visited_files,
        &mut touched_files,
        &mut repos,
        &mut seen_repos,
        &mut warnings,
    );

    (repos, warnings, touched_files)
}

fn parse_conf_recursive(
    path: &Path,
    visited_files: &mut HashSet<PathBuf>,
    touched_files: &mut Vec<PathBuf>,
    repos: &mut Vec<String>,
    seen_repos: &mut HashSet<String>,
    warnings: &mut Vec<String>,
) {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited_files.insert(canonical.clone()) {
        return;
    }
    touched_files.push(canonical);

    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(err) => {
            warnings.push(format!(
                "failed to read pacman config '{}': {err}",
                path.display()
            ));
            return;
        }
    };

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') && line.len() >= 3 {
            let section = line[1..line.len() - 1].trim();
            if !section.is_empty()
                && !section.eq_ignore_ascii_case("options")
                && seen_repos.insert(section.to_owned())
            {
                repos.push(section.to_owned());
            }
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("include") {
            continue;
        }

        let pattern = value.trim();
        let entries = match glob::glob(pattern) {
            Ok(entries) => entries,
            Err(err) => {
                warnings.push(format!(
                    "invalid Include glob '{pattern}' in '{}': {err}",
                    path.display()
                ));
                continue;
            }
        };

        let mut matched_paths = Vec::new();
        for entry in entries {
            match entry {
                Ok(matched) => matched_paths.push(matched),
                Err(err) => warnings.push(format!(
                    "failed to expand Include glob '{pattern}' in '{}': {err}",
                    path.display()
                )),
            }
        }
        matched_paths.sort();

        for matched in matched_paths {
            parse_conf_recursive(
                &matched,
                visited_files,
                touched_files,
                repos,
                seen_repos,
                warnings,
            );
        }
    }
}

pub fn detect_codec(magic: &[u8]) -> SyncCodec {
    if magic.len() >= 2 && magic[0] == 0x1f && magic[1] == 0x8b {
        SyncCodec::Gzip
    } else if magic.len() >= 4 && magic[..4] == [0x28, 0xb5, 0x2f, 0xfd] {
        SyncCodec::Zstd
    } else if magic.len() >= 6 && magic[..6] == [0xfd, 0x37, 0x7a, 0x58, 0x5a, 0x00] {
        SyncCodec::Xz
    } else {
        SyncCodec::PlainTar
    }
}

pub fn scan_sync_db(repo: &str, path: &Path) -> Result<HashSet<String>, String> {
    let mut names = HashSet::with_capacity(256);
    scan_sync_db_with_sink(repo, path, |pkg_name| {
        if !names.contains(pkg_name) {
            names.insert(pkg_name.to_owned());
        }
    })?;
    Ok(names)
}

fn scan_sync_db_with_sink(
    repo: &str,
    path: &Path,
    mut on_pkg: impl FnMut(&str),
) -> Result<(), String> {
    const IN_MEMORY_LIMIT: u64 = 64 * 1024 * 1024;

    let mut file = File::open(path).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            format!(
                "sync database missing for repo '{repo}': {}",
                path.display()
            )
        } else {
            format!(
                "failed to open sync database '{}' for repo '{repo}': {err}",
                path.display()
            )
        }
    })?;

    let file_len = file.metadata().map_or(0, |m| m.len());
    if file_len > 0 && file_len <= IN_MEMORY_LIMIT {
        let mut raw = Vec::with_capacity(usize::try_from(file_len).unwrap_or(0));
        file.read_to_end(&mut raw)
            .map_err(|err| format!("failed to read sync database '{}': {err}", path.display()))?;
        if raw.is_empty() {
            return Err(format!("sync database '{}' (tar) is empty", path.display()));
        }
        let codec = detect_codec(&raw);
        let slice = raw.as_slice();
        return match codec {
            SyncCodec::Gzip => {
                scan_tar_stream(GzDecoder::new(slice), path, codec, true, &mut on_pkg)
            }
            SyncCodec::Zstd => {
                let decoder = StreamingDecoder::new(slice).map_err(|err| {
                    format!(
                        "failed to decode sync database '{}' ({}): {err}",
                        path.display(),
                        codec.as_str()
                    )
                })?;
                scan_tar_stream(decoder, path, codec, true, &mut on_pkg)
            }
            SyncCodec::Xz => {
                scan_tar_stream(XzReader::new(slice, true), path, codec, true, &mut on_pkg)
            }
            SyncCodec::PlainTar => scan_tar_stream(slice, path, codec, false, &mut on_pkg),
        };
    }

    let mut magic = [0u8; 6];
    let magic_len = read_prefix(&mut file, &mut magic).map_err(|err| {
        format!(
            "failed to read header of sync database '{}': {err}",
            path.display()
        )
    })?;
    if magic_len == 0 {
        return Err(format!("sync database '{}' (tar) is empty", path.display()));
    }

    let codec = detect_codec(&magic[..magic_len]);
    let prefix = magic[..magic_len].to_vec();
    let chained = BufReader::with_capacity(128 * 1024, Cursor::new(prefix).chain(file));

    match codec {
        SyncCodec::Gzip => {
            let decoder = GzDecoder::new(chained);
            scan_tar_stream(decoder, path, codec, true, &mut on_pkg)
        }
        SyncCodec::Zstd => {
            let decoder = StreamingDecoder::new(chained).map_err(|err| {
                format!(
                    "failed to decode sync database '{}' ({}): {err}",
                    path.display(),
                    codec.as_str()
                )
            })?;
            scan_tar_stream(decoder, path, codec, true, &mut on_pkg)
        }
        SyncCodec::Xz => {
            let decoder = XzReader::new(chained, true);
            scan_tar_stream(decoder, path, codec, true, &mut on_pkg)
        }
        SyncCodec::PlainTar => scan_tar_stream(chained, path, codec, false, &mut on_pkg),
    }
}

fn read_prefix(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        let n = file.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

/// Streaming buffered 512-byte tar header scanner that avoids `tar::Archive` per-entry
/// allocations and skips file payloads directly inside a 128 KiB read buffer.
struct TarStreamBuf<R> {
    reader: R,
    buf: Vec<u8>,
    pos: usize,
    filled: usize,
}

impl<R: Read> TarStreamBuf<R> {
    fn new(reader: R) -> Self {
        Self {
            reader,
            buf: vec![0u8; 128 * 1024],
            pos: 0,
            filled: 0,
        }
    }

    /// Reads an exact 512-byte header block. Returns `Ok(None)` on clean EOF at block boundary.
    fn next_header<'a>(&mut self, out: &'a mut [u8; 512]) -> io::Result<Option<&'a [u8; 512]>> {
        if self.filled - self.pos >= 512 {
            out.copy_from_slice(&self.buf[self.pos..self.pos + 512]);
            self.pos += 512;
            return Ok(Some(out));
        }

        let mut copied = 0usize;
        while copied < 512 {
            if self.pos == self.filled {
                self.pos = 0;
                self.filled = self.reader.read(&mut self.buf)?;
                if self.filled == 0 {
                    if copied == 0 {
                        return Ok(None);
                    }
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "truncated tar header block",
                    ));
                }
            }
            let take = (512 - copied).min(self.filled - self.pos);
            out[copied..copied + take].copy_from_slice(&self.buf[self.pos..self.pos + take]);
            self.pos += take;
            copied += take;
        }
        Ok(Some(out))
    }

    fn read_exact_vec(&mut self, len: usize, out: &mut Vec<u8>) -> io::Result<()> {
        out.clear();
        out.reserve(len);
        let mut remaining = len;
        while remaining > 0 {
            if self.pos == self.filled {
                self.pos = 0;
                self.filled = self.reader.read(&mut self.buf)?;
                if self.filled == 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "truncated tar extended header payload",
                    ));
                }
            }
            let take = remaining.min(self.filled - self.pos);
            out.extend_from_slice(&self.buf[self.pos..self.pos + take]);
            self.pos += take;
            remaining -= take;
        }
        Ok(())
    }

    fn skip_exact(&mut self, mut len: u64) -> io::Result<()> {
        while len > 0 {
            let avail = (self.filled - self.pos) as u64;
            if avail > 0 {
                let take = avail.min(len);
                self.pos += usize::try_from(take).unwrap_or(usize::MAX);
                len -= take;
                continue;
            }
            self.pos = 0;
            self.filled = self.reader.read(&mut self.buf)?;
            if self.filled == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "truncated tar entry payload",
                ));
            }
        }
        Ok(())
    }

    fn drain_to_eof(&mut self) -> io::Result<()> {
        loop {
            let n = self.reader.read(&mut self.buf)?;
            if n == 0 {
                return Ok(());
            }
        }
    }
}

fn scan_tar_stream<R: Read>(
    reader: R,
    path: &Path,
    codec: SyncCodec,
    verify_trailer: bool,
    on_pkg: &mut impl FnMut(&str),
) -> Result<(), String> {
    let mut stream = TarStreamBuf::new(reader);
    let mut header = [0u8; 512];
    let mut ext_buf = Vec::new();
    let mut next_long_path: Option<String> = None;

    let fmt_err = |detail: &dyn std::fmt::Display| {
        format!(
            "corrupt entry in sync database '{}' ({}): {detail}",
            path.display(),
            codec.as_str()
        )
    };

    while let Some(hdr) = stream.next_header(&mut header).map_err(|e| fmt_err(&e))? {
        if is_zero_block(hdr) {
            break;
        }

        if !verify_tar_checksum(hdr) {
            return Err(fmt_err(&"invalid tar header checksum"));
        }

        let size = parse_tar_size(&hdr[124..136]).ok_or_else(|| fmt_err(&"invalid tar size"))?;
        let padded = size.checked_add(511).map_or(u64::MAX, |v| v & !511);
        let typeflag = hdr[156];

        if typeflag == b'L' || typeflag == b'x' {
            let read_len =
                usize::try_from(size).map_err(|_| fmt_err(&"extended header too large"))?;
            stream
                .read_exact_vec(read_len, &mut ext_buf)
                .map_err(|e| fmt_err(&e))?;
            stream
                .skip_exact(padded.saturating_sub(size))
                .map_err(|e| fmt_err(&e))?;

            if typeflag == b'L' {
                let end = ext_buf
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(ext_buf.len());
                next_long_path = Some(String::from_utf8_lossy(&ext_buf[..end]).into_owned());
            } else if let Some(pax_path) = parse_pax_path(&ext_buf) {
                next_long_path = Some(pax_path.to_owned());
            }
            continue;
        }

        if typeflag == b'g' {
            stream.skip_exact(padded).map_err(|e| fmt_err(&e))?;
            continue;
        }

        if let Some(long_path) = next_long_path.take() {
            let top = top_level_component(&long_path);
            if let Some(pkg_name) = extract_pkg_name_from_dir(top) {
                on_pkg(pkg_name);
            }
        } else {
            let top_bytes = extract_header_top_component(hdr);
            if let Ok(top) = std::str::from_utf8(top_bytes) {
                if let Some(pkg_name) = extract_pkg_name_from_dir(top) {
                    on_pkg(pkg_name);
                }
            } else {
                let lossy = String::from_utf8_lossy(top_bytes);
                if let Some(pkg_name) = extract_pkg_name_from_dir(&lossy) {
                    on_pkg(pkg_name);
                }
            }
        }

        if padded > 0 {
            stream.skip_exact(padded).map_err(|e| fmt_err(&e))?;
        }
    }

    // Drain compressed streams to EOF so gzip/xz/zstd validate frame checksums and trailers.
    if verify_trailer {
        stream.drain_to_eof().map_err(|e| fmt_err(&e))?;
    }

    Ok(())
}

#[inline]
fn is_zero_block(hdr: &[u8; 512]) -> bool {
    hdr[0] == 0 && hdr.iter().all(|&b| b == 0)
}

fn verify_tar_checksum(hdr: &[u8; 512]) -> bool {
    let Some(expected) = parse_tar_octal(&hdr[148..156]) else {
        return false;
    };
    let mut unsigned_sum: u64 = 8 * u64::from(b' ');
    for &b in &hdr[..148] {
        unsigned_sum += u64::from(b);
    }
    for &b in &hdr[156..] {
        unsigned_sum += u64::from(b);
    }
    if unsigned_sum == expected {
        return true;
    }
    let mut signed_sum: i64 = 8 * i64::from(b' ');
    for &b in &hdr[..148] {
        signed_sum += i64::from(b.cast_signed());
    }
    for &b in &hdr[156..] {
        signed_sum += i64::from(b.cast_signed());
    }
    signed_sum == expected.cast_signed()
}

#[inline]
fn parse_tar_octal(field: &[u8]) -> Option<u64> {
    let mut saw_digit = false;
    let mut val = 0u64;
    for &b in field {
        if matches!(b, b'0'..=b'7') {
            saw_digit = true;
            val = val.checked_mul(8)?.checked_add(u64::from(b - b'0'))?;
        } else if saw_digit || (b != b' ' && b != 0) {
            break;
        }
    }
    saw_digit.then_some(val)
}

#[inline]
fn parse_tar_size(field: &[u8]) -> Option<u64> {
    if field.first().is_some_and(|&b| (b & 0x80) != 0) {
        let mut val = 0u64;
        for &b in &field[1..] {
            val = (val << 8) | u64::from(b);
        }
        return Some(val);
    }
    parse_tar_octal(field).or(Some(0))
}

#[inline]
fn extract_header_top_component(hdr: &[u8; 512]) -> &[u8] {
    let prefix = cstr_bytes(&hdr[345..500]);
    let raw = if !prefix.is_empty() && &hdr[257..262] == b"ustar" {
        prefix
    } else {
        cstr_bytes(&hdr[..100])
    };
    top_level_component_bytes(raw)
}

#[inline]
fn cstr_bytes(slice: &[u8]) -> &[u8] {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    &slice[..end]
}

#[inline]
fn top_level_component_bytes(mut path: &[u8]) -> &[u8] {
    loop {
        if let Some(rest) = path.strip_prefix(b"./") {
            path = rest;
        } else if let Some(rest) = path.strip_prefix(b"/") {
            path = rest;
        } else {
            break;
        }
    }
    let end = path.iter().position(|&b| b == b'/').unwrap_or(path.len());
    &path[..end]
}

fn parse_pax_path(data: &[u8]) -> Option<&str> {
    let mut rest = data;
    while !rest.is_empty() {
        let space = rest.iter().position(|&b| b == b' ')?;
        let len_str = std::str::from_utf8(&rest[..space]).ok()?;
        let rec_len: usize = len_str.parse().ok()?;
        if rec_len == 0 || rec_len > rest.len() {
            return None;
        }
        let record = &rest[space + 1..rec_len];
        if let Some(path_bytes) = record.strip_prefix(b"path=") {
            let trimmed = path_bytes.strip_suffix(b"\n").unwrap_or(path_bytes);
            return std::str::from_utf8(trimmed).ok();
        }
        rest = &rest[rec_len..];
    }
    None
}

fn top_level_component(path: &str) -> &str {
    let trimmed = path.trim_start_matches("./").trim_start_matches('/');
    trimmed.split('/').next().unwrap_or("")
}

pub fn extract_pkg_name_from_dir(dir_name: &str) -> Option<&str> {
    let without_rel = dir_name.rsplit_once('-')?.0;
    let name = without_rel.rsplit_once('-')?.0;
    (!name.is_empty()).then_some(name)
}
