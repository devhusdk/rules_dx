//! Codec and validation for env shards.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::collections::BTreeSet;
use dx_path::proto_validate;
use prost as _;

/// Writer binary entry point for env shards.
pub mod writer;

pub use plan_proto::dx::env::plan::v1 as proto;
use proto::{DxEnvEntry, DxEnvShard};

/// The textual shape of one `--entry` value.
pub const ENTRY_SHAPE: &str = "KEY|VALUE[|EXEC_PATH]";

/// Why an env shard failed to decode or validate.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The exec path is not a clean relative path.
    #[error("invalid exec path for {producer} {path:?}: {reason}")]
    BadExecPath {
        /// The offending exec path.
        path: String,
        /// The producing label.
        producer: String,
        /// Why the path was rejected.
        reason: &'static str,
    },
    /// The key is not a single token.
    #[error("invalid key for {producer} {key:?}: {reason}")]
    BadKey {
        /// The offending key.
        key: String,
        /// The producing label.
        producer: String,
        /// Why the key was rejected.
        reason: &'static str,
    },
    /// The producer is not a label.
    #[error("invalid producer {value:?}: want a // or @ label")]
    BadProducer {
        /// The offending producer.
        value: String,
    },
    /// The value is empty or contains a separator.
    #[error("invalid value for {producer} {key:?}: {reason}")]
    BadValue {
        /// The key the value belongs to.
        key: String,
        /// The producing label.
        producer: String,
        /// Why the value was rejected.
        reason: &'static str,
    },
    /// The bytes are not a valid shard encoding.
    #[error("cannot decode env shard: {0}")]
    Decode(String),
    /// Two entries share a key.
    #[error("duplicate key for {producer} {key:?}")]
    DuplicateKey {
        /// The repeated key.
        key: String,
        /// The producing label.
        producer: String,
    },
    /// The shard has no entries.
    #[error("empty entries for {producer}: want at least one entry")]
    EmptyEntries {
        /// The producing label.
        producer: String,
    },
    /// The shard names no integration.
    #[error("empty integration for {producer}: want a non-empty integration")]
    EmptyIntegration {
        /// The producing label.
        producer: String,
    },
    /// The shard names no producer.
    #[error("empty producer: want a non-empty label")]
    EmptyProducer,
}

fn check_key(producer: &str, key: &str) -> Result<(), Error> {
    let reason = if key.is_empty() {
        Some("must be a non-empty single token")
    } else if key.contains('/') || key.contains('\\') {
        Some("must not contain '/' or '\\'")
    } else if key.contains('|') {
        Some("must not contain '|'")
    } else {
        None
    };
    reason.map_or(Ok(()), |why| {
        Err(Error::BadKey {
            key: key.to_owned(),
            producer: producer.to_owned(),
            reason: why,
        })
    })
}

fn check_value(producer: &str, key: &str, value: &str) -> Result<(), Error> {
    let reason = if value.is_empty() {
        Some("must be a non-empty identity input")
    } else if value.contains('|') {
        Some("must not contain '|'")
    } else {
        None
    };
    reason.map_or(Ok(()), |why| {
        Err(Error::BadValue {
            key: key.to_owned(),
            producer: producer.to_owned(),
            reason: why,
        })
    })
}

fn check_exec_path(producer: &str, path: &str) -> Result<(), Error> {
    if path.is_empty() {
        return Ok(());
    }
    if path.ends_with(".dxenv.pb") {
        return Err(Error::BadExecPath {
            path: path.to_owned(),
            producer: producer.to_owned(),
            reason: "must not use the reserved shard suffix",
        });
    }
    let reason = match dx_path::classify(path) {
        None | Some(dx_path::PathProblem::Empty | dx_path::PathProblem::EmptyComponent) => None,
        Some(dx_path::PathProblem::Absolute) => Some("must not be absolute"),
        Some(dx_path::PathProblem::Backslash) => Some("must not contain '\\'"),
        Some(dx_path::PathProblem::ControlCharacter) => {
            Some("must not contain a control character")
        }
        Some(dx_path::PathProblem::Dot | dx_path::PathProblem::DotDot) => {
            Some("must not contain '.' or '..' segments")
        }
    };
    reason.map_or(Ok(()), |why| {
        Err(Error::BadExecPath {
            path: path.to_owned(),
            producer: producer.to_owned(),
            reason: why,
        })
    })
}

