use core::error::Error;
use dx_test_scratch::write_file;
use std::fs;
use std::path::Path;

use documentation_ir::encode_shard;
use documentation_ir::proto::{DocIr, Relations, Symbol};

use super::{
    ArgsError, CheckError, Inputs, anchor_name, check, first_field, has_empty_link_target,
    inline_targets, link_targets, parse_args, resolve_route, source_path, split_reference, tidy,
    usage,
};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(ToString::to_string).collect()
}

fn write_shard(dir: &Path, ids: &[&str]) {
    let shard = DocIr {
        language: "rust".to_owned(),
        package: "demo".to_owned(),
        symbols: ids
            .iter()
            .map(|id| Symbol {
                id: id.to_string(),
                ..Symbol::default()
            })
            .collect(),
    };
    let bytes = encode_shard(&shard).expect("encode");
    fs::write(dir.join("shard.ir.pb"), bytes).expect("write");
}

fn inputs(dir: &Path) -> Inputs {
    let named = |name: &str| dir.join(name).to_string_lossy().into_owned();
    Inputs {
        api: Some(named("api.md")),
        book: Some(named("book.toml")),
        data: vec![],
        prose: vec![named("guide.md")],
        records: None,
        shards: vec![named("shard.ir.pb")],
    }
}

#[test]
fn an_anchor_matches_mdbook_ids() {
    assert_eq!(anchor_name("## Getting Started"), "getting-started");
    assert_eq!(anchor_name("# A/B and C"), "ab-and-c");
    assert_eq!(anchor_name("### Spaced -- Out"), "spaced----out");
    assert_eq!(anchor_name("#  Trim  Me  "), "trim--me");
    assert_eq!(anchor_name("## rust_library"), "rust_library");
    assert_eq!(anchor_name("## `--here`"), "--here");
    assert_eq!(
        anchor_name("## \u{4e2d}\u{6587} Stra\u{df}e"),
        "\u{4e2d}\u{6587}-stra\u{df}e"
    );
    assert_eq!(anchor_name("## \u{dc}n\u{ef}code"), "\u{dc}n\u{ef}code");
}

#[test]
fn an_empty_link_target_is_recognised() {
    assert!(has_empty_link_target("See [gone]()."));
    assert!(!has_empty_link_target("See [gone](here.md)."));
    assert!(!has_empty_link_target("a ] b ( c )"));
}

#[test]
fn every_inline_target_on_a_line_is_found() {
    let found = inline_targets("[a](one.md) and [b](two.md)");
    assert_eq!(found, vec!["one.md".to_owned(), "two.md".to_owned()]);
}

#[test]
fn a_reference_definition_yields_its_target() {
    let line = "[symbol]: api/python/demo/Thing.create.md";
    assert_eq!(
        split_reference(line).map(|(_, rest)| rest.trim_start()),
        Some("api/python/demo/Thing.create.md")
    );
    assert_eq!(split_reference("not a definition"), None);
}

#[test]
fn titles_are_tidied_the_way_the_checker_expects() {
    assert_eq!(tidy("  <api.md>  "), "api.md");
    assert_eq!(tidy("\"quoted\""), "");
    assert_eq!(tidy("a b"), "a b");
}

#[test]
fn only_the_first_space_delimited_field_survives() {
    assert_eq!(first_field("api.md \"title here\""), "api.md");
    assert_eq!(first_field(""), "");
}

#[test]
fn routes_resolve_against_the_directory_of_the_page() {
    assert_eq!(resolve_route("a.md", "b.md").as_deref(), Some("b.md"));
    assert_eq!(
        resolve_route("a.md", "./cli/x.md").as_deref(),
        Some("cli/x.md")
    );
    assert_eq!(
        resolve_route("cli/a.md", "../b.md").as_deref(),
        Some("b.md")
    );
    assert_eq!(
        resolve_route("cli/a.md", "x.md").as_deref(),
        Some("cli/x.md")
    );
    assert_eq!(resolve_route("a.md", "../b.md"), None);
    assert_eq!(resolve_route("cli/a.md", "../../b.md"), None);
    assert_eq!(resolve_route("a.md", "/b.md"), None);
}

#[test]
fn the_required_arguments_are_checked_in_order() {
    let error = |argv: &[&str]| parse_args(&args(argv)).unwrap_err();
    let unknown = error(&["--nope", "x"]);
    assert_eq!(unknown.to_string(), "unknown argument '--nope'");
    assert!(matches!(unknown, ArgsError::Unknown { .. }), "{unknown:?}");
    let missing = error(&["--book"]);
    assert_eq!(missing.to_string(), "--book needs a FILE");
    assert!(
        matches!(missing, ArgsError::MissingValue { .. }),
        "{missing:?}"
    );
    for (argv, flag) in [
        (&["--api", "api.md"][..], "--book"),
        (&["--book", "b", "--api", "a"][..], "--shard"),
        (
            &["--book", "b", "--api", "a", "--shard", "s"][..],
            "--prose",
        ),
    ] {
        let required = error(argv);
        assert_eq!(required.to_string(), format!("{flag} FILE is required"));
        let line = usage();
        let mandatory = line.split(" [").next().unwrap_or_default();
        assert!(mandatory.contains(flag), "{flag}: {line}");
        assert!(
            matches!(required, ArgsError::Required { flag: named, .. } if named == flag),
            "{required:?}"
        );
    }
}

