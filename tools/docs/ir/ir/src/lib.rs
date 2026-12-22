extern crate alloc;

pub mod json;
pub mod tool;

use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt::Write as _;

pub use doc_ir_proto::dx::documentation::v1 as proto;
use dx_path::proto_validate::{
    OrderViolation, check_sorted_next, decode_with_validation, encode_with_validation,
};
use dx_path::reject_reason;
use proto::{DocIr, Extension, Symbol};

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    AliasCollision {
        id: String,
        alias: String,
        other: String,
    },
    Decode(String),
    DuplicateAlias {
        id: String,
        alias: String,
    },
    DuplicateExtension {
        id: String,
        key: String,
    },
    DuplicateSymbolId {
        id: String,
    },
    EmptyLanguage,
    EmptyPackage,
    EmptySymbolId {
        index: usize,
    },
    ForeignAlias {
        id: String,
        alias: String,
    },
    OrphanMember {
        id: String,
        parent: String,
    },
    UnsafeDisplayName {
        id: String,
    },
    UnsafeSourcePath {
        id: String,
        path: String,
        reason: &'static str,
    },
    UnsortedAliases {
        id: String,
    },
    UnsortedExtensions {
        id: String,
    },
    UnsortedSymbols {
        id: String,
    },
}

impl core::fmt::Display for Error {
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            Self::AliasCollision {
                ref id,
                ref alias,
                ref other,
            } => write!(
                f,
                "symbol '{id}' re-exports as '{alias}', which '{other}' already names"
            ),
            Self::Decode(ref error) => f.write_str(error),
            Self::DuplicateAlias { ref id, ref alias } => {
                write!(f, "symbol '{id}' lists the alias '{alias}' twice")
            }
            Self::DuplicateExtension { ref id, ref key } => {
                write!(f, "symbol '{id}' lists the extension '{key}' twice")
            }
            Self::DuplicateSymbolId { ref id } => write!(f, "two symbols have the id '{id}'"),
            Self::EmptyLanguage => f.write_str("the shard names no language"),
            Self::EmptyPackage => f.write_str("the shard names no package"),
            Self::EmptySymbolId { index } => write!(f, "symbol {index} has an empty id"),
            Self::ForeignAlias { ref id, ref alias } => write!(
                f,
                "symbol '{id}' re-exports as '{alias}', outside its own language and package"
            ),
            Self::OrphanMember { ref id, ref parent } => write!(
                f,
                "symbol '{id}' is a member of '{parent}', which is not exactly one component"
            ),
            Self::UnsafeDisplayName { ref id } => {
                write!(
                    f,
                    "symbol '{id}' has a control character in its display name"
                )
            }
            Self::UnsafeSourcePath {
                ref id,
                ref path,
                reason,
            } => write!(
                f,
                "symbol '{id}' has an unsafe source path '{path}': {reason}"
            ),
            Self::UnsortedAliases { ref id } => {
                write!(f, "the aliases of symbol '{id}' are not sorted")
            }
            Self::UnsortedExtensions { ref id } => {
                write!(f, "the extensions of symbol '{id}' are not sorted")
            }
            Self::UnsortedSymbols { ref id } => {
                write!(f, "the symbols are not sorted by id at '{id}'")
            }
        }
    }
}

impl core::error::Error for Error {}

#[inline]
#[must_use]
pub fn escape_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'_' {
            out.push(char::from(byte));
        } else {
            write!(out, "~{byte:02X}").unwrap_or_default();
        }
    }
    out
}

#[inline]
#[must_use]
pub fn extension(key: &str, value: &str) -> Extension {
    Extension {
        key: key.to_owned(),
        value: value.as_bytes().to_vec(),
    }
}

#[inline]
#[must_use]
pub fn is_valid_package(package: &str) -> bool {
    !package.is_empty() && !package.contains(':') && !package.chars().any(char::is_whitespace)
}

#[inline]
#[must_use]
pub fn normalize_text(text: &str) -> String {
    text.replace("\r\n", "\n").trim_end().to_owned()
}

#[inline]
pub fn sorted_shard(
    language: &str,
    package: &str,
    mut symbols: Vec<Symbol>,
) -> Result<DocIr, Error> {
    symbols.sort_by(|left, right| left.id.cmp(&right.id));
    let shard = DocIr {
        language: language.to_owned(),
        package: package.to_owned(),
        symbols,
    };
    validate_shard(&shard)?;
    Ok(shard)
}

