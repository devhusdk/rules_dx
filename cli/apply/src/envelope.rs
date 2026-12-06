use alloc::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// Envelope version.
pub const ENVELOPE_VERSION: u32 = 1;

/// File operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileOperation {
    /// Content.
    pub content: String,
    /// Original sha256.
    pub original_sha256: Option<String>,
    /// Path.
    pub path: String,
}

/// Envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    /// Operations.
    pub operations: Vec<FileOperation>,
    /// Version.
    pub version: u32,
}

/// Envelope error.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnvelopeError {
    /// Duplicate path.
    #[error("envelope repeats path: {path}")]
    DuplicatePath {
        /// Path concerned.
        path: String,
    },
    /// Empty operations.
    #[error("envelope has no operations")]
    EmptyOperations,
    /// Empty path.
    #[error("envelope operation has empty path")]
    EmptyPath,
    /// Invalid digest.
    #[error("invalid digest: {path}")]
    InvalidDigest {
        /// Path concerned.
        path: String,
    },
    /// Invalid json.
    #[error("invalid envelope JSON: {0}")]
    InvalidJson(String),
    /// Unserializable.
    #[error("envelope is not serializable: {0}")]
    Unserializable(String),
    /// Unsupported version.
    #[error("unsupported envelope version: {got}")]
    UnsupportedVersion {
        /// Version that was found.
        got: u32,
    },
}

/// Parse envelope.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse_envelope(json: &str) -> Result<Envelope, EnvelopeError> {
    let envelope: Envelope =
        serde_json::from_str(json).map_err(|err| EnvelopeError::InvalidJson(err.to_string()))?;
    if envelope.version != ENVELOPE_VERSION {
        return Err(EnvelopeError::UnsupportedVersion {
            got: envelope.version,
        });
    }
    if envelope.operations.is_empty() {
        return Err(EnvelopeError::EmptyOperations);
    }
    let mut seen = BTreeSet::new();
    for op in &envelope.operations {
        if !seen.insert(op.path.as_str()) {
            return Err(EnvelopeError::DuplicatePath {
                path: op.path.clone(),
            });
        }
        if op.path.is_empty() {
            return Err(EnvelopeError::EmptyPath);
        }
        if let Some(digest) = op.original_sha256.as_deref()
            && !dx_digest::is_hex(digest)
        {
            return Err(EnvelopeError::InvalidDigest {
                path: op.path.clone(),
            });
        }
    }
    Ok(envelope)
}

/// Emit envelope.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn emit_envelope(envelope: &Envelope) -> Result<String, EnvelopeError> {
    // LCOV_EXCL_START - reason: unreachable serialize, issue: 1055
    serde_json::to_string(envelope).map_err(|err| EnvelopeError::Unserializable(err.to_string()))
    // LCOV_EXCL_STOP - reason: end unreachable serialize, issue: 1055
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Envelope {
        Envelope {
            operations: vec![FileOperation {
                content: "new\n".to_owned(),
                original_sha256: Some(dx_digest::sha256_hex(b"old\n")),
                path: "a.txt".to_owned(),
            }],
            version: ENVELOPE_VERSION,
        }
    }

    #[test]
    fn round_trip_parse_emit() {
        let envelope = sample();
        let json = emit_envelope(&envelope).expect("serializes");
        assert_eq!(parse_envelope(&json), Ok(envelope));
    }

    #[test]
    fn create_without_digest_parses() {
        let envelope = Envelope {
            operations: vec![FileOperation {
                content: "hi\n".to_owned(),
                original_sha256: None,
                path: "new.txt".to_owned(),
            }],
            version: ENVELOPE_VERSION,
        };
        let json = emit_envelope(&envelope).expect("serializes");
        assert_eq!(parse_envelope(&json), Ok(envelope));
    }

    #[test]
    fn missing_required_key_fails() {
        let err = parse_envelope(r#"{"version":1}"#).expect_err("operations is required");
        assert!(matches!(err, EnvelopeError::InvalidJson(_)));
    }

    #[test]
    fn unknown_key_fails() {
        let err = parse_envelope(r#"{"version":1,"operations":[],"extra":true}"#)
            .expect_err("unknown keys are rejected");
        assert!(matches!(err, EnvelopeError::InvalidJson(_)));
    }

    #[test]
    fn wrong_version_fails() {
        assert_eq!(
            parse_envelope(r#"{"version":2,"operations":[]}"#),
            Err(EnvelopeError::UnsupportedVersion { got: 2 })
        );
    }

    #[test]
    fn empty_operations_fail() {
        assert_eq!(
            parse_envelope(r#"{"version":1,"operations":[]}"#),
            Err(EnvelopeError::EmptyOperations)
        );
    }

    #[test]
    fn malformed_digest_fails() {
        let json = r#"{"version":1,"operations":[{"path":"a.txt","original_sha256":"xyz","content":"x"}]}"#;
        assert_eq!(
            parse_envelope(json),
            Err(EnvelopeError::InvalidDigest {
                path: "a.txt".to_owned()
            })
        );
    }

    #[test]
    fn uppercase_digest_fails() {
        let digest = dx_digest::sha256_hex(b"old\n").to_uppercase();
        let json = format!(
            r#"{{"version":1,"operations":[{{"path":"a.txt","original_sha256":"{digest}","content":"x"}}]}}"#
        );
        assert_eq!(
            parse_envelope(&json),
            Err(EnvelopeError::InvalidDigest {
                path: "a.txt".to_owned()
            })
        );
    }

    #[test]
    fn empty_path_fails() {
        let json = r#"{"version":1,"operations":[{"path":"","content":"x"}]}"#;
        assert_eq!(parse_envelope(json), Err(EnvelopeError::EmptyPath));
    }

    #[test]
    fn duplicate_path_fails() {
        let json = r#"{"version":1,"operations":[{"path":"a.txt","content":"x"},{"path":"a.txt","content":"y"}]}"#;
        assert_eq!(
            parse_envelope(json),
            Err(EnvelopeError::DuplicatePath {
                path: "a.txt".to_owned()
            })
        );
    }
}
