use super::{graph, sample};
use dx_testing::cli::{graph_rule as rule, graph_rule_of_kind, graph_rule_with_aspect, strings};

#[test]
fn near_candidates_are_owners_direct_users_and_same_package_rules() {
    let graph = sample();
    assert_eq!(
        graph.near_test_candidates(&strings(&["//c:m"])),
        ["//c:m", "//c:t"]
    );
    assert_eq!(
        graph.near_test_candidates(&strings(&["//a:lib"])),
        ["//a:lib", "//a:t", "//b:t"],
        "manual users and depth-two users are left out"
    );
    assert_eq!(
        graph.near_test_candidates(&strings(&["//x:gone"])),
        Vec::<String>::new()
    );
}

#[test]
fn near_candidates_look_through_aliases_and_include_the_whole_package() {
    let graph = graph(&[
        rule("//a:lib", &["//a:a.rs"], &[]),
        graph_rule_of_kind("//a:lib_alias", "alias", &["//a:lib"], &[]),
        rule("//c:via_alias", &["//a:lib_alias"], &[]),
        rule("//a:sibling", &["//a:other.rs"], &[]),
        rule("//d:far", &["//c:via_alias"], &[]),
    ]);
    assert_eq!(
        graph.near_test_candidates(&strings(&["//a:lib"])),
        ["//a:lib", "//a:lib_alias", "//a:sibling", "//c:via_alias"]
    );
}

#[test]
fn a_check_target_owns_no_file() {
    let graph = graph(&[
        rule("//a:lib", &["//a:a.rs"], &[]),
        rule("//a:lib.lint", &["//a:a.rs"], &["manual", "dx-check"]),
    ]);
    assert_eq!(graph.file_owners(&strings(&["//a:a.rs"])), ["//a:lib"]);
}

#[test]
fn file_owners_drop_manual_rules_that_carry_the_file_only_through_an_aspect() {
    let driver = "//tool:driver.escript";
    let graph = graph(&[
        graph_rule_with_aspect("//lib:compile", &["//lib:a.erl"], &[driver], &[]),
        graph_rule_with_aspect("//fixtures:bad_config_subject", &[], &[driver], &["manual"]),
        graph_rule_with_aspect(
            "//fixtures:opted_in",
            &[],
            &[driver],
            &["dx-clippy-all-hosts"],
        ),
        graph_rule_with_aspect("//fixtures:driver_test", &[driver], &[driver], &["manual"]),
        rule("//fixtures:shared_test", &["//lib:a.erl"], &["manual"]),
        graph_rule_with_aspect(
            "//fixtures:lonely_subject",
            &[],
            &["//tool:lonely.escript"],
            &["manual"],
        ),
    ]);
    assert_eq!(
        graph.file_owners(&strings(&[driver])),
        [
            "//fixtures:driver_test",
            "//fixtures:opted_in",
            "//lib:compile"
        ],
        "a manual rule that also lists the file in an attribute is kept"
    );
    assert_eq!(
        graph.file_owners(&strings(&["//lib:a.erl"])),
        ["//fixtures:shared_test", "//lib:compile"],
        "a manual rule that lists the file next to a regular owner is kept"
    );
    assert_eq!(
        graph.file_owners(&strings(&["//tool:lonely.escript"])),
        ["//fixtures:lonely_subject"],
        "a file that only aspect-carrying manual rules hold still resolves to them"
    );
}

#[test]
fn file_owners_keep_manual_rules_whose_own_label_attribute_names_the_file() {
    let driver = "//tool:driver.escript";
    let manual_reading = |name: &str, attribute: &str| {
        serde_json::json!({"type": "RULE", "rule": {
            "name": name,
            "ruleInput": [driver],
            "attribute": [
                {"name": attribute, "type": "LABEL", "stringValue": driver},
                {"name": "tags", "stringListValue": ["manual"]},
            ],
        }})
        .to_string()
    };
    let graph = graph(&[
        rule("//lib:compile", &[driver], &[]),
        manual_reading("//fixtures:own_driver", "_driver"),
        manual_reading("//fixtures:own_tool", "tool"),
        manual_reading("//fixtures:aspect_driver", "$driver"),
    ]);
    assert_eq!(
        graph.file_owners(&strings(&[driver])),
        [
            "//fixtures:own_driver",
            "//fixtures:own_tool",
            "//lib:compile"
        ],
        "only an aspect's private attribute marks the file as aspect-carried"
    );
}

fn forward(name: &str, upstream: &str, tags: &[&str], sets_min_os: bool) -> String {
    let mut attributes = vec![
        serde_json::json!({"name": "upstream", "stringValue": upstream}),
        serde_json::json!({"name": "tags", "stringListValue": tags}),
    ];
    if sets_min_os {
        attributes.push(serde_json::json!({
            "name": "sets_min_os",
            "type": "BOOLEAN",
            "intValue": 1,
            "stringValue": "true",
            "booleanValue": true,
        }));
    }
    serde_json::json!({"type": "RULE", "rule": {
        "name": name,
        "ruleClass": "_swift_library_forward",
        "ruleInput": ["//a:a.swift", upstream],
        "attribute": attributes,
    }})
    .to_string()
}

