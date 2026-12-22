use super::*;
use dx_process::Scope;
use dx_test_scratch::write;
use dx_testing::cli::strings;

fn scope(targets: &[&str]) -> ResolvedScope {
    ResolvedScope {
        scope: Scope::ResolvedOwners(strings(targets)),
        targets: strings(targets),
        excluded: Vec::new(),
        kept: Vec::new(),
    }
}

#[test]
fn apply_drops_covered_labels_and_subtracts_patterns() {
    type Case = (
        &'static [&'static str],
        &'static [&'static str],
        &'static [&'static str],
        &'static [&'static str],
        &'static [&'static str],
    );
    let exclude = strings(&["//third_party/...", "//vendor:blob"]);
    let cases: [Case; 5] = [
        (
            &["//..."],
            &[],
            &["//..."],
            &["//third_party/...", "//vendor:blob"],
            &[],
        ),
        (
            &["//app:bin", "//third_party/x:y"],
            &["app/main.rs"],
            &["//app:bin"],
            &[],
            &[],
        ),
        (
            &["//app/...", "//third_party/x:y"],
            &["//app/...", "//third_party/x:y"],
            &["//app/...", "//third_party/x:y"],
            &[],
            &["//third_party/x:y"],
        ),
        (
            &["//third_party/..."],
            &["//third_party/..."],
            &["//third_party/..."],
            &[],
            &["//third_party/..."],
        ),
        (
            &["//vendor:all"],
            &[],
            &["//vendor:all"],
            &["//vendor:blob"],
            &[],
        ),
    ];
    for (targets, typed, after, excluded, kept) in cases {
        let got = apply(scope(targets), &exclude, &strings(typed)).expect("apply");
        assert_eq!(got.targets, strings(after), "{targets:?}");
        assert_eq!(got.excluded, strings(excluded), "{targets:?}");
        assert_eq!(got.kept, strings(kept), "{targets:?}");
    }
}

#[test]
fn no_excludes_leave_the_scope_alone() {
    let before = scope(&["//third_party/x:y"]);
    assert_eq!(apply(before.clone(), &[], &[]).expect("apply"), before);
}

#[test]
fn an_external_repo_target_is_never_excluded() {
    let got = apply(
        scope(&["@dep//:lib"]),
        &strings(&["//third_party/..."]),
        &[],
    )
    .expect("apply");
    assert_eq!(got.targets, strings(&["@dep//:lib"]));
    assert_eq!(got.excluded, Vec::<String>::new());
}

#[test]
fn excluding_everything_fails_instead_of_widening_to_the_repo() {
    let err = apply(
        scope(&["//third_party/..."]),
        &strings(&["//third_party/..."]),
        &strings(&["third_party"]),
    )
    .expect_err("all excluded");
    assert_eq!(
        err,
        ResolveError::AllExcluded {
            scopes: strings(&["third_party"])
        }
    );
}