#[test]
fn a_shard_without_symbols_names_no_symbols() {
    let guard = dx_test_scratch::tempdir("empty-ids");
    let dir = guard.path();
    write_file(dir, "book.toml", "title = \"demo\"\n");
    write_file(dir, "api.md", "# API\n");
    write_shard(dir, &[]);
    write_file(dir, "guide.md", "# Guide\n");
    let error = check(&inputs(dir)).unwrap_err();
    assert!(matches!(error, CheckError::NoSymbols), "{error:?}");
    assert_eq!(error.to_string(), "shard names no symbols");
}

#[test]
fn a_shard_that_does_not_decode_is_refused() {
    let guard = dx_test_scratch::tempdir("bad-shard");
    let dir = guard.path();
    write_file(dir, "book.toml", "title = \"demo\"\n");
    write_file(dir, "api.md", "# API\n");
    write_file(dir, "shard.ir.pb", "not a shard\n");
    write_file(dir, "guide.md", "# Guide\n");
    let error = check(&inputs(dir)).unwrap_err();
    assert!(
        matches!(error, CheckError::InvalidShard { ref path, .. } if path.ends_with("shard.ir.pb")),
        "{error:?}"
    );
    assert!(
        error.to_string().contains("is not a valid DocIr shard"),
        "{error}"
    );
}

fn anchor_site(dir: &Path, guide_links: &str) -> Result<(), CheckError> {
    write_file(dir, "book.toml", "title = \"demo\"\n");
    write_file(
        dir,
        "api.md",
        "# API Reference\n\n## rust_library\n\n- [`demo::T`](api/rust/demo/T.md)\n",
    );
    write_shard(dir, &["rust:demo:T"]);
    write_file(
        dir,
        "guide.md",
        &format!("# Guide\n\n## `--here`\n\n## 中文\n\n{guide_links}\n"),
    );
    check(&inputs(dir))
}