/// Checks a shard's producer, integration and entries.
///
/// # Errors
///
/// Returns the first [`Error`] naming the invalid field.
#[inline]
pub fn validate(shard: &DxEnvShard) -> Result<(), Error> {
    if shard.producer.is_empty() {
        return Err(Error::EmptyProducer);
    }
    if !(shard.producer.starts_with("//") || shard.producer.starts_with('@')) {
        return Err(Error::BadProducer {
            value: shard.producer.clone(),
        });
    }
    if shard.integration.is_empty() {
        return Err(Error::EmptyIntegration {
            producer: shard.producer.clone(),
        });
    }
    if shard.entries.is_empty() {
        return Err(Error::EmptyEntries {
            producer: shard.producer.clone(),
        });
    }
    let mut seen = BTreeSet::new();
    for entry in &shard.entries {
        check_key(&shard.producer, &entry.key)?;
        check_value(&shard.producer, &entry.key, &entry.value)?;
        check_exec_path(&shard.producer, &entry.exec_path)?;
        proto_validate::check_unique_insert(&mut seen, &entry.key, |existing| {
            Error::DuplicateKey {
                key: (*existing).clone(),
                producer: shard.producer.clone(),
            }
        })?;
    }
    Ok(())
}

/// Validates a shard and encodes it.
///
/// # Errors
///
/// Returns [`Error`] when validation fails.
#[inline]
pub fn encode_validated(shard: &DxEnvShard) -> Result<Vec<u8>, Error> {
    proto_validate::encode_with_validation(shard, validate)
}

/// Decodes a shard and validates it.
///
/// # Errors
///
/// Returns [`Error::Decode`] for bad bytes, or the validation [`Error`].
#[inline]
pub fn decode_validated(bytes: &[u8]) -> Result<DxEnvShard, Error> {
    proto_validate::decode_with_validation(bytes, validate, Error::Decode)
}

/// Splits a `KEY|VALUE[|EXEC_PATH]` entry.
#[must_use]
#[inline]
pub fn parse_entry(raw: &str) -> Option<DxEnvEntry> {
    let parts: Vec<&str> = raw.split('|').collect();
    match *parts.as_slice() {
        [key, value] => Some(DxEnvEntry {
            key: key.into(),
            value: value.into(),
            exec_path: String::new(),
        }),
        [key, value, exec_path] => Some(DxEnvEntry {
            key: key.into(),
            value: value.into(),
            exec_path: exec_path.into(),
        }),
        _ => None,
    }
}

