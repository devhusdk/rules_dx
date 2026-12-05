//! Validates and encodes codegen shards, the files that list what a generator produced.
#![deny(clippy::indexing_slicing, clippy::panic, clippy::string_slice)]

extern crate alloc;

/// Command-line writer that turns `--entry` arguments into a shard file.
pub mod writer;

use alloc::collections::BTreeSet;
use dx_path::{PathProblem, WorkspaceRelativePath, proto_validate};
use proto::{DxCodegenEntry, DxCodegenShard};

/// The generated protobuf types of a codegen shard.
pub use codegen_proto::rules_dx::codegen as proto;

/// Shape of an `--entry` argument, for usage messages.
pub const ENTRY_SHAPE: &str = "LOGICAL_PATH|IMPORT_ROOT|NAMESPACE[|EXEC_PATH[|REPLACES]]";

/// Why a codegen shard is rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// An exec path is not a clean workspace-relative path.
    #[error("invalid exec path for {producer} {path:?}: {reason}")]
    BadExecPath {
        /// Label of the producer.
        producer: String,
        /// The offending path.
        path: String,
        /// What is wrong with the path.
        reason: &'static str,
    },
    /// The language holds whitespace or a control character.
    #[error(
        "invalid language {value:?} for {producer}: must not contain whitespace or a control character"
    )]
    BadLanguage {
        /// Label of the producer.
        producer: String,
        /// The offending language.
        value: String,
    },
    /// A logical path or import root is not a clean workspace-relative path.
    #[error("invalid path for {producer} {path:?}: {reason}")]
    BadPath {
        /// Label of the producer.
        producer: String,
        /// The offending path.
        path: String,
        /// What is wrong with the path.
        reason: &'static str,
    },
    /// The producer is not a label.
    #[error("invalid producer {value:?}: want a // or @ label")]
    BadProducer {
        /// The offending producer.
        value: String,
    },
    /// A replacement names a bad path or lacks its exec path.
    #[error("invalid replaces for {producer} {path:?}: {reason}")]
    BadReplaces {
        /// Label of the producer.
        producer: String,
        /// The offending path.
        path: String,
        /// What is wrong with the replacement.
        reason: &'static str,
    },
    /// The bytes do not decode as a shard.
    #[error("cannot decode codegen shard: {0}")]
    Decode(String),
    /// Two entries share a logical path, ignoring case.
    #[error("duplicate logical path for {producer} {path:?}")]
    DuplicateLogicalPath {
        /// Label of the producer.
        producer: String,
        /// The repeated logical path.
        path: String,
    },
    /// The shard lists no entries.
    #[error("empty entries for {producer}: want at least one entry")]
    EmptyEntries {
        /// Label of the producer.
        producer: String,
    },
    /// The language is empty.
    #[error("empty language for {producer}: want a non-empty language")]
    EmptyLanguage {
        /// Label of the producer.
        producer: String,
    },
    /// The producer is empty.
    #[error("empty producer: want a non-empty label")]
    EmptyProducer,
    /// An entry is writable, but projections are read-only.
    #[error("entry not read-only for {producer} {path:?}: projections are always read-only")]
    NotReadOnly {
        /// Label of the producer.
        producer: String,
        /// The logical path of the writable entry.
        path: String,
    },
}

fn has_blank_or_control(value: &str) -> bool {
    value
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
}

fn path_problem(path: &str) -> Option<&'static str> {
    match WorkspaceRelativePath::new(path) {
        Err(PathProblem::Empty) => Some("must be a non-empty workspace-relative path"),
        Err(PathProblem::Absolute) => Some("must not be absolute"),
        Err(PathProblem::Backslash) => Some("must not contain '\\'"),
        Err(PathProblem::Dot | PathProblem::DotDot) => {
            Some("must not contain '.' or '..' segments")
        }
        Err(PathProblem::ControlCharacter) => Some("must not contain a control character"),
        Err(PathProblem::EmptyComponent) | Ok(_) => None,
    }
}

fn check_path(producer: &str, path: &str) -> Result<(), Error> {
    path_problem(path).map_or(Ok(()), |reason| {
        Err(Error::BadPath {
            producer: producer.to_owned(),
            path: path.to_owned(),
            reason,
        })
    })
}

