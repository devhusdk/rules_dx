#[must_use]
#[inline]
pub fn is_reserved_device(name: &str) -> bool {
    let stem = name
        .split(['.', ':'])
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ')
        .to_ascii_lowercase();
    let port = stem
        .strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"));
    matches!(
        stem.as_str(),
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
    ) || port.is_some_and(|number| {
        let mut digits = number.chars();
        matches!(
            (digits.next(), digits.next()),
            (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None)
        )
    })
}

#[must_use]
#[inline]
pub fn member_name_error(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("archive member name must not be empty".to_owned());
    }
    if name.contains('\0') {
        return Some(format!("archive member name {name:?} contains NUL"));
    }
    if name.starts_with('/') {
        return Some(format!("archive member name {name:?} must be relative"));
    }
    if name.contains('\\') {
        return Some(format!(
            "archive member name {name:?} must use '/' separators"
        ));
    }
    if name.contains(':') {
        return Some(format!("archive member name {name:?} must not contain ':'"));
    }
    for segment in name.split('/') {
        if segment.is_empty() {
            return Some(format!(
                "archive member name {name:?} must not contain empty segments"
            ));
        }
        if segment == "." || segment == ".." {
            return Some(format!(
                "archive member name {name:?} must not contain '.' or '..'"
            ));
        }
        if segment.ends_with(['.', ' ']) {
            return Some(format!(
                "archive member name {name:?} must not end a segment with '.' or ' '"
            ));
        }
        if is_reserved_device(segment) {
            return Some(format!(
                "archive member name {name:?} uses a Windows device name"
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reserved_stem_is_rejected_whatever_the_suffix() {
        for name in [
            "nul",
            "NUL.txt",
            "com1.log",
            "COM0",
            "CONIN$",
            "conout$.txt",
        ] {
            assert!(is_reserved_device(name), "{name:?}");
        }
        for name in ["console", "pydoclint", "com", "com10", "comx", "lpt"] {
            assert!(!is_reserved_device(name), "{name:?}");
        }
    }

    #[test]
    fn a_reserved_stem_with_trailing_spaces_or_dots_is_rejected() {
        for name in ["nul ", "NUL  .txt", "com1 ", "aux. ", "con.", "lpt9 .log"] {
            assert!(is_reserved_device(name), "{name:?}");
        }
        assert!(!is_reserved_device(" nul"));
        assert!(!is_reserved_device(""));
    }

    #[test]
    fn a_superscript_port_or_a_stream_suffix_is_still_a_device() {
        for name in [
            "COM\u{b9}",
            "com\u{b2}.txt",
            "LPT\u{b3}",
            "lpt\u{b9}.log",
            "nul:",
            "CON:stream",
            "aux :x",
        ] {
            assert!(is_reserved_device(name), "{name:?}");
        }
        assert!(!is_reserved_device("com\u{2074}"));
        assert!(!is_reserved_device("console:x"));
    }

    #[test]
    fn a_member_name_may_not_use_a_device_name_in_any_segment() {
        for name in [
            "bin/CON.exe",
            "NUL",
            "aux.txt/file",
            "COM1",
            "lpt9.log",
            "CONOUT$",
            "bin/COM\u{b9}.txt",
            "LPT\u{b3}",
        ] {
            assert_eq!(
                member_name_error(name),
                Some(format!(
                    "archive member name {name:?} uses a Windows device name"
                ))
            );
        }
        for name in ["console.exe", "bin/tool", "com10", "tool.v2"] {
            assert_eq!(member_name_error(name), None, "{name} must be accepted");
        }
    }

    #[test]
    fn a_member_name_stays_relative_and_portable() {
        for (name, reason) in [
            ("a\0b", "contains NUL"),
            ("/a", "must be relative"),
            ("a\\b", "must use '/' separators"),
            ("a:b", "must not contain ':'"),
            ("a//b", "must not contain empty segments"),
            ("a/../b", "must not contain '.' or '..'"),
            ("./a", "must not contain '.' or '..'"),
            ("tool.", "must not end a segment with '.' or ' '"),
            ("tool ", "must not end a segment with '.' or ' '"),
            ("a/b.", "must not end a segment with '.' or ' '"),
        ] {
            assert_eq!(
                member_name_error(name),
                Some(format!("archive member name {name:?} {reason}"))
            );
        }
        assert_eq!(
            member_name_error("").as_deref(),
            Some("archive member name must not be empty")
        );
    }
}
