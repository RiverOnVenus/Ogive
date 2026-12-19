use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

use super::{DbError, InstallReason, RawPackage};

pub fn parse_local_dir(local_dir: &Path) -> Result<Vec<RawPackage>, DbError> {
    let entries = fs::read_dir(local_dir).map_err(|source| DbError::LocalDirRead {
        path: local_dir.to_path_buf(),
        source,
    })?;

    let mut desc_paths = Vec::with_capacity(2048);
    for entry_res in entries {
        let entry = entry_res.map_err(|source| DbError::LocalDirRead {
            path: local_dir.to_path_buf(),
            source,
        })?;
        let mut path = entry.path();
        let file_type = entry.file_type().map_err(|source| DbError::LocalDirRead {
            path: path.clone(),
            source,
        })?;
        let is_dir = if file_type.is_symlink() {
            fs::metadata(&path)
                .map_err(|source| DbError::LocalDirRead {
                    path: path.clone(),
                    source,
                })?
                .is_dir()
        } else {
            file_type.is_dir()
        };
        if is_dir {
            path.push("desc");
            desc_paths.push(path);
        }
    }

    desc_paths
        .par_iter()
        .map_init(
            || Vec::<u8>::with_capacity(2048),
            |buf, desc_path| parse_desc_file_with_buf(desc_path, buf),
        )
        .collect()
}

pub fn parse_desc_file(path: &Path) -> Result<RawPackage, DbError> {
    let mut buf = Vec::with_capacity(2048);
    parse_desc_file_with_buf(path, &mut buf)
}

fn parse_desc_file_with_buf(path: &Path, buf: &mut Vec<u8>) -> Result<RawPackage, DbError> {
    buf.clear();
    let mut file = File::open(path).map_err(|source| DbError::LocalDescRead {
        path: path.to_path_buf(),
        source,
    })?;
    file.read_to_end(buf)
        .map_err(|source| DbError::LocalDescRead {
            path: path.to_path_buf(),
            source,
        })?;
    let content = std::str::from_utf8(buf).map_err(|err| DbError::LocalDescRead {
        path: path.to_path_buf(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, err),
    })?;
    parse_desc_content(path, content)
}

#[derive(Clone, Copy)]
enum Section {
    Name,
    Version,
    Desc,
    Size,
    Reason,
    InstallDate,
    Groups,
    Depends,
    OptDepends,
    Provides,
    Other,
}

impl Section {
    #[inline]
    fn from_header(header: &str) -> Self {
        match header.as_bytes() {
            b"%NAME%" => Self::Name,
            b"%VERSION%" => Self::Version,
            b"%DESC%" => Self::Desc,
            b"%SIZE%" => Self::Size,
            b"%REASON%" => Self::Reason,
            b"%INSTALLDATE%" => Self::InstallDate,
            b"%GROUPS%" => Self::Groups,
            b"%DEPENDS%" => Self::Depends,
            b"%OPTDEPENDS%" => Self::OptDepends,
            b"%PROVIDES%" => Self::Provides,
            _ => Self::Other,
        }
    }

    #[inline]
    fn required_non_empty_name(self) -> Option<&'static str> {
        match self {
            Self::Size => Some("%SIZE%"),
            Self::Reason => Some("%REASON%"),
            Self::InstallDate => Some("%INSTALLDATE%"),
            _ => None,
        }
    }
}

#[derive(Default)]
struct DescBuilder {
    name: Option<String>,
    version: Option<String>,
    desc: String,
    size: Option<u64>,
    reason: Option<InstallReason>,
    install_date: Option<i64>,
    groups: Vec<String>,
    depends: Vec<String>,
    optdepends: Vec<String>,
    provides: Vec<String>,
}

