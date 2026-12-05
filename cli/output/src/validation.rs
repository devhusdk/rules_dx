use crate::lifecycle::SCHEMA_MAJOR;
use std::io::Error;
use std::io::ErrorKind;
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
/// The output error.
pub enum OutputError {
    #[error("unknown output mode {value:?}")]
    /// The unknown output mode case.
    UnknownOutputMode { value: String },
    #[error("conflicting stdout report with {mode} mode: reports must target files")]
    /// The conflicting stdout report case.
    ConflictingStdoutReport { mode: &'static str },
    #[error("second stdout report: at most one report may target stdout")]
    /// The second stdout report case.
    SecondStdoutReport,
    #[error("empty {field}: want a non-empty value")]
    /// The empty field case.
    EmptyField { field: &'static str },
    #[error("invalid command mode {value:?}: want default or check")]
    /// The bad command mode case.
    BadCommandMode { value: String },
    #[error("invalid severity {value:?}")]
    /// The bad severity case.
    BadSeverity { value: String },
    #[error("invalid capability source {value:?}: want cli-grammar|workspace-record|unobserved")]
    /// The bad source case.
    BadSource { value: String },
    #[error("invalid capability availability {value:?}: want available|unavailable|unknown")]
    /// The bad availability case.
    BadAvailability { value: String },
    #[error("invalid {field} {value:?}")]
    /// The bad value case.
    BadValue { field: &'static str, value: String },
    #[error("invalid threshold {value:?}")]
    /// The bad threshold case.
    BadThreshold { value: String },
    #[error("invalid color {value:?}: want auto|always|never")]
    /// The bad color case.
    BadColor { value: String },
    #[error("invalid path {path:?}: {reason}")]
    /// The bad path case.
    BadPath { path: String, reason: &'static str },
    #[error("invalid digest for {field} {value:?}")]
    /// The bad digest case.
    BadDigest { field: &'static str, value: String },
    #[error("invalid edit at index {index}: {reason}")]
    /// The bad edit case.
    BadEdit { index: usize, reason: &'static str },
    #[error("range without path: ranges require a file path")]
    /// The range without path case.
    RangeWithoutPath,
    #[error("inverted range: start must not exceed end")]
    /// The inverted range case.
    InvertedRange,
    #[error("unexpected resolution: check-mode diagnostics carry no resolution")]
    /// The unexpected resolution case.
    UnexpectedResolution,
    #[error("missing failure reason for {path:?}")]
    /// The missing reason case.
    MissingReason { path: String },
    #[error("unexpected failure reason for {path:?}: only refused changes carry a reason")]
    /// The unexpected reason case.
    UnexpectedReason { path: String },
    #[error("not an event: value is not an NDJSON event object")]
    /// The not an event case.
    NotAnEvent,
    #[error("unregistered event {event:?}")]
    /// The unregistered event case.
    UnregisteredEvent { event: String },
    #[error("unsupported schema {major}.{minor}: want major {want}", want = SCHEMA_MAJOR)]
    /// The unsupported schema case.
    UnsupportedSchema { major: u64, minor: u64 },
    #[error("I/O error: {message}")]
    /// The io case.
    Io {
        /// The kind.
        kind: ErrorKind,
        /// The message.
        message: String,
    },
    #[error("invalid correlation {value:?}: want 1-128 chars of [A-Za-z0-9/_:.-]")]
    /// The bad correlation case.
    BadCorrelation { value: String },
}

impl OutputError {
    #[must_use]
    /// Implements is broken pipe.
    #[inline]
    pub fn is_broken_pipe(&self) -> bool {
        match self {
            Self::Io { kind, message: _ } => *kind == ErrorKind::BrokenPipe,
            Self::UnknownOutputMode { value: _ }
            | Self::ConflictingStdoutReport { mode: _ }
            | Self::SecondStdoutReport
            | Self::EmptyField { field: _ }
            | Self::BadCommandMode { value: _ }
            | Self::BadSeverity { value: _ }
            | Self::BadSource { value: _ }
            | Self::BadAvailability { value: _ }
            | Self::BadValue { field: _, value: _ }
            | Self::BadThreshold { value: _ }
            | Self::BadColor { value: _ }
            | Self::BadPath { path: _, reason: _ }
            | Self::BadDigest { field: _, value: _ }
            | Self::BadEdit {
                index: _,
                reason: _,
            }
            | Self::RangeWithoutPath
            | Self::InvertedRange
            | Self::UnexpectedResolution
            | Self::MissingReason { path: _ }
            | Self::UnexpectedReason { path: _ }
            | Self::NotAnEvent
            | Self::UnregisteredEvent { event: _ }
            | Self::UnsupportedSchema { major: _, minor: _ }
            | Self::BadCorrelation { value: _ } => false,
        }
    }
}

impl From<Error> for OutputError {
    #[inline]
    fn from(error: Error) -> Self {
        Self::Io {
            kind: error.kind(),
            message: error.to_string(),
        }
    }
}

/// Implements check path.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn check_path(path: &str) -> Result<(), OutputError> {
    match dx_path::reject_reason(path) {
        None => Ok(()),
        Some(reason) => Err(OutputError::BadPath {
            path: path.to_owned(),
            reason,
        }),
    }
}

/// Implements parse digest.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse_digest(field: &'static str, text: &str) -> Result<[u8; 32], OutputError> {
    dx_digest::parse_hex(text)
        .ok()
        .ok_or_else(|| OutputError::BadDigest {
            field,
            value: text.to_owned(),
        })
}

/// Implements check correlation.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn check_correlation(value: &str) -> Result<(), OutputError> {
    if value.is_empty() || value.len() > 128 {
        return Err(OutputError::BadCorrelation {
            value: value.to_owned(),
        });
    }
    let ok = value.bytes().all(|b| {
        b.is_ascii_alphanumeric() || b == b'/' || b == b'_' || b == b':' || b == b'.' || b == b'-'
    });
    if !ok {
        return Err(OutputError::BadCorrelation {
            value: value.to_owned(),
        });
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// The edit.
pub struct Edit {
    /// The start.
    pub start: u64,
    /// The end.
    pub end: u64,
    /// The replacement.
    pub replacement: String,
}

/// Implements check edits.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn check_edits(edits: &[Edit]) -> Result<(), OutputError> {
    if edits.is_empty() {
        return Err(OutputError::BadEdit {
            index: 0,
            reason: "edit set must be non-empty",
        });
    }
    for (index, edit) in edits.iter().enumerate() {
        if edit.start > edit.end {
            return Err(OutputError::BadEdit {
                index,
                reason: "start must not exceed end",
            });
        }
        if let Some(prev) = index.checked_sub(1).and_then(|prev| edits.get(prev)) {
            if edit.start <= prev.start {
                return Err(OutputError::BadEdit {
                    index,
                    reason: "edits must be in strictly increasing start order",
                });
            }
            if prev.end > edit.start {
                return Err(OutputError::BadEdit {
                    index,
                    reason: "an insertion cannot sit inside a replaced range",
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn paths_mirror_result_protocol_rules() {
        check_path("src/app.py").expect("valid");
        assert!(check_path("").is_err());
        assert!(check_path("/abs").is_err());
        assert!(check_path("C:/Windows/System32/x").is_err());
        assert!(check_path("a\\b").is_err());
        assert!(check_path("a//b").is_err());
        assert!(check_path("./a").is_err());
        assert!(check_path("a/../b").is_err());
    }

    #[test]
    fn path_messages_are_pinned_to_dx_path_ladder() {
        for (path, reason) in [
            ("", "path must be non-empty"),
            ("/abs", "path must be workspace-relative, not absolute"),
            (
                "C:/Windows/System32/x",
                "path must be workspace-relative, not absolute",
            ),
            ("a\\b", "path must use forward slashes"),
            ("a//b", "path must have no empty component"),
            ("trailing/", "path must have no empty component"),
            ("./a", "path must have no '.' component"),
            (".", "path must have no '.' component"),
            ("a/../b", "path must have no '..' component"),
            ("..", "path must have no '..' component"),
        ] {
            assert_eq!(
                check_path(path),
                Err(OutputError::BadPath {
                    path: path.to_owned(),
                    reason,
                }),
                "path: {path:?}"
            );
        }
        assert_eq!(
            check_path("/a//b"),
            Err(OutputError::BadPath {
                path: "/a//b".to_owned(),
                reason: "path must be workspace-relative, not absolute",
            })
        );
        assert_eq!(
            check_path("a/./../b"),
            Err(OutputError::BadPath {
                path: "a/./../b".to_owned(),
                reason: "path must have no '.' component",
            })
        );
    }

    #[test]
    fn digests_require_lowercase_hex() {
        assert_eq!(parse_digest("d", DIGEST).expect("valid").len(), 32);
        let _error1 = parse_digest("d", &DIGEST.to_uppercase()).expect_err("expected an error");
        let _error2 = parse_digest("d", "0123").expect_err("expected an error");
        let _error3 = parse_digest("d", &format!("{DIGEST}00")).expect_err("expected an error");
        let _error4 = parse_digest("d", &"zz".repeat(32)).expect_err("expected an error");
    }

    #[test]
    fn edit_shapes_validated() {
        let edits = vec![
            Edit {
                start: 0,
                end: 5,
                replacement: String::new(),
            },
            Edit {
                start: 5,
                end: 5,
                replacement: "x".to_owned(),
            },
        ];
        check_edits(&edits).expect("adjacent ok");
        assert!(check_edits(&[]).is_err());
        assert!(
            check_edits(&[Edit {
                start: 9,
                end: 3,
                replacement: String::new(),
            }])
            .is_err()
        );
        assert!(
            check_edits(&[
                Edit {
                    start: 4,
                    end: 4,
                    replacement: "a".to_owned(),
                },
                Edit {
                    start: 4,
                    end: 4,
                    replacement: "b".to_owned(),
                },
            ])
            .is_err()
        );
        assert!(
            check_edits(&[
                Edit {
                    start: 2,
                    end: 8,
                    replacement: "a".to_owned(),
                },
                Edit {
                    start: 5,
                    end: 5,
                    replacement: "b".to_owned(),
                },
            ])
            .is_err()
        );
    }

    #[test]
    fn display_is_human_readable() {
        assert_eq!(
            OutputError::SecondStdoutReport.to_string(),
            "second stdout report: at most one report may target stdout"
        );
    }

    #[test]
    fn correlation_shape_validated() {
        check_correlation("update:cargo").expect("namespaced");
        check_correlation("run//app:bin").expect("target scope");
        check_correlation("check/format").expect("umbrella phase");
        assert!(check_correlation("").is_err());
        assert!(check_correlation("has space").is_err());
        assert!(check_correlation(&"x".repeat(129)).is_err());
        assert_eq!(
            check_correlation("bad!").expect_err("punctuation"),
            OutputError::BadCorrelation {
                value: "bad!".to_owned()
            }
        );
    }

    #[test]
    fn broken_pipe_detected_case_insensitive() {
        use std::io::{Error, ErrorKind};
        assert!(OutputError::from(Error::from(ErrorKind::BrokenPipe)).is_broken_pipe());
        assert!(OutputError::from(Error::new(ErrorKind::BrokenPipe, "gone")).is_broken_pipe());
        assert!(!OutputError::from(Error::other("broken pipe")).is_broken_pipe());
        assert!(!OutputError::from(Error::from(ErrorKind::PermissionDenied)).is_broken_pipe());
        assert!(!OutputError::NotAnEvent.is_broken_pipe());
    }
}
