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
fn the_inputs_of_a_rule_include_its_files() {
    let graph = sample();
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

fn forward(name: &str, upstream: &str, tags: &[&str]) -> String {
    serde_json::json!({"type": "RULE", "rule": {
        "name": name,
        "ruleClass": "_swift_library_forward",
        "ruleInput": ["//a:a.swift", upstream],
        "attribute": [
            {"name": "upstream", "stringValue": upstream},
            {"name": "tags", "stringListValue": tags},
        ],
    }})
    .to_string()
}

#[test]
fn manual_owners_whose_upstream_a_regular_or_min_os_owner_forwards_are_left_out() {
    let graph = graph(&[
        rule("//a:lib_upstream", &["//a:a.swift"], &["manual"]),
        forward("//a:lib", "//a:lib_upstream", &["manual"]),
        forward("//a:lib_min_os", "//a:lib_upstream", &[]),
        rule("//a:tagged_upstream", &["//a:a.swift"], &["manual"]),
        forward("//a:tagged", "//a:tagged_upstream", &["manual"]),
        forward("//a:tagged_min_os", "//a:tagged_upstream", &["manual"]),
        rule("//a:hand_upstream", &["//a:a.swift"], &["manual"]),
        forward("//a:hand", "//a:hand_upstream", &["manual"]),
        rule("//a:plain_upstream", &["//a:a.swift"], &[]),
        forward("//a:plain", "//a:plain_upstream", &[]),
    ]);
    assert_eq!(
        graph.without_forwarded(graph.file_owners(&strings(&["//a:a.swift"]))),
        [
            "//a:hand",
            "//a:hand_upstream",
            "//a:lib_min_os",
            "//a:plain",
            "//a:plain_upstream",
            "//a:tagged_min_os"
        ]
    );
}
