use super::*;
use core::fmt::Write as _;
use dx_error::ErrorKind;
use dx_testing::cli::strings;

fn marker(kind: &str) -> String {
    ["LCOV", "_EXCL", kind].concat()
}

fn manifest(text: &str) -> SourceManifest {
    parse_source_manifest(text).unwrap()
}

fn sources(files: &[(&str, &str)]) -> impl Fn(&str) -> Result<String, LcovError> + use<> {
    let entries: BTreeMap<String, String> = files
        .iter()
        .map(|&(path, text)| (path.to_owned(), text.to_owned()))
        .collect();
    move |path| {
        entries.get(path).cloned().ok_or_else(|| LcovError::Io {
            message: format!("no such fixture: {path}"),
        })
    }
}

fn blank_sources() -> impl Fn(&str) -> Result<String, LcovError> {
    |_| Ok(String::new())
}

fn sources_with_code() -> impl Fn(&str) -> Result<String, LcovError> {
    |_| Ok("fn a() {}\n".to_owned())
}

fn lcov(path: &str, lines: &[(u32, u64)]) -> String {
    let mut out = format!("SF:{path}\n");
    for &(line, count) in lines {
        writeln!(out, "DA:{line},{count}").unwrap();
    }
    out.push_str("end_of_record\n");
    out
}

fn excluded_source() -> String {
    format!(
        "// {} - reason: generated glue, issue: 1.\nfn a() {{}}\n// {} - reason: end, issue: 1.\n",
        marker("_START"),
        marker("_STOP")
    )
}

#[test]
fn parses_rows_with_kind_and_origin() {
    let parsed = manifest("v2 cell linux_x86_64\nprod source a.rs\ntest generated b/c d.rs\n");
    assert_eq!(parsed.cell, "linux_x86_64");
    assert_eq!(
        parsed.rows,
        vec![
            SourceRow {
                generated: false,
                path: "a.rs".to_owned(),
                test: false
            },
            SourceRow {
                generated: true,
                path: "b/c d.rs".to_owned(),
                test: true
            },
        ]
    );
}

#[test]
fn rejects_bad_headers_and_unknown_cells() {
    for text in [
        "",
        "v1 cell linux_x86_64\n",
        "v2 cell\n",
        "v2 cell \n",
        "v1 os linux\n",
    ] {
        let error = parse_source_manifest(text).unwrap_err().to_string();
        assert!(
            error.contains("unsupported source manifest header"),
            "{error}"
        );
    }
    let error = parse_source_manifest("v2 cell unknown\nprod source a.rs\n")
        .unwrap_err()
        .to_string();
    assert!(error.contains("unknown cell"), "{error}");
    let empty = parse_source_manifest("").unwrap_err();
    assert_eq!(empty.kind(), ErrorKind::Failure);
}

#[test]
fn rejects_malformed_rows() {
    let cases = [
        ("prod a.rs", "malformed source manifest row 2"),
        ("prod source ", "malformed source manifest row 2"),
        ("lib source a.rs", "unknown source kind \"lib\" at row 2"),
        (
            "prod vendored a.rs",
            "unknown source origin \"vendored\" at row 2",
        ),
        ("cell linux arm64", "more than one cell at row 2"),
    ];
    for (row, want) in cases {
        let error = parse_source_manifest(&format!("v2 cell linux_x86_64\n{row}\n"))
            .unwrap_err()
            .to_string();
        assert!(error.contains(want), "{row}: {error}");
    }
}

#[test]
fn a_prod_row_makes_the_file_prod() {
    let parsed = manifest(
        "v2 cell linux_x86_64\nprod source a.rs\ntest source b.rs\ntest source a.rs\ntest source c.rs\nprod source c.rs\n",
    );
    let rows: Vec<(&str, bool)> = parsed
        .rows
        .iter()
        .map(|row| (row.path.as_str(), row.test))
        .collect();
    assert_eq!(rows, vec![("a.rs", false), ("b.rs", true), ("c.rs", false)]);
}

#[test]
fn rejects_duplicates_and_aliases() {
    for text in [
        "v2 cell linux_x86_64\nprod source a.rs\nprod source a.rs\n",
        "v2 cell linux_x86_64\ntest source a.rs\ntest source a.rs\n",
        "v2 cell linux_x86_64\nprod source a.rs\ntest generated a.rs\n",
        "v2 cell linux_x86_64\nprod source a.rs\ntest source a.rs\nprod source a.rs\n",
    ] {
        let error = parse_source_manifest(text).unwrap_err().to_string();
        assert!(
            error.contains("duplicate path in source manifest: a.rs"),
            "{text}: {error}"
        );
    }
    let error =
        parse_source_manifest("v2 cell linux_x86_64\nprod source a.rs\nprod source ./a.rs\n")
            .unwrap_err()
            .to_string();
    assert!(error.contains("path alias in source manifest"), "{error}");
}

