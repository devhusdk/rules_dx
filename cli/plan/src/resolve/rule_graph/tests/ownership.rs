use super::{graph, sample};
use dx_testing::cli::{graph_rule as rule, graph_rule_of_kind, graph_rule_with_aspect, strings};
use serde_json::Value;

#[test]
fn own_sources_names_matched_rules_without_users_or_manual_rules() {
    let graph = sample();
    assert_eq!(graph.own_sources(&strings(&["//a:lib"])), ["//a:lib"]);
    let package = graph.own_sources(&strings(&["//c:all"]));
    assert!(package.contains(&"//c:t".to_owned()), "{package:?}");
    assert!(!package.contains(&"//c:m".to_owned()), "{package:?}");
    assert!(!package.contains(&"//a:t".to_owned()), "{package:?}");
    assert_eq!(
        graph.own_sources(&strings(&["//a:a.rs", "@@x+//:y"])).len(),
        0
    );
}

fn rule_reading(name: &str, inputs: &[&str], attribute: &Value) -> String {
    serde_json::json!({
        "type": "RULE",
        "rule": {"name": name, "ruleInput": inputs, "attribute": [attribute]},
    })
    .to_string()
}

#[test]
fn own_sources_adds_rules_that_read_a_selected_rules_sources() {
    let graph = graph(&[
        rule("//a:lib", &["//a:lib.rs"], &[]),
        rule_reading(
            "//a:unit",
            &["//a:lib"],
            &serde_json::json!({"name": "crate", "stringValue": "//a:lib"}),
        ),
        rule("//a:bin_upstream", &["//a:lib"], &["manual"]),
        rule_reading(
            "//a:bin",
            &["//a:bin_upstream"],
            &serde_json::json!({"name": "upstream", "stringValue": "//a:bin_upstream"}),
        ),
        rule("//a:hint", &["//a:schema.json"], &[]),
        rule_reading(
            "//a:corpus",
            &["//a:hint"],
            &serde_json::json!({
                "name": "aspect_hints",
                "selectorList": {"elements": [{"entries": [
                    {"label": "//conditions:default", "stringListValue": ["//a:hint"]},
                ]}]},
            }),
        ),
        rule_reading(
            "//a:user",
            &["//a:lib"],
            &serde_json::json!({"name": "deps", "stringListValue": ["//a:lib"]}),
        ),
    ]);
    assert_eq!(
        graph.own_sources(&strings(&["//a:lib"])),
        ["//a:lib", "//a:unit"]
    );
    assert_eq!(
        graph.own_sources(&strings(&["//a:bin_upstream"])),
        ["//a:bin"]
    );
    assert_eq!(
        graph.own_sources(&strings(&["//a:hint"])),
        ["//a:corpus", "//a:hint"]
    );
}

#[test]
fn own_sources_follow_generated_files_filegroups_and_aliases() {
    let generated = serde_json::json!({
        "type": "RULE",
        "rule": {
            "name": "//a:gen",
            "ruleClass": "genrule",
            "ruleInput": ["//a:schema.json"],
            "ruleOutput": ["//a:gen.rs"],
        },
    })
    .to_string();
    let written = serde_json::json!({
        "type": "RULE",
        "rule": {
            "name": "//a:write",
            "ruleClass": "write_file",
            "ruleInput": ["//a:template.txt"],
            "ruleOutput": ["//a:written.rs"],
        },
    })
    .to_string();
    let graph = graph(&[
        generated,
        written,
        graph_rule_of_kind("//a:lib", "rust_library", &["//a:gen", "//a:lib.rs"], &[]),
        graph_rule_of_kind("//a:file_user", "rust_library", &["//a:written.rs"], &[]),
        graph_rule_of_kind("//a:lib_alias", "alias", &["//a:lib"], &[]),
        rule_reading(
            "//a:unit",
            &["//a:lib_alias"],
            &serde_json::json!({"name": "crate", "stringValue": "//a:lib_alias"}),
        ),
        graph_rule_of_kind("//a:bin", "rust_binary", &["//a:lib_alias"], &[]),
        graph_rule_of_kind("//a:py_files", "filegroup", &["//a:x.py"], &[]),
        graph_rule_of_kind("//a:py", "py_library", &["//a:py_files"], &[]),
    ]);
    assert_eq!(
        graph.own_sources(&strings(&["//a:gen"])),
        ["//a:gen", "//a:lib", "//a:lib_alias", "//a:unit"]
    );
    assert_eq!(
        graph.own_sources(&strings(&["//a:write"])),
        ["//a:file_user", "//a:write"]
    );
    assert_eq!(
        graph.own_sources(&strings(&["//a:py_files"])),
        ["//a:py", "//a:py_files"]
    );
}

#[test]
fn own_sources_and_direct_users_add_one_hop_of_reverse_dependencies() {
    let graph = graph(&[
        rule("//a:lib", &["//a:lib.rs"], &[]),
        rule_reading(
            "//a:unit",
            &["//a:lib"],
            &serde_json::json!({"name": "crate", "stringValue": "//a:lib"}),
        ),
        rule("//b:bin", &["//a:lib"], &[]),
        rule("//b:app", &["//b:bin"], &[]),
        rule("//b:held", &["//a:lib"], &["manual"]),
        graph_rule_of_kind("//a:lib_alias", "alias", &["//a:lib"], &[]),
        rule("//c:via_alias", &["//a:lib_alias"], &[]),
    ]);
    assert_eq!(
        graph.own_sources_and_direct_users(&strings(&["//a:lib"])),
        [
            "//a:lib",
            "//a:lib_alias",
            "//a:unit",
            "//b:bin",
            "//c:via_alias"
        ]
    );
    assert_eq!(
        graph.own_sources_and_direct_users(&strings(&["//b:app"])),
        ["//b:app"]
    );
}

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
fn package_scopes_seed_every_rule_they_hold() {
    let graph = sample();
    assert_eq!(graph.affected(&strings(&["//d/..."])), ["//d:lone"]);
    assert_eq!(graph.affected(&strings(&["//e/..."])), Vec::<String>::new());
    assert_eq!(graph.affected(&strings(&["//d:all"])), ["//d:lone"]);
    assert_eq!(graph.affected(&strings(&["//c/..."])), ["//c:m", "//c:t"]);
    assert_eq!(graph.affected(&strings(&["//b:*"])), ["//b:t"]);
}

#[test]
fn owners_are_the_direct_users_of_a_file() {
    let graph = sample();
    assert_eq!(graph.owners_of(&strings(&["//a:a.txt"])), ["//a:lib"]);
    assert_eq!(
        graph.owners_of(&strings(&["//a:nobody.txt"])),
        Vec::<String>::new()
    );
    let owners = strings(&["//a:lib"]);
    assert!(graph.inputs_of(&owners).contains("//a:a.txt"));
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
