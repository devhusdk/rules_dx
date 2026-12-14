#[cfg(test)]
mod tests {
    use super::*;

    fn argv_of(parts: &[&str]) -> Vec<String> {
        parts.iter().map(ToString::to_string).collect()
    }

    fn argv_for(kind: &str, count: usize) -> Vec<String> {
        let mut argv = argv_of(&[PROG, kind]);
        argv.extend((0..count).map(|i| format!("a{i}")));
        argv
    }

    #[test]
    fn arity_is_checked_per_kind() {
        for (name, exact, longest) in [("notice", 4, 9), ("inventory", 4, 5)] {
            assert!(parse(&argv_for(name, exact)).is_ok(), "{name} exact");
            assert!(parse(&argv_for(name, longest)).is_ok(), "{name} longest");
            for count in [0, exact - 1] {
                assert_eq!(
                    parse(&argv_for(name, count)),
                    Err(ParseError::Arity {
                        name,
                        usage: spec_for(name).expect("kind").usage,
                    }),
                    "{name} {count}"
                );
            }
        }
        assert!(parse(&argv_for("inventory", 6)).is_err(), "inventory long");
    }

    #[test]
    fn every_kind_in_the_table_is_reachable() {
        for spec in KINDS {
            assert_eq!(spec_for(spec.name).map(|found| found.kind), Some(spec.kind));
            assert!(all_kinds_usage().contains(spec.usage));
        }
    }

    #[test]
    fn notice_keeps_texts_in_order() {
        let single = parse(&argv_of(&[
            PROG,
            "notice",
            "manifest",
            "out",
            "//demo:root",
            "a.txt",
        ]));
        assert_eq!(
            single,
            Ok(Invocation::Notice {
                manifest: PathBuf::from("manifest"),
                dst: PathBuf::from("out"),
                root: "//demo:root".to_owned(),
                texts: vec![PathBuf::from("a.txt")],
                runtimes: None,
            })
        );
        let Ok(Invocation::Notice { texts, .. }) = parse(&argv_of(&[
            PROG,
            "notice",
            "manifest",
            "out",
            "//demo:root",
            "a.txt",
            "b.txt",
        ])) else {
            panic!("multi-text notice argv parses");
        };
        assert_eq!(texts, vec![PathBuf::from("a.txt"), PathBuf::from("b.txt")]);
    }

    #[test]
    fn notice_reads_the_runtimes_flag() {
        let Ok(Invocation::Notice {
            runtimes, texts, ..
        }) = parse(&argv_of(&[
            PROG,
            "notice",
            "manifest",
            "out",
            "//demo:root",
            "--runtimes=r.json",
            "a.txt",
        ]))
        else {
            panic!("notice with runtimes parses");
        };
        assert_eq!(runtimes, Some(PathBuf::from("r.json")));
        assert_eq!(texts, vec![PathBuf::from("a.txt")]);
    }

    #[test]
    fn notice_text_lists_expand_in_order() {
        let dir = dx_test_scratch::tempdir("dx-release-");
        let list = dir.path().join("texts.txt");
        std::fs::write(&list, "a.txt\n\nb.txt\n").expect("list");
        let texts = vec![
            PathBuf::from(format!("@{}", list.display())),
            PathBuf::from("c.txt"),
        ];
        assert_eq!(
            expand_text_lists(&texts).expect("expand"),
            vec![
                PathBuf::from("a.txt"),
                PathBuf::from("b.txt"),
                PathBuf::from("c.txt")
            ]
        );
    }

    #[test]
    fn unreadable_text_lists_and_inventories_keep_their_errors() {
        let dir = dx_test_scratch::tempdir("dx-release-");
        let missing = dir.path().join("missing.txt");
        let error = execute(&Invocation::Notice {
            manifest: dir.path().join("inventory.txt"),
            dst: dir.path().join("NOTICE"),
            root: "//demo:root".to_owned(),
            texts: vec![PathBuf::from(format!("@{}", missing.display()))],
            runtimes: None,
        })
        .expect_err("missing list");
        assert!(matches!(error, ToolError::TextList(_)), "{error:?}");
        assert!(error.to_string().starts_with("cannot read "), "{error}");

        let shipped = dir.path().join("shipped.json");
        std::fs::write(&shipped, "{}").expect("shipped");
        let inventory_error = execute(&Invocation::Inventory {
            shipped: dir.path().join("absent.json"),
            licenses: shipped,
            dst: dir.path().join("manifest.txt"),
            texts: dir.path().join("texts"),
            runtimes: None,
        })
        .expect_err("missing shipped file");
        assert!(
            matches!(inventory_error, ToolError::Inventory(InventoryError::Io(_))),
            "{inventory_error:?}"
        );
        assert!(
            inventory_error.to_string().starts_with("cannot read "),
            "{inventory_error}"
        );
    }