#[test]
fn unexecuted_module_is_reported_even_when_every_reported_line_is_hit() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\nprod source lib/lib.rs\nprod source lib/split.rs\n",
    )];
    let load = sources(&[
        ("lib/lib.rs", "fn a() {}\n"),
        ("lib/split.rs", "fn b() {}\n"),
    ]);
    let result = account(
        &manifests,
        &[lcov("lib/lib.rs", &[(1, 3)])],
        &|_| true,
        &load,
    );
    assert_eq!(
        result.errors,
        vec!["production source absent from coverage report: lib/split.rs"]
    );
    assert_eq!(result.eligible_files, 1);
    assert_eq!(result.files["lib/lib.rs"], Disposition::Eligible);
    assert!(!result.files.contains_key("lib/split.rs"));
    assert_eq!((result.covered_lines, result.eligible_lines), (1, 1));
    assert!(!result.meets(100));
    assert!(!result.meets(0));
}

#[test]
fn in_scope_follows_the_requested_targets() {
    let scoped = strings(&["//cli/plan/...", "//lib:unit", "//:root"]);
    assert!(in_scope(&scoped, "cli/plan/src/a.rs"));
    assert!(in_scope(&scoped, "lib/src/a.rs"));
    assert!(in_scope(&scoped, "root.rs"));
    assert!(!in_scope(&scoped, "cli/planner/a.rs"));
    assert!(!in_scope(&scoped, "cli/adopt/src/error.rs"));
    assert!(!in_scope(&scoped, "library/a.rs"));
    assert!(!in_scope(&scoped, "lib2/a.rs"));
    assert!(in_scope(&strings(&["//..."]), "any/where.rs"));
    assert!(in_scope(&[], "any/where.rs"));
    assert!(in_scope(&strings(&["tools/..."]), "any/where.rs"));
}

#[test]
fn scoped_run_does_not_flag_unreported_sources_outside_the_scope() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\ntest source cli/plan/a_test.rs\nprod source cli/plan/a.rs\nprod source cli/adopt/error.rs\n",
    )];
    let load = sources(&[
        ("cli/plan/a.rs", "fn a() {}\n"),
        ("cli/adopt/error.rs", "fn e() {}\n"),
    ]);
    let documents = [lcov("cli/plan/a.rs", &[(1, 1)])];
    let scope = strings(&["//cli/plan/..."]);
    let scoped = account(
        &manifests,
        &documents,
        &|path| in_scope(&scope, path),
        &load,
    );
    assert!(scoped.errors.is_empty(), "{:?}", scoped.errors);
    assert_eq!(scoped.absent, Vec::<String>::new());
    assert_eq!(scoped.files["cli/adopt/error.rs"], Disposition::Support);
    let full_scope = strings(&["//..."]);
    let full = account(
        &manifests,
        &documents,
        &|path| in_scope(&full_scope, path),
        &load,
    );
    assert_eq!(
        full.errors,
        vec!["production source absent from coverage report: cli/adopt/error.rs"]
    );
    assert_eq!(full.absent, vec!["cli/adopt/error.rs"]);
}

#[test]
fn scoped_run_still_flags_an_unreported_source_inside_the_scope() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\nprod source cli/plan/a.rs\nprod source cli/plan/b.rs\n",
    )];
    let load = sources(&[
        ("cli/plan/a.rs", "fn a() {}\n"),
        ("cli/plan/b.rs", "fn b() {}\n"),
    ]);
    let scope = strings(&["//cli/plan/..."]);
    let result = account(
        &manifests,
        &[lcov("cli/plan/a.rs", &[(1, 1)])],
        &|path| in_scope(&scope, path),
        &load,
    );
    assert_eq!(
        result.errors,
        vec!["production source absent from coverage report: cli/plan/b.rs"]
    );
}

#[test]
fn orphan_report_path_is_an_error() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let documents = [lcov("a.rs", &[(1, 1)]), lcov("stray.rs", &[(1, 1)])];
    let result = account(
        &manifests,
        &documents,
        &|_| true,
        &sources(&[("a.rs", "fn a() {}\n")]),
    );
    assert_eq!(
        result.errors,
        vec!["coverage report path not owned by any target: stray.rs"]
    );
}

#[test]
fn zero_hit_file_is_eligible_and_counted() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let load = sources(&[("a.rs", "fn a() {\n}\n")]);
    let result = account(
        &manifests,
        &[lcov("a.rs", &[(1, 0), (2, 0)])],
        &|_| true,
        &load,
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.files["a.rs"], Disposition::Eligible);
    assert_eq!((result.raw_lines, result.eligible_lines), (2, 2));
}

