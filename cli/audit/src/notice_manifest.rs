use crate::locks;
use dx_error::DxError;

#[derive(Clone, Debug, Eq, PartialEq)]
/// The notice entry type.
pub struct NoticeEntry {
    /// The license.
    pub license: String,
    /// The package.
    pub package: String,
    /// The set.
    pub set: String,
    /// The text path.
    pub text_path: String,
    /// The text sha256.
    pub text_sha256: String,
    /// The version.
    pub version: String,
}

/// Parse notice manifest.
#[inline]
pub fn parse_notice_manifest(input: &str) -> Result<Vec<NoticeEntry>, DxError> {
    let text = locks::strip_bom(input);
    let mut entries = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('|').collect();
        let &[
            ref package,
            ref set,
            ref version,
            ref license,
            ref text_path,
            ref text_sha256,
        ] = fields.as_slice()
        else {
            return Err(DxError::failure(format!(
                "notice manifest line {}: want 6 '|' fields 'package|set|version|license|text|sha256' where text is a per-package relative path (for example 'cargo/serde/LICENSE'), got {}",
                index.saturating_add(1),
                fields.len()
            )));
        };
        let entry = NoticeEntry {
            package: package.trim().to_owned(),
            set: set.trim().to_owned(),
            version: version.trim().to_owned(),
            license: license.trim().to_owned(),
            text_path: text_path.trim().to_owned(),
            text_sha256: text_sha256.trim().to_owned(),
        };
        if entry.package.is_empty()
            || entry.set.is_empty()
            || entry.version.is_empty()
            || entry.license.is_empty()
        {
            return Err(DxError::failure(format!(
                "notice manifest line {}: package, set, version, and license must be non-empty",
                index.saturating_add(1)
            )));
        }
        if entry.text_path.is_empty() {
            if !entry.text_sha256.is_empty() {
                return Err(DxError::failure(format!(
                    "notice manifest line {}: sha256 must be empty when no text file is named",
                    index.saturating_add(1)
                )));
            }
        } else if let Err(problem) = notice_text_path_error(&entry.text_path) {
            return Err(DxError::failure(format!(
                "notice manifest line {}: text '{}' {problem}",
                index.saturating_add(1),
                entry.text_path
            )));
        } else if !dx_digest::is_lower_hex(&entry.text_sha256, 32) {
            return Err(DxError::failure(format!(
                "notice manifest line {}: sha256 for text '{}' must be 64 lowercase hex characters",
                index.saturating_add(1),
                entry.text_path
            )));
        }
        entries.push(entry);
    }
    entries.sort_by(|left, right| {
        (&left.package, &left.set, &left.version, &left.license).cmp(&(
            &right.package,
            &right.set,
            &right.version,
            &right.license,
        ))
    });
    for pair in entries.windows(2) {
        let [first, second] = pair else {
            continue;
        };
        if (&first.package, &first.set, &first.version, &first.license)
            == (
                &second.package,
                &second.set,
                &second.version,
                &second.license,
            )
        {
            return Err(DxError::failure(format!(
                "notice manifest: duplicate entry {}@{} ({}) [{}]",
                first.package, first.version, first.license, first.set
            )));
        }
    }
    Ok(entries)
}

/// Notice text path error.
#[inline]
pub fn notice_text_path_error(text_path: &str) -> Result<(), DxError> {
    if text_path.contains('\\') {
        return Err(DxError::failure("must use '/' separators, not '\\'"));
    }
    if text_path.starts_with('/') {
        return Err(DxError::failure("must be a relative path (no leading '/')"));
    }
    if text_path.contains(['\0', ':']) {
        return Err(DxError::failure("must not contain ':' or NUL"));
    }
    for component in text_path.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(DxError::failure(
                "must not contain empty, '.', or '..' path components",
            ));
        }
    }
    Ok(())
}

#[must_use]
/// Notice text sha256.
#[inline]
pub fn notice_text_sha256(words: &str) -> String {
    let mut body = words.trim_end_matches('\n').to_owned();
    body.push('\n');
    dx_digest::sha256_hex(body.as_bytes())
}

