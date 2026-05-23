use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_yaml::Value;
use tempfile::NamedTempFile;

use crate::error::{SpottyError, SpottyResult};

/// Author-visible plus tool-managed fields. Unknown fields are not modelled
/// here — we never re-serialize the whole front matter, so they're preserved
/// implicitly by editing the raw text instead.
#[derive(Debug, Clone)]
pub struct FrontMatter {
    pub title: String,
    pub labels: Option<Vec<String>>,
    pub blogger_id: Option<String>,
    /// Kept around for completeness; spotty only writes these fields and never
    /// re-uses them after parsing, but reading them lets us validate types.
    #[allow(dead_code)]
    pub blogger_url: Option<String>,
    #[allow(dead_code)]
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::Crlf => "\r\n",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParsedFile {
    pub path: PathBuf,
    pub raw: String,
    /// Byte offset of the character immediately after the opening `---` line.
    pub fm_body_start: usize,
    /// Byte offset of the start of the closing `---` line (delimiter).
    pub fm_terminator_start: usize,
    /// Byte offset of the character immediately after the closing `---` line.
    pub body_start: usize,
    pub line_ending: LineEnding,
    pub front_matter: FrontMatter,
}

impl ParsedFile {
    /// The raw YAML text between the two `---` delimiters (without delimiters).
    pub fn front_matter_yaml(&self) -> &str {
        &self.raw[self.fm_body_start..self.fm_terminator_start]
    }

    /// The body markdown (everything after the closing `---` line).
    pub fn body(&self) -> &str {
        &self.raw[self.body_start..]
    }
}

pub fn read_and_parse(path: &Path) -> SpottyResult<ParsedFile> {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(SpottyError::FileNotFound(format!(
                "markdown file not found: {}",
                path.display()
            )));
        }
        Err(e) => {
            return Err(SpottyError::Generic(format!(
                "could not read {}: {e}",
                path.display()
            )))
        }
    };

    let line_ending = if raw.contains("\r\n") {
        LineEnding::Crlf
    } else {
        LineEnding::Lf
    };

    let (fm_body_start, fm_terminator_start, body_start) = locate_front_matter(&raw)?;
    let fm_yaml = &raw[fm_body_start..fm_terminator_start];
    let front_matter = parse_front_matter(fm_yaml)?;

    Ok(ParsedFile {
        path: path.to_path_buf(),
        raw,
        fm_body_start,
        fm_terminator_start,
        body_start,
        line_ending,
        front_matter,
    })
}

/// Find the front matter delimiters and return:
/// - byte offset of start of YAML content (after opening `---\n`)
/// - byte offset of start of closing `---` delimiter line
/// - byte offset of start of body (after closing `---\n` and any trailing newline)
fn locate_front_matter(raw: &str) -> SpottyResult<(usize, usize, usize)> {
    // The file must start with `---` followed by a newline. We allow an
    // optional UTF-8 BOM since it's a common stumble.
    let mut cursor = 0usize;
    let bytes = raw.as_bytes();
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        cursor = 3;
    }

    let first_line_end = match find_line_end(raw, cursor) {
        Some(p) => p,
        None => {
            return Err(SpottyError::FrontMatter(
                "missing YAML front matter (file has no `---` delimiter)".into(),
            ))
        }
    };
    let first_line = raw[cursor..first_line_end.0].trim_end_matches('\r');
    if first_line.trim() != "---" {
        return Err(SpottyError::FrontMatter(
            "file must begin with a `---` front matter delimiter".into(),
        ));
    }
    let fm_body_start = first_line_end.1;

    // Scan subsequent lines for the closing `---`.
    let mut pos = fm_body_start;
    while pos < raw.len() {
        let (line_content_end, next_start) = match find_line_end(raw, pos) {
            Some(p) => p,
            None => (raw.len(), raw.len()),
        };
        let line = raw[pos..line_content_end].trim_end_matches('\r');
        if line.trim() == "---" {
            let fm_terminator_start = pos;
            let body_start = next_start;
            return Ok((fm_body_start, fm_terminator_start, body_start));
        }
        pos = next_start;
        if next_start == line_content_end {
            // No newline after this line and not a delimiter -> unterminated.
            break;
        }
    }

    Err(SpottyError::FrontMatter(
        "front matter is not terminated by a closing `---` line".into(),
    ))
}