#[test]
fn excluded_lines_are_counted_apart() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let source = format!(
        "fn a() {{}}\nfn b() {{}} // {} - reason: defensive, issue: 1.\n",
        marker("_LINE")
    );
    let load = sources(&[("a.rs", source.as_str())]);
    let result = account(
        &manifests,
        &[lcov("a.rs", &[(1, 1), (2, 0)])],
        &|_| true,
        &load,
    );
    assert_eq!(
        (
            result.raw_lines,
            result.excluded_lines,
            result.eligible_lines
        ),
        (2, 1, 1)
    );
}

#[test]
fn unreadable_reported_source_counts_every_line() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let result = account(
        &manifests,
        &[lcov("a.rs", &[(1, 1)])],
        &|_| true,
        &sources(&[]),
    );
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
    assert_eq!(result.eligible_lines, 1);
}

#[test]
fn header_without_lines_is_support() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\nprod source cc/a.h\nprod source cc/a.cc\n",
    )];
    let documents = [lcov("cc/a.h", &[]), lcov("cc/a.cc", &[(1, 1)])];
    let result = account(
        &manifests,
        &documents,
        &|_| true,
        &sources(&[("cc/a.cc", "int a;\n")]),
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.files["cc/a.h"], Disposition::Support);
    assert_eq!(result.support_files, 1);
    assert_eq!(result.eligible_files, 1);
}

#[test]
fn header_absent_from_the_report_is_support() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\nprod source cc/decl.hpp\nprod source cc/a.cc\n",
    )];
    let documents = [lcov("cc/a.cc", &[(1, 1)])];
    let result = account(
        &manifests,
        &documents,
        &|_| true,
        &sources(&[("cc/decl.hpp", "int a();\n"), ("cc/a.cc", "int a;\n")]),
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.files["cc/decl.hpp"], Disposition::Support);
    assert_eq!(result.support_files, 1);
}

#[test]
fn declaration_stubs_are_support() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\nprod source ts/a.d.ts\nprod source ts/b.d.mts\n",
    )];
    let result = account(&manifests, &[], &|_| true, &blank_sources());
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.files["ts/a.d.ts"], Disposition::Support);
    assert_eq!(result.files["ts/b.d.mts"], Disposition::Support);
    assert_eq!(result.unsupported_files, 0);
    assert_eq!(result.support_files, 2);
}

#[test]
fn generated_report_path_matches_its_short_path() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\nprod generated gen/out.cc\n",
    )];
    let documents = [lcov("bazel-out/k8-fastbuild/bin/gen/out.cc", &[(1, 1)])];
    let result = account(&manifests, &documents, &|_| true, &blank_sources());
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.files["gen/out.cc"], Disposition::Eligible);
}

#[test]
fn bazel_out_path_without_bin_keeps_its_spelling() {
    assert_eq!(
        source_key("bazel-out/stable-status.txt"),
        "bazel-out/stable-status.txt"
    );
    assert_eq!(source_key("other/a.rs"), "other/a.rs");
}

#[test]
fn dot_slash_report_path_matches() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let documents = [lcov("./a.rs", &[(1, 1)])];
    let result = account(&manifests, &documents, &|_| true, &blank_sources());
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.eligible_files, 1);
}

#[test]
fn cell_only_file_is_required_in_that_cell_only() {
    let x86 = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let arm = [manifest(
        "v2 cell linux_arm64\nprod source a.rs\nprod source arm.rs\n",
    )];
    let documents = [lcov("a.rs", &[(1, 1)])];
    assert_eq!(
        account(&x86, &documents, &|_| true, &sources_with_code()).errors,
        Vec::<String>::new()
    );
    let result = account(&arm, &documents, &|_| true, &sources_with_code());
    assert_eq!(result.cell, "linux_arm64");
    assert_eq!(
        result.errors,
        vec!["production source absent from coverage report: arm.rs"]
    );
}

#[test]
fn mixed_cells_are_an_error() {
    let manifests = [
        manifest("v2 cell linux_x86_64\nprod source a.rs\n"),
        manifest("v2 cell linux_arm64\nprod source b.rs\n"),
    ];
    let documents = [lcov("a.rs", &[(1, 1)]), lcov("b.rs", &[(1, 1)])];
    let result = account(&manifests, &documents, &|_| true, &blank_sources());
    assert_eq!(
        result.errors,
        vec!["coverage source manifests name more than one cell: linux_arm64, linux_x86_64"]
    );
}

#[test]
fn empty_manifest_set_is_an_error() {
    let result = account(&[], &[lcov("a.rs", &[(1, 1)])], &|_| true, &blank_sources());
    assert_eq!(result.cell, "unknown");
    assert_eq!(
        result.errors,
        vec![
            "no coverage source manifests were reported",
            "coverage report path not owned by any target: a.rs",
        ]
    );
}

#[test]
fn invalid_report_is_an_error() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let result = account(
        &manifests,
        &["DA:1,1\n".to_owned()],
        &|_| true,
        &sources_with_code(),
    );
    assert_eq!(result.errors.len(), 2, "{:?}", result.errors);
    assert!(result.errors[0].starts_with("invalid coverage report: "));
    assert_eq!(
        result.errors[1],
        "production source absent from coverage report: a.rs"
    );
}