    #[test]
    fn inventory_keeps_all_fields() {
        assert_eq!(
            parse(&argv_of(&[
                PROG,
                "inventory",
                "shipped.json",
                "license.toml",
                "manifest.txt",
                "texts",
                "runtimes.json"
            ])),
            Ok(Invocation::Inventory {
                shipped: PathBuf::from("shipped.json"),
                licenses: PathBuf::from("license.toml"),
                dst: PathBuf::from("manifest.txt"),
                texts: PathBuf::from("texts"),
                runtimes: Some(PathBuf::from("runtimes.json")),
            })
        );
    }

    #[test]
    fn unknown_kind_or_bad_arity_exits_one() {
        assert_eq!(parse(&argv_of(&[PROG])), Err(ParseError::UnknownKind));
        assert_eq!(parse(&argv_of(&[])), Err(ParseError::UnknownKind));
        assert_eq!(
            parse(&argv_of(&[PROG, "spdx"])),
            Err(ParseError::UnknownKind)
        );
        assert_eq!(notice_tool_run(&argv_of(&[])), 1i32);
        assert_eq!(notice_tool_run(&argv_of(&[PROG, "nope", "a", "b"])), 1i32);
        for spec in KINDS {
            assert_eq!(
                notice_tool_run(&argv_for(spec.name, 0)),
                1i32,
                "{}",
                spec.name
            );
        }
    }

    #[test]
    fn missing_input_exits_one() {
        for argv in [
            argv_of(&[
                PROG,
                "notice",
                "/definitely/missing/inventory.txt",
                "/definitely/missing/NOTICE",
                "//demo:root",
                "/definitely/missing/a.txt",
            ]),
            argv_of(&[
                PROG,
                "inventory",
                "/definitely/missing/shipped.json",
                "/definitely/missing/license.toml",
                "/definitely/missing/manifest.txt",
                "/definitely/missing/texts",
            ]),
        ] {
            assert_eq!(notice_tool_run(&argv), 1i32, "{argv:?}");
        }
    }
}
use alloc::fmt;
use std::path::{Path, PathBuf};

use dx_atomic_fs::path_io::{self, PathIoError};

use crate::inventory::InventoryError;

const PROG: &str = "notice_tool";

const KINDS: &[KindSpec] = &[
    KindSpec {
        kind: Kind::Notice,
        name: "notice",
        usage: "<manifest> <out> <root> [--runtimes=<runtimes.json>] <text|@list> [<text|@list> ...]",
        min: 4,
        max: None,
    },
    KindSpec {
        kind: Kind::Inventory,
        name: "inventory",
        usage: "<shipped.json> <license.toml> <manifest> <texts_dir> [<runtimes.json>]",
        min: 4,
        max: Some(5),
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Inventory,
    Notice,
}

struct KindSpec {
    kind: Kind,
    max: Option<usize>,
    min: usize,
    name: &'static str,
    usage: &'static str,
}

#[derive(Debug, PartialEq, Eq)]
enum Invocation {
    Inventory {
        dst: PathBuf,
        licenses: PathBuf,
        runtimes: Option<PathBuf>,
        shipped: PathBuf,
        texts: PathBuf,
    },
    Notice {
        dst: PathBuf,
        manifest: PathBuf,
        root: String,
        runtimes: Option<PathBuf>,
        texts: Vec<PathBuf>,
    },
}

impl Invocation {
    fn dst(&self) -> &Path {
        match *self {
            Self::Notice { ref dst, .. } | Self::Inventory { ref dst, .. } => dst,
        }
    }

    const fn kind_name(&self) -> &'static str {
        match *self {
            Self::Notice { .. } => "notice",
            Self::Inventory { .. } => "inventory",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ParseError {
    Arity {
        name: &'static str,
        usage: &'static str,
    },
    UnknownKind,
}

#[derive(Debug)]
enum ToolError {
    Inventory(InventoryError),
    Notice(crate::NoticeError),
    TextList(PathIoError),
}

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::TextList(ref source) => write!(f, "{source}"),
            Self::Inventory(ref source) => write!(f, "{source}"),
            Self::Notice(ref source) => write!(f, "{source}"),
        }
    }
}

