#![deny(clippy::indexing_slicing, clippy::panic, clippy::string_slice)]

pub mod writer;

pub use codegen_proto::rules_dx::codegen as proto;
use proto::{DxCodegenEntry, DxCodegenShard};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("cannot decode codegen shard: {0}")]
    Decode(String),
    #[error("empty producer: want a non-empty label")]
    EmptyProducer,
    #[error("invalid producer {value:?}: want a // or @ label")]
    BadProducer { value: String },
    #[error("empty language for {producer}: want a non-empty language")]
    EmptyLanguage { producer: String },
    #[error(
        "invalid language {value:?} for {producer}: must not contain whitespace or a control character"
    )]
    BadLanguage { producer: String, value: String },
    #[error("empty entries for {producer}: want at least one entry")]
    EmptyEntries { producer: String },
    #[error("invalid path for {producer} {path:?}: {reason}")]
    BadPath {
        producer: String,
        path: String,
        reason: &'static str,
    },
    #[error("invalid exec path for {producer} {path:?}: {reason}")]
    BadExecPath {
        producer: String,
        path: String,
        reason: &'static str,
    },
    #[error("invalid replaces for {producer} {path:?}: {reason}")]
    BadReplaces {
        producer: String,
        path: String,
        reason: &'static str,
    },
    #[error("duplicate logical path for {producer} {path:?}")]
    DuplicateLogicalPath { producer: String, path: String },
    #[error("entry not read-only for {producer} {path:?}: projections are always read-only")]
    NotReadOnly { producer: String, path: String },
}