#[test]
fn prod_wins_over_test_across_manifests() {
    let manifests = [
        manifest("v2 cell linux_x86_64\ntest source a.rs\n"),
        manifest("v2 cell linux_x86_64\nprod source a.rs\n"),
        manifest("v2 cell linux_x86_64\nprod source b.rs\n"),
        manifest("v2 cell linux_x86_64\ntest source b.rs\n"),
    ];
    let result = account(&manifests, &[], &|_| true, &sources_with_code());
    assert_eq!(
        result.errors,
        vec![
            "production source absent from coverage report: a.rs",
            "production source absent from coverage report: b.rs",
        ]
    );
}

#[test]
fn library_dep_of_a_test_counts_when_the_manifest_marks_it_prod() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\ntest source greet_test.rs\nprod source greet.rs\n",
    )];
    let result = account(
        &manifests,
        &[lcov("greet.rs", &[(1, 1), (2, 0)])],
        &|_| true,
        &blank_sources(),
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.support_files, 1);
    assert_eq!((result.covered_lines, result.eligible_lines), (1, 2));
}

#[test]
fn testonly_sources_are_support_even_when_absent() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\ntest source helper.rs\ntest source helper_test.rs\n",
    )];
    let result = account(
        &manifests,
        &[lcov("helper.rs", &[(1, 0)])],
        &|_| true,
        &blank_sources(),
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.support_files, 2);
    assert_eq!(result.eligible_lines, 0);
}

#[test]
fn unsupported_files_are_listed_and_counted() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\nprod source tool.sh\nprod source rules.bzl\n",
    )];
    let result = account(&manifests, &[], &|_| true, &blank_sources());
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.unsupported_files, 2);
    assert_eq!(result.files["tool.sh"], Disposition::Unsupported);
    assert_eq!(result.files["rules.bzl"], Disposition::Unsupported);
}

fn cc_manifest(cell: &str) -> SourceManifest {
    manifest(&format!(
        "v2 cell {cell}\nprod source lua/runtime/launcher.cc\nprod source a.h\nprod source a.rs\n"
    ))
}

#[test]
fn every_cell_requires_cc() {
    for cell in [
        "linux_x86_64",
        "linux_arm64",
        "macos_arm64",
        "windows_x86_64",
        "windows_arm64",
    ] {
        let manifests = [cc_manifest(cell)];
        let result = account(
            &manifests,
            &[lcov("a.rs", &[(1, 1)])],
            &|_| true,
            &blank_sources(),
        );
        assert_eq!(result.absent, vec!["lua/runtime/launcher.cc"], "{cell}");
    }
}

#[test]
fn whole_file_exclusion_accounts_an_absent_source() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let source = format!("\n{}", excluded_source());
    let result = account(
        &manifests,
        &[],
        &|_| true,
        &sources(&[("a.rs", source.as_str())]),
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.files["a.rs"], Disposition::Excluded);
    assert_eq!(result.excluded_files, 1);
}

#[test]
fn whole_file_exclusion_reads_each_comment_syntax() {
    for (path, comment) in [
        ("a.py", "#"),
        ("a.erl", "%"),
        ("a.hs", "--"),
        ("a.ml", "(*"),
    ] {
        let source = format!(
            "{comment} {} - reason: glue, issue: 1.\nx = 1\n{comment} {} - reason: end, issue: 1.\n",
            marker("_START"),
            marker("_STOP")
        );
        let manifests = [manifest(&format!(
            "v2 cell linux_x86_64\nprod source {path}\n"
        ))];
        let result = account(
            &manifests,
            &[],
            &|_| true,
            &sources(&[(path, source.as_str())]),
        );
        assert_eq!(result.excluded_files, 1, "{path}: {:?}", result.errors);
    }
}

#[test]
fn partial_or_invalid_exclusion_does_not_account_an_absent_source() {
    let partial = format!("{}fn outside() {{}}\n", excluded_source());
    let unmarked = "fn a() {}\n".to_owned();
    let invalid = format!("fn a() {{}} // {}\n", marker("_LINE"));
    for source in [partial, unmarked, invalid] {
        let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
        let result = account(
            &manifests,
            &[],
            &|_| true,
            &sources(&[("a.rs", source.as_str())]),
        );
        assert_eq!(
            result.errors,
            vec!["production source absent from coverage report: a.rs"],
            "{source}"
        );
    }
}

#[test]
fn summary_names_every_count() {
    let result = CellAccount {
        cell: "linux_x86_64".to_owned(),
        covered_lines: 7,
        eligible_files: 3,
        eligible_lines: 8,
        excluded_files: 1,
        excluded_lines: 2,
        raw_lines: 10,
        support_files: 4,
        unsupported_files: 5,
        ..CellAccount::default()
    };
    let summary = result.summary();
    for part in [
        "linux_x86_64",
        "10 raw",
        "2 excluded",
        "8 eligible",
        "7 covered",
        "3 eligible",
        "4 support",
        "1 excluded",
        "5 unsupported",
    ] {
        assert!(summary.contains(part), "{part}: {summary}");
    }
}

