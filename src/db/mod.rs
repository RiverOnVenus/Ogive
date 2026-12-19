pub mod local;
pub mod sync;
pub mod vercmp;

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Fast non-cryptographic hasher for internal package name lookups.
#[derive(Default)]
pub(crate) struct FastHasher(u64);

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        const PRIME: u64 = 0x517c_c1b7_2722_0a95;
        let mut h = self.0;
        let (chunks, rem) = bytes.as_chunks::<8>();
        for chunk in chunks {
            let word = u64::from_ne_bytes(*chunk);
            h = (h.rotate_left(5) ^ word).wrapping_mul(PRIME);
        }
        if !rem.is_empty() {
            let mut tail = 0u64;
            for (shift, &byte) in rem.iter().enumerate() {
                tail |= u64::from(byte) << (shift * 8);
            }
            h = (h.rotate_left(5) ^ tail).wrapping_mul(PRIME);
        }
        self.0 = h;
    }
}

pub(crate) type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHasher>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallReason {
    Explicit,
    Dependency,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawPackage {
    pub name: String,
    pub version: String,
    pub desc: String,
    pub size: u64,
    pub reason: InstallReason,
    pub install_date: Option<i64>,
    pub groups: Vec<String>,
    pub depends: Vec<String>,
    pub optdepends: Vec<String>,
    pub provides: Vec<String>,
    pub repo: String,
}

#[derive(Debug, Clone)]
pub struct RawDatabase {
    pub db_path: PathBuf,
    pub local_mtime: SystemTime,
    pub packages: Vec<RawPackage>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct DbLoadOptions {
    pub db_path: PathBuf,
    pub config_path: PathBuf,
    pub load_sync: bool,
}

#[derive(Debug, Error)]
pub enum DbError {
    #[error("failed to read local database directory '{path}': {source}")]
    LocalDirRead {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to stat local database directory '{path}': {source}")]
    LocalMetadata {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("failed to read local package desc '{path}': {source}")]
    LocalDescRead {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("malformed local package desc '{path}': {detail}")]
    MalformedDesc { path: PathBuf, detail: String },
}

pub fn local_dir_mtime(db_path: &Path) -> Result<SystemTime, DbError> {
    let local_dir = db_path.join("local");
    let meta = std::fs::metadata(&local_dir).map_err(|source| DbError::LocalMetadata {
        path: local_dir.clone(),
        source,
    })?;
    meta.modified().map_err(|source| DbError::LocalMetadata {
        path: local_dir,
        source,
    })
}

pub fn load(options: &DbLoadOptions) -> Result<RawDatabase, DbError> {
    load_with_sync_cache(options, None)
}

pub(crate) fn load_with_sync_cache(
    options: &DbLoadOptions,
    sync_cache: Option<&mut sync::SyncRepoCache>,
) -> Result<RawDatabase, DbError> {
    let local_dir = options.db_path.join("local");
    let local_mtime = local_dir_mtime(&options.db_path)?;
    let mut packages = local::parse_local_dir(&local_dir)?;
    let mut warnings = Vec::new();

    if options.load_sync {
        if let Some(cache) = sync_cache {
            let (repo_sets, sync_warnings) =
                cache.load_or_refresh(&options.db_path, &options.config_path);
            warnings.extend(sync_warnings);
            assign_repos_from_sets(&mut packages, repo_sets);
        } else {
            let mut installed_idx: FastMap<&str, usize> =
                FastMap::with_capacity_and_hasher(packages.len(), BuildHasherDefault::default());
            for (idx, pkg) in packages.iter().enumerate() {
                installed_idx.insert(pkg.name.as_str(), idx);
            }
            let (repo_masks, sync_warnings) = sync::load_repo_masks_for_installed(
                &options.db_path,
                &options.config_path,
                &installed_idx,
                packages.len(),
            );
            warnings.extend(sync_warnings);

            for (idx, pkg) in packages.iter_mut().enumerate() {
                let word = idx / 64;
                let mask = 1u64 << (idx % 64);
                pkg.repo = repo_masks
                    .iter()
                    .find_map(|(repo_name, bits)| {
                        ((bits[word] & mask) != 0).then(|| repo_name.clone())
                    })
                    .unwrap_or_else(|| "local".to_owned());
            }
        }
    } else {
        for pkg in &mut packages {
            "unknown".clone_into(&mut pkg.repo);
        }
    }

    Ok(RawDatabase {
        db_path: options.db_path.clone(),
        local_mtime,
        packages,
        warnings,
    })
}

fn assign_repos_from_sets(
    packages: &mut [RawPackage],
    repo_sets: &[(String, std::collections::HashSet<String>)],
) {
    for pkg in packages {
        pkg.repo = repo_sets
            .iter()
            .find_map(|(repo_name, members)| members.contains(&pkg.name).then(|| repo_name.clone()))
            .unwrap_or_else(|| "local".to_owned());
    }
}