fn has_blank_or_control(value: &str) -> bool {
    value.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn check_path(producer: &str, path: &str) -> Result<(), Error> {
    let reason = match dx_path::WorkspaceRelativePath::new(path) {
        Err(dx_path::PathProblem::Empty) => Some("must be a non-empty workspace-relative path"),
        Err(dx_path::PathProblem::Absolute) => Some("must not be absolute"),
        Err(dx_path::PathProblem::Backslash) => Some("must not contain '\\'"),
        Err(dx_path::PathProblem::Dot | dx_path::PathProblem::DotDot) => {
            Some("must not contain '.' or '..' segments")
        }
        Err(dx_path::PathProblem::ControlCharacter) => Some("must not contain a control character"),
        Err(dx_path::PathProblem::EmptyComponent) | Ok(_) => None,
    };
    match reason {
        Some(reason) => Err(Error::BadPath {
            producer: producer.to_owned(),
            path: path.to_owned(),
            reason,
        }),
        None => Ok(()),
    }
}

fn check_exec_path(producer: &str, path: &str) -> Result<(), Error> {
    if path.is_empty() {
        return Ok(());
    }
    if path.to_lowercase().ends_with(".dxcodegen.pb") {
        return Err(Error::BadExecPath {
            producer: producer.to_owned(),
            path: path.to_owned(),
            reason: "must not use the reserved shard suffix",
        });
    }
    check_path(producer, path).map_err(|error| match error {
        Error::BadPath {
            producer,
            path,
            reason,
        } => Error::BadExecPath {
            producer,
            path,
            reason,
        },
        other @ (Error::Decode(_)
        | Error::EmptyProducer
        | Error::BadProducer { value: _ }
        | Error::EmptyLanguage { producer: _ }
        | Error::BadLanguage {
            producer: _,
            value: _,
        }
        | Error::EmptyEntries { producer: _ }
        | Error::BadExecPath {
            producer: _,
            path: _,
            reason: _,
        }
        | Error::BadReplaces {
            producer: _,
            path: _,
            reason: _,
        }
        | Error::DuplicateLogicalPath {
            producer: _,
            path: _,
        }
        | Error::NotReadOnly {
            producer: _,
            path: _,
        }) => other,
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
    if let Err(error) = check_path(producer, replaces) {
        let (path, reason) = match error {
            Error::BadPath {
                path,
                reason,
                producer: _,
            } => (path, reason),
            other @ (Error::Decode(_)
            | Error::EmptyProducer
            | Error::BadProducer { value: _ }
            | Error::EmptyLanguage { producer: _ }
            | Error::BadLanguage {
                producer: _,
                value: _,
            }
            | Error::EmptyEntries { producer: _ }
            | Error::BadExecPath {
                producer: _,
                path: _,
                reason: _,
            }
            | Error::BadReplaces {
                producer: _,
                path: _,
                reason: _,
            }
            | Error::DuplicateLogicalPath {
                producer: _,
                path: _,
            }
            | Error::NotReadOnly {
                producer: _,
                path: _,
            }) => return Err(other),
        };
        return Err(Error::BadReplaces {
            producer: producer.to_owned(),
            path,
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
    let mut seen = std::collections::BTreeSet::new();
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
        dx_path::proto_validate::check_unique_insert(
            &mut seen,
            entry.logical_path.to_lowercase(),
            |_| Error::DuplicateLogicalPath {
                producer: shard.producer.clone(),
                path: entry.logical_path.clone(),
            },
        )?;
    }
    Ok(())
}

pub fn encode_validated(shard: &DxCodegenShard) -> Result<Vec<u8>, Error> {
    dx_path::proto_validate::encode_with_validation(shard, validate)
}

pub fn decode_validated(bytes: &[u8]) -> Result<DxCodegenShard, Error> {
    dx_path::proto_validate::decode_with_validation(bytes, validate, Error::Decode)
}

pub const ENTRY_SHAPE: &str = "LOGICAL_PATH|IMPORT_ROOT|NAMESPACE[|EXEC_PATH[|REPLACES]]";

#[must_use]
pub fn parse_entry(raw: &str) -> Option<DxCodegenEntry> {
    let parts: Vec<&str> = raw.split('|').collect();
    let (logical_path, import_root, namespace, exec_path, replaces) = match parts.as_slice() {
        [logical_path, import_root, namespace] => (*logical_path, *import_root, *namespace, "", ""),
        [logical_path, import_root, namespace, exec_path] => {
            (*logical_path, *import_root, *namespace, *exec_path, "")
        }
        [logical_path, import_root, namespace, exec_path, replaces] => (
            *logical_path,
            *import_root,
            *namespace,
            *exec_path,
            *replaces,
        ),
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

#[must_use]
pub fn shard(producer: String, language: String, entries: Vec<DxCodegenEntry>) -> DxCodegenShard {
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
        let bytes = encode_validated(&with_exec).unwrap();
        assert_eq!(decode_validated(&bytes).unwrap(), with_exec);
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
        let mut shard = sample();
        shard.entries.clear();
        assert_eq!(
            validate(&shard),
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
                        producer: _,
                        path: _,
                        reason: _
                    })
                ),
                "logical path {path:?} must fail",
            );
            let mut shard = sample();
            shard.entries[0].import_root = path.into();
            assert!(
                matches!(
                    validate(&shard),
                    Err(Error::BadPath {
                        producer: _,
                        path: _,
                        reason: _
                    })
                ),
                "import root {path:?} must fail",
            );
        }
        assert!(validate(&sample()).is_ok());
        for path in ["/out/a.rs", "src\\a.rs", "src/./a.rs", "a.dxcodegen.pb"] {
            let mut shard = sample();
            shard.entries[0].exec_path = path.into();
            assert!(
                matches!(
                    validate(&shard),
                    Err(Error::BadExecPath {
                        producer: _,
                        path: _,
                        reason: _
                    })
                ),
                "exec path {path:?} must fail",
            );
        }
        let mut ok = sample();
        ok.entries[0].exec_path = "result_proto.lib.rs".into();
        assert!(validate(&ok).is_ok());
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
        assert!(
            validate(&allowed).is_ok(),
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
        let mut ordered = sample();
        ordered.entries[0].logical_path = "src\\/./a.rs".into();
        assert_eq!(
            validate(&ordered),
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
        let mut shard = sample();
        shard.entries[0].read_only = false;
        assert_eq!(
            validate(&shard),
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
        assert!(validate(&shard).is_ok());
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
                    producer: _,
                    path: _,
                    reason: _
                })
            ),
            "replaces without exec must fail",
        );
        let mut shard = sample();
        shard.entries[0] = entry_with_replaces(
            "src/beta.rs",
            "src",
            "beta",
            "result.lib.rs",
            "src/other.rs",
        );
        assert!(
            matches!(
                validate(&shard),
                Err(Error::BadReplaces {
                    producer: _,
                    path: _,
                    reason: _
                })
            ),
            "cross-path replaces must fail",
        );
        for path in ["/src/a.rs", "src\\a.rs", "src/./a.rs"] {
            let mut shard = sample();
            shard.entries[0] =
                entry_with_replaces("src/beta.rs", "src", "beta", "result.lib.rs", path);
            assert!(
                matches!(
                    validate(&shard),
                    Err(Error::BadReplaces {
                        producer: _,
                        path: _,
                        reason: _
                    })
                ),
                "replaces {path:?} must fail",
            );
        }
        assert!(validate(&sample()).is_ok());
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
        assert_eq!(built.entries, [] as [DxCodegenEntry; 0]);
    }
}