#[test]
fn absent_lists_only_missing_production_sources() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\nprod source a.rs\nprod source missing.rs\ntest source t_test.rs\nprod source cc/decl.hpp\n",
    )];
    let result = account(
        &manifests,
        &[lcov("a.rs", &[(1, 1)])],
        &|_| true,
        &sources_with_code(),
    );
    assert_eq!(result.absent, vec!["missing.rs".to_owned()]);
}

#[test]
fn whole_file_excluded_source_is_not_absent() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let source = format!("\n{}", excluded_source());
    let result = account(
        &manifests,
        &[],
        &|_| true,
        &sources(&[("a.rs", source.as_str())]),
    );
    assert_eq!(result.absent, Vec::<String>::new());
}

#[test]
fn zero_hit_eligible_line_fails_only_a_nonzero_minimum() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let load = sources(&[("a.rs", "fn a() {\n}\n")]);
    let result = account(
        &manifests,
        &[lcov("a.rs", &[(1, 1), (2, 0)])],
        &|_| true,
        &load,
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!((result.covered_lines, result.eligible_lines), (1, 2));
    assert!(!result.meets(100));
    assert!(result.meets(50));
    assert!(result.meets(0));
}

#[test]
fn fully_covered_cell_meets_one_hundred() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let load = sources(&[("a.rs", "fn a() {\n}\n")]);
    let result = account(
        &manifests,
        &[lcov("a.rs", &[(1, 1), (2, 4)])],
        &|_| true,
        &load,
    );
    assert_eq!((result.covered_lines, result.eligible_lines), (2, 2));
    assert!(result.meets(100));
}

#[test]
fn empty_denominator_never_meets() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source tool.sh\n")];
    let result = account(&manifests, &[], &|_| true, &blank_sources());
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.eligible_lines, 0);
    assert!(!result.meets(0));
}

#[test]
fn invalid_marker_in_a_reported_source_is_an_error() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let source = format!("// {}\nfn a() {{}}\n", marker("_LINE"));
    let load = sources(&[("a.rs", source.as_str())]);
    let result = account(
        &manifests,
        &[lcov("a.rs", &[(1, 1), (2, 1)])],
        &|_| true,
        &load,
    );
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
    assert!(result.errors[0].contains("a.rs"), "{:?}", result.errors);
    assert_eq!((result.covered_lines, result.eligible_lines), (2, 2));
    assert!(!result.meets(100));
}

#[test]
fn unloadable_source_counts_raw_with_hits() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let result = account(
        &manifests,
        &[lcov("a.rs", &[(1, 1), (2, 0)])],
        &|_| true,
        &sources(&[]),
    );
    assert_eq!(result.errors.len(), 1, "{:?}", result.errors);
    assert_eq!(
        (
            result.raw_lines,
            result.eligible_lines,
            result.covered_lines
        ),
        (2, 2, 1)
    );
}

#[test]
fn reported_unsupported_language_stays_out_of_the_denominator() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\nprod source a.rs\nprod source tool.sh\n",
    )];
    let documents = [lcov("a.rs", &[(1, 1)]), lcov("tool.sh", &[(1, 0), (2, 0)])];
    let result = account(
        &manifests,
        &documents,
        &|_| true,
        &sources(&[("a.rs", "fn a() {}\n")]),
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!((result.covered_lines, result.eligible_lines), (1, 1));
    assert_eq!(result.files["tool.sh"], Disposition::Unsupported);
    assert!(result.meets(100));
}

#[test]
fn excluded_lines_leave_the_covered_count() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let source = format!(
        "fn a() {{}}\nfn b() {{}} // {} - reason: defensive, issue: 1.\n",
        marker("_LINE")
    );
    let load = sources(&[("a.rs", source.as_str())]);
    let result = account(
        &manifests,
        &[lcov("a.rs", &[(1, 1), (2, 3)])],
        &|_| true,
        &load,
    );
    assert_eq!((result.covered_lines, result.eligible_lines), (1, 1));
}

#[test]
fn duplicate_records_union_with_max_hits() {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let documents = [
        lcov("a.rs", &[(1, 0), (2, 1)]),
        lcov("a.rs", &[(1, 3), (3, 0)]),
    ];
    let load = sources(&[("a.rs", "fn a() {}\nfn b() {}\nfn c() {}\n")]);
    let result = account(&manifests, &documents, &|_| true, &load);
    assert_eq!((result.covered_lines, result.eligible_lines), (2, 3));
}

