use crate::label::Label;

#[derive(Clone, Copy, Eq, PartialEq)]
enum PatternKind {
    Package,
    Recursive,
    Target,
}

struct ParsedPattern<'a> {
    kind: PatternKind,
    name: &'a str,
    package: &'a str,
    repo: &'a str,
}

#[must_use]
#[inline]
pub fn names_every_package(scope: &str) -> bool {
    matches!(scope.strip_prefix("./").unwrap_or(scope), "..." | "//...")
}

fn is_clean_package(package: &str) -> bool {
    package.is_empty()
        || package
            .split('/')
            .all(|part| !matches!(part, "" | "." | ".."))
}

fn parse_pattern(text: &str) -> Option<ParsedPattern<'_>> {
    if text.chars().any(|ch| ch.is_control() || ch == '\\') {
        return None;
    }
    let label = Label::parse(text)?;
    if label.relative {
        return None;
    }
    let repo = label.repo_name().unwrap_or_default();
    let (package, name) = (label.package, label.name);
    let all = matches!(name, "all" | "*" | "all-targets");
    if package == "..." || package.ends_with("/...") {
        if name != "..." && !all {
            return None;
        }
        let dir = package
            .strip_suffix("...")
            .unwrap_or(package)
            .trim_end_matches('/');
        if !is_clean_package(dir) {
            return None;
        }
        return Some(ParsedPattern {
            kind: PatternKind::Recursive,
            name: "",
            package: dir,
            repo,
        });
    }
    if package.contains("...") || !is_clean_package(package) {
        return None;
    }
    let kind = if all {
        PatternKind::Package
    } else {
        PatternKind::Target
    };
    Some(ParsedPattern {
        kind,
        name,
        package,
        repo,
    })
}

#[must_use]
#[inline]
pub fn pattern_covers(entry_text: &str, root_text: &str) -> bool {
    let (Some(entry), Some(root)) = (parse_pattern(entry_text), parse_pattern(root_text)) else {
        return false;
    };
    if entry.repo != root.repo {
        return false;
    }
    match entry.kind {
        PatternKind::Recursive => {
            entry.package.is_empty()
                || root.package == entry.package
                || root
                    .package
                    .strip_prefix(entry.package)
                    .is_some_and(|tail| tail.starts_with('/'))
        }
        PatternKind::Package => {
            root.kind != PatternKind::Recursive && root.package == entry.package
        }
        PatternKind::Target => {
            root.kind == PatternKind::Target
                && root.package == entry.package
                && root.name == entry.name
        }
    }
}

#[must_use]
#[inline]
pub fn recursive_dir(text: &str) -> Option<&str> {
    let pattern = parse_pattern(text)?;
    (pattern.kind == PatternKind::Recursive
        && pattern.repo.is_empty()
        && !pattern.package.is_empty())
    .then_some(pattern.package)
}

#[must_use]
#[inline]
pub fn is_valid_pattern(text: &str) -> bool {
    parse_pattern(text).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_patterns_cover_scopes() {
        let covers = pattern_covers;
        for root in [
            "//...",
            "//cli/...",
            "//cli/cli:dx_cli",
            "//:root",
            "@//cli:x",
            "@@//cli/...",
        ] {
            assert!(covers("//...", root), "{root}");
        }
        assert!(!covers("//...", "@other//a:b"));
        for root in ["//cli:x", "//cli/...", "//cli/cli/...", "//cli/cli:dx"] {
            assert!(covers("//cli/...", root), "{root}");
        }
        for root in ["//client:x", "//...", "//other/..."] {
            assert!(!covers("//cli/...", root), "{root}");
        }
        assert!(covers("//cli:all", "//cli:x"));
        assert!(!covers("//cli:all", "//cli/..."));
        assert!(covers("//cli:dx", "//cli:dx"));
        assert!(!covers("//cli:dx", "//cli:other"));
        assert!(covers("@repo//...", "@repo//a:b"));
        assert!(!covers("@repo//...", "//a:b"));
        assert!(!covers("//...", "cargo"));
        assert!(covers("@@repo+//...", "@@repo+//a:b"));
        assert!(covers("@@repo+//a:all", "@@repo+//a:b"));
        assert!(covers("@repo", "@repo//:repo"));
        assert!(covers("//a", "//a:a"));
        assert!(!covers("//...", "@@repo+//a:b"));
        assert!(!covers("//a:all", ":b"));
        assert!(covers("//...", "//a b:x y"));
        assert!(covers("//a b/...", "//a b/c:x"));
    }

    #[test]
    fn bad_patterns_are_rejected() {
        for bad in [
            "cli",
            "//cli/",
            "//a/.../b",
            "//a:",
            "",
            ":a",
            "@",
            "@r:a",
            "//a/...:x",
            "//../...",
            "//a/../b/...",
            "//a/./b:c",
            "//a//b",
            "//a//b/...",
            "//a\\b:c",
            "//a:b\r",
            "//a:b\n",
            "//a:\u{0}",
        ] {
            assert!(!is_valid_pattern(bad), "{bad:?}");
            assert_eq!(recursive_dir(bad), None, "{bad:?}");
        }
        for good in [
            "//...",
            "//a:b",
            "//a",
            "@r//a/...",
            "//a:all",
            "@r",
            "@r//a",
            "@@r+//a:b",
            "@@r+//...",
            "//a b:c d",
        ] {
            assert!(is_valid_pattern(good), "{good}");
        }
    }

    #[test]
    fn recursive_dir_reads_every_recursive_spelling() {
        for pattern in [
            "//vendor/...",
            "//vendor/...:all",
            "//vendor/...:*",
            "//vendor/...:all-targets",
        ] {
            assert_eq!(recursive_dir(pattern), Some("vendor"), "{pattern}");
        }
        assert_eq!(recursive_dir("//a/b/..."), Some("a/b"));
        for pattern in [
            "//...",
            "//...:all",
            "//pkg:all",
            "//pkg",
            "@ext//vendor/...",
            "//vendor/...:x",
        ] {
            assert_eq!(recursive_dir(pattern), None, "{pattern}");
        }
    }
}
