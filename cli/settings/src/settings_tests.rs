use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;

use dx_error::Location;
use dx_test_scratch::{tempdir, write};
use serde::Deserialize;

use crate::{CoverageMinimums, FamilySelection, Settings, load, parse};

const CASES: &str = include_str!(env!("DX_SETTINGS_CASES"));

const DX: &str = "dx = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx\")\n";

#[derive(Deserialize)]
struct Tools {
    format: Vec<String>,
    lint: Vec<String>,
    typecheck: Vec<String>,
}

#[derive(Deserialize)]
struct Values {
    allowed_large_files: Vec<String>,
    cache_key_header: String,
    commits: String,
    coverage_min: u32,
    coverage_min_changed_lines: u32,
    generate_targets: Vec<String>,
}

#[derive(Deserialize)]
struct Case {
    disabled: BTreeSet<String>,
    error: String,
    families: BTreeMap<String, Tools>,
    line: Option<usize>,
    name: String,
    named: BTreeSet<String>,
    settings: serde_json::Value,
    text: String,
}

#[derive(Deserialize)]
struct Cases {
    cases: Vec<Case>,
    defaults: BTreeMap<String, Tools>,
}

fn selections(tools: BTreeMap<String, Tools>) -> BTreeMap<String, FamilySelection> {
    tools
        .into_iter()
        .map(|(id, tools)| {
            let selection = FamilySelection {
                format: tools.format,
                lint: tools.lint,
                typecheck: tools.typecheck,
            };
            (id, selection)
        })
        .collect()
}

fn message(module: &str) -> String {
    let error = parse(module).expect_err(module);
    error.message().to_owned()
}

#[test]
fn dx_reads_every_case_as_bazel_does() {
    let Cases { cases, defaults } = serde_json::from_str(CASES).expect("the cases");
    let defaults = selections(defaults);
    for case in cases {
        let found = parse(&case.text);
        if let Some(line) = case.line {
            let error = found.expect_err(&case.name);
            let place = Location::new("MODULE.bazel").with_line(Some(line));
            assert_eq!(error.location(), Some(&place), "{}", case.name);
            assert_eq!(
                error.message(),
                format!("MODULE.bazel:{line}: {}", case.error),
                "{}",
                case.name
            );
            continue;
        }
        let mut families = defaults.clone();
        families.extend(selections(case.families));
        families.retain(|id, _| !case.disabled.contains(id));
        let values: Values = serde_json::from_value(case.settings).expect(&case.name);
        let percent = |value: u32| (value > 0).then_some(value);
        let want = Settings {
            allowed_large_files: values.allowed_large_files,
            cache_key_header: Some(values.cache_key_header).filter(|header| !header.is_empty()),
            conventional_commits: !values.commits.is_empty(),
            coverage: CoverageMinimums {
                min: percent(values.coverage_min),
                min_changed_lines: percent(values.coverage_min_changed_lines),
            },
            disabled: case.disabled,
            families,
            generate_targets: values.generate_targets,
            named: case.named,
        };
        assert_eq!(found, Ok(want), "{}", case.name);
    }
}