fn check_exec_path(producer: &str, path: &str) -> Result<(), Error> {
    if path.is_empty() {
        return Ok(());
    }
    let reason = if path.to_lowercase().ends_with(".dxcodegen.pb") {
        Some("must not use the reserved shard suffix")
    } else {
        path_problem(path)
    };
    reason.map_or(Ok(()), |reason| {
        Err(Error::BadExecPath {
            producer: producer.to_owned(),
            path: path.to_owned(),
            reason,
        })
    })
}

fn check_replaces(
    producer: &str,
    logical_path: &str,
    exec_path: &str,
    replaces: &str,
) -> Result<(), Error> {
    if replaces.is_empty() {
        return Ok(());
    }
    if let Some(reason) = path_problem(replaces) {
        return Err(Error::BadReplaces {
            producer: producer.to_owned(),
            path: replaces.to_owned(),
            reason,
        });
    }
    if replaces != logical_path {
        return Err(Error::BadReplaces {
            producer: producer.to_owned(),
            path: replaces.to_owned(),
            reason: "must equal logical path",
        });
    }
    if exec_path.is_empty() {
        return Err(Error::BadReplaces {
            producer: producer.to_owned(),
            path: replaces.to_owned(),
            reason: "needs a non-empty exec path binding the replacing artifact",
        });
    }
    Ok(())
}

/// Checks that `shard` names a producer and language and lists clean, unique, read-only entries.
///
/// # Errors
///
/// Returns the first problem found.
#[inline]
pub fn validate(shard: &DxCodegenShard) -> Result<(), Error> {
    if shard.producer.is_empty() {
        return Err(Error::EmptyProducer);
    }
    if !(shard.producer.starts_with("//") || shard.producer.starts_with('@'))
        || shard.producer == "//"
        || shard.producer == "@"
        || has_blank_or_control(&shard.producer)
    {
        return Err(Error::BadProducer {
            value: shard.producer.clone(),
        });
    }
    if shard.language.is_empty() {
        return Err(Error::EmptyLanguage {
            producer: shard.producer.clone(),
        });
    }
    if has_blank_or_control(&shard.language) {
        return Err(Error::BadLanguage {
            producer: shard.producer.clone(),
            value: shard.language.clone(),
        });
    }
    if shard.entries.is_empty() {
        return Err(Error::EmptyEntries {
            producer: shard.producer.clone(),
        });
    }
    let mut seen = BTreeSet::new();
    for entry in &shard.entries {
        check_path(&shard.producer, &entry.logical_path)?;
        check_path(&shard.producer, &entry.import_root)?;
        check_exec_path(&shard.producer, &entry.exec_path)?;
        check_replaces(
            &shard.producer,
            &entry.logical_path,
            &entry.exec_path,
            &entry.replaces,
        )?;
        if !entry.read_only {
            return Err(Error::NotReadOnly {
                producer: shard.producer.clone(),
                path: entry.logical_path.clone(),
            });
        }
        proto_validate::check_unique_insert(&mut seen, entry.logical_path.to_lowercase(), |_| {
            Error::DuplicateLogicalPath {
                producer: shard.producer.clone(),
                path: entry.logical_path.clone(),
            }
        })?;
    }
    Ok(())
}

/// Validates `shard` and encodes it to bytes.
///
/// # Errors
///
/// Returns the validation error of `shard`.
#[inline]
pub fn encode_validated(shard: &DxCodegenShard) -> Result<Vec<u8>, Error> {
    proto_validate::encode_with_validation(shard, validate)
}

/// Decodes `bytes` and validates the shard.
///
/// # Errors
///
/// Returns [`Error::Decode`] for bytes that are not a shard, else the validation error.
#[inline]
pub fn decode_validated(bytes: &[u8]) -> Result<DxCodegenShard, Error> {
    proto_validate::decode_with_validation(bytes, validate, Error::Decode)
}

/// Parses a `LOGICAL|ROOT|NAMESPACE[|EXEC[|REPLACES]]` entry argument.
#[inline]
#[must_use]
pub fn parse_entry(raw: &str) -> Option<DxCodegenEntry> {
    let parts: Vec<&str> = raw.split('|').collect();
    let (logical_path, import_root, namespace, exec_path, replaces) = match *parts.as_slice() {
        [logical_path, import_root, namespace] => (logical_path, import_root, namespace, "", ""),
        [logical_path, import_root, namespace, exec_path] => {
            (logical_path, import_root, namespace, exec_path, "")
        }
        [logical_path, import_root, namespace, exec_path, replaces] => {
            (logical_path, import_root, namespace, exec_path, replaces)
        }
        _ => return None,
    };
    Some(DxCodegenEntry {
        logical_path: logical_path.into(),
        import_root: import_root.into(),
        namespace: namespace.into(),
        read_only: true,
        exec_path: exec_path.into(),
        replaces: replaces.into(),
    })
}

