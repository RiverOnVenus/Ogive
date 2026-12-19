use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionOp {
    Lt,
    Le,
    Eq,
    Ge,
    Gt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepConstraint<'a> {
    pub name: &'a str,
    pub op: Option<(VersionOp, &'a str)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Provision<'a> {
    pub name: &'a str,
    pub version: Option<&'a str>,
}

pub fn parse_dep(raw: &str, strip_opt_desc: bool) -> DepConstraint<'_> {
    let spec = if strip_opt_desc {
        strip_optdep_description(raw)
    } else {
        raw.trim()
    };

    if let Some((idx, op, op_len)) = find_version_op(spec) {
        let name = spec[..idx].trim();
        let version = spec[idx + op_len..].trim();
        DepConstraint {
            name,
            op: Some((op, version)),
        }
    } else {
        DepConstraint {
            name: spec,
            op: None,
        }
    }
}

pub fn parse_provision(raw: &str) -> Provision<'_> {
    let trimmed = raw.trim();
    if let Some((name, version)) = trimmed.split_once('=') {
        Provision {
            name: name.trim(),
            version: Some(version.trim()),
        }
    } else {
        Provision {
            name: trimmed,
            version: None,
        }
    }
}

pub(crate) fn strip_optdep_description(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some((head, _)) = trimmed.split_once(": ") {
        return head.trim();
    }
    if let Some(colon_idx) = trimmed.find(':') {
        let before_colon = &trimmed[..colon_idx];
        // A colon after a version operator is an ALPM epoch separator (for example foo>=1:2.0).
        if find_version_op(before_colon).is_none() {
            return before_colon.trim();
        }
    }
    trimmed
}

fn find_version_op(spec: &str) -> Option<(usize, VersionOp, usize)> {
    let bytes = spec.as_bytes();
    for i in 0..bytes.len() {
        match bytes[i] {
            b'>' => {
                if bytes.get(i + 1) == Some(&b'=') {
                    return Some((i, VersionOp::Ge, 2));
                }
                return Some((i, VersionOp::Gt, 1));
            }
            b'<' => {
                if bytes.get(i + 1) == Some(&b'=') {
                    return Some((i, VersionOp::Le, 2));
                }
                return Some((i, VersionOp::Lt, 1));
            }
            b'=' => return Some((i, VersionOp::Eq, 1)),
            _ => {}
        }
    }
    None
}

pub fn satisfies_constraint(installed_ver: &str, op: VersionOp, required_ver: &str) -> bool {
    let cmp = alpm_pkg_vercmp(installed_ver, required_ver);
    match op {
        VersionOp::Lt => cmp == Ordering::Less,
        VersionOp::Le => cmp != Ordering::Greater,
        VersionOp::Eq => cmp == Ordering::Equal,
        VersionOp::Ge => cmp != Ordering::Less,
        VersionOp::Gt => cmp == Ordering::Greater,
    }
}

pub fn satisfies_direct(pkg_name: &str, pkg_version: &str, dep: &DepConstraint<'_>) -> bool {
    if pkg_name != dep.name {
        return false;
    }
    match dep.op {
        None => true,
        Some((op, required_ver)) => satisfies_constraint(pkg_version, op, required_ver),
    }
}

pub fn satisfies_provision(provision: &Provision<'_>, dep: &DepConstraint<'_>) -> bool {
    if provision.name != dep.name {
        return false;
    }
    match dep.op {
        None => true,
        Some((op, required_ver)) => provision
            .version
            .is_some_and(|prov_ver| satisfies_constraint(prov_ver, op, required_ver)),
    }
}

/// Pure Rust implementation of libalpm's `alpm_pkg_vercmp`.
pub fn alpm_pkg_vercmp(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }

    let (epoch1, ver1, rel1) = parse_evr(a);
    let (epoch2, ver2, rel2) = parse_evr(b);

    let cmp = rpmvercmp(epoch1, epoch2);
    if cmp != Ordering::Equal {
        return cmp;
    }

    let cmp = rpmvercmp(ver1, ver2);
    if cmp != Ordering::Equal {
        return cmp;
    }

    match (rel1, rel2) {
        (Some(r1), Some(r2)) => rpmvercmp(r1, r2),
        _ => Ordering::Equal,
    }
}

fn parse_evr(evr: &str) -> (&str, &str, Option<&str>) {
    let (epoch, rest) = match evr.split_once(':') {
        Some((e, r)) => (if e.is_empty() { "0" } else { e }, r),
        None => ("0", evr),
    };

    match rest.rsplit_once('-') {
        Some((ver, rel)) => (epoch, ver, Some(rel)),
        None => (epoch, rest, None),
    }
}

fn rpmvercmp(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }

    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let mut i = 0;
    let mut j = 0;

    while i < ab.len() && j < bb.len() {
        let sep_start_a = i;
        while i < ab.len() && !ab[i].is_ascii_alphanumeric() {
            i += 1;
        }
        let sep_start_b = j;
        while j < bb.len() && !bb[j].is_ascii_alphanumeric() {
            j += 1;
        }

        // Different non-alphanumeric separator lengths decide ordering in libalpm.
        let sep_len_a = i - sep_start_a;
        let sep_len_b = j - sep_start_b;
        if sep_len_a != sep_len_b {
            return sep_len_a.cmp(&sep_len_b);
        }

        if i >= ab.len() || j >= bb.len() {
            break;
        }

        let is_num = ab[i].is_ascii_digit();
        let run_start_a = i;
        let run_start_b = j;

        if is_num {
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
        } else {
            while i < ab.len() && ab[i].is_ascii_alphabetic() {
                i += 1;
            }
            while j < bb.len() && bb[j].is_ascii_alphabetic() {
                j += 1;
            }
        }

        let seg_a = &ab[run_start_a..i];
        let seg_b = &bb[run_start_b..j];

        // Numeric segments always sort newer than alphabetic segments when types mismatch.
        if seg_b.is_empty() {
            return if is_num {
                Ordering::Greater
            } else {
                Ordering::Less
            };
        }

        if is_num {
            let trimmed_a = strip_leading_zeros(seg_a);
            let trimmed_b = strip_leading_zeros(seg_b);
            let cmp = trimmed_a
                .len()
                .cmp(&trimmed_b.len())
                .then_with(|| trimmed_a.cmp(trimmed_b));
            if cmp != Ordering::Equal {
                return cmp;
            }
        } else {
            let cmp = seg_a.cmp(seg_b);
            if cmp != Ordering::Equal {
                return cmp;
            }
        }
    }

    if i >= ab.len() && j >= bb.len() {
        return Ordering::Equal;
    }

    // Remaining suffix: separator or digit means newer; bare alpha suffix (e.g. 1.0a) means older.
    if i < ab.len() {
        if ab[i].is_ascii_alphabetic() {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    } else if bb[j].is_ascii_alphabetic() {
        Ordering::Greater
    } else {
        Ordering::Less
    }
}

fn strip_leading_zeros(digits: &[u8]) -> &[u8] {
    let first_non_zero = digits
        .iter()
        .position(|&byte| byte != b'0')
        .unwrap_or(digits.len());
    &digits[first_non_zero..]
}