#[test]
fn orphan_candidates_keep_covered_languages_only() {
    let tracked = strings(&[
        "b/lib.rs",
        "a/main.go",
        "a/main.go",
        "include/api.h",
        "types/api.d.ts",
        "types/api.ts",
        "app/module-info.java",
        "README.md",
        ".dx/state/x.rs",
    ]);
    assert_eq!(
        orphan_candidates(&tracked),
        strings(&["a/main.go", "b/lib.rs", "include/api.h", "types/api.ts"])
    );
}

#[test]
fn recorded_orphans_become_sorted_deduped_errors() {
    let mut result = CellAccount {
        covered_lines: 1,
        eligible_lines: 1,
        ..CellAccount::default()
    };
    assert!(result.meets(0));
    result.record_orphans(strings(&["z.rs", "a.rs", "z.rs"]));
    assert_eq!(result.orphans, strings(&["a.rs", "z.rs"]));
    assert_eq!(
        result.errors,
        vec![
            "tracked source not owned by any Bazel target: a.rs",
            "tracked source not owned by any Bazel target: z.rs"
        ]
    );
    assert!(!result.meets(0));
}

#[test]
fn unreadable_source_is_an_error_for_reported_and_absent_files() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\nprod source a.rs\nprod source b.rs\n",
    )];
    let result = account(
        &manifests,
        &[lcov("a.rs", &[(1, 1)])],
        &|_| true,
        &sources(&[]),
    );
    assert!(
        result
            .errors
            .iter()
            .any(|error| error.starts_with("cannot read a.rs for LCOV_EXCL markers")),
        "{:?}",
        result.errors
    );
    assert!(
        result
            .errors
            .iter()
            .any(|error| error.starts_with("cannot read b.rs for LCOV_EXCL markers")),
        "{:?}",
        result.errors
    );
}

#[test]
fn dart_runner_uris_resolve_to_owned_paths_and_drop_pub_packages() {
    let parsed = manifest(
        "v2 cell linux_x86_64\ntest source app/test/a_test.dart\nprod source app/lib/main.dart\n",
    );
    let report = [
        lcov("org-dartlang-root:///app/test/a_test.dart", &[(4, 1)]),
        lcov("package:app/main.dart", &[(3, 1)]),
        lcov("package:other/none.dart", &[(1, 1)]),
    ]
    .concat();
    let result = account(&[parsed], &[report], &|_| true, &blank_sources());
    assert_eq!(result.errors, Vec::<String>::new());
}

#[test]
fn only_reports_with_dart_uris_are_rewritten() {
    let owned = BTreeSet::from(["app/lib/main.dart".to_owned()]);
    let plain = lcov("app/lib/a.rs", &[(1, 1)]);
    assert!(matches!(
        resolve_dart_uris(&plain, &owned),
        Cow::Borrowed(_)
    ));
    let dart = [
        lcov("package:app/main.dart", &[(3, 1)]),
        lcov("package:other/none.dart", &[(1, 1)]),
    ]
    .concat();
    assert_eq!(
        resolve_dart_uris(&dart, &owned),
        lcov("app/lib/main.dart", &[(3, 1)])
    );
}

#[test]
fn a_report_with_either_dart_uri_spelling_alone_is_rewritten() {
    let owned = BTreeSet::from(["app/lib/main.dart".to_owned()]);
    for uri in [
        "package:app/main.dart",
        "org-dartlang-root:///app/lib/main.dart",
    ] {
        assert_eq!(
            resolve_dart_uris(&lcov(uri, &[(3, 1)]), &owned),
            lcov("app/lib/main.dart", &[(3, 1)]),
            "{uri}"
        );
    }
}

#[test]
fn a_range_covering_an_instrumented_line_only_at_an_edge_is_not_stale() {
    let source = format!(
        "fn a() {{}}\nfn b() {{}} // {} - reason: rare, issue: 1.\n\nfn c() {{}} // {} - reason: rare, issue: 1.\n",
        marker("_START"),
        marker("_STOP")
    );
    for edge in [2, 4] {
        assert_eq!(
            hygiene_errors(&source, &[(1, 1), (edge, 1)]),
            Vec::<String>::new(),
            "{edge}"
        );
    }
}

#[test]
fn markers_outside_the_code_for_another_platform_are_still_stale() {
    let line = marker("_LINE");
    for (source, compiled) in [
        (
            format!(
                "#[cfg(windows)]\nfn b() {{}}\n// {line} - reason: gone, issue: 1.\nfn a() {{}}\n"
            ),
            4,
        ),
        (
            format!(
                "fn a() {{}}\n// {line} - reason: gone, issue: 1.\n#[cfg(windows)]\nfn b() {{}}\n"
            ),
            1,
        ),
    ] {
        assert_eq!(
            hygiene_errors(&source, &[(compiled, 1)]).len(),
            1,
            "{source}"
        );
    }
}