#[test]
fn bazel_labels_put_negatives_before_kept_targets() {
    let resolved = ResolvedScope {
        excluded: strings(&["//third_party/..."]),
        kept: strings(&["//third_party/x:y"]),
        ..scope(&["//...", "//third_party/x:y"])
    };
    assert_eq!(
        bazel_labels(&resolved),
        strings(&["//...", "-//third_party/...", "//third_party/x:y"])
    );
    assert_eq!(
        query_set(&resolved),
        r#"((set("//...") except set("//third_party/...")) + set("//third_party/x:y"))"#
    );
    assert_eq!(query_set(&scope(&["//a:b"])), r#"set("//a:b")"#);
}

#[test]
fn a_tagged_query_keeps_a_manual_target_only_when_it_is_named() {
    let resolved = ResolvedScope {
        excluded: strings(&["//third_party/..."]),
        kept: strings(&["//third_party/x:y"]),
        ..scope(&["//...", "//app:b", "//third_party/x:y"])
    };
    assert_eq!(
        tagged_query(&resolved, "dx-fuzz", str::to_owned),
        concat!(
            r#"attr(tags, "[\[ ]dx-fuzz[,\]]", ((set("//..." "//app:b") except set("//third_party/..."))"#,
            r#" + set("//third_party/x:y")))"#,
            r#" except (attr(tags, "[\[ ]manual[,\]]", (set("//...") except set("//third_party/...")))"#,
            r#" except set("//app:b" "//third_party/x:y"))"#,
        )
    );
}

#[test]
fn support_query_spares_tests_suites_and_named_labels() {
    assert_eq!(test_support_query(&scope(&["//a:b", "//a:c"])), None);
    assert_eq!(
        test_support_query(&scope(&["//app/..."])).as_deref(),
        Some(
            r#"let s = set("//app/...") in ((attr(testonly, 1, $s) except tests($s)) except kind("^test_suite rule$", $s))"#
        )
    );
    let resolved = ResolvedScope {
        excluded: strings(&["//third_party/..."]),
        kept: strings(&["//third_party/x:y"]),
        ..scope(&["//...", "//app:fixture", "//third_party/x:y"])
    };
    assert_eq!(
        test_support_query(&resolved).as_deref(),
        Some(concat!(
            r#"(let s = (set("//...") except set("//third_party/...")) in "#,
            r#"((attr(testonly, 1, $s) except tests($s)) except kind("^test_suite rule$", $s))"#,
            r#" except set("//app:fixture" "//third_party/x:y"))"#,
        ))
    );
}

#[test]
fn load_reads_dx_toml_and_rejects_a_bad_pattern() {
    let scratch = dx_test_scratch::tempdir("dx-resolve-exclude-");
    let root = scratch.path();
    assert_eq!(load(root).expect("missing file"), Vec::<String>::new());
    write(
        root,
        "dx.toml",
        "[scope]\nexclude = [\"//third_party/...\"]\n",
    )
    .unwrap();
    assert_eq!(load(root).expect("load"), strings(&["//third_party/..."]));
    write(root, "dx.toml", "[scope]\nexclude = [\"third_party\"]\n").unwrap();
    let err = load(root).expect_err("bad pattern");
    assert!(matches!(&err, ResolveError::Config { .. }), "{err}");
    assert_eq!(
        err.to_string(),
        "dx.toml: invalid label pattern \"third_party\""
    );
}

#[test]
fn resolve_applies_dx_toml_excludes_for_every_entry_point() {
    let scratch = dx_test_scratch::tempdir("dx-resolve-exclude-entry-");
    let root = scratch.path();
    write(
        root,
        "dx.toml",
        "[scope]\nexclude = [\"//third_party/...\"]\n",
    )
    .unwrap();
    let query = super::super::NeverQuery;
    let whole = super::super::resolve(&[], root, &query, &[]).expect("resolve");
    assert_eq!(whole.targets, strings(&["//..."]));
    assert_eq!(whole.excluded, strings(&["//third_party/..."]));
    let tests = super::super::resolve_for_test(&[], root, &query, &[]).expect("resolve");
    assert_eq!(tests, whole);
    let named = super::super::resolve(&strings(&["//third_party/x:y"]), root, &query, &[])
        .expect("resolve");
    assert_eq!(named.kept, strings(&["//third_party/x:y"]));
}

#[test]
fn within_narrows_broader_entries_to_the_scope() {
    type Case = (
        &'static [&'static str],
        &'static [&'static str],
        &'static [&'static str],
    );
    let cases: [Case; 5] = [
        (&["//..."], &["//cli/plan/..."], &["//cli/plan/..."]),
        (
            &["//cli/plan:plan", "//cli/cli:dx"],
            &["//cli/plan/..."],
            &["//cli/plan:plan"],
        ),
        (&["//cli/..."], &["//cli/plan:plan"], &["//cli/plan:plan"]),
        (
            &["//...", "//cli/plan/..."],
            &["//cli/plan/...", "//docs/..."],
            &["//cli/plan/...", "//docs/..."],
        ),
        (&["//cli/cli:dx"], &["//cli/plan/..."], &[]),
    ];
    for (labels, scope, expected) in cases {
        assert_eq!(
            within(&strings(labels), &strings(scope)),
            strings(expected),
            "{labels:?} within {scope:?}"
        );
    }
}