/// Returns (end-of-line-content-index, start-of-next-line-index) or None if EOF.
/// end-of-line-content-index is the position of the `\n` character (or EOF if no `\n`).
fn find_line_end(raw: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = raw.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            return Some((i, i + 1));
        }
        i += 1;
    }
    if from == bytes.len() {
        None
    } else {
        Some((bytes.len(), bytes.len()))
    }
}

fn parse_front_matter(yaml: &str) -> SpottyResult<FrontMatter> {
    let value: Value = if yaml.trim().is_empty() {
        Value::Mapping(Default::default())
    } else {
        serde_yaml::from_str(yaml).map_err(|e| {
            SpottyError::FrontMatter(format!("front matter is not valid YAML: {e}"))
        })?
    };
    let map = match value {
        Value::Mapping(m) => m,
        _ => {
            return Err(SpottyError::FrontMatter(
                "front matter must be a YAML mapping".into(),
            ))
        }
    };

    let title = match map.get(&Value::String("title".into())) {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        Some(Value::String(_)) => {
            return Err(SpottyError::FrontMatter(
                "Required field 'title' is present but empty.".into(),
            ))
        }
        Some(_) => {
            return Err(SpottyError::FrontMatter(
                "Required field 'title' must be a string.".into(),
            ))
        }
        None => {
            return Err(SpottyError::FrontMatter(
                "Required field 'title' is missing from front matter.".into(),
            ))
        }
    };

    let labels = match map.get(&Value::String("labels".into())) {
        Some(Value::Sequence(seq)) => {
            let mut out = Vec::with_capacity(seq.len());
            for item in seq {
                match item {
                    Value::String(s) => out.push(s.clone()),
                    _ => {
                        return Err(SpottyError::FrontMatter(
                            "'labels' must be a list of strings.".into(),
                        ))
                    }
                }
            }
            Some(out)
        }
        Some(Value::Null) | None => None,
        Some(Value::String(_)) => {
            return Err(SpottyError::FrontMatter(
                "'labels' must be a YAML list, not a string. Use [tag1, tag2].".into(),
            ))
        }
        Some(_) => {
            return Err(SpottyError::FrontMatter(
                "'labels' must be a YAML list of strings.".into(),
            ))
        }
    };

    let blogger_id = match map.get(&Value::String("blogger_id".into())) {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::Null) | None => None,
        Some(_) => {
            return Err(SpottyError::FrontMatter(
                "'blogger_id' must be a string.".into(),
            ))
        }
    };

    let blogger_url = string_field(&map, "blogger_url")?;
    let published_at = string_field(&map, "published_at")?;

    Ok(FrontMatter {
        title,
        labels,
        blogger_id,
        blogger_url,
        published_at,
    })
}

fn string_field(map: &serde_yaml::Mapping, key: &str) -> SpottyResult<Option<String>> {
    match map.get(&Value::String(key.into())) {
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(Value::Null) | None => Ok(None),
        Some(_) => Err(SpottyError::FrontMatter(format!(
            "'{key}' must be a string."
        ))),
    }
}

/// Atomically write `blogger_id`, `blogger_url`, `published_at` back into the
/// front matter of the parsed file. These three lines are appended at the end
/// of the front matter block, preserving everything else byte-for-byte.
pub fn write_back_blogger_metadata(
    parsed: &ParsedFile,
    blogger_id: &str,
    blogger_url: &str,
    published_at: &str,
) -> SpottyResult<()> {
    let nl = parsed.line_ending.as_str();

    // Make sure the existing front matter body ends with a newline before we
    // append. If it doesn't (very unusual but possible), add one.
    let mut appended = String::new();
    let needs_leading_nl = !parsed.front_matter_yaml().ends_with('\n');
    if needs_leading_nl {
        appended.push_str(nl);
    }
    appended.push_str(&format!("blogger_id: \"{}\"{}", escape_yaml_dq(blogger_id), nl));
    appended.push_str(&format!(
        "blogger_url: \"{}\"{}",
        escape_yaml_dq(blogger_url),
        nl
    ));
    appended.push_str(&format!(
        "published_at: \"{}\"{}",
        escape_yaml_dq(published_at),
        nl
    ));

    let mut new_contents = String::with_capacity(parsed.raw.len() + appended.len());
    new_contents.push_str(&parsed.raw[..parsed.fm_terminator_start]);
    new_contents.push_str(&appended);
    new_contents.push_str(&parsed.raw[parsed.fm_terminator_start..]);

    atomic_write(&parsed.path, new_contents.as_bytes())
}