#[test]
fn a_tag_that_bazel_rejects_is_an_error_with_the_allowed_names() {
    for (tag, want) in [
        (
            "dx.tool(language = \"go\")",
            "`dx` has no tag `tool`; choose from `settings`, `tools`",
        ),
        (
            "dx.settings(skip_tool = [])",
            "`dx.settings` has no attribute `skip_tool`; choose from `allowed_large_files`, `cache_key_header`, `commits`, `coverage_min`, `coverage_min_changed_lines`, `generate_targets`, `skip_tools`",
        ),
        ("dx.tools(lint = [])", "`dx.tools` needs `language`"),
        (
            "dx.tools(language = \"go\", lint = \"typos\")",
            "`lint` of `dx.tools` must be a list of strings, written out",
        ),
        (
            "dx.tools(language = \"go\", lint = [\"typos\", 1])",
            "`lint` of `dx.tools` must be a list of strings, written out",
        ),
        (
            "dx.tools(language = [\"go\"])",
            "`language` of `dx.tools` must be a string, written out",
        ),
        (
            "dx.tools(language = \"go\", disabled = \"yes\")",
            "`disabled` of `dx.tools` must be `True` or `False`, written out",
        ),
        (
            "dx.settings(coverage_min = -1)",
            "`coverage_min` of `dx.settings` must be a whole number from 0 to 100, written out",
        ),
        (
            "dx.settings(commits = True)",
            "`commits` of `dx.settings` must be `conventional`, written out",
        ),
        (
            "dx.settings([\"typos\"])",
            "`dx.settings` takes only `name = value` arguments; choose from `allowed_large_files`, `cache_key_header`, `commits`, `coverage_min`, `coverage_min_changed_lines`, `generate_targets`, `skip_tools`",
        ),
    ] {
        assert_eq!(
            message(&format!("{DX}{tag}\n")),
            format!("MODULE.bazel:2: {want}")
        );
    }
}

#[test]
fn a_use_that_dx_cannot_read_is_an_error_and_never_skipped() {
    let chained = DX.trim_end().replace("dx = ", "");
    for (module, line) in [
        (
            format!("{DX}[dx.tools(language = id) for id in [\"go\"]]\n"),
            2,
        ),
        (
            format!("{DX}alias = dx\nalias.tools(language = \"go\")\n"),
            2,
        ),
        (format!("\n{chained}.tools(language = \"go\")\n"), 2),
        (
            "F = \"@rules_dx//core:extensions.bzl\"\ndx = use_extension(F, \"dx\")\n".to_owned(),
            2,
        ),
    ] {
        let found = message(&module);
        assert!(
            found.starts_with(&format!("MODULE.bazel:{line}: dx cannot read this use")),
            "{module}: {found}"
        );
    }
}

#[test]
fn tags_are_found_by_the_extension_and_not_by_the_name_of_the_variable() {
    let named = |module: &str| parse(module).expect(module).named;
    let go = BTreeSet::from(["go".to_owned()]);
    for (module, want) in [
        (
            "bazel_dep(name = \"rules_dx\", repo_name = \"x\")\nq = use_extension(\"@x//core:extensions.bzl\", \"dx\")\nuse_repo(q, \"dx_workspace\")\nq.tools(language = \"go\")\n",
            &go,
        ),
        (
            "module(name = \"rules_dx\")\ndx = use_extension(\"//core:extensions.bzl\", \"dx\")\ndx.tools(language = \"go\")\n",
            &go,
        ),
        (
            "dx = use_extension(\"//core:extensions.bzl\", \"dx\")\ndx.tools(language = \"go\")\n",
            &BTreeSet::new(),
        ),
        ("", &BTreeSet::new()),
    ] {
        assert_eq!(named(module), *want, "{module}");
    }
}

#[test]
fn a_workspace_is_read_with_its_included_files() {
    let dir = tempdir("settings");
    assert_eq!(load(dir.path()), parse(""));
    write(
        dir.path(),
        "MODULE.bazel",
        "include(\"//tools:dx.MODULE.bazel\")\n",
    )
    .unwrap();
    write(
        dir.path(),
        "tools/dx.MODULE.bazel",
        &format!("{DX}dx.tools(language = \"nope\")\n"),
    )
    .unwrap();
    let error = load(dir.path()).expect_err("an unknown language");
    let place = Location::new("tools/dx.MODULE.bazel").with_line(Some(2));
    assert_eq!(error.location(), Some(&place));
    fs::remove_file(dir.path().join("MODULE.bazel")).unwrap();
    fs::create_dir_all(dir.path().join("MODULE.bazel")).unwrap();
    let unread = load(dir.path()).expect_err("a directory");
    assert_eq!(unread.location(), Some(&Location::new("MODULE.bazel")));
}