/// Builds a shard from its parts.
#[inline]
#[must_use]
pub const fn shard(
    producer: String,
    language: String,
    entries: Vec<DxCodegenEntry>,
) -> DxCodegenShard {
    DxCodegenShard {
        producer,
        language,
        entries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message as _;

    fn entry(logical_path: &str, import_root: &str, namespace: &str) -> DxCodegenEntry {
        DxCodegenEntry {
            logical_path: logical_path.into(),
            import_root: import_root.into(),
            namespace: namespace.into(),
            read_only: true,
            exec_path: String::new(),
            replaces: String::new(),
        }
    }

    fn entry_with_exec(
        logical_path: &str,
        import_root: &str,
        namespace: &str,
        exec_path: &str,
    ) -> DxCodegenEntry {
        DxCodegenEntry {
            logical_path: logical_path.into(),
            import_root: import_root.into(),
            namespace: namespace.into(),
            read_only: true,
            exec_path: exec_path.into(),
            replaces: String::new(),
        }
    }

    fn entry_with_replaces(
        logical_path: &str,
        import_root: &str,
        namespace: &str,
        exec_path: &str,
        replaces: &str,
    ) -> DxCodegenEntry {
        DxCodegenEntry {
            logical_path: logical_path.into(),
            import_root: import_root.into(),
            namespace: namespace.into(),
            read_only: true,
            exec_path: exec_path.into(),
            replaces: replaces.into(),
        }
    }

    fn sample() -> DxCodegenShard {
        DxCodegenShard {
            producer: "//gen:alpha".into(),
            language: "rust".into(),
            entries: vec![
                entry("src/beta.rs", "src", "beta"),
                entry("src/alpha.rs", "src", "alpha"),
            ],
        }
    }

    #[test]
    fn roundtrip_preserves_field_order_and_read_only() {
        let shard = sample();
        let bytes = encode_validated(&shard).unwrap();
        assert_eq!(decode_validated(&bytes).unwrap(), shard);
        let mut with_exec = sample();
        with_exec.entries[0] = entry_with_exec("src/beta.rs", "src", "beta", "result.lib.rs");
        let bytes_2 = encode_validated(&with_exec).unwrap();
        assert_eq!(decode_validated(&bytes_2).unwrap(), with_exec);
    }

    #[test]
    fn rejects_bad_producers() {
        let mut shard = sample();
        shard.producer.clear();
        assert_eq!(validate(&shard), Err(Error::EmptyProducer));
        shard.producer = "gen:alpha".into();
        assert_eq!(
            validate(&shard),
            Err(Error::BadProducer {
                value: "gen:alpha".into(),
            })
        );
    }

    #[test]
    fn rejects_empty_language_and_empty_entries() {
        let mut shard = sample();
        shard.language.clear();
        assert_eq!(
            validate(&shard),
            Err(Error::EmptyLanguage {
                producer: "//gen:alpha".into(),
            })
        );
        let mut shard_2 = sample();
        shard_2.entries.clear();
        assert_eq!(
            validate(&shard_2),
            Err(Error::EmptyEntries {
                producer: "//gen:alpha".into(),
            })
        );
    }

    #[test]
    fn rejects_bad_paths() {
        for path in [
            "",
            "/src/a.rs",
            "C:/src/a.rs",
            "src\\a.rs",
            "src/./a.rs",
            "src/../a.rs",
            "src/\u{0}/a.rs",
            "src//./a.rs",
        ] {
            let mut shard = sample();
            shard.entries[0].logical_path = path.into();
            assert!(
                matches!(
                    validate(&shard),
                    Err(Error::BadPath {
                        producer: _producer,
                        path: _path,
                        reason: _reason
                    })
                ),
                "logical path {path:?} must fail",
            );
            let mut shard_2 = sample();
            shard_2.entries[0].import_root = path.into();
            assert!(
                matches!(
                    validate(&shard_2),
                    Err(Error::BadPath {
                        producer: _producer,
                        path: _path,
                        reason: _reason
                    })
                ),
                "import root {path:?} must fail",
            );
        }
        assert_eq!(validate(&sample()), Ok(()));
        for path in ["/out/a.rs", "src\\a.rs", "src/./a.rs", "a.dxcodegen.pb"] {
            let mut shard_3 = sample();
            shard_3.entries[0].exec_path = path.into();
            assert!(
                matches!(
                    validate(&shard_3),
                    Err(Error::BadExecPath {
                        producer: _producer,
                        path: _path,
                        reason: _reason
                    })
                ),
                "exec path {path:?} must fail",
            );
        }
        let mut ok = sample();
        ok.entries[0].exec_path = "result_proto.lib.rs".into();
        assert_eq!(validate(&ok), Ok(()));
    }

    #[test]
    fn path_messages_are_pinned_to_dx_path_ladder() {
        for (path, reason) in [
            ("", "must be a non-empty workspace-relative path"),
            ("/src/a.rs", "must not be absolute"),
            ("C:/src/a.rs", "must not be absolute"),
            ("C:src/a.rs", "must not be absolute"),
            ("src\\a.rs", "must not contain '\\'"),
            ("src/./a.rs", "must not contain '.' or '..' segments"),
            ("src/../a.rs", "must not contain '.' or '..' segments"),
            ("src//./a.rs", "must not contain '.' or '..' segments"),
            ("src/\u{0}/a.rs", "must not contain a control character"),
        ] {
            let mut shard = sample();
            shard.entries[0].logical_path = path.into();
            assert_eq!(
                validate(&shard),
                Err(Error::BadPath {
                    producer: "//gen:alpha".into(),
                    path: path.into(),
                    reason,
                }),
                "logical path {path:?}"
            );
        }
        let mut allowed = sample();
        allowed.entries[0].logical_path = "a//b".into();
        allowed.entries[0].import_root = "src".into();
        assert_eq!(
            validate(&allowed),
            Ok(()),
            "empty-component stays allowed for Starlark parity"
        );
        let mut ordered = sample();
        ordered.entries[0].logical_path = "/src/./a.rs".into();
        assert_eq!(
            validate(&ordered),
            Err(Error::BadPath {
                producer: "//gen:alpha".into(),
                path: "/src/./a.rs".into(),
                reason: "must not be absolute",
            })
        );
        let mut ordered_2 = sample();
        ordered_2.entries[0].logical_path = "src\\/./a.rs".into();
        assert_eq!(
            validate(&ordered_2),
            Err(Error::BadPath {
                producer: "//gen:alpha".into(),
                path: "src\\/./a.rs".into(),
                reason: "must not contain '\\'",
            })
        );
    }

    #[test]
    fn rejects_duplicates_and_writable_entries() {
        let mut shard = sample();
        shard.entries[1].logical_path = shard.entries[0].logical_path.clone();
        assert_eq!(
            validate(&shard),
            Err(Error::DuplicateLogicalPath {
                producer: "//gen:alpha".into(),
                path: "src/beta.rs".into(),
            })
        );
        let mut shard_2 = sample();
        shard_2.entries[0].read_only = false;
        assert_eq!(
            validate(&shard_2),
            Err(Error::NotReadOnly {
                producer: "//gen:alpha".into(),
                path: "src/beta.rs".into(),
            })
        );
    }

    #[test]
    fn rejects_paths_that_differ_only_by_case() {
        let mut shard = sample();
        shard.entries[0].logical_path = "src/Beta.rs".into();
        shard.entries[1].logical_path = "src/beta.rs".into();
        assert_eq!(
            validate(&shard),
            Err(Error::DuplicateLogicalPath {
                producer: "//gen:alpha".into(),
                path: "src/beta.rs".into(),
            })
        );
    }

    #[test]
    fn accepts_explicit_replacement_contract() {
        let mut shard = sample();
        shard.entries[0] =
            entry_with_replaces("src/beta.rs", "src", "beta", "result.lib.rs", "src/beta.rs");
        assert_eq!(validate(&shard), Ok(()));
        let bytes = encode_validated(&shard).expect("encode contracted shard");
        assert_eq!(decode_validated(&bytes).expect("decode"), shard);
    }

    #[test]
    fn rejects_bad_replacement_contracts() {
        let mut shard = sample();
        shard.entries[0] = entry_with_replaces("src/beta.rs", "src", "beta", "", "src/beta.rs");
        assert!(
            matches!(
                validate(&shard),
                Err(Error::BadReplaces {
                    producer: _producer,
                    path: _path,
                    reason: _reason
                })
            ),
            "replaces without exec must fail",
        );
        let mut shard_2 = sample();
        shard_2.entries[0] = entry_with_replaces(
            "src/beta.rs",
            "src",
            "beta",
            "result.lib.rs",
            "src/other.rs",
        );
        assert!(
            matches!(
                validate(&shard_2),
                Err(Error::BadReplaces {
                    producer: _producer,
                    path: _path,
                    reason: _reason
                })
            ),
            "cross-path replaces must fail",
        );
        for path in ["/src/a.rs", "src\\a.rs", "src/./a.rs"] {
            let mut shard_3 = sample();
            shard_3.entries[0] =
                entry_with_replaces("src/beta.rs", "src", "beta", "result.lib.rs", path);
            assert!(
                matches!(
                    validate(&shard_3),
                    Err(Error::BadReplaces {
                        producer: _producer,
                        path: _path,
                        reason: _reason
                    })
                ),
                "replaces {path:?} must fail",
            );
        }
        assert_eq!(validate(&sample()), Ok(()));
    }

    #[test]
    fn rejects_producers_that_are_not_labels() {
        for producer in [
            "//",
            "@",
            "//gen:al pha",
            "//gen:alpha\n",
            "//gen:alpha\r\n",
            "@\u{0}x",
        ] {
            let mut shard = sample();
            shard.producer = producer.into();
            assert_eq!(
                validate(&shard),
                Err(Error::BadProducer {
                    value: producer.into(),
                }),
                "producer {producer:?}"
            );
        }
    }

    #[test]
    fn rejects_languages_with_whitespace_or_control_characters() {
        for language in ["ru st", "rust\n", "rust\r", "ru\u{0}st", "\u{a0}"] {
            let mut shard = sample();
            shard.language = language.into();
            assert_eq!(
                validate(&shard),
                Err(Error::BadLanguage {
                    producer: "//gen:alpha".into(),
                    value: language.into(),
                }),
                "language {language:?}"
            );
        }
    }

    #[test]
    fn the_reserved_shard_suffix_is_matched_without_regard_to_case() {
        for path in ["a.DXCODEGEN.PB", "out/b.DxCodegen.Pb"] {
            let mut shard = sample();
            shard.entries[0].exec_path = path.into();
            assert_eq!(
                validate(&shard),
                Err(Error::BadExecPath {
                    producer: "//gen:alpha".into(),
                    path: path.into(),
                    reason: "must not use the reserved shard suffix",
                }),
                "exec path {path:?}"
            );
        }
    }

    #[test]
    fn rejects_garbage_bytes() {
        assert!(matches!(
            decode_validated(&[0xff; 5]),
            Err(Error::Decode(_))
        ));
        let mut shard = sample();
        shard.language.clear();
        let bytes = shard.encode_to_vec();
        assert_eq!(
            decode_validated(&bytes),
            Err(Error::EmptyLanguage {
                producer: "//gen:alpha".into(),
            })
        );
    }

    #[test]
    fn display_names_the_error() {
        assert!(Error::EmptyProducer.to_string().contains("empty producer"));
    }

    #[test]
    fn parse_entry_binds_every_arity() {
        for (raw, exec_path, replaces) in [
            ("src/a.rs|src|a", "", ""),
            ("src/a.rs|src|a|out/a.rs", "out/a.rs", ""),
            ("src/a.rs|src|a|out/a.rs|src/a.rs", "out/a.rs", "src/a.rs"),
        ] {
            let parsed = parse_entry(raw).unwrap_or_else(|| panic!("{raw:?} parses"));
            assert_eq!(parsed.logical_path, "src/a.rs");
            assert_eq!(parsed.import_root, "src");
            assert_eq!(parsed.namespace, "a");
            assert!(parsed.read_only);
            assert_eq!(parsed.exec_path, exec_path);
            assert_eq!(parsed.replaces, replaces);
        }
    }

    #[test]
    fn parse_entry_rejects_other_arities() {
        assert_eq!(parse_entry("src/a.rs|src"), None);
        assert_eq!(parse_entry("a|b|c|d|e|f"), None);
    }

    #[test]
    fn shard_carries_its_fields() {
        let built = shard("//gen:alpha".into(), "rust".into(), Vec::new());
        assert_eq!(built.producer, "//gen:alpha");
        assert_eq!(built.language, "rust");
        assert_eq!(built.entries, Vec::<DxCodegenEntry>::new());
    }
}