fn hygiene_errors(source: &str, lines: &[(u32, u64)]) -> Vec<String> {
    let manifests = [manifest("v2 cell linux_x86_64\nprod source a.rs\n")];
    let load = sources(&[("a.rs", source)]);
    account(&manifests, &[lcov("a.rs", lines)], &|_| true, &load).errors
}

#[test]
fn stale_line_ignore_is_an_error() {
    let source = format!(
        "fn a() {{}}\n// {} - reason: gone, issue: 1.\n",
        marker("_LINE")
    );
    let errors = hygiene_errors(&source, &[(1, 1)]);
    assert!(
        errors
            .iter()
            .any(|error| error.starts_with("stale coverage ignore at a.rs:2")),
        "{errors:?}"
    );
}

#[test]
fn markers_in_code_for_another_platform_are_not_stale() {
    let source = format!(
        "fn a() {{}}\n#[cfg(windows)]\nfn b() {{\n    c(); // {} - reason: rare, issue: 1.\n    // {} - reason: rare, issue: 1.\n    d();\n    // {} - reason: rare, issue: 1.\n}}\n",
        marker("_LINE"),
        marker("_START"),
        marker("_STOP")
    );
    assert_eq!(hygiene_errors(&source, &[(1, 1)]), Vec::<String>::new());
    let unix = source.replace("windows", "unix");
    assert_eq!(hygiene_errors(&unix, &[(1, 1)]).len(), 2);
}

#[test]
fn markers_in_tests_that_were_not_compiled_are_not_stale() {
    let source = format!(
        "fn a() {{}}\n#[cfg(test)]\nmod tests {{\n    fn b() {{}} // {} - reason: rare, issue: 1.\n    fn c() {{}}\n}}\n",
        marker("_LINE")
    );
    assert_eq!(hygiene_errors(&source, &[(1, 1)]), Vec::<String>::new());
    assert_eq!(hygiene_errors(&source, &[(1, 1), (5, 1)]).len(), 1);
}

#[test]
fn stale_range_is_an_error() {
    let source = format!(
        "fn a() {{}}\n// {} - reason: gone, issue: 1.\n\n// {} - reason: gone, issue: 1.\n",
        marker("_START"),
        marker("_STOP")
    );
    let errors = hygiene_errors(&source, &[(1, 1)]);
    assert!(
        errors
            .iter()
            .any(|error| error.starts_with("stale coverage range at a.rs:2-4")),
        "{errors:?}"
    );
}

#[test]
fn ignoring_every_instrumented_line_is_an_error() {
    let source = format!(
        "// {} - reason: all, issue: 1.\nfn a() {{}}\n// {} - reason: all, issue: 1.\n",
        marker("_START"),
        marker("_STOP")
    );
    let errors = hygiene_errors(&source, &[(2, 0)]);
    assert!(
        errors
            .iter()
            .any(|error| error.starts_with("broad coverage ignore at a.rs")),
        "{errors:?}"
    );
}

#[test]
fn ignore_on_an_instrumented_line_is_clean() {
    let source = format!(
        "fn a() {{}}\nfn b() {{}} // {} - reason: defensive, issue: 1.\n",
        marker("_LINE")
    );
    assert_eq!(
        hygiene_errors(&source, &[(1, 1), (2, 0)]),
        Vec::<String>::new()
    );
}

fn absent_paths(path: &str, source: &str) -> Vec<String> {
    let manifests = [manifest(&format!(
        "v2 cell linux_x86_64\nprod source {path}\n"
    ))];
    let load = |_: &str| Ok(source.to_owned());
    account(&manifests, &[], &|_| true, &load).absent
}

#[test]
fn an_unreported_source_without_functions_has_nothing_to_measure() {
    for (path, source) in [
        ("a.rs", "mod b;\npub use b::C;\npub const D: u32 = 1;\n"),
        (
            "a.rs",
            "pub trait T {\n    fn a(&self);\n}\ntype F = fn(u32) -> u32;\n",
        ),
        (
            "a.rs",
            "//! fn a() {}\npub const A: &str = \"fn a() {}\";\n",
        ),
        ("a.rs", "#[cfg(windows)]\nfn a() {}\n"),
        ("a.rs", "mod b {\n    include!(env!(\"B\"));\n}\n"),
        (
            "a.rs",
            "const A: &str = include_str!(\"a.txt\");\nconst B: &[u8] = include_bytes!(\"b\");\n",
        ),
        ("doc.go", "// Package a has func b.\npackage a\n"),
        (
            "doc.go",
            "/*\nfunc b() {}\n*/\npackage a\n\nconst s = \"func\"\n",
        ),
        ("a.go", "//go:build js\n\npackage a\n\nfunc b() {}\n"),
        ("a_windows.go", "package a\n\nfunc b() {}\n"),
    ] {
        assert_eq!(absent_paths(path, source), Vec::<String>::new(), "{source}");
    }
}