fn library(name: &str, tags: &[&str]) -> Vec<String> {
    let upstream = format!("{name}_upstream");
    vec![
        rule(&upstream, &["//a:a.swift"], &["manual"]),
        forward(name, &upstream, tags, false),
    ]
}

fn library_with_min_os(name: &str, tags: &[&str]) -> Vec<String> {
    let mut rules = library(name, &["manual"]);
    rules.push(forward(
        &format!("{name}_min_os"),
        &format!("{name}_upstream"),
        tags,
        true,
    ));
    rules
}

#[test]
fn a_file_is_owned_by_the_targets_that_build_its_library() {
    let cases: [(&str, Vec<String>, &[&str]); 8] = [
        ("a library", library("//a:lib", &[]), &["//a:lib"]),
        (
            "a manual library",
            library("//a:lib", &["manual"]),
            &["//a:lib", "//a:lib_upstream"],
        ),
        (
            "a library over a target that is not manual",
            vec![
                rule("//a:lib_upstream", &["//a:a.swift"], &[]),
                forward("//a:lib", "//a:lib_upstream", &[], false),
            ],
            &["//a:lib", "//a:lib_upstream"],
        ),
        (
            "a library with min_os",
            library_with_min_os("//a:lib", &[]),
            &["//a:lib_min_os"],
        ),
        (
            "a manual library with min_os",
            library_with_min_os("//a:lib", &["manual"]),
            &["//a:lib_min_os"],
        ),
        (
            "a manual library named net_min_os",
            library("//a:net_min_os", &["manual"]),
            &["//a:net_min_os", "//a:net_min_os_upstream"],
        ),
        (
            "a library named net_min_os with min_os",
            library_with_min_os("//a:net_min_os", &[]),
            &["//a:net_min_os_min_os"],
        ),
        (
            "a manual library named net_min_os with min_os",
            library_with_min_os("//a:net_min_os", &["manual"]),
            &["//a:net_min_os_min_os"],
        ),
    ];
    for (what, rules, want) in cases {
        let graph = graph(&rules);
        assert_eq!(
            graph.without_forwarded(graph.file_owners(&strings(&["//a:a.swift"]))),
            want,
            "{what}"
        );
    }
}

fn borrower(name: &str, (kind, attribute): (&str, &str), of: &str, tags: &[&str]) -> String {
    serde_json::json!({"type": "RULE", "rule": {
        "name": name,
        "ruleClass": kind,
        "ruleInput": [of],
        "attribute": [
            {"name": attribute, "stringValue": of},
            {"name": "tags", "stringListValue": tags},
        ],
    }})
    .to_string()
}

#[test]
fn a_file_is_also_checked_in_the_targets_that_compile_its_owner() {
    let library = || rule("//a:lib", &["//a:a.rs"], &[]);
    let cases: [(&str, Vec<String>, &[&str]); 8] = [
        (
            "a Rust test crate",
            vec![
                library(),
                borrower("//a:t", ("rust_test", "crate"), "//a:lib", &[]),
            ],
            &["//a:lib", "//a:t"],
        ),
        (
            "a Go test that embeds a library that embeds another",
            vec![
                library(),
                borrower("//a:outer", ("go_library", "embed"), "//a:lib", &[]),
                borrower("//a:t", ("go_test", "embed"), "//a:outer", &[]),
            ],
            &["//a:lib", "//a:outer", "//a:t"],
        ),
        (
            "a wrapper around a manual test",
            vec![
                library(),
                borrower(
                    "//a:t_upstream",
                    ("go_test", "embed"),
                    "//a:lib",
                    &["manual"],
                ),
                borrower("//a:t", ("forward", "upstream"), "//a:t_upstream", &[]),
            ],
            &["//a:lib", "//a:t"],
        ),
        (
            "a test of the wrapper and not of the target that lists the file",
            vec![
                library(),
                borrower("//a:public", ("forward", "upstream"), "//a:lib", &[]),
                borrower("//a:t", ("rust_test", "crate"), "//a:public", &[]),
            ],
            &["//a:lib", "//a:t"],
        ),
        (
            "a test that names the library through an alias",
            vec![
                library(),
                graph_rule_of_kind("//a:name", "alias", &["//a:lib"], &[]),
                borrower("//a:t", ("rust_test", "crate"), "//a:name", &[]),
            ],
            &["//a:lib", "//a:t"],
        ),
        (
            "a manual test, which a directory scope leaves out too",
            vec![
                library(),
                borrower("//a:t", ("rust_test", "crate"), "//a:lib", &["manual"]),
            ],
            &["//a:lib"],
        ),
        (
            "a rule of another kind that names its input crate",
            vec![
                library(),
                borrower("//a:t", ("crates_deploy", "crate"), "//a:lib", &[]),
            ],
            &["//a:lib"],
        ),
        (
            "a dependent, which compiles only its own sources",
            vec![
                library(),
                borrower("//a:t", ("rust_test", "deps"), "//a:lib", &[]),
            ],
            &["//a:lib"],
        ),
    ];
    for (what, rules, want) in cases {
        let graph = graph(&rules);
        let owners = graph.file_owners(&strings(&["//a:a.rs"]));
        assert_eq!(
            graph.without_forwarded(graph.with_source_users(owners)),
            want,
            "{what}"
        );
    }
}