/// Render notice manifest.
#[inline]
pub fn render_notice_manifest(header: &str, entries: &[NoticeEntry]) -> Result<String, DxError> {
    if let Some(bad) = field_separator(header) {
        return Err(DxError::failure(format!(
            "notice manifest: header {header:?} must not contain {bad}"
        )));
    }
    let mut sorted: Vec<&NoticeEntry> = entries.iter().collect();
    sorted.sort_by(|left, right| {
        (&left.package, &left.set, &left.version, &left.license).cmp(&(
            &right.package,
            &right.set,
            &right.version,
            &right.license,
        ))
    });
    let mut out = String::new();
    if !header.is_empty() {
        out.push_str("# ");
        out.push_str(header);
        out.push('\n');
    }
    for entry in sorted {
        let fields = [
            ("package", &entry.package),
            ("set", &entry.set),
            ("version", &entry.version),
            ("license", &entry.license),
            ("text", &entry.text_path),
            ("sha256", &entry.text_sha256),
        ];
        for (name, value) in fields {
            if let Some(bad) = field_separator(value) {
                return Err(DxError::failure(format!(
                    "notice manifest: {name} {value:?} of {}@{} must not contain {bad}",
                    entry.package, entry.version
                )));
            }
        }
        out.push_str(&fields.map(|(_, value)| value.as_str()).join("|"));
        out.push('\n');
    }
    Ok(out)
}

fn field_separator(value: &str) -> Option<&'static str> {
    if value.contains('|') {
        Some("'|'")
    } else if value.contains('\n') {
        Some("'\\n'")
    } else if value.contains('\r') {
        Some("'\\r'")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(package: &str, words: &str) -> NoticeEntry {
        NoticeEntry {
            package: package.to_owned(),
            set: "cargo".to_owned(),
            version: "1.0.0".to_owned(),
            license: "MIT".to_owned(),
            text_path: format!("cargo/{package}/LICENSE"),
            text_sha256: notice_text_sha256(words),
        }
    }

    #[test]
    fn render_parse_round_trip_is_order_independent() {
        let first = entry("aaa", "A\n");
        let second = entry("bbb", "B\n");
        let one = render_notice_manifest("gen", &[first.clone(), second.clone()]).expect("renders");
        let two = render_notice_manifest("gen", &[second.clone(), first.clone()]).expect("renders");
        assert_eq!(one, two);
        assert!(one.starts_with("# gen\n"));
        assert_eq!(parse_notice_manifest(&one), Ok(vec![first, second]));
    }

    #[test]
    fn render_refuses_separators_in_fields_and_header() {
        for bad in ["a|b", "a\nb", "a\rb"] {
            let mut fields: Vec<NoticeEntry> = Vec::new();
            for index in 0_u8..6_u8 {
                let mut field = entry("aaa", "A\n");
                match index {
                    0_u8 => field.package = bad.to_owned(),
                    1_u8 => field.set = bad.to_owned(),
                    2_u8 => field.version = bad.to_owned(),
                    3_u8 => field.license = bad.to_owned(),
                    4_u8 => field.text_path = bad.to_owned(),
                    _ => field.text_sha256 = bad.to_owned(),
                }
                fields.push(field);
            }
            for entry in fields {
                let err = render_notice_manifest("gen", &[entry]).expect_err("separator in field");
                assert!(err.message().contains("must not contain"), "{err}");
            }
            let err = render_notice_manifest(bad, &[]).expect_err("separator in header");
            assert!(
                err.message().starts_with("notice manifest: header"),
                "{err}"
            );
        }
    }

    #[test]
    fn manifest_ignores_a_leading_byte_order_mark() {
        let sha = "a".repeat(64);
        let line = format!("pkg|set|1.0|MIT|cargo/pkg/LICENSE|{sha}\n");
        let plain = parse_notice_manifest(&line).expect("plain");
        let with_bom = parse_notice_manifest(&format!("\u{feff}{line}")).expect("bom");
        assert_eq!(plain, with_bom);
        parse_notice_manifest(&format!("\u{feff}# header\n{line}")).expect("bom comment");
    }

    #[test]
    fn text_path_rejects_drive_letters_and_nul() {
        for path in ["C:/x/LICENSE", "C:x/LICENSE", "a/b:stream", "a/\0b"] {
            drop(notice_text_path_error(path).expect_err(&format!("{path:?}")));
        }
        drop(notice_text_path_error("cargo/serde/LICENSE").unwrap());
    }
}