/// Builds a shard from its parts.
#[must_use]
#[inline]
pub const fn shard(producer: String, integration: String, entries: Vec<DxEnvEntry>) -> DxEnvShard {
    DxEnvShard {
        producer,
        integration,
        entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message as _;

    fn entry(key: &str, value: &str) -> DxEnvEntry {
        DxEnvEntry {
            key: key.into(),
            value: value.into(),
            exec_path: String::new(),
        }
    }

    fn entry_with_exec(key: &str, value: &str, exec_path: &str) -> DxEnvEntry {
        DxEnvEntry {
            key: key.into(),
            value: value.into(),
            exec_path: exec_path.into(),
        }
    }

    fn sample() -> DxEnvShard {
        DxEnvShard {
            producer: "//core/env:alpha".into(),
            integration: "rust".into(),
            entries: vec![entry("abi", "gnu"), entry("runtime", "stable-x86_64")],
        }
    }

    #[test]
    fn roundtrip_preserves_entries_and_exec_paths() {
        let shard = sample();
        let bytes = encode_validated(&shard).unwrap();
        assert_eq!(decode_validated(&bytes).unwrap(), shard);
        let mut with_exec = sample();
        with_exec.entries[0] = entry_with_exec("abi", "gnu", "toolchain/rustc");
        let more = encode_validated(&with_exec).unwrap();
        assert_eq!(decode_validated(&more).unwrap(), with_exec);
    }

    #[test]
    fn rejects_bad_producers() {
        let mut shard = sample();
        shard.producer.clear();
        assert_eq!(validate(&shard), Err(Error::EmptyProducer));
        shard.producer = "env:alpha".into();
        assert_eq!(
            validate(&shard),
            Err(Error::BadProducer {
                value: "env:alpha".into(),
            })
        );
    }

    #[test]
    fn rejects_empty_integration_and_empty_entries() {
        let mut shard = sample();
        shard.integration.clear();
        assert_eq!(
            validate(&shard),
            Err(Error::EmptyIntegration {
                producer: "//core/env:alpha".into(),
            })
        );
        let mut shard = sample();
        shard.entries.clear();
        assert_eq!(
            validate(&shard),
            Err(Error::EmptyEntries {
                producer: "//core/env:alpha".into(),
            })
        );
    }

    #[test]
    fn rejects_bad_keys_and_values() {
        for key in ["", "a/b", "a\\b", "a|b"] {
            let mut shard = sample();
            shard.entries[0].key = key.into();
            assert!(
                matches!(
                    validate(&shard),
                    Err(Error::BadKey {
                        key: _,
                        producer: _,
                        reason: _
                    })
                ),
                "key {key:?} must fail",
            );
        }
        for value in ["", "a|b"] {
            let mut shard = sample();
            shard.entries[0].value = value.into();
            assert!(
                matches!(
                    validate(&shard),
                    Err(Error::BadValue {
                        key: _,
                        producer: _,
                        reason: _
                    })
                ),
                "value {value:?} must fail",
            );
        }
        assert_eq!(validate(&sample()), Ok(()));
        for path in ["/out/rustc", "tool\\chain", "src/./rustc", "a.dxenv.pb"] {
            let mut shard = sample();
            shard.entries[0].exec_path = path.into();
            assert!(
                matches!(
                    validate(&shard),
                    Err(Error::BadExecPath {
                        path: _,
                        producer: _,
                        reason: _
                    })
                ),
                "exec path {path:?} must fail",
            );
        }
        let mut ok = sample();
        ok.entries[0].exec_path = "toolchain/rustc".into();
        assert_eq!(validate(&ok), Ok(()));
    }

    #[test]
    fn exec_path_messages_are_pinned_to_dx_path_ladder() {
        for (path, reason) in [
            ("/out/rustc", "must not be absolute"),
            ("C:/out/rustc", "must not be absolute"),
            ("tool\\chain", "must not contain '\\'"),
            ("src/./rustc", "must not contain '.' or '..' segments"),
            ("src/../rustc", "must not contain '.' or '..' segments"),
            ("a.dxenv.pb", "must not use the reserved shard suffix"),
        ] {
            let mut bad = sample();
            bad.entries[0].exec_path = path.into();
            assert_eq!(
                validate(&bad),
                Err(Error::BadExecPath {
                    producer: "//core/env:alpha".into(),
                    path: path.into(),
                    reason,
                }),
                "exec path {path:?}"
            );
        }
        assert_eq!(validate(&sample()), Ok(()));
        let mut allowed = sample();
        allowed.entries[0].exec_path = "a//b".into();
        assert_eq!(
            validate(&allowed),
            Ok(()),
            "empty-component stays allowed for Starlark parity"
        );
        let mut ordered = sample();
        ordered.entries[0].exec_path = "/src/./rustc".into();
        assert_eq!(
            validate(&ordered),
            Err(Error::BadExecPath {
                producer: "//core/env:alpha".into(),
                path: "/src/./rustc".into(),
                reason: "must not be absolute",
            })
        );
    }

    #[test]
    fn rejects_duplicate_keys() {
        let mut shard = sample();
        shard.entries[1].key = shard.entries[0].key.clone();
        assert_eq!(
            validate(&shard),
            Err(Error::DuplicateKey {
                producer: "//core/env:alpha".into(),
                key: "abi".into(),
            })
        );
    }

    #[test]
    fn rejects_garbage_bytes() {
        assert!(matches!(
            decode_validated(&[0xff; 5]),
            Err(Error::Decode(_))
        ));
        let mut shard = sample();
        shard.integration.clear();
        let bytes = shard.encode_to_vec();
        assert_eq!(
            decode_validated(&bytes),
            Err(Error::EmptyIntegration {
                producer: "//core/env:alpha".into(),
            })
        );
    }

    #[test]
    fn display_names_the_error() {
        assert!(Error::EmptyProducer.to_string().contains("empty producer"));
    }

    #[test]
    fn parse_entry_binds_both_arities() {
        assert_eq!(parse_entry("K|v"), Some(entry("K", "v")));
        assert_eq!(
            parse_entry("K|v|out/k.txt"),
            Some(entry_with_exec("K", "v", "out/k.txt"))
        );
        assert_eq!(parse_entry("K|v|"), Some(entry("K", "v")));
    }

    #[test]
    fn parse_entry_rejects_other_arities() {
        assert_eq!(parse_entry("K"), None);
        assert_eq!(parse_entry("K|v|out|extra"), None);
    }

    #[test]
    fn shard_carries_its_fields() {
        let built = shard(
            "//core/env:alpha".into(),
            "rust".into(),
            vec![entry("K", "v")],
        );
        assert_eq!(built.producer, "//core/env:alpha");
        assert_eq!(built.integration, "rust");
        assert_eq!(built.entries, vec![entry("K", "v")]);
    }
}
