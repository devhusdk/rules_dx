use chrono::{Datelike as _, NaiveDate};
use dx_path::label::Label;

/// The only `schema_version` dx accepts.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// The schema minor version this dx build reads.
pub const SCHEMA_MINOR: u32 = 9;

/// A dx.toml value that breaks a convention.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ConventionProblem {
    /// A label pattern is malformed.
    #[error("invalid label pattern {value:?}")]
    BadPattern {
        /// Value that was given.
        value: String,
    },
    /// The schema version is not a whole number.
    #[error("schema_version must be a whole number, found {found}")]
    BadSchemaVersion {
        /// Value that was found.
        found: String,
    },
    /// A required field is empty.
    #[error("{field} must not be empty")]
    EmptyField {
        /// Name of the field.
        field: &'static str,
    },
    /// The entry has expired.
    #[error("expired {expires} (today is {today}); renewal needs review")]
    Expired {
        /// Expiry date.
        expires: String,
        /// Current date.
        today: String,
    },
    /// A date is not in YYYY-MM-DD form.
    #[error("invalid date {value:?}; want YYYY-MM-DD")]
    InvalidDate {
        /// Value that was given.
        value: String,
    },
    /// The schema version is missing.
    #[error("schema_version is missing; add `schema_version = {CURRENT_SCHEMA_VERSION}`")]
    MissingSchemaVersion,
    #[error(
        "schema_version {found} is not accepted; the only accepted value is {CURRENT_SCHEMA_VERSION}"
    )]
    /// The schema version is not the accepted one.
    UnsupportedSchemaVersion {
        /// Value that was found.
        found: i64,
    },
}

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

/// Checks that a `schema_version` value is present and is the accepted version.
pub fn check_schema_version(value: Option<&toml::Value>) -> Result<(), ConventionProblem> {
    let Some(raw) = value else {
        return Err(ConventionProblem::MissingSchemaVersion);
    };
    let Some(found) = raw.as_integer() else {
        return Err(ConventionProblem::BadSchemaVersion {
            found: raw.to_string(),
        });
    };
    if found != i64::from(CURRENT_SCHEMA_VERSION) {
        return Err(ConventionProblem::UnsupportedSchemaVersion { found });
    }
    Ok(())
}

/// Parses a `YYYY-MM-DD` date with a year of at least 1.
pub fn parse_date(value: &str) -> Result<NaiveDate, ConventionProblem> {
    let bytes = value.as_bytes();
    let shaped = bytes.len() == 10
        && bytes.get(4) == Some(&b'-')
        && bytes.get(7) == Some(&b'-')
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit());
    match NaiveDate::parse_from_str(value, "%Y-%m-%d") {
        Ok(date) if shaped && date.year() >= 1 => Ok(date),
        _ => Err(ConventionProblem::InvalidDate {
            value: value.to_owned(),
        }),
    }
}

/// Fails when `expires` is not after `today`.
pub fn check_expiry(expires: &str, today: &str) -> Result<(), ConventionProblem> {
    let expires_date = parse_date(expires)?;
    let today_date = parse_date(today)?;
    if expires_date <= today_date {
        return Err(ConventionProblem::Expired {
            expires: expires.to_owned(),
            today: today.to_owned(),
        });
    }
    Ok(())
}

/// Fails when an exception has no reason or has expired.
pub fn check_exception(reason: &str, expires: &str, today: &str) -> Result<(), ConventionProblem> {
    if reason.trim().is_empty() {
        return Err(ConventionProblem::EmptyField { field: "reason" });
    }
    check_expiry(expires, today)
}

fn is_clean_package(package: &str) -> bool {
    package.is_empty()
        || package
            .split('/')
            .all(|part| !matches!(part, "" | "." | ".."))
}

fn parse_pattern(text: &str) -> Option<ParsedPattern<'_>> {
    if text
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '\\')
    {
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

/// Whether the pattern `entry_text` covers every target that `root_text` names.
#[must_use]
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

/// The directory a recursive main-repo pattern such as `//pkg/...` names.
#[must_use]
pub fn recursive_dir(text: &str) -> Option<&str> {
    let pattern = parse_pattern(text)?;
    (pattern.kind == PatternKind::Recursive
        && pattern.repo.is_empty()
        && !pattern.package.is_empty())
    .then_some(pattern.package)
}

/// Whether `text` is a label pattern dx accepts.
#[must_use]
pub fn is_valid_pattern(text: &str) -> bool {
    parse_pattern(text).is_some()
}