#[test]
fn an_unreported_source_with_code_is_absent() {
    for (path, source) in [
        ("a.rs", "fn main() {}\n"),
        (
            "a.rs",
            "impl A {\n    const fn b() -> [u8; 2] {\n        [1, 2]\n    }\n}\n",
        ),
        ("a.rs", "static A: LazyLock<u32> = LazyLock::new(|| 1);\n"),
        ("a.rs", "include!(\"b.rs\");\nfn a() {}\n"),
        ("a.rs", "macro_rules! a {\n    () => {};\n}\n"),
        ("a.rs", "#[cfg(unix)]\nfn a() {}\n"),
        ("a.rs", "const A: &str = \"\n"),
        ("a.go", "package a\n\nfunc b() {}\n"),
        ("a.go", "package a\n\nvar b = func() int { return 1 }\n"),
        ("a.go", "package a\n\nconst s = \"/*\"\n\nfunc b() {}\n"),
        ("a.go", "//go:build linux\n\npackage a\n\nfunc b() {}\n"),
        ("a.go", "//go:build custom\n\npackage a\n\nfunc b() {}\n"),
        ("a_linux.go", "package a\n\nfunc b() {}\n"),
        ("a.py", "A = 1\n"),
    ] {
        assert_eq!(absent_paths(path, source), [path], "{source}");
    }
}

#[test]
fn merges_hits_of_report_paths_that_share_one_key() {
    let report = [format!(
        "{}{}",
        lcov("./src/a.py", &[(1, 1)]),
        lcov("src/a.py", &[(2, 0)])
    )];
    let cell = account(
        &[manifest("v2 cell linux\nprod source src/a.py\n")],
        &report,
        &|_| true,
        &blank_sources(),
    );
    assert_eq!((cell.covered_lines, cell.eligible_lines), (1, 2));
}

fn absent_modules(cell: &str, files: &[(&str, &str)]) -> Vec<String> {
    let mut rows = format!("v2 cell {cell}\n");
    let mut report = String::new();
    for &(path, source) in files {
        writeln!(rows, "prod source {path}").unwrap();
        if source.contains("mod ") {
            report.push_str(&lcov(path, &[(1, 1)]));
        }
    }
    account(&[manifest(&rows)], &[report], &|_| true, &sources(files)).absent
}

#[test]
fn a_module_file_declared_for_another_platform_is_not_absent() {
    let code = "fn run() {}\n";
    for (parent, source, module) in [
        ("a/lib.rs", "#[cfg(windows)]\npub mod nt;\n", "a/nt.rs"),
        ("a/lib.rs", "#[cfg(windows)]\nmod nt;\n", "a/nt/mod.rs"),
        ("a/b.rs", "#[cfg(windows)]\nmod nt;\n", "a/b/nt.rs"),
        ("lib.rs", "#![cfg(windows)]\nmod nt;\n", "nt.rs"),
        (
            "a/b.rs",
            "#[cfg(unix)]\n#[path = \"unix.rs\"]\nmod tree;\n#[cfg(windows)]\n#[path = \"../c/nt.rs\"]\nmod tree;\n",
            "c/nt.rs",
        ),
    ] {
        let files = [(parent, source), (module, code)];
        assert_eq!(
            absent_modules("linux_x86_64", &files),
            Vec::<String>::new(),
            "{source}"
        );
        assert_eq!(
            absent_modules("windows_x86_64", &files),
            [module],
            "{source}"
        );
    }
}

#[test]
fn a_module_file_declared_for_this_platform_too_is_absent() {
    let windows = "#[cfg(windows)]\nmod nt;\n";
    let code = ("a/nt.rs", "fn run() {}\n");
    for files in [
        vec![("a/lib.rs", "mod nt;\n"), code],
        vec![
            ("a/lib.rs", windows),
            ("b/lib.rs", "#[path = \"../a/nt.rs\"]\nmod nt;\n"),
            code,
        ],
        vec![("a/lib.rs", "#[cfg(windows)]\nuse b::c;\nmod nt;\n"), code],
        vec![("a/lib.rs", "#[cfg(feature = \"x\")]\nmod nt;\n"), code],
        vec![
            (
                "a/lib.rs",
                "#[cfg(windows)]\n#[path = \"/nt.rs\"]\nmod nt;\n",
            ),
            code,
        ],
    ] {
        assert_eq!(
            absent_modules("linux_x86_64", &files),
            ["a/nt.rs"],
            "{files:?}"
        );
    }
}

#[test]
fn suffix_rules_ignore_ascii_case() {
    let manifests = [manifest(
        "v2 cell linux_x86_64\nprod source cc/A.H\nprod source ts/a.D.TS\nprod source a.rs\n",
    )];
    let result = account(
        &manifests,
        &[lcov("a.rs", &[(1, 1)])],
        &|_| true,
        &blank_sources(),
    );
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.files["cc/A.H"], Disposition::Support);
    assert_eq!(result.files["ts/a.D.TS"], Disposition::Support);
}