#[test]
fn an_anchor_with_underscores_or_dashes_resolves() {
    let guard = dx_test_scratch::tempdir("anchor-ok");
    let result = anchor_site(guard.path(), "[a](api.md#rust_library) [b](#--here)");
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn a_fragment_without_underscores_is_dangling() {
    let guard = dx_test_scratch::tempdir("frag-bad");
    let error = anchor_site(guard.path(), "[a](api.md#dxrustcrate)").unwrap_err();
    assert!(
        matches!(error, CheckError::DanglingFragment { .. }),
        "{error:?}"
    );
    assert_eq!(error.to_string(), "dangling fragment 'api.md#dxrustcrate'");
}

#[test]
fn a_collapsed_dash_anchor_is_dangling() {
    let guard = dx_test_scratch::tempdir("anchor-bad");
    let error = anchor_site(guard.path(), "[a](#-here)").unwrap_err();
    assert!(
        matches!(error, CheckError::DanglingAnchor { .. }),
        "{error:?}"
    );
    assert_eq!(error.to_string(), "dangling anchor '#-here'");
}

#[test]
fn a_fragment_of_the_wrong_case_is_dangling() {
    let guard = dx_test_scratch::tempdir("frag-case");
    let error = anchor_site(guard.path(), "[a](api.md#DX_RUST_CRATE)").unwrap_err();
    assert!(
        matches!(error, CheckError::DanglingFragment { .. }),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "dangling fragment 'api.md#DX_RUST_CRATE'"
    );
}

#[test]
fn a_percent_encoded_anchor_resolves() {
    let guard = dx_test_scratch::tempdir("anchor-pct");
    let result = anchor_site(guard.path(), "[a](#%E4%B8%AD%E6%96%87)");
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn a_site_with_nothing_linked_holds_together() {
    let guard = dx_test_scratch::tempdir("plain");
    let dir = guard.path();
    write_file(dir, "book.toml", "title = \"demo\"\n");
    write_file(
        dir,
        "api.md",
        "# API Reference\n\n- [`demo::T`](api/rust/demo/T.md)\n",
    );
    write_shard(dir, &["rust:demo:T"]);
    write_file(dir, "guide.md", "# Guide\n\nPlain prose with no links.\n");
    let result = check(&inputs(dir));
    assert!(result.is_ok(), "{result:?}");
}

fn refusal(prose: &[&str], data: &[&str], files: &[(&str, &str)]) -> String {
    let guard = dx_test_scratch::tempdir("refusal");
    let dir = guard.path();
    write_file(dir, "book.toml", "[book]\ntitle = \"demo\"\n");
    write_file(
        dir,
        "api.md",
        "# API Reference\n\n- [`Circle::area`](api/rust/docs_fixture/shapes.Circle.area.md)\n",
    );
    write_shard(dir, &["rust:docs_fixture:shapes.Circle.area"]);
    write_file(dir, "guide.md", "# Guide\n\n## Getting Started\n\nText.\n");
    for &(path, text) in files {
        write_file(dir, path, text);
    }
    let root = format!("{}/", dir.to_string_lossy().replace('\\', "/"));
    let under = |names: &[&str]| -> Vec<String> {
        names.iter().map(|name| format!("{root}{name}")).collect()
    };
    let inputs = Inputs {
        data: under(data),
        prose: under(prose),
        ..inputs(dir)
    };
    check(&inputs)
        .err()
        .map(|error| error.to_string().replace(&root, ""))
        .unwrap_or_default()
}

#[test]
fn every_link_form_a_real_site_uses_resolves() {
    let guide = "# Guide\n\n## Getting Started\n\n\
         [API index](api.md)\n\
         [summary](SUMMARY.md)\n\
         [the symbol page](api/rust/docs_fixture/shapes.Circle.area.md)\n\
         [another guide](other.md)\n\
         [a directory](cli/)\n\
         [an anchor](#getting-started)\n\
         [a fragment](other.md#usage)\n\
         [remote](https://example.com/docs)\n\
         [mail](mailto:docs@example.com)\n\
         [reference style][symbol]\n";
    let refused = refusal(
        &["guide.md", "other.md", "cli/README.md", "symbol.md"],
        &["LICENSE"],
        &[
            ("guide.md", guide),
            ("other.md", "# Other\n\n## Usage\n\nText.\n"),
            ("cli/README.md", "# CLI\n\n[the licence](../LICENSE)\n"),
            ("LICENSE", "Apache 2.0\n"),
            (
                "symbol.md",
                "# Symbols\n\n[symbol]: api/rust/docs_fixture/shapes.Circle.area.md\n",
            ),
        ],
    );
    assert_eq!(refused, "");
}

#[test]
fn a_broken_site_is_refused_with_the_part_named() {
    type Files<'text> = &'text [(&'text str, &'text str)];
    let guide_only: &[&str] = &["guide.md"];
    let cases: &[(&[&str], Files<'_>, &str)] = &[
        (
            guide_only,
            &[("guide.md", "# Guide\n\nSee [gone](missing.md).\n")],
            "dangling link 'missing.md'",
        ),
        (
            guide_only,
            &[(
                "guide.md",
                "# Guide\n\nSee [gone](api/rust/docs_fixture/shapes.Circle.gone.md).\n",
            )],
            "dangling link 'api/rust/docs_fixture/shapes.Circle.gone.md'",
        ),
        (
            guide_only,
            &[(
                "guide.md",
                "# Guide\n\nSee [gone][ref].\n\n[ref]: missing.md\n",
            )],
            "dangling link 'missing.md'",
        ),
        (
            guide_only,
            &[("guide.md", "# Guide\n\nSee [gone](#nothing-here).\n")],
            "dangling anchor '#nothing-here'",
        ),
        (
            guide_only,
            &[(
                "guide.md",
                "# Guide\n\nSee [gone](guide.md#nothing-here).\n",
            )],
            "dangling fragment 'guide.md#nothing-here'",
        ),
        (
            guide_only,
            &[("guide.md", "# Guide\n\nSee [gone]().\n")],
            "empty link target",
        ),
        (
            guide_only,
            &[("book.toml", "[book]\nauthors = [\"rules_dx\"]\n")],
            "book has no title",
        ),
        (
            guide_only,
            &[("api.md", "# API Reference\n")],
            "missing API page for rust:docs_fixture:shapes.Circle.area",
        ),
        (
            &["guide.md", "other.md"],
            &[("other.md", "No title here.\n")],
            "prose missing title 'other.md'",
        ),
        (
            &["docs/a/guide.md", "docs/b/setup.md"],
            &[
                ("docs/a/guide.md", "# Guide\n\n[setup](setup.md)\n"),
                ("docs/b/setup.md", "# Setup\n"),
            ],
            "dangling link 'setup.md'",
        ),
        (
            &["docs/guide.md", "docs/README.md", "top.md"],
            &[
                ("docs/guide.md", "# Guide\n\n[top](../README.md)\n"),
                ("docs/README.md", "# Docs\n"),
                ("top.md", "# Top\n"),
            ],
            "dangling link '../README.md'",
        ),
        (
            &["guide.md", "other.md", "third.md"],
            &[
                ("guide.md", "# Guide\n\n[x](other.md#install)\n"),
                ("other.md", "# Other\n"),
                ("third.md", "# Third\n\n## Install\n"),
            ],
            "dangling fragment 'other.md#install'",
        ),
    ];
    for &(prose, files, want) in cases {
        assert_eq!(refusal(prose, &[], files), want, "{files:?}");
    }
}

#[test]
fn a_reexport_without_its_own_api_page_is_refused() {
    let guard = dx_test_scratch::tempdir("reexport");
    let dir = guard.path();
    write_file(dir, "book.toml", "title = \"demo\"\n");
    write_file(
        dir,
        "api.md",
        "# API\n\n- [`demo::T`](api/rust/demo/T.md)\n",
    );
    write_file(dir, "guide.md", "# Guide\n");
    let shard = DocIr {
        language: "rust".to_owned(),
        package: "demo".to_owned(),
        symbols: vec![Symbol {
            id: "rust:demo:T".to_owned(),
            relations: Some(Relations {
                reexported_as: vec!["rust:demo:U".to_owned()],
                ..Relations::default()
            }),
            ..Symbol::default()
        }],
    };
    fs::write(
        dir.join("shard.ir.pb"),
        encode_shard(&shard).expect("encode"),
    )
    .expect("write");
    let error = check(&inputs(dir)).unwrap_err();
    assert_eq!(error.to_string(), "missing API page for rust:demo:U");
}

#[test]
fn each_unreadable_input_is_reported_with_its_path() {
    for missing in [
        "book.toml",
        "api.md",
        "guide.md",
        "shard.ir.pb",
        "records.json",
    ] {
        let guard = dx_test_scratch::tempdir("unreadable");
        let dir = guard.path();
        write_file(dir, "book.toml", "title = \"demo\"\n");
        write_file(
            dir,
            "api.md",
            "# API\n\n- [`demo::T`](api/rust/demo/T.md)\n",
        );
        write_shard(dir, &["rust:demo:T"]);
        write_file(dir, "guide.md", "# Guide\n");
        write_file(dir, "records.json", "[]");
        fs::remove_file(dir.join(missing)).expect("remove");
        let mut inputs = inputs(dir);
        inputs.records = Some(dir.join("records.json").to_string_lossy().into_owned());
        let error = check(&inputs).unwrap_err();
        let CheckError::Read(ref read) = error else {
            panic!("{missing}: {error:?}");
        };
        assert_eq!(read.path(), dir.join(missing), "{error}");
        assert!(Error::source(&error).is_some(), "{missing}: {error:?}");
    }
}

fn records_site(dir: &Path, records: &str) -> Result<(), CheckError> {
    write_file(dir, "book.toml", "title = \"demo\"\n");
    write_file(
        dir,
        "api.md",
        "# API\n\n- [`demo::T`](api/rust/demo/T.md)\n",
    );
    write_shard(dir, &["rust:demo:T"]);
    write_file(dir, "guide.md", "# Guide\n");
    write_file(dir, "records.json", records);
    let mut inputs = inputs(dir);
    inputs.records = Some(dir.join("records.json").to_string_lossy().into_owned());
    check(&inputs)
}

#[test]
fn a_search_record_url_must_resolve_to_a_rendered_page() {
    let good = "[{\"url\": \"api/rust/demo/T.html\", \"title\": \"demo::T\"}]";
    let ok_guard = dx_test_scratch::tempdir("records-ok");
    let result = records_site(ok_guard.path(), good);
    assert!(result.is_ok(), "{result:?}");
    let bad = "[{\"title\": \"x\", \"url\": \"api/rust/demo/Gone.html\"}]";
    let bad_guard = dx_test_scratch::tempdir("records-bad");
    let error = records_site(bad_guard.path(), bad).unwrap_err();
    assert!(
        matches!(error, CheckError::RecordUrl { ref url } if url == "api/rust/demo/Gone.html"),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "search record url 'api/rust/demo/Gone.html' has no rendered page"
    );
}

#[test]
fn links_inside_a_code_fence_are_not_checked() {
    let text = "[a](a.md)\n```powershell\n[Environment]::Set('x')\n[b](b.md)\n```\n[c](c.md)\n";
    let found = link_targets(&["guide.md".to_owned()], &[text.to_owned()], "");
    let targets: Vec<&str> = found.iter().map(|pair| pair.1.as_str()).collect();
    assert_eq!(targets, ["a.md", "c.md"]);
}

#[test]
fn generated_pages_route_like_source_pages() {
    assert_eq!(
        source_path("bazel-out/k8-fastbuild/bin/docs/support-matrix.md"),
        "docs/support-matrix.md"
    );
    assert_eq!(source_path("docs/tutorial.md"), "docs/tutorial.md");
}
