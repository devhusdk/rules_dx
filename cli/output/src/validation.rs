use crate::lifecycle::SCHEMA_MAJOR;
use std::io::Error;
use std::io::ErrorKind;
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
/// The output error.
pub enum OutputError {
    #[error("invalid capability availability {value:?}: want available|unavailable|unknown")]
    /// The bad availability case.
    BadAvailability {
        /// Value that was given.
        value: String,
    },
    #[error("invalid color {value:?}: want auto|always|never")]
    /// The bad color case.
    BadColor {
        /// Value that was given.
        value: String,
    },
    #[error("invalid command mode {value:?}: want default or check")]
    /// The bad command mode case.
    BadCommandMode {
        /// Value that was given.
        value: String,
    },
    #[error("invalid correlation {value:?}: want 1-128 chars of [A-Za-z0-9/_:.-]")]
    /// The bad correlation case.
    BadCorrelation {
        /// Value that was given.
        value: String,
    },
    #[error("invalid digest for {field} {value:?}")]
    /// The bad digest case.
    BadDigest {
        /// Name of the field.
        field: &'static str,
        /// Value that was given.
        value: String,
    },
    #[error("invalid edit at index {index}: {reason}")]
    /// The bad edit case.
    BadEdit {
        /// Position of the edit.
        index: usize,
        /// Why the value is bad.
        reason: &'static str,
    },
    #[error("invalid path {path:?}: {reason}")]
    /// The bad path case.
    BadPath {
        /// Path concerned.
        path: String,
        /// Why the value is bad.
        reason: &'static str,
    },
    #[error("invalid severity {value:?}")]
    /// The bad severity case.
    BadSeverity {
        /// Value that was given.
        value: String,
    },
    #[error("invalid capability source {value:?}: want cli-grammar|workspace-record|unobserved")]
    /// The bad source case.
    BadSource {
        /// Value that was given.
        value: String,
    },
    #[error("invalid threshold {value:?}")]
    /// The bad threshold case.
    BadThreshold {
        /// Value that was given.
        value: String,
    },
    #[error("invalid {field} {value:?}")]
    /// The bad value case.
    BadValue {
        /// Name of the field.
        field: &'static str,
        /// Value that was given.
        value: String,
    },
    #[error("conflicting stdout report with {mode} mode: reports must target files")]
    /// The conflicting stdout report case.
    ConflictingStdoutReport {
        /// Output mode concerned.
        mode: &'static str,
    },
    #[error("empty {field}: want a non-empty value")]
    /// The empty field case.
    EmptyField {
        /// Name of the field.
        field: &'static str,
    },
    #[error("inverted range: start must not exceed end")]
    /// The inverted range case.
    InvertedRange,
    #[error("I/O error: {message}")]
    /// The io case.
    Io {
        /// The kind.
        kind: ErrorKind,
        /// The message.
        message: String,
    },
    #[error("missing failure reason for {path:?}")]
    /// The missing reason case.
    MissingReason {
        /// Path concerned.
        path: String,
    },
    #[error("not an event: value is not an NDJSON event object")]
    /// The not an event case.
    NotAnEvent,
    #[error("range without path: ranges require a file path")]
    /// The range without path case.
    RangeWithoutPath,
    #[error("second stdout report: at most one report may target stdout")]
    /// The second stdout report case.
    SecondStdoutReport,
    #[error("unexpected failure reason for {path:?}: only refused changes carry a reason")]
    /// The unexpected reason case.
    UnexpectedReason {
        /// Path concerned.
        path: String,
    },
    #[error("unexpected resolution: check-mode diagnostics carry no resolution")]
    /// The unexpected resolution case.
    UnexpectedResolution,
    #[error("unknown output mode {value:?}")]
    /// The unknown output mode case.
    UnknownOutputMode {
        /// Value that was given.
        value: String,
    },
    #[error("unregistered event {event:?}")]
    /// The unregistered event case.
    UnregisteredEvent {
        /// Event name that is not registered.
        event: String,
    },
    #[error("unsupported schema {major}.{minor}: want major {want}", want = SCHEMA_MAJOR)]
    /// The unsupported schema case.
    UnsupportedSchema {
        /// Major version.
        major: u64,
        /// Minor version.
        minor: u64,
    },
}

impl OutputError {
    #[must_use]
    /// Implements is broken pipe.
    #[inline]
    pub fn is_broken_pipe(&self) -> bool {
        match *self {
            Self::Io { kind, .. } => kind == ErrorKind::BrokenPipe,
            Self::UnknownOutputMode { .. }
            | Self::ConflictingStdoutReport { .. }
            | Self::SecondStdoutReport
            | Self::EmptyField { .. }
            | Self::BadCommandMode { .. }
            | Self::BadSeverity { .. }
            | Self::BadSource { .. }
            | Self::BadAvailability { .. }
            | Self::BadValue { .. }
            | Self::BadThreshold { .. }
            | Self::BadColor { .. }
            | Self::BadPath { .. }
            | Self::BadDigest { .. }
            | Self::BadEdit { .. }
            | Self::RangeWithoutPath
            | Self::InvertedRange
            | Self::UnexpectedResolution
            | Self::MissingReason { .. }
            | Self::UnexpectedReason { .. }
            | Self::NotAnEvent
            | Self::UnregisteredEvent { .. }
            | Self::UnsupportedSchema { .. }
            | Self::BadCorrelation { .. } => false,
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

#[derive(Debug, Clone, PartialEq, Eq)]
/// The edit.
pub struct Edit {
    /// The end.
    pub end: u64,
    /// The replacement.
    pub replacement: String,
    /// The start.
    pub start: u64,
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
    let ok = value.bytes().all(|item| {
        item.is_ascii_alphanumeric()
            || item == b'/'
            || item == b'_'
            || item == b':'
            || item == b'.'
            || item == b'-'
    });
    if !ok {
        return Err(OutputError::BadCorrelation {
            value: value.to_owned(),
        });
    }
    Ok(())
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
        if let Some(prev) = index.checked_sub(1).and_then(|before| edits.get(before)) {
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
                end: 5,
                replacement: String::new(),
                start: 0,
            },
            Edit {
                end: 5,
                replacement: "x".to_owned(),
                start: 5,
            },
        ];
        check_edits(&edits).expect("adjacent ok");
        assert!(check_edits(&[]).is_err());
        assert!(
            check_edits(&[Edit {
                end: 3,
                replacement: String::new(),
                start: 9,
            }])
            .is_err()
        );
        assert!(
            check_edits(&[
                Edit {
                    end: 4,
                    replacement: "a".to_owned(),
                    start: 4,
                },
                Edit {
                    end: 4,
                    replacement: "b".to_owned(),
                    start: 4,
                },
            ])
            .is_err()
        );
        assert!(
            check_edits(&[
                Edit {
                    end: 8,
                    replacement: "a".to_owned(),
                    start: 2,
                },
                Edit {
                    end: 5,
                    replacement: "b".to_owned(),
                    start: 5,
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
