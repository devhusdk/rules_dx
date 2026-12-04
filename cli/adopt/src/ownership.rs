const OVERRIDE_MARKER: &str = "dx: override of base ";

/// Ownership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ownership {
    /// Block.
    Block,
    /// Extends.
    Extends,
    /// Keys.
    Keys,
    /// Lines.
    Lines,
    /// Once.
    Once,
    /// Pin.
    Pin,
    /// Whole.
    Whole,
}

impl Ownership {
    /// Every ownership.
    pub const ALL: [Self; 7] = [
        Self::Whole,
        Self::Extends,
        Self::Keys,
        Self::Block,
        Self::Lines,
        Self::Pin,
        Self::Once,
    ];

    /// Header.
    #[must_use]
    #[inline]
    pub fn header(self, path: &str, edit_instead: Option<&str>) -> Option<String> {
        let prefix = comment_prefix(path)?;
        let text = match self {
            Self::Whole => match edit_instead {
                Some(file) => format!("dx: generated, do not edit; edit {file} instead"),
                None => "dx: generated, do not edit".to_owned(),
            },
            Self::Extends => match edit_instead {
                Some(base) => format!("dx: yours; dx owns only the base it extends, {base}"),
                None => "dx: yours; dx owns only the base it extends".to_owned(),
            },
            Self::Keys => "dx: yours; dx sets only its own keys".to_owned(),
            Self::Block => "dx: yours; dx rewrites only its marked block".to_owned(),
            Self::Lines => "dx: yours; dx adds its missing lines".to_owned(),
            Self::Pin => "dx: yours, except the rules_dx pin".to_owned(),
            Self::Once => "dx: written once, yours to edit".to_owned(),
        };
        Some(format!("{prefix}{text}"))
    }

    /// Label.
    #[must_use]
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Whole => "whole",
            Self::Extends => "extends",
            Self::Keys => "keys",
            Self::Block => "block",
            Self::Lines => "lines",
            Self::Pin => "pin",
            Self::Once => "once",
        }
    }
}

/// Override base.
#[must_use]
#[inline]
pub fn override_base(text: &str) -> Option<&str> {
    let (head, _) = split_override_header(text);
    let (_, rest) = head.lines().next_back()?.split_once(OVERRIDE_MARKER)?;
    rest.split_whitespace().next()
}

/// Split override header.
#[must_use]
#[inline]
pub fn split_override_header(text: &str) -> (&str, &str) {
    let mut cut = 0_usize;
    for line in text.split_inclusive('\n') {
        let start = line.trim_start_matches('\u{feff}').trim_start();
        let comment = start.is_empty()
            || ["#", "//", "REM", ";", "--"]
                .iter()
                .any(|prefix| start.starts_with(prefix));
        if !comment {
            break;
        }
        cut = cut.saturating_add(line.len());
        if line.contains(OVERRIDE_MARKER) {
            return text.split_at(cut);
        }
    }
    ("", text)
}

fn comment_prefix(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    match extension {
        Some("json" | "md") => None,
        Some("cmd" | "bat") => Some("REM "),
        Some("yml" | "yaml" | "toml" | "bazel" | "bzl" | "bazelrc" | "sh" | "py") => Some("# "),
        _ => match name {
            ".envrc" | ".gitignore" | ".bazelignore" | ".gitattributes" | ".editorconfig" => {
                Some("# ")
            }
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::Ownership;

    #[test]
    fn labels_are_distinct_lowercase_words() {
        let labels: Vec<&str> = Ownership::ALL.iter().map(|own| own.label()).collect();
        assert_eq!(
            labels,
            ["whole", "extends", "keys", "block", "lines", "pin", "once"]
        );
    }

    #[test]
    fn header_uses_the_comment_syntax_of_the_file() {
        assert_eq!(
            Ownership::Whole.header("tools/x.bazelrc", None).as_deref(),
            Some("# dx: generated, do not edit")
        );
        assert_eq!(
            Ownership::Whole
                .header("tools/dx.cmd", Some("MODULE.bazel"))
                .as_deref(),
            Some("REM dx: generated, do not edit; edit MODULE.bazel instead")
        );
        assert_eq!(
            Ownership::Extends
                .header("ruff.toml", Some(".dx/ruff.toml"))
                .as_deref(),
            Some("# dx: yours; dx owns only the base it extends, .dx/ruff.toml")
        );
        assert_eq!(
            Ownership::Pin
                .header(".github/workflows/ci.yml", None)
                .as_deref(),
            Some("# dx: yours, except the rules_dx pin")
        );
        assert_eq!(
            Ownership::Lines.header(".gitignore", None).as_deref(),
            Some("# dx: yours; dx adds its missing lines")
        );
        assert_eq!(
            Ownership::Once.header(".envrc", None).as_deref(),
            Some("# dx: written once, yours to edit")
        );
    }

    #[test]
    fn override_header_gives_the_base_sha() {
        assert_eq!(
            super::override_base("# dx: override of base abc123\nkey = 1\n"),
            Some("abc123")
        );
        assert_eq!(
            super::override_base("// dx: override of base f00 extra\n{}\n"),
            Some("f00")
        );
        assert_eq!(
            super::override_base("key = 1\n# dx: override of base abc\n"),
            None
        );
        assert_eq!(super::override_base("# yours\n"), None);
        assert_eq!(
            super::override_base("\u{feff}# dx: override of base abc\r\nkey = 1\r\n"),
            Some("abc")
        );
    }

    #[test]
    fn split_override_header_cuts_after_the_marker_line() {
        assert_eq!(
            super::split_override_header("# yours\n# dx: override of base abc\nkey = 1\n"),
            ("# yours\n# dx: override of base abc\n", "key = 1\n")
        );
        assert_eq!(
            super::split_override_header("key = 1\n# dx: override of base abc\n"),
            ("", "key = 1\n# dx: override of base abc\n")
        );
        assert_eq!(
            super::split_override_header("\u{feff}# dx: override of base abc\r\nkey = 1\r\n"),
            ("\u{feff}# dx: override of base abc\r\n", "key = 1\r\n")
        );
    }

    #[test]
    fn header_is_none_where_a_comment_does_not_fit() {
        for path in [
            ".vscode/settings.json",
            "AGENTS.md",
            ".bazelversion",
            ".dx/pins",
        ] {
            assert_eq!(Ownership::Once.header(path, None), None, "{path}");
        }
    }
}