#[inline]
pub fn validate_shard(shard: &DocIr) -> Result<(), Error> {
    if shard.language.is_empty() {
        return Err(Error::EmptyLanguage);
    }
    if shard.package.is_empty() {
        return Err(Error::EmptyPackage);
    }
    let prefix = format!("{}:{}:", shard.language, shard.package);
    let mut previous_id: Option<&String> = None;
    for (index, symbol) in shard.symbols.iter().enumerate() {
        validate_symbol(symbol, index, &prefix)?;
        match check_sorted_next(previous_id, &symbol.id) {
            Ok(()) => {}
            Err(OrderViolation::Duplicate) => {
                return Err(Error::DuplicateSymbolId {
                    id: symbol.id.clone(),
                });
            }
            Err(OrderViolation::Unsorted) => {
                return Err(Error::UnsortedSymbols {
                    id: symbol.id.clone(),
                });
            }
        }
        previous_id = Some(&symbol.id);
    }
    validate_alias_collisions(shard)?;
    validate_component_members(shard)
}

fn validate_alias_collisions(shard: &DocIr) -> Result<(), Error> {
    let ids: BTreeSet<&str> = shard
        .symbols
        .iter()
        .map(|symbol| symbol.id.as_str())
        .collect();
    let mut claimed: BTreeMap<&str, &str> = BTreeMap::new();
    for symbol in &shard.symbols {
        let Some(relations) = symbol.relations.as_ref() else {
            continue;
        };
        for alias in &relations.reexported_as {
            let collision = if ids.contains(alias.as_str()) {
                Some(alias.as_str())
            } else {
                claimed.insert(alias.as_str(), symbol.id.as_str())
            };
            if let Some(other) = collision {
                return Err(Error::AliasCollision {
                    id: symbol.id.clone(),
                    alias: alias.clone(),
                    other: other.to_owned(),
                });
            }
        }
    }
    Ok(())
}

fn validate_component_members(shard: &DocIr) -> Result<(), Error> {
    let kind_of = |id: &str| {
        shard
            .symbols
            .iter()
            .find(|symbol| symbol.id == id)
            .map(|symbol| symbol.kind)
    };
    let component = i32::from(proto::SymbolKind::Component);
    let event = i32::from(proto::SymbolKind::Event);
    let slot = i32::from(proto::SymbolKind::Slot);
    for symbol in &shard.symbols {
        let parents: &[String] = symbol
            .relations
            .as_ref()
            .map_or(&[], |relations| relations.member_of.as_slice());
        match symbol.kind {
            kind if kind == component => {
                if let Some(parent) = parents.first() {
                    return Err(Error::OrphanMember {
                        id: symbol.id.clone(),
                        parent: parent.clone(),
                    });
                }
            }
            kind if kind == event || kind == slot => match parents {
                [parent] if kind_of(parent) == Some(component) => {}
                _ => {
                    return Err(Error::OrphanMember {
                        id: symbol.id.clone(),
                        parent: parents.join(","),
                    });
                }
            },
            _ => {}
        }
    }
    Ok(())
}

fn validate_symbol(symbol: &Symbol, index: usize, prefix: &str) -> Result<(), Error> {
    if symbol.id.is_empty() {
        return Err(Error::EmptySymbolId { index });
    }
    if symbol.display_name.chars().any(char::is_control) {
        return Err(Error::UnsafeDisplayName {
            id: symbol.id.clone(),
        });
    }
    if let Some(source) = symbol.source.as_ref()
        && let Some(reason) = reject_reason(&source.file)
    {
        return Err(Error::UnsafeSourcePath {
            id: symbol.id.clone(),
            path: source.file.clone(),
            reason,
        });
    }
    let mut previous: Option<&String> = None;
    for extension in &symbol.extensions {
        match check_sorted_next(previous, &extension.key) {
            Ok(()) => {}
            Err(OrderViolation::Duplicate) => {
                return Err(Error::DuplicateExtension {
                    id: symbol.id.clone(),
                    key: extension.key.clone(),
                });
            }
            Err(OrderViolation::Unsorted) => {
                return Err(Error::UnsortedExtensions {
                    id: symbol.id.clone(),
                });
            }
        }
        previous = Some(&extension.key);
    }
    validate_aliases(symbol, prefix)
}

