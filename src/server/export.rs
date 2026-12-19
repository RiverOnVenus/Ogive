use std::borrow::Cow;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use thiserror::Error;

use super::WebAssets;
use super::snapshot::GraphSnapshot;

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("embedded frontend index.html is missing")]
    MissingIndexHtml,

    #[error("output path '{0}' has no parent directory")]
    MissingParentDir(PathBuf),

    #[error("output parent directory '{0}' does not exist")]
    ParentDirNotFound(PathBuf),

    #[error("failed to serialize graph payload: {0}")]
    Serialize(#[from] serde_json::Error),

    #[error("failed to write export file '{path}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

pub fn export_html(snapshot: &GraphSnapshot, output_path: &Path) -> Result<(), ExportError> {
    let html = assemble_offline_html(snapshot)?;
    write_atomic(output_path, html.as_bytes())
}

fn cached_inlined_template() -> Result<&'static (String, String), ExportError> {
    static TEMPLATE: OnceLock<Option<(String, String)>> = OnceLock::new();
    let template = TEMPLATE.get_or_init(|| {
        let index_asset = WebAssets::get("index.html")?;
        let index_html = String::from_utf8_lossy(index_asset.data.as_ref());
        let styled = inline_local_stylesheets(&index_html);
        let inlined = inline_local_scripts(&styled);
        let insert_pos = inlined
            .find("<script")
            .or_else(|| inlined.rfind("</body>"))
            .unwrap_or(inlined.len());
        Some((
            inlined[..insert_pos].to_owned(),
            inlined[insert_pos..].to_owned(),
        ))
    });
    template.as_ref().ok_or(ExportError::MissingIndexHtml)
}

pub fn assemble_offline_html(snapshot: &GraphSnapshot) -> Result<String, ExportError> {
    let (prefix, suffix) = cached_inlined_template()?;

    // Reuse the snapshot's pre-serialized JSON buffer directly to avoid serializing twice.
    let json_owned: Cow<'_, str> = if !snapshot.pre_serialized_json.is_empty()
        && let Ok(pre) = std::str::from_utf8(&snapshot.pre_serialized_json)
    {
        Cow::Borrowed(pre)
    } else {
        Cow::Owned(serde_json::to_string(&snapshot.payload)?)
    };

    let mut out = String::with_capacity(prefix.len() + suffix.len() + json_owned.len() + 128);
    out.push_str(prefix);
    out.push_str("<script>window.__OGIVE_DATA__ = ");
    append_escaped_json_for_html_script(&json_owned, &mut out);
    out.push_str(";</script>");
    if !suffix.is_empty() {
        out.push('\n');
        out.push_str(suffix);
    }

    Ok(out)
}

/// Escapes characters that could prematurely terminate an HTML `<script>` element
/// or break JS parsing (`</script>`, `<!--`, U+2028, U+2029).
pub fn escape_json_for_html_script(json: &str) -> String {
    let mut out = String::with_capacity(json.len() + 64);
    append_escaped_json_for_html_script(json, &mut out);
    out
}

fn append_escaped_json_for_html_script(json: &str, out: &mut String) {
    let bytes = json.as_bytes();
    let len = bytes.len();
    let mut last = 0usize;
    let mut i = 0usize;

    while i < len {
        let b = bytes[i];
        let replacement = match b {
            b'<' => Some(("\\u003c", 1usize)),
            b'>' => Some(("\\u003e", 1usize)),
            b'&' => Some(("\\u0026", 1usize)),
            // U+2028 is UTF-8 [0xE2, 0x80, 0xA8]; U+2029 is [0xE2, 0x80, 0xA9].
            0xE2 if i + 2 < len && bytes[i + 1] == 0x80 => match bytes[i + 2] {
                0xA8 => Some(("\\u2028", 3usize)),
                0xA9 => Some(("\\u2029", 3usize)),
                _ => None,
            },
            _ => None,
        };
        if let Some((esc, skip)) = replacement {
            out.push_str(&json[last..i]);
            out.push_str(esc);
            i += skip;
            last = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&json[last..]);
}

fn inline_local_stylesheets(html: &str) -> String {
    let mut result = String::with_capacity(html.len());
    let mut rest = html;

    while let Some(link_start) = rest.find("<link ") {
        result.push_str(&rest[..link_start]);
        let after_start = &rest[link_start..];
        let Some(tag_end_rel) = after_start.find('>') else {
            result.push_str(after_start);
            return result;
        };
        let tag = &after_start[..=tag_end_rel];
        rest = &after_start[tag_end_rel + 1..];

        if tag.contains("rel=\"stylesheet\"")
            && let Some(href) = extract_attr(tag, "href")
            && let Some(css) = load_embedded_text(href)
        {
            result.push_str("<style>\n");
            result.push_str(&css.replace("</style", "<\\/style"));
            result.push_str("\n</style>");
            continue;
        }
        result.push_str(tag);
    }

    result.push_str(rest);
    result
}

fn inline_local_scripts(html: &str) -> String {
    let mut result = String::with_capacity(html.len());
    let mut rest = html;

    while let Some(script_start) = rest.find("<script ") {
        result.push_str(&rest[..script_start]);
        let after_start = &rest[script_start..];
        let Some(open_end_rel) = after_start.find('>') else {
            result.push_str(after_start);
            return result;
        };
        let open_tag = &after_start[..=open_end_rel];
        let after_open = &after_start[open_end_rel + 1..];
        let Some(close_rel) = after_open.find("</script>") else {
            result.push_str(after_start);
            return result;
        };
        rest = &after_open[close_rel + "</script>".len()..];

        if let Some(src) = extract_attr(open_tag, "src")
            && let Some(js) = load_embedded_text(src)
        {
            let is_module = open_tag.contains("type=\"module\"");
            if is_module {
                result.push_str("<script type=\"module\">\n");
            } else {
                result.push_str("<script>\n");
            }
            result.push_str(&js.replace("</script", "<\\/script"));
            result.push_str("\n</script>");
            continue;
        }

        result.push_str(&after_start[..open_end_rel + 1 + close_rel + "</script>".len()]);
    }

    result.push_str(rest);
    result
}

fn extract_attr<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let needle = format!("{attr}=\"");
    let start = tag.find(&needle)? + needle.len();
    let tail = &tag[start..];
    let end = tail.find('"')?;
    Some(&tail[..end])
}

fn load_embedded_text(asset_ref: &str) -> Option<String> {
    if asset_ref.starts_with("http://") || asset_ref.starts_with("https://") {
        return None;
    }
    let normalized = asset_ref.trim_start_matches("./").trim_start_matches('/');
    let asset = WebAssets::get(normalized)?;
    Some(String::from_utf8_lossy(asset.data.as_ref()).into_owned())
}

fn write_atomic(output_path: &Path, bytes: &[u8]) -> Result<(), ExportError> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    let parent = match output_path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    if !parent.is_dir() {
        return Err(ExportError::ParentDirNotFound(parent.to_path_buf()));
    }

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = output_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("export.html");
    let tmp_path = parent.join(format!(
        ".{file_name}.ogive-tmp-{}-{seq}",
        std::process::id()
    ));

    let write_res = (|| -> Result<(), std::io::Error> {
        let mut file = File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(source) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(ExportError::Io {
            path: tmp_path,
            source,
        });
    }

    if let Err(source) = fs::rename(&tmp_path, output_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(ExportError::Io {
            path: output_path.to_path_buf(),
            source,
        });
    }

    Ok(())
}