fn escape_yaml_dq(s: &str) -> String {
    // Double-quoted YAML: escape backslash and double-quote.
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

/// Write bytes to `path` atomically: temp file in the same directory, fsync,
/// then rename. On Windows, `std::fs::rename` calls `MoveFileEx` with
/// `MOVEFILE_REPLACE_EXISTING`, which gives the cross-volume-safe atomic
/// rename we need within the same volume.
pub fn atomic_write(path: &Path, contents: &[u8]) -> SpottyResult<()> {
    let dir = path
        .parent()
        .ok_or_else(|| SpottyError::Generic(format!("path has no parent: {}", path.display())))?;
    let mut tmp = NamedTempFile::new_in(dir).map_err(|e| {
        SpottyError::Generic(format!(
            "could not create temp file in {}: {e}",
            dir.display()
        ))
    })?;
    tmp.write_all(contents).map_err(|e| {
        SpottyError::Generic(format!("could not write temp file: {e}"))
    })?;
    tmp.as_file_mut().sync_all().map_err(|e| {
        SpottyError::Generic(format!("could not fsync temp file: {e}"))
    })?;
    tmp.persist(path).map_err(|e| {
        SpottyError::Generic(format!(
            "could not rename temp file onto {}: {}",
            path.display(),
            e.error
        ))
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_minimal_front_matter() {
        let src = "---\ntitle: Hello\nlabels: [a, b]\n---\nbody\n";
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), src).unwrap();
        let parsed = read_and_parse(tmp.path()).unwrap();
        assert_eq!(parsed.front_matter.title, "Hello");
        assert_eq!(
            parsed.front_matter.labels,
            Some(vec!["a".to_string(), "b".to_string()])
        );
        assert_eq!(parsed.body(), "body\n");
    }

    #[test]
    fn missing_title_is_frontmatter_error() {
        let src = "---\nlabels: [a]\n---\nbody\n";
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), src).unwrap();
        let err = read_and_parse(tmp.path()).unwrap_err();
        assert_eq!(err.exit_code(), 41);
    }

    #[test]
    fn comma_string_labels_rejected() {
        let src = "---\ntitle: x\nlabels: rust, blogging\n---\nbody\n";
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), src).unwrap();
        let err = read_and_parse(tmp.path()).unwrap_err();
        assert_eq!(err.exit_code(), 41);
    }

    #[test]
    fn unterminated_front_matter_errors() {
        let src = "---\ntitle: x\nbody";
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), src).unwrap();
        let err = read_and_parse(tmp.path()).unwrap_err();
        assert_eq!(err.exit_code(), 41);
    }

    #[test]
    fn write_back_appends_known_fields_and_preserves_body() {
        let src = "---\ntitle: x\nlabels: [a]\nseries: hacks\n---\nbody content\n";
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), src).unwrap();
        let parsed = read_and_parse(tmp.path()).unwrap();
        write_back_blogger_metadata(&parsed, "123", "https://x.example/p.html", "2026-05-23T10:00:00Z")
            .unwrap();
        let after = std::fs::read_to_string(tmp.path()).unwrap();
        // Author-supplied fields preserved.
        assert!(after.contains("title: x"));
        assert!(after.contains("labels: [a]"));
        assert!(after.contains("series: hacks"));
        // New fields appended in spec order.
        let id_pos = after.find("blogger_id:").unwrap();
        let url_pos = after.find("blogger_url:").unwrap();
        let pub_pos = after.find("published_at:").unwrap();
        assert!(id_pos < url_pos && url_pos < pub_pos);
        // blogger_id quoted.
        assert!(after.contains("blogger_id: \"123\""));
        // Body untouched.
        assert!(after.ends_with("body content\n"));
    }

    #[test]
    fn blogger_id_as_int_parses_as_string() {
        let src = "---\ntitle: x\nblogger_id: 1234567890123456789\n---\nbody\n";
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), src).unwrap();
        let parsed = read_and_parse(tmp.path()).unwrap();
        assert_eq!(
            parsed.front_matter.blogger_id.as_deref(),
            Some("1234567890123456789")
        );
    }

    #[test]
    fn crlf_line_endings_preserved() {
        let src = "---\r\ntitle: x\r\n---\r\nbody\r\n";
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), src).unwrap();
        let parsed = read_and_parse(tmp.path()).unwrap();
        assert!(matches!(parsed.line_ending, LineEnding::Crlf));
        write_back_blogger_metadata(&parsed, "1", "u", "t").unwrap();
        let after = std::fs::read_to_string(tmp.path()).unwrap();
        assert!(after.contains("blogger_id: \"1\"\r\n"));
        assert!(after.ends_with("body\r\n"));
    }
}
