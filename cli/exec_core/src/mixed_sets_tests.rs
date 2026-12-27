use super::*;
use dx_adopt::dependency_sets::discover;
use dx_plan::resolve::QueryResult;
use dx_test_scratch::tempdir;
use dx_testing::cli::graph_stdout;
use std::io;

const TWO_SETS: &str = r#"x = use_extension("@rules_dx//perl:extensions.bzl", "cpan")
x.lock(name = "cpan", lock = "//:cpan.lock.json")
x.lock(name = "cpan_tools", lock = "//tools:cpan.lock.json")
use_repo(x, "cpan", "cpan_tools")
y = use_extension("@rules_dx//d:extensions.bzl", "dub")
y.lock(name = "dub", lock = "//d:dub.lock.json")
use_repo(y, "dub")
"#;

const ONE_SET_EACH: &str = r#"x = use_extension("@rules_dx//perl:extensions.bzl", "cpan")
x.lock(name = "cpan", lock = "//:cpan.lock.json")
use_repo(x, "cpan")
y = use_extension("@rules_dx//d:extensions.bzl", "dub")
y.lock(name = "dub", lock = "//d:dub.lock.json")
use_repo(y, "dub")
"#;

struct Bazel(Vec<String>);

impl QueryRunner for Bazel {
    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        let is_mapping = argv.iter().any(|arg| arg == "dump_repo_mapping");
        let stdout = if is_mapping {
            serde_json::json!({
                "cpan": "rules_dx++cpan+cpan",
                "cpan_tools": "rules_dx++cpan+cpan_tools",
                "dub": "rules_dx++dub+dub",
                "other": "other+",
            })
            .to_string()
        } else {
            graph_stdout(&self.0)
        };
        Ok(QueryResult {
            code: Some(0),
            stderr: Vec::new(),
            stdout: stdout.into_bytes(),
        })
    }
}

fn rule(class: &str, name: &str, attr: &str, links: &[&str]) -> String {
    serde_json::json!({"type": "RULE", "rule": {
        "name": name,
        "ruleClass": class,
        "ruleOutput": [format!("{name}.out")],
        "attribute": [{"name": attr, "type": "LABEL_LIST", "stringListValue": links}],
    }})
    .to_string()
}

fn messages(module: &str, rules: &[String]) -> Vec<String> {
    let workspace = tempdir("dx-mixed-sets-");
    let registry = discover(module, &|_: &str| Err(io::ErrorKind::NotFound.into()))
        .expect("module loads")
        .expect("module has sets");
    mixed_sets(workspace.path(), &Bazel(rules.to_vec()), &[], &registry)
        .expect("mixed sets")
        .iter()
        .map(ToString::to_string)
        .collect()
}

#[test]
fn a_program_that_links_two_sets_of_one_ecosystem_is_named_with_both() {
    let library = |attr, links: &[&str]| rule("perl_library", "//lib:lib", attr, links);
    let program = |class, links: &[&str]| rule(class, "//app:app", "deps", links);
    let mixed = "//app:app uses packages from more than one cpan dependency set: cpan in //app:app, cpan_tools in //lib:lib";
    let tools = library("deps", &["@cpan_tools//:Moo"]);
    let cases: &[(&str, &str, Vec<String>, &[&str])] = &[
        (
            "through a library",
            TWO_SETS,
            vec![
                program("perl_binary", &["@cpan//:Moo", "//lib:lib"]),
                tools.clone(),
            ],
            &[mixed],
        ),
        (
            "through a label that names the main repository",
            TWO_SETS,
            vec![
                program("perl_binary", &["@cpan//:Moo", "@@//lib:lib"]),
                tools.clone(),
            ],
            &[mixed],
        ),
        (
            "through an output",
            TWO_SETS,
            vec![
                program("perl_test", &["@cpan//:Moo", "//lib:lib.out"]),
                tools.clone(),
            ],
            &[mixed],
        ),
        (
            "once for the programs that share a cause",
            TWO_SETS,
            vec![
                rule("perl_test", "//z:z", "deps", &["//app:mid"]),
                rule("perl_test", "//b:b", "deps", &["//app:mid"]),
                rule(
                    "perl_library",
                    "//app:mid",
                    "deps",
                    &["@cpan//:Moo", "@cpan_tools//:Moo"],
                ),
            ],
            &[
                "//b:b uses packages from more than one cpan dependency set: cpan in //app:mid, cpan_tools in //app:mid",
            ],
        ),
        (
            "a library alone",
            TWO_SETS,
            vec![
                program("perl_library", &["@cpan//:Moo", "//lib:lib"]),
                tools.clone(),
            ],
            &[],
        ),
        (
            "a file it only reads",
            TWO_SETS,
            vec![
                program("perl_binary", &["@cpan//:Moo", "//lib:lib"]),
                library("data", &["@cpan_tools//:Moo"]),
            ],
            &[],
        ),
        (
            "two ecosystems",
            TWO_SETS,
            vec![program(
                "perl_binary",
                &["@cpan//:Moo", "@dub//:vibe", "@other//:x"],
            )],
            &[],
        ),
        (
            "one set each",
            ONE_SET_EACH,
            vec![program("perl_binary", &["@cpan//:Moo", "//lib:lib"]), tools],
            &[],
        ),
    ];
    for case in cases {
        assert_eq!(messages(case.1, &case.2), case.3, "{}", case.0);
    }
}