impl DescBuilder {
    #[inline]
    fn apply_line(&mut self, path: &Path, section: Section, value: &str) -> Result<(), DbError> {
        match section {
            Section::Name => {
                if self.name.is_some() {
                    return Err(malformed(path, "duplicate %NAME% entry".to_owned()));
                }
                self.name = Some(value.to_owned());
            }
            Section::Version => {
                if self.version.is_some() {
                    return Err(malformed(path, "duplicate %VERSION% entry".to_owned()));
                }
                self.version = Some(value.to_owned());
            }
            Section::Desc => {
                if !self.desc.is_empty() {
                    self.desc.push(' ');
                }
                self.desc.push_str(value);
            }
            Section::Size => {
                let parsed = value.parse::<u64>().map_err(|err| {
                    malformed(path, format!("invalid %SIZE% value '{value}': {err}"))
                })?;
                self.size = Some(parsed);
            }
            Section::Reason => {
                self.reason = Some(match value {
                    "0" => InstallReason::Explicit,
                    "1" => InstallReason::Dependency,
                    other => {
                        return Err(malformed(
                            path,
                            format!("invalid %REASON% value '{other}', expected 0 or 1"),
                        ));
                    }
                });
            }
            Section::InstallDate => {
                let parsed = value.parse::<i64>().map_err(|err| {
                    malformed(
                        path,
                        format!("invalid %INSTALLDATE% value '{value}': {err}"),
                    )
                })?;
                self.install_date = Some(parsed);
            }
            Section::Groups => self.groups.push(value.to_owned()),
            Section::Depends => self.depends.push(value.to_owned()),
            Section::OptDepends => self.optdepends.push(value.to_owned()),
            Section::Provides => self.provides.push(value.to_owned()),
            Section::Other => {}
        }
        Ok(())
    }

    fn build(self, path: &Path) -> Result<RawPackage, DbError> {
        let name = self
            .name
            .filter(|value| !value.is_empty())
            .ok_or_else(|| malformed(path, "missing required %NAME% field".to_owned()))?;
        let version = self
            .version
            .filter(|value| !value.is_empty())
            .ok_or_else(|| malformed(path, "missing required %VERSION% field".to_owned()))?;

        // Metapackages with zero installed files legitimately omit %SIZE% in ALPM local desc files.
        let size = self.size.unwrap_or(0);
        // Omitted %REASON% means explicitly installed in ALPM local desc files.
        let reason = self.reason.unwrap_or(InstallReason::Explicit);

        Ok(RawPackage {
            name,
            version,
            desc: self.desc,
            size,
            reason,
            install_date: self.install_date,
            groups: self.groups,
            depends: self.depends,
            optdepends: self.optdepends,
            provides: self.provides,
            repo: String::new(),
        })
    }
}

pub fn parse_desc_content(path: &Path, content: &str) -> Result<RawPackage, DbError> {
    let mut builder = DescBuilder::default();
    let mut current_section: Option<Section> = None;
    let mut section_has_value = false;

    for raw_line in content.lines() {
        let bytes = raw_line.as_bytes();
        if bytes.is_empty() {
            validate_closed_section(path, current_section, section_has_value)?;
            current_section = None;
            section_has_value = false;
            continue;
        }

        if bytes.len() >= 3 && bytes[0] == b'%' && bytes[bytes.len() - 1] == b'%' {
            validate_closed_section(path, current_section, section_has_value)?;
            current_section = Some(Section::from_header(raw_line));
            section_has_value = false;
            continue;
        }

        let Some(section) = current_section else {
            return Err(malformed(
                path,
                format!("unexpected line outside any section: '{raw_line}'"),
            ));
        };
        section_has_value = true;
        builder.apply_line(path, section, raw_line)?;
    }

    validate_closed_section(path, current_section, section_has_value)?;
    builder.build(path)
}

#[inline]
fn validate_closed_section(
    path: &Path,
    section: Option<Section>,
    has_value: bool,
) -> Result<(), DbError> {
    if !has_value && let Some(name) = section.and_then(Section::required_non_empty_name) {
        return Err(malformed(path, format!("empty {name} section")));
    }
    Ok(())
}

fn malformed(path: &Path, detail: String) -> DbError {
    DbError::MalformedDesc {
        path: PathBuf::from(path),
        detail,
    }
}