fn validate_aliases(symbol: &Symbol, prefix: &str) -> Result<(), Error> {
    let Some(relations) = symbol.relations.as_ref() else {
        return Ok(());
    };
    let mut previous: Option<&String> = None;
    for alias in &relations.reexported_as {
        if !alias.starts_with(prefix) || alias.len() == prefix.len() {
            return Err(Error::ForeignAlias {
                id: symbol.id.clone(),
                alias: alias.clone(),
            });
        }
        match check_sorted_next(previous, alias) {
            Ok(()) => {}
            Err(OrderViolation::Duplicate) => {
                return Err(Error::DuplicateAlias {
                    id: symbol.id.clone(),
                    alias: alias.clone(),
                });
            }
            Err(OrderViolation::Unsorted) => {
                return Err(Error::UnsortedAliases {
                    id: symbol.id.clone(),
                });
            }
        }
        previous = Some(alias);
    }
    Ok(())
}

#[inline]
pub fn encode_shard(shard: &DocIr) -> Result<Vec<u8>, Error> {
    encode_with_validation(shard, validate_shard)
}

#[inline]
pub fn decode_shard(bytes: &[u8]) -> Result<DocIr, Error> {
    decode_with_validation(bytes, validate_shard, Error::Decode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message as _;
    use proto::{Param, Relations, Returns, SourceRef, SymbolKind, Visibility};

    #[test]
    fn escape_segment_keeps_word_bytes_and_hex_escapes_the_rest() {
        assert_eq!(escape_segment("Ab_9"), "Ab_9");
        assert_eq!(
            escape_segment("scale(double,double)"),
            "scale~28double~2Cdouble~29"
        );
        assert_eq!(escape_segment("\u{e9}"), "~C3~A9");
    }
    #[test]
    fn segments_escape_every_byte_outside_the_word_set() {
        for (raw, escaped) in [
            ("area", "area"),
            ("empty?", "empty~3F"),
            ("save!", "save~21"),
            ("label=", "label~3D"),
            ("[]", "~5B~5D"),
            ("<=>", "~3C~3D~3E"),
            ("~", "~7E"),
            ("\u{e9}t\u{e9}", "~C3~A9t~C3~A9"),
            ("`", "~60"),
        ] {
            assert_eq!(escape_segment(raw), escaped, "{raw}");
        }
    }

    fn example_shard() -> DocIr {
        DocIr {
            language: "python".to_owned(),
            package: "mylib".to_owned(),
            symbols: vec![Symbol {
                id: "python:mylib:AccountService.create".to_owned(),
                kind: i32::from(SymbolKind::Method),
                signature_text: "def create(self, input: AccountInput) -> Account".to_owned(),
                doc_markdown: "Creates a new account.".to_owned(),
                params: vec![Param {
                    name: "input".to_owned(),
                    r#type: "AccountInput".to_owned(),
                    doc: "Validated input.".to_owned(),
                }],
                returns: Some(Returns {
                    r#type: "Account".to_owned(),
                    doc: "The created account.".to_owned(),
                }),
                examples: vec!["```python\nsvc.create(data)\n```".to_owned()],
                source: Some(SourceRef {
                    file: "src/account.py".to_owned(),
                    line: 42,
                    generated: false,
                }),
                visibility: i32::from(Visibility::Public),
                relations: Some(Relations {
                    member_of: vec!["python:mylib:AccountService".to_owned()],
                    implements: vec![],
                    reexported_as: vec!["python:mylib:create".to_owned()],
                }),
                extensions: vec![],
                display_name: String::new(),
            }],
        }
    }

    #[test]
    fn a_display_name_roundtrips_and_may_be_empty() {
        let mut shard = example_shard();
        shard.symbols[0].display_name = "AccountService#create?".to_owned();
        let bytes = encode_shard(&shard).unwrap();
        assert_eq!(decode_shard(&bytes).unwrap(), shard);
        assert_eq!(encode_shard(&shard).unwrap(), bytes);
        assert_eq!(example_shard().symbols[0].display_name, "");
        drop(encode_shard(&example_shard()).unwrap());
    }

    #[test]
    fn a_display_name_with_a_control_character_is_rejected() {
        for bad in ["Account\nService", "Account\u{7}", "\r", "tab\there"] {
            let mut shard = example_shard();
            shard.symbols[0].display_name = bad.to_owned();
            let expected = Error::UnsafeDisplayName {
                id: "python:mylib:AccountService.create".to_owned(),
            };
            assert_eq!(encode_shard(&shard), Err(expected.clone()), "{bad:?}");
            assert_eq!(
                decode_shard(&shard.encode_to_vec()),
                Err(expected),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn documented_example_roundtrips_byte_identical() {
        let shard = example_shard();
        let bytes = encode_shard(&shard).unwrap();
        assert_eq!(decode_shard(&bytes).unwrap(), shard);
        assert_eq!(encode_shard(&shard).unwrap(), bytes);
    }

    fn symbol_named(name: &str) -> Symbol {
        Symbol {
            id: format!("python:mylib:{name}"),
            kind: i32::from(SymbolKind::Variable),
            visibility: i32::from(Visibility::Public),
            ..Symbol::default()
        }
    }

    #[test]
    fn sorted_shard_orders_symbols_and_reports_an_invalid_shard() {
        let symbols = vec![symbol_named("b"), symbol_named("a")];
        let shard = sorted_shard("python", "mylib", symbols.clone()).unwrap();
        assert_eq!(shard.symbols, [symbol_named("a"), symbol_named("b")]);
        assert_eq!(decode_shard(&encode_shard(&shard).unwrap()), Ok(shard));
        assert_eq!(
            sorted_shard("python", "", symbols),
            Err(Error::EmptyPackage)
        );
        assert_eq!(
            sorted_shard(
                "python",
                "mylib",
                vec![symbol_named("a"), symbol_named("a")]
            ),
            Err(Error::DuplicateSymbolId {
                id: "python:mylib:a".to_owned()
            })
        );
    }

    #[test]
    fn a_package_is_one_non_empty_id_segment() {
        for valid in ["mylib", "a.b", "example.com/m/geo"] {
            assert!(is_valid_package(valid), "{valid:?}");
        }
        for invalid in ["", "a:b", "a b", "a\n"] {
            assert!(!is_valid_package(invalid), "{invalid:?}");
        }
    }

    #[test]
    fn normalize_text_unifies_line_ends_and_drops_trailing_space() {
        assert_eq!(normalize_text("  a\r\nb \r\n\n"), "  a\nb");
    }

    #[test]
    fn a_variable_symbol_roundtrips() {
        let mut shard = example_shard();
        shard.symbols[0].kind = i32::from(SymbolKind::Variable);
        shard.symbols[0].relations = None;
        let bytes = encode_shard(&shard).unwrap();
        let decoded = decode_shard(&bytes).unwrap();
        assert_eq!(decoded.symbols[0].kind(), SymbolKind::Variable);
        assert_eq!(i32::from(SymbolKind::Variable), 13i32);
        assert_eq!(decoded, shard);
    }

    #[test]
    fn encode_and_decode_reject_the_same_invalid_shards() {
        let mut bad_lang = example_shard();
        bad_lang.language.clear();
        assert_eq!(encode_shard(&bad_lang), Err(Error::EmptyLanguage));

        let mut bad_pkg = example_shard();
        bad_pkg.package.clear();
        assert_eq!(encode_shard(&bad_pkg), Err(Error::EmptyPackage));

        let mut bad_id = example_shard();
        bad_id.symbols[0].id.clear();
        assert_eq!(
            encode_shard(&bad_id),
            Err(Error::EmptySymbolId { index: 0 })
        );

        let mut dup = example_shard();
        dup.symbols.push(dup.symbols[0].clone());
        assert_eq!(
            encode_shard(&dup),
            Err(Error::DuplicateSymbolId {
                id: "python:mylib:AccountService.create".to_owned(),
            })
        );

        let mut bad_path = example_shard();
        bad_path.symbols[0].source = Some(SourceRef {
            file: "/home/user/src/account.py".to_owned(),
            line: 42,
            ..SourceRef::default()
        });
        assert_eq!(
            encode_shard(&bad_path),
            Err(Error::UnsafeSourcePath {
                id: "python:mylib:AccountService.create".to_owned(),
                path: "/home/user/src/account.py".to_owned(),
                reason: "path must be workspace-relative, not absolute",
            })
        );

        let raw = bad_id.encode_to_vec();
        assert_eq!(decode_shard(&raw), Err(Error::EmptySymbolId { index: 0 }));
        assert!(matches!(decode_shard(&[0xff; 5]), Err(Error::Decode(_))));
    }

    #[test]
    fn every_unsafe_source_path_is_rejected_with_its_ladder_reason() {
        for (file, reason) in [
            ("", "path must be non-empty"),
            ("/abs/a.py", "path must be workspace-relative, not absolute"),
            ("..\\a.py", "path must use forward slashes"),
            ("a//b.py", "path must have no empty component"),
            ("a/./b.py", "path must have no '.' component"),
            ("../a.py", "path must have no '..' component"),
            ("a/../../b.py", "path must have no '..' component"),
        ] {
            assert_eq!(reject_reason(file), Some(reason), "rung: {file:?}");
            let mut shard = example_shard();
            shard.symbols[0].source = Some(SourceRef {
                file: file.to_owned(),
                line: 42,
                ..SourceRef::default()
            });
            assert_eq!(
                encode_shard(&shard),
                Err(Error::UnsafeSourcePath {
                    id: "python:mylib:AccountService.create".to_owned(),
                    path: file.to_owned(),
                    reason,
                }),
                "source path accepted: {file:?}"
            );
        }
        assert_eq!(reject_reason("src/account.py"), None);
    }

    #[test]
    fn decoding_rejects_a_symbol_whose_source_path_escapes_the_workspace() {
        let mut escaping = example_shard();
        escaping.symbols[0].source = Some(SourceRef {
            file: "../../../etc/passwd".to_owned(),
            line: 1,
            ..SourceRef::default()
        });
        let bytes = escaping.encode_to_vec();
        assert_eq!(
            decode_shard(&bytes),
            Err(Error::UnsafeSourcePath {
                id: "python:mylib:AccountService.create".to_owned(),
                path: "../../../etc/passwd".to_owned(),
                reason: "path must have no '..' component",
            })
        );
    }

    #[test]
    fn extension_keys_must_be_strictly_increasing() {
        let mut shard = example_shard();
        shard.symbols[0].extensions = vec![
            Extension {
                key: "b".to_owned(),
                value: b"2".to_vec(),
            },
            Extension {
                key: "a".to_owned(),
                value: b"1".to_vec(),
            },
        ];
        assert_eq!(
            encode_shard(&shard),
            Err(Error::UnsortedExtensions {
                id: "python:mylib:AccountService.create".to_owned(),
            })
        );

        shard.symbols[0].extensions = vec![
            Extension {
                key: "a".to_owned(),
                value: b"1".to_vec(),
            },
            Extension {
                key: "a".to_owned(),
                value: b"2".to_vec(),
            },
        ];
        assert_eq!(
            encode_shard(&shard),
            Err(Error::DuplicateExtension {
                id: "python:mylib:AccountService.create".to_owned(),
                key: "a".to_owned(),
            })
        );

        shard.symbols[0].extensions = vec![Extension {
            key: "a".to_owned(),
            value: b"1".to_vec(),
        }];
        let bytes = encode_shard(&shard).unwrap();
        assert_eq!(encode_shard(&shard).unwrap(), bytes);
    }

    #[test]
    fn symbols_must_be_strictly_increasing() {
        let mut second = example_shard().symbols[0].clone();
        second.id = "python:mylib:AccountService.delete".to_owned();
        second.relations = None;
        second.source = Some(SourceRef {
            file: "src/account.py".to_owned(),
            line: 84,
            ..SourceRef::default()
        });

        let mut reversed = example_shard();
        reversed.symbols = vec![second.clone(), reversed.symbols.remove(0)];
        assert_eq!(
            encode_shard(&reversed),
            Err(Error::UnsortedSymbols {
                id: "python:mylib:AccountService.create".to_owned(),
            })
        );

        let mut ordered = example_shard();
        ordered.symbols.push(second);
        let bytes = encode_shard(&ordered).unwrap();
        assert_eq!(decode_shard(&bytes).unwrap(), ordered);
        assert_eq!(encode_shard(&ordered).unwrap(), bytes);

        let raw = reversed.encode_to_vec();
        assert_eq!(
            decode_shard(&raw),
            Err(Error::UnsortedSymbols {
                id: "python:mylib:AccountService.create".to_owned(),
            })
        );
    }

    fn component_shard() -> DocIr {
        let mut shard = example_shard();
        let make = |id: &str, kind: SymbolKind, parent: Option<&str>| Symbol {
            id: format!("vue:mylib:{id}"),
            kind: i32::from(kind),
            relations: parent.map(|name| Relations {
                member_of: vec![format!("vue:mylib:{name}")],
                ..Relations::default()
            }),
            ..Symbol::default()
        };
        shard.language = "vue".to_owned();
        shard.symbols = vec![
            make("Button", SymbolKind::Component, None),
            make("Button.event_click", SymbolKind::Event, Some("Button")),
            make("Button.exposed_focus", SymbolKind::Method, Some("Button")),
            make("Button.prop_label", SymbolKind::Property, Some("Button")),
            make("Button.slot_default", SymbolKind::Slot, Some("Button")),
        ];
        shard
    }

    #[test]
    fn a_component_with_all_member_kinds_validates() {
        let shard = component_shard();
        let bytes = encode_shard(&shard).unwrap();
        assert_eq!(decode_shard(&bytes).unwrap(), shard);
    }

    #[test]
    fn events_and_slots_need_a_component_parent() {
        let mut orphan = component_shard();
        orphan.symbols[1].relations = None;
        assert_eq!(
            encode_shard(&orphan),
            Err(Error::OrphanMember {
                id: "vue:mylib:Button.event_click".to_owned(),
                parent: String::new(),
            })
        );
        let mut wrong = component_shard();
        wrong.symbols[0].kind = i32::from(SymbolKind::Class);
        assert!(matches!(
            encode_shard(&wrong),
            Err(Error::OrphanMember { .. })
        ));
    }

    #[test]
    fn a_component_cannot_be_a_member() {
        let mut shard = component_shard();
        shard.symbols[0].relations = Some(Relations {
            member_of: vec!["vue:mylib:Other".to_owned()],
            ..Relations::default()
        });
        assert_eq!(
            encode_shard(&shard),
            Err(Error::OrphanMember {
                id: "vue:mylib:Button".to_owned(),
                parent: "vue:mylib:Other".to_owned(),
            })
        );
    }

    #[test]
    fn reexport_aliases_must_be_sorted_unique_and_in_the_shard() {
        let mut shard = example_shard();
        let relations_0 = shard.symbols[0].relations.as_mut().unwrap();
        relations_0.reexported_as = vec!["python:mylib:b".to_owned(), "python:mylib:a".to_owned()];
        assert_eq!(
            encode_shard(&shard),
            Err(Error::UnsortedAliases {
                id: "python:mylib:AccountService.create".to_owned(),
            })
        );

        let relations_1 = shard.symbols[0].relations.as_mut().unwrap();
        relations_1.reexported_as = vec!["python:mylib:a".to_owned(), "python:mylib:a".to_owned()];
        assert_eq!(
            encode_shard(&shard),
            Err(Error::DuplicateAlias {
                id: "python:mylib:AccountService.create".to_owned(),
                alias: "python:mylib:a".to_owned(),
            })
        );

        for foreign in ["python:other:a", "rust:mylib:a", "python:mylib:"] {
            let relations_2 = shard.symbols[0].relations.as_mut().unwrap();
            relations_2.reexported_as = vec![foreign.to_owned()];
            assert_eq!(
                encode_shard(&shard),
                Err(Error::ForeignAlias {
                    id: "python:mylib:AccountService.create".to_owned(),
                    alias: foreign.to_owned(),
                }),
                "alias accepted: {foreign}"
            );
        }

        let relations_3 = shard.symbols[0].relations.as_mut().unwrap();
        relations_3.reexported_as = vec!["python:mylib:a".to_owned(), "python:mylib:b".to_owned()];
        let bytes = encode_shard(&shard).unwrap();
        assert_eq!(decode_shard(&bytes).unwrap(), shard);
    }

    #[test]
    fn an_alias_may_not_equal_another_symbols_id_or_alias() {
        let mut shard = example_shard();
        let mut other = shard.symbols[0].clone();
        other.id = "python:mylib:create".to_owned();
        other.relations = None;
        shard.symbols.push(other);
        assert_eq!(
            encode_shard(&shard),
            Err(Error::AliasCollision {
                id: "python:mylib:AccountService.create".to_owned(),
                alias: "python:mylib:create".to_owned(),
                other: "python:mylib:create".to_owned(),
            })
        );

        let mut second = example_shard();
        let mut extra = second.symbols[0].clone();
        extra.id = "python:mylib:other".to_owned();
        second.symbols.push(extra);
        assert_eq!(
            encode_shard(&second),
            Err(Error::AliasCollision {
                id: "python:mylib:other".to_owned(),
                alias: "python:mylib:create".to_owned(),
                other: "python:mylib:AccountService.create".to_owned(),
            })
        );

        second.symbols[1].relations.as_mut().unwrap().reexported_as =
            vec!["python:mylib:other_alias".to_owned()];
        let bytes = encode_shard(&second).unwrap();
        assert_eq!(decode_shard(&bytes).unwrap(), second);
    }
}