impl core::error::Error for ToolError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match *self {
            Self::TextList(ref source) => Some(source),
            Self::Inventory(ref source) => Some(source),
            Self::Notice(ref source) => Some(source),
        }
    }
}

fn spec_for(name: &str) -> Option<&'static KindSpec> {
    KINDS.iter().find(|spec| spec.name == name)
}

fn parse(argv: &[String]) -> Result<Invocation, ParseError> {
    let spec = argv
        .get(1)
        .and_then(|name| spec_for(name))
        .ok_or(ParseError::UnknownKind)?;
    let rest = argv.get(2..).ok_or(ParseError::UnknownKind)?;
    let arity_error = || ParseError::Arity {
        name: spec.name,
        usage: spec.usage,
    };
    if rest.len() < spec.min || spec.max.is_some_and(|max| rest.len() > max) {
        return Err(arity_error());
    }
    Ok(match spec.kind {
        Kind::Notice => {
            let [manifest, dst, root, third, ..] = rest else {
                return Err(arity_error());
            };
            let runtimes = third.strip_prefix("--runtimes=").map(PathBuf::from);
            let texts_from = if runtimes.is_some() { 4 } else { 3 };
            Invocation::Notice {
                manifest: PathBuf::from(manifest),
                dst: PathBuf::from(dst),
                root: root.clone(),
                texts: rest
                    .get(texts_from..)
                    .unwrap_or(&[])
                    .iter()
                    .map(PathBuf::from)
                    .collect(),
                runtimes,
            }
        }
        Kind::Inventory => {
            let [shipped, licenses, dst, texts, extra @ ..] = rest else {
                return Err(arity_error());
            };
            Invocation::Inventory {
                shipped: PathBuf::from(shipped),
                licenses: PathBuf::from(licenses),
                dst: PathBuf::from(dst),
                texts: PathBuf::from(texts),
                runtimes: extra.first().map(PathBuf::from),
            }
        }
    })
}

fn all_kinds_usage() -> String {
    KINDS
        .iter()
        .map(|spec| format!("{PROG} {} {}", spec.name, spec.usage))
        .collect::<Vec<_>>()
        .join("\n       ")
}

fn usage_for(error: &ParseError) -> i32 {
    match *error {
        ParseError::UnknownKind => crate::bin_error(format!("usage: {}", all_kinds_usage())),
        ParseError::Arity { name, usage } => crate::bin_usage(&format!("{PROG} {name}"), usage),
    }
}

fn expand_text_lists(texts: &[PathBuf]) -> Result<Vec<PathBuf>, PathIoError> {
    let mut out = Vec::with_capacity(texts.len());
    for text in texts {
        match text.to_str().and_then(|text| text.strip_prefix('@')) {
            Some(list) => {
                let body = path_io::read_to_string(Path::new(list))?;
                out.extend(
                    body.lines()
                        .filter(|line| !line.is_empty())
                        .map(PathBuf::from),
                );
            }
            None => out.push(text.clone()),
        }
    }
    Ok(out)
}

fn execute(invocation: &Invocation) -> Result<(), ToolError> {
    match invocation {
        Invocation::Notice {
            manifest,
            dst,
            root,
            texts,
            runtimes,
        } => {
            let texts = expand_text_lists(texts).map_err(ToolError::TextList)?;
            crate::write_notice(manifest, dst, root, &texts, runtimes.as_deref())
                .map_err(ToolError::Notice)
        }
        Invocation::Inventory {
            shipped,
            licenses,
            dst,
            texts,
            runtimes,
        } => crate::inventory::write_inventory(shipped, licenses, dst, texts, runtimes.as_deref())
            .map_err(ToolError::Inventory),
    }
}

#[must_use]
#[inline]
pub fn notice_tool_run(argv: &[String]) -> i32 {
    let invocation = match parse(argv) {
        Ok(invocation) => invocation,
        Err(error) => return usage_for(&error),
    };
    match execute(&invocation) {
        Ok(()) => 0,
        Err(error) => crate::bin_cannot_write(
            &format!("{PROG} {}", invocation.kind_name()),
            invocation.dst(),
            error,
        ),
    }
}
