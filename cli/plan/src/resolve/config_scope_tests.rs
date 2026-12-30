use super::*;
use crate::args::Command;
use crate::resolve::exclude::apply;
use crate::resolve::types::KEEP_GOING_PARTIAL;
use crate::resolve::{NeverQuery, QueryResult};
use core::cell::RefCell;
use dx_path::pattern::pattern_covers;
use dx_test_scratch::write;
use dx_testing::cli::strings;
use std::fs;
use std::io;

type Attributes = Vec<(&'static str, &'static str, Vec<String>)>;

#[derive(Clone)]
enum Node {
    Attributed(&'static str, Attributes),
    Generated,
    Rule(&'static str, Vec<String>),
    Source,
    Group,
}

fn record(
    label: &str,
    class: &str,
    inputs: &[String],
    attributes: &Attributes,
) -> serde_json::Value {
    let attribute: Vec<serde_json::Value> = attributes
        .iter()
        .map(|(name, kind, labels)| match (*kind, labels.as_slice()) {
            (_, []) => serde_json::json!({"name": name, "type": kind}),
            ("LABEL" | "STRING", [first, ..]) => {
                serde_json::json!({"name": name, "type": kind, "stringValue": first})
            }
            (_, labels) => {
                serde_json::json!({"name": name, "type": kind, "stringListValue": labels})
            }
        })
        .collect();
    serde_json::json!({
        "type": "RULE",
        "rule": {"name": label, "ruleClass": class, "ruleInput": inputs, "attribute": attribute},
    })
}

struct GraphQuery {
    broken: RefCell<BTreeSet<String>>,
    nodes: RefCell<BTreeMap<String, Node>>,
    runs: RefCell<Vec<String>>,
}

impl GraphQuery {
    fn new() -> Self {
        let rule = |class: &'static str, inputs: &[&str]| Node::Rule(class, strings(inputs));
        let nodes = [
            (
                "//app:lib",
                rule(
                    "rust_library",
                    &[
                        "//app:lib.rs",
                        "//shared:files",
                        "//app:gen",
                        "//app:tool",
                        "@ext//:x",
                    ],
                ),
            ),
            (
                "//app:tool",
                rule("alias", &["//app:bin.rs", "//app:nested"]),
            ),
            ("//app:nested", rule("filegroup", &["//app:deep.txt"])),
            (
                "//app:gen",
                rule("genrule", &["//app:gen.in", "//app:visible"]),
            ),
            ("//app:visible", Node::Group),
            ("//app:gen.out", Node::Generated),
            (
                "//shared:files",
                rule("filegroup", &["//shared:a.json", "//shared:inner"]),
            ),
            ("//shared:inner", rule("filegroup", &["//shared:b.json"])),
            (
                "//other:lib",
                Node::Attributed(
                    "py_library",
                    vec![
                        ("srcs", "LABEL_LIST", strings(&["//other:a.py"])),
                        ("deps", "LABEL_LIST", strings(&["//app:lib"])),
                        (
                            "data",
                            "LABEL_LIST",
                            strings(&["//app:gen.out", "//shared:files"]),
                        ),
                    ],
                ),
            ),
            ("//app:lib.rs", Node::Source),
            ("//app:bin.rs", Node::Source),
            ("//app:deep.txt", Node::Source),
            ("//app:gen.in", Node::Source),
            ("//shared:a.json", Node::Source),
            ("//shared:b.json", Node::Source),
            ("//other:a.py", Node::Source),
        ];
        Self {
            broken: RefCell::new(BTreeSet::new()),
            nodes: RefCell::new(
                nodes
                    .into_iter()
                    .map(|(name, node)| (name.to_owned(), node))
                    .collect(),
            ),
            runs: RefCell::new(Vec::new()),
        }
    }

    fn answer(&self, expression: &str) -> String {
        let nodes = self.nodes.borrow();
        let broken = self.broken.borrow();
        let (listed, looks_ahead) = match expression.strip_prefix("let p = set(") {
            Some(rest) => (rest.split(')').next().unwrap_or_default(), true),
            None => (expression, false),
        };
        let mut named: BTreeMap<&str, &Node> = listed
            .split('"')
            .skip(1)
            .step_by(2)
            .flat_map(|scope| expand(&nodes, scope))
            .collect();
        if looks_ahead {
            let mut pending: Vec<&Node> = named.values().copied().collect();
            while let Some(held) = pending.pop() {
                let Node::Rule(_, inputs) = held else {
                    continue;
                };
                for input in inputs {
                    if let Some((name, found)) = nodes.get_key_value(input)
                        && named.insert(name, found).is_none()
                    {
                        pending.push(found);
                    }
                }
            }
        }
        named.retain(|label, _| !broken.contains(*label));
        let lines: Vec<String> = named
            .into_iter()
            .map(|(label, node)| match node {
                Node::Rule(class, inputs) => record(label, class, inputs, &Vec::new()),
                Node::Attributed(class, attributes) => {
                    let inputs: BTreeSet<String> = attributes
                        .iter()
                        .flat_map(|(_, _, labels)| labels.iter().cloned())
                        .collect();
                    let inputs: Vec<String> = inputs.into_iter().collect();
                    record(label, class, &inputs, attributes)
                }
                Node::Source => {
                    serde_json::json!({"type": "SOURCE_FILE", "sourceFile": {"name": label}})
                }
                Node::Generated => {
                    serde_json::json!({"type": "GENERATED_FILE", "generatedFile": {"name": label}})
                }
                Node::Group => {
                    serde_json::json!({"type": "PACKAGE_GROUP", "packageGroup": {"name": label}})
                }
            })
            .map(|record| record.to_string())
            .collect();
        lines.join("\n")
    }

    fn take_runs(&self) -> Vec<String> {
        self.runs.take()
    }
}

impl QueryRunner for GraphQuery {
    fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
        let file = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--query_file="))
            .ok_or_else(|| io::Error::other("no query file"))?;
        let expression = fs::read_to_string(file)?;
        self.runs.borrow_mut().push(expression.clone());
        let fails = self
            .broken
            .borrow()
            .iter()
            .any(|label| expression.contains(&format!("\"{label}\"")));
        Ok(QueryResult {
            code: Some(if fails { KEEP_GOING_PARTIAL } else { 0i32 }),
            stderr: Vec::new(),
            stdout: self.answer(&expression).into_bytes(),
        })
    }
}

fn expand<'graph>(
    nodes: &'graph BTreeMap<String, Node>,
    scope: &str,
) -> Vec<(&'graph str, &'graph Node)> {
    let is_rule = |node: &Node| matches!(node, Node::Rule(..) | Node::Attributed(..));
    nodes
        .iter()
        .filter(|(name, node)| {
            pattern_covers(scope, name) && (is_rule(node) || pattern_covers(name, scope))
        })
        .map(|(name, node)| (name.as_str(), node))
        .collect()
}

fn workspace() -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir("dx-config-scope-sources-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, "app/BUILD.bazel", "").unwrap();
    scratch
}

fn labels(targets: &[String]) -> ResolvedScope {
    ResolvedScope {
        scope: dx_process::Scope::Labels(targets.to_vec()),
        targets: targets.to_vec(),
        excluded: Vec::new(),
        kept: Vec::new(),
    }
}

fn widened(scopes: &[String], root: &Path, runner: &dyn QueryRunner) -> Widened {
    ScopedSources::default()
        .widen(scopes, root, runner, &[])
        .expect("scoped sources")
}

fn widen(
    memo: &mut ScopedSources,
    scopes: &[String],
    root: &Path,
    runner: &dyn QueryRunner,
) -> Widened {
    memo.widen(scopes, root, runner, &[])
        .expect("scoped sources")
}

const UNIVERSE: [&str; 7] = [
    "//app:lib",
    "//app:tool",
    "//app:gen",
    "//app:gen.out",
    "//app:nested",
    "//shared:files",
    "//other:lib",
];

#[test]
fn every_run_asks_bazel_and_sees_its_current_graph() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let scope = strings(&["//broad:lib"]);
    let lib = |sources: &[&str]| Node::Rule("rust_library", strings(sources));
    let set = |name: &str, node| {
        drop(graph.nodes.borrow_mut().insert(name.to_owned(), node));
    };
    set("//broad:a.rs", Node::Source);
    set("//broad:b.rs", Node::Source);
    set("//broad:lib", lib(&["//broad:a.rs"]));
    let owned = || widened(&scope, root, &graph).owned_files;
    assert_eq!(owned(), Some(strings(&["broad/a.rs"])));
    assert_ne!(graph.take_runs(), Vec::<String>::new());
    set("//broad:lib", lib(&["//broad:a.rs", "//broad:b.rs"]));
    assert_eq!(owned(), Some(strings(&["broad/a.rs", "broad/b.rs"])));
    assert_ne!(graph.take_runs(), Vec::<String>::new());
}

fn owned_graph() -> GraphQuery {
    let graph = GraphQuery::new();
    let tagged = |tags: &[&str]| {
        let tags = [&["dx-has-checks"], tags].concat();
        Node::Attributed("rust_binary", vec![("tags", "STRING_LIST", strings(&tags))])
    };
    let check = |owner: &str, target: &str, tags: &[&str]| {
        let tags = [&["dx-check", "dx-lint", "manual"], tags].concat();
        Node::Attributed(
            "dx_lint_check",
            vec![
                ("owner", "STRING", strings(&[owner])),
                ("tags", "STRING_LIST", strings(&tags)),
                ("target", "LABEL", strings(&[target])),
            ],
        )
    };
    let leads = |class: &'static str, to: &str| Node::Rule(class, strings(&[to]));
    graph.nodes.borrow_mut().extend(
        [
            ("//own:fz", leads("fuzz_wrapper", "//own:fz_bin")),
            ("//own:fz_bin", tagged(&["dx-public-fz"])),
            ("//own:fz_bin.lint", check("fz_bin", "//own:fz_bin", &[])),
            ("//own:hand", tagged(&["manual"])),
            (
                "//own:hand.lint",
                check("hand", "//own:hand", &["dx-manual-owner"]),
            ),
            ("//own:image", Node::Rule("oci_image", Vec::new())),
            (
                "//own:image_quality",
                tagged(&["dx-public-image", "dx-public-index"]),
            ),
            (
                "//own:image_quality.lint",
                check("image_quality", "//own:image_quality", &[]),
            ),
            ("//own:index", leads("oci_image_index", "//own:image")),
            ("//own:min", tagged(&[])),
            ("//own:min.lint", check("min", "//own:min_min_os", &[])),
            ("//own:min_min_os", tagged(&[])),
            ("//own:own", tagged(&[])),
            ("//own:own.lint", check("own", "//own:own", &[])),
            ("//own:quiet", tagged(&["no-lint"])),
            ("//own/deep:deep", tagged(&[])),
            (
                "//own/deep:deep.lint",
                check("deep", "//own/deep:deep", &[]),
            ),
            ("//far:deep", leads("alias", "//own/deep:deep")),
            ("//far:hand", leads("alias", "//own:hand")),
            ("//far:image", leads("alias", "//own:image")),
            ("//far:min", leads("alias", "//own:min_min_os")),
            ("//far:own", leads("alias", "//own:own")),
            ("//far:quiet", leads("alias", "//own:quiet")),
            (
                "//far:suite",
                Node::Rule("test_suite", strings(&["//own:image", "//own:own"])),
            ),
            ("//far:twice", leads("alias", "//far:own")),
        ]
        .map(|(name, node)| (name.to_owned(), node)),
    );
    graph
}

#[test]
fn every_owner_in_scope_is_checked_or_noted() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = owned_graph();
    let excludes = strings(&["//own/deep/..."]);
    let hand = &["//own:hand"][..];
    let quiet = &["//own:quiet"][..];
    let none = &[][..];
    for (targets, checked, manual, opted_out) in [
        (&["//own"][..], &["own"][..], none, none),
        (&["//own:own"], &["own"], none, none),
        (&["//own:own.lint"], &["own"], none, none),
        (&["//own:fz"], &["fz_bin"], none, none),
        (&["//own:min_min_os"], &["min"], none, none),
        (&["//own:hand"], &["hand"], none, none),
        (&["//own:quiet"], &[], none, quiet),
        (&["//own/deep"], &["deep"], none, none),
        (&["//far:own"], &["own"], none, none),
        (&["//far:twice"], &["own"], none, none),
        (&["//far:suite"], &["image_quality", "own"], none, none),
        (&["//own:image"], &["image_quality"], none, none),
        (&["//own:index"], &["image_quality"], none, none),
        (&["//far:image"], &["image_quality"], none, none),
        (&["//far:min"], &["min"], none, none),
        (&["//far:hand"], &["hand"], none, none),
        (&["//far:quiet"], &[], none, quiet),
        (&["//far:deep"], &["deep"], none, none),
        (
            &["//far/..."],
            &["image_quality", "min", "own"],
            hand,
            quiet,
        ),
        (
            &["//far:all", "//far:deep"],
            &["deep", "image_quality", "min", "own"],
            hand,
            quiet,
        ),
        (
            &["//own/..."],
            &["fz_bin", "image_quality", "min", "own"],
            hand,
            quiet,
        ),
        (
            &["//own/...", "//own/deep/..."],
            &["deep", "fz_bin", "image_quality", "min", "own"],
            hand,
            quiet,
        ),
        (
            &["//..."],
            &["fz_bin", "image_quality", "min", "own"],
            hand,
            quiet,
        ),
        (
            &["//...", "//own/deep/..."],
            &["deep", "fz_bin", "image_quality", "min", "own"],
            hand,
            quiet,
        ),
        (
            &["//...", "//own/deep"],
            &["deep", "fz_bin", "image_quality", "min", "own"],
            hand,
            quiet,
        ),
        (
            &["//...", "//far:deep"],
            &["deep", "fz_bin", "image_quality", "min", "own"],
            hand,
            quiet,
        ),
        (
            &["//...", "//far:hand"],
            &["fz_bin", "hand", "image_quality", "min", "own"],
            none,
            quiet,
        ),
        (
            &["//...", "//own:hand"],
            &["fz_bin", "hand", "image_quality", "min", "own"],
            none,
            quiet,
        ),
    ] {
        let targets = strings(targets);
        let resolved = apply(labels(&targets), &excludes, &targets).expect("scope");
        let selected = widened(&resolved.targets, root, &graph)
            .checks
            .select(&resolved, &excludes, Command::Lint)
            .expect("every owner has a check or opts out");
        let owners: BTreeSet<&str> = selected
            .owners
            .values()
            .filter_map(|owner| Some(owner.rsplit_once(':')?.1))
            .collect();
        assert_eq!(owners, checked.iter().copied().collect(), "{targets:?}");
        let set = |labels: &[&str]| strings(labels).into_iter().collect::<BTreeSet<_>>();
        assert_eq!(selected.manual, set(manual), "{targets:?}");
        assert_eq!(selected.opted_out, set(opted_out), "{targets:?}");
    }
}

#[test]
fn a_named_target_that_no_check_covers_is_noted() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = owned_graph();
    let lib = |attribute: &'static str, file: &str, tags: &[&str]| {
        Node::Attributed(
            "py_library",
            vec![
                (attribute, "LABEL_LIST", strings(&[file])),
                ("tags", "STRING_LIST", strings(tags)),
            ],
        )
    };
    let alias = |to: &str| Node::Attributed("alias", vec![("actual", "LABEL", strings(&[to]))]);
    let files = ["data", "hand", "plain", "template"];
    for file in files {
        write(root, &format!("bare/{file}.py"), "").unwrap();
    }
    graph.nodes.borrow_mut().extend(
        files
            .map(|file| (format!("//bare:{file}.py"), Node::Source))
            .into_iter()
            .chain(
                [
                    ("//bare:data", lib("data", "//bare:data.py", &[])),
                    ("//bare:hand", lib("srcs", "//bare:hand.py", &["manual"])),
                    ("//bare:plain", lib("srcs", "//bare:plain.py", &[])),
                    (
                        "//bare:template",
                        lib("template", "//bare:template.py", &[]),
                    ),
                    ("//lead:hand", alias("//bare:hand")),
                    ("//lead:plain", alias("//bare:plain")),
                    (
                        "//lead:suite",
                        Node::Rule(
                            "test_suite",
                            strings(&["//bare:hand", "//bare:plain", "//own:own"]),
                        ),
                    ),
                    ("//lead:twice", alias("//lead:hand")),
                ]
                .map(|(name, node)| (name.to_owned(), node)),
            ),
    );
    let hand = &["//bare:hand"][..];
    let plain = &["//bare:plain"][..];
    let none = &[][..];
    for (targets, checked, unchecked) in [
        (&["//bare:data"][..], none, none),
        (&["//bare:hand"], none, hand),
        (&["//bare:plain"], none, plain),
        (&["//bare:template"], none, &["//bare:template"]),
        (&["//lead:hand"], none, hand),
        (&["//lead:plain"], none, plain),
        (&["//lead:twice"], none, hand),
        (
            &["//lead:suite"],
            &["//own:own"],
            &["//bare:hand", "//bare:plain"],
        ),
        (&["//own:own"], &["//own:own"], none),
        (&["//bare/..."], none, plain),
        (&["//lead/..."], &["//own:own"], plain),
        (
            &["//lead/...", "//lead:hand"],
            &["//own:own"],
            &["//bare:hand", "//bare:plain"],
        ),
    ] {
        let targets = strings(targets);
        let mut checks = widened(&targets, root, &graph).checks;
        checks
            .keep_unchecked_sources(&dx_adopt::SourceTree::settled(root))
            .expect("files");
        let selected = checks
            .select(&labels(&targets), &[], Command::Lint)
            .expect("select");
        let owners: Vec<&String> = selected.owners.values().collect();
        assert_eq!(owners, checked.iter().collect::<Vec<_>>(), "{targets:?}");
        assert_eq!(
            Vec::from_iter(selected.unchecked),
            strings(unchecked),
            "{targets:?}"
        );
    }
}

#[test]
fn a_named_target_that_no_check_belongs_to_is_told_apart() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = owned_graph();
    let tagged =
        |tags: &[&str]| Node::Attributed("genrule", vec![("tags", "STRING_LIST", strings(tags))]);
    let alias = |to: &str| Node::Attributed("alias", vec![("actual", "LABEL", strings(&[to]))]);
    write(root, "gen/notes.txt", "").unwrap();
    graph.nodes.borrow_mut().extend(
        [
            ("//gen:calm", tagged(&["no-lint"])),
            ("//gen:made", tagged(&[])),
            ("//gen:notes.txt", Node::Source),
            ("//gen:gen", tagged(&[])),
            ("//lead:calm", alias("//gen:calm")),
            ("//lead:made", alias("//gen:made")),
            ("//lead:own", alias("//own:own")),
        ]
        .map(|(name, node)| (name.to_owned(), node)),
    );
    for (scopes, resolved, command, noted) in [
        (
            &["//gen:made"][..],
            &["//gen:made"][..],
            Command::Lint,
            &["//gen:made"][..],
        ),
        (&["//gen"], &["//gen"], Command::Lint, &["//gen:gen"]),
        (
            &["//gen:notes.txt"],
            &["//gen:notes.txt"],
            Command::Lint,
            &["//gen:notes.txt"],
        ),
        (
            &["//lead:made"],
            &["//lead:made"],
            Command::Lint,
            &["//lead:made"],
        ),
        (&["//lead:own"], &["//lead:own"], Command::Lint, &[]),
        (&["//own:own"], &["//own:own"], Command::Lint, &[]),
        (&["//gen:calm"], &["//gen:calm"], Command::Lint, &[]),
        (&["//lead:calm"], &["//lead:calm"], Command::Lint, &[]),
        (
            &["//gen:calm"],
            &["//gen:calm"],
            Command::Format,
            &["//gen:calm"],
        ),
        (&["//gen/..."], &["//gen/..."], Command::Lint, &[]),
        (&["//gen:absent"], &["//gen:absent"], Command::Lint, &[]),
        (&["gen/notes.txt"], &["//gen:made"], Command::Lint, &[]),
        (
            &["//...", "//gen:made"],
            &["//...", "//gen:made"],
            Command::Lint,
            &["//gen:made"],
        ),
    ] {
        let resolved = labels(&strings(resolved));
        let mut checks = widened(&resolved.targets, root, &graph).checks;
        checks
            .keep_unchecked_sources(&dx_adopt::SourceTree::settled(root))
            .expect("files");
        let scopes = strings(scopes);
        let selected = checks
            .select_for_files(
                &resolved,
                &[],
                command,
                (&scopes, &named_files(&scopes, root)),
            )
            .expect("select");
        assert_eq!(
            Vec::from_iter(selected.without_checks),
            strings(noted),
            "{scopes:?} {command:?}"
        );
    }
}

#[test]
fn a_named_file_is_noted_only_when_no_check_covers_that_file() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let srcs = |files: &[&str]| ("srcs", "LABEL_LIST", strings(files));
    let tags = |tags: &[&str]| ("tags", "STRING_LIST", strings(tags));
    let both = &["//mix:bare.py", "//mix:held.py"];
    graph.nodes.borrow_mut().extend(
        [
            ("//mix:bare.py", Node::Source),
            ("//mix:held.py", Node::Source),
            (
                "//mix:lib",
                Node::Attributed(
                    "py_library",
                    vec![
                        srcs(&["//mix:held.py"]),
                        tags(&["dx-has-checks", "no-lint"]),
                    ],
                ),
            ),
            (
                "//mix:files",
                Node::Attributed("filegroup", vec![srcs(both)]),
            ),
        ]
        .map(|(name, node)| (name.to_owned(), node)),
    );
    write(root, "mix/bare.py", "").unwrap();
    write(root, "mix/held.py", "").unwrap();
    let files = &["//mix:files"][..];
    for (scopes, targets, noted) in [
        (
            &["mix/held.py"][..],
            &["//mix:files", "//mix:lib"][..],
            &[][..],
        ),
        (&["mix/bare.py"], files, files),
        (
            &["mix/held.py", "//mix:files"],
            &["//mix:files", "//mix:lib"],
            files,
        ),
    ] {
        let resolved = labels(&strings(targets));
        let mut checks = widened(&resolved.targets, root, &graph).checks;
        checks
            .keep_unchecked_sources(&dx_adopt::SourceTree::settled(root))
            .expect("files");
        let scopes = strings(scopes);
        let named = named_files(&scopes, root);
        let selected = checks
            .select_for_files(&resolved, &[], Command::Lint, (&scopes, &named))
            .expect("select");
        assert_eq!(
            Vec::from_iter(selected.unchecked),
            strings(noted),
            "{scopes:?}"
        );
    }
}

#[test]
fn only_an_owner_whose_package_did_not_load_may_lack_a_check() {
    let scratch = workspace();
    let owners = ["//bad:lib", "//good:lib"];
    let graph = GraphQuery::new();
    graph.nodes.borrow_mut().extend(owners.map(|name| {
        let tags = vec![("tags", "STRING_LIST", strings(&["dx-has-checks"]))];
        (name.to_owned(), Node::Attributed("rust_library", tags))
    }));
    graph
        .broken
        .borrow_mut()
        .extend(strings(&["//bad/...", "//bad:all"]));
    let checks = widened(
        &strings(&["//bad/...", "//good/..."]),
        scratch.path(),
        &graph,
    )
    .checks;
    let select = |name: &str| checks.select(&labels(&strings(&[name])), &[], Command::Lint);
    let [bad, good] = owners;
    let unsure = select(bad).expect("its package did not load").unsure;
    assert_eq!(unsure, [bad.to_owned()].into());
    let error = select(good).expect_err("its package loaded");
    assert!(error.to_string().contains(good), "{error}");
}

#[test]
fn every_subset_of_a_scope_the_run_queried_answers_as_a_fresh_query_would() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let universe = strings(&UNIVERSE);
    let mut memo = ScopedSources::default();
    drop(widen(&mut memo, &universe, root, &graph));
    drop(graph.take_runs());
    for mask in 1..(1u32 << universe.len()) {
        let subset: Vec<String> = universe
            .iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1u32 << bit) != 0)
            .map(|(_, label)| label.clone())
            .collect();
        let fresh = widened(&subset, root, &graph);
        drop(graph.take_runs());
        let known = widen(&mut memo, &subset, root, &NeverQuery);
        let selected = |widened: &Widened| {
            widened
                .checks
                .select(&labels(&subset), &[], Command::Lint)
                .expect("no owner lacks a check")
        };
        assert_eq!(selected(&known), selected(&fresh), "{subset:?}");
        assert_eq!(known.owned_files, fresh.owned_files, "{subset:?}");
        assert_eq!(known.inert, fresh.inert, "{subset:?}");
        assert_eq!(known.placed, fresh.placed, "{subset:?}");
    }
}

#[test]
fn a_wider_scope_queries_only_the_targets_the_run_has_not_seen() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let mut memo = ScopedSources::default();
    drop(widen(&mut memo, &strings(&["//app:gen"]), root, &graph));
    drop(graph.take_runs());
    let wider = widen(
        &mut memo,
        &strings(&["//app:gen", "//app:tool"]),
        root,
        &graph,
    )
    .owned_files;
    assert_eq!(wider, Some(strings(&["app/bin.rs"])));
    let runs = graph.take_runs();
    assert_eq!(
        runs.first().map(String::as_str),
        Some("set(\"//app:tool\")")
    );
    assert!(
        runs.iter().all(|run| !run.contains("//app:gen\"")),
        "{runs:?}"
    );
}

#[test]
fn a_pattern_scope_is_kept_as_a_group_and_teaches_its_targets() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let pattern = strings(&["//app/..."]);
    let mut memo = ScopedSources::default();
    let tree = widen(&mut memo, &pattern, root, &graph);
    let owned = tree.owned_files.as_deref().expect("every target loaded");
    assert!(owned.contains(&"shared/a.json".to_owned()), "{tree:?}");
    assert_eq!(widen(&mut memo, &pattern, root, &NeverQuery), tree);
    assert_eq!(
        widen(&mut memo, &strings(&["//app:tool"]), root, &NeverQuery).owned_files,
        Some(strings(&["app/bin.rs"]))
    );
    assert!(!names_one_target("//app:all"));
    assert!(!names_one_target("//app/...:all"));
    assert!(names_one_target("//app:gen"));
}

#[test]
fn patterns_and_labels_are_walked_together_and_known_apart() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let tree = strings(&["//app/..."]);
    let fresh = widened(&tree, root, &graph);
    let walked = |runs: &[String]| runs.iter().filter(|run| !run.starts_with("kind(")).count();
    let rounds = walked(&graph.take_runs());
    for labels in [
        ["//other:lib", "//shared:files"],
        ["//app:gen", "//app:gen.in"],
        ["//app:gen.out", "//shared:a.json"],
    ] {
        let mixed: Vec<String> = tree.iter().cloned().chain(strings(&labels)).collect();
        let mut memo = ScopedSources::default();
        let together = widen(&mut memo, &mixed, root, &graph);
        let runs = graph.take_runs();
        assert!(walked(&runs) <= rounds, "{runs:?}");
        let apart = widened(&strings(&labels), root, &graph);
        drop(graph.take_runs());
        let files = |widened: &Widened| -> BTreeSet<String> {
            let owned = widened.owned_files.clone();
            owned.expect("every target loaded").into_iter().collect()
        };
        assert_eq!(
            files(&together),
            &files(&fresh) | &files(&apart),
            "{labels:?}"
        );
        assert_eq!(widen(&mut memo, &mixed, root, &NeverQuery), together);
        let known = widen(&mut memo, &tree, root, &NeverQuery);
        assert_eq!(known.owned_files, fresh.owned_files, "{labels:?}");
    }
}

#[test]
fn the_targets_that_loaded_are_kept_when_another_target_fails_to_load() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    drop(graph.nodes.borrow_mut().insert(
        "//broken:lib".to_owned(),
        Node::Rule("rust_library", strings(&["//broken:lib.rs"])),
    ));
    let _broken = graph.broken.borrow_mut().insert("//broken:lib".to_owned());
    let union = strings(&["//app:gen", "//broken:lib", "//other:lib"]);
    let mut memo = ScopedSources::default();
    drop(widen(&mut memo, &union, root, &graph));
    drop(graph.take_runs());
    let loaded = strings(&["//app:gen", "//other:lib"]);
    let fresh = widened(&loaded, root, &graph);
    drop(graph.take_runs());
    assert_eq!(widen(&mut memo, &loaded, root, &NeverQuery), fresh);
    drop(widen(&mut memo, &union, root, &graph));
    assert_eq!(graph.take_runs(), strings(&["set(\"//broken:lib\")"]));
}

#[test]
fn nothing_is_kept_when_an_input_of_the_scope_fails_to_load() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let _broken = graph
        .broken
        .borrow_mut()
        .insert("//shared:files".to_owned());
    let scope = strings(&["//app:gen", "//app:lib"]);
    let mut memo = ScopedSources::default();
    drop(widen(&mut memo, &scope, root, &graph));
    drop(graph.take_runs());
    drop(widen(&mut memo, &scope, root, &graph));
    assert_ne!(
        graph.take_runs(),
        Vec::<String>::new(),
        "the inputs of //app:lib were not all resolved"
    );
}

#[test]
fn a_scope_owns_the_sources_its_rules_take_outside_data() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let list = |name: &'static str, labels: &[&str]| (name, "LABEL_LIST", strings(labels));
    for (name, node) in [
        (
            "//fixture:lib",
            Node::Attributed(
                "rust_library",
                vec![
                    list("srcs", &["//fixture:lib.rs", "//fixture:sources"]),
                    list("data", &["//fixture:corpus"]),
                ],
            ),
        ),
        (
            "//fixture:sources",
            Node::Attributed(
                "filegroup",
                vec![
                    list("srcs", &["//fixture:util.rs"]),
                    list("data", &["//fixture:testdata/c.zig"]),
                ],
            ),
        ),
        (
            "//fixture:corpus",
            Node::Rule(
                "filegroup",
                strings(&["//fixture:testdata/a.jl", "//fixture:testdata/b.cc"]),
            ),
        ),
        (
            "//fixture:both",
            Node::Attributed(
                "rust_test",
                vec![
                    list("srcs", &["//fixture:main.rs"]),
                    list("data", &["//fixture:main.rs", "//fixture:testdata/a.jl"]),
                ],
            ),
        ),
        (
            "//fixture:picked",
            Node::Attributed(
                "rust_test",
                vec![
                    list("srcs", &["//fixture:main.rs"]),
                    list("data", &["//fixture:testdata/b.cc"]),
                    ("crate_root", "LABEL", Vec::new()),
                ],
            ),
        ),
        (
            "//fixture:embeds",
            Node::Attributed(
                "rust_test",
                vec![
                    list("srcs", &["//fixture:main.rs"]),
                    list("compile_data", &["//fixture:testdata/c.zig"]),
                ],
            ),
        ),
        (
            "//fixture:suite",
            Node::Rule("test_suite", strings(&["//fixture:lib"])),
        ),
        (
            "//fixture:forwarded",
            Node::Attributed(
                "rust_test",
                vec![("crate", "LABEL", strings(&["//fixture:lib"]))],
            ),
        ),
        (
            "//fixture:hinted",
            Node::Attributed(
                "rust_test",
                vec![
                    list("srcs", &["//fixture:main.rs"]),
                    list("aspect_hints", &["//config:policy"]),
                ],
            ),
        ),
        (
            "//config:policy",
            Node::Attributed(
                "dx_tool_config",
                vec![list("srcs", &["//config:policy.toml"])],
            ),
        ),
        (
            "//far:test",
            Node::Attributed(
                "rust_test",
                vec![("crate", "LABEL", strings(&["//broken:lib"]))],
            ),
        ),
        (
            "//broken:lib",
            Node::Rule("rust_library", strings(&["//broken:lib.rs"])),
        ),
        ("//app:empty", Node::Rule("test_suite", Vec::new())),
        (
            "//fixture:extracted",
            Node::Rule("starlark_doc_extract", strings(&["//fixture:main.rs"])),
        ),
    ] {
        drop(graph.nodes.borrow_mut().insert(name.to_owned(), node));
    }
    for source in [
        "//fixture:lib.rs",
        "//fixture:util.rs",
        "//fixture:main.rs",
        "//fixture:testdata/a.jl",
        "//fixture:testdata/b.cc",
        "//fixture:testdata/c.zig",
        "//config:policy.toml",
        "//broken:lib.rs",
    ] {
        drop(
            graph
                .nodes
                .borrow_mut()
                .insert(source.to_owned(), Node::Source),
        );
    }
    let _broken = graph.broken.borrow_mut().insert("//broken:lib".to_owned());
    let files = |paths: &[&str]| Some(strings(paths));
    for (scopes, owned) in [
        (
            vec!["//app:lib"],
            files(&[
                "app/bin.rs",
                "app/deep.txt",
                "app/lib.rs",
                "shared/a.json",
                "shared/b.json",
            ]),
        ),
        (vec!["//app:tool"], files(&["app/bin.rs"])),
        (vec!["//other:lib"], files(&["other/a.py"])),
        (vec!["//app:nested"], files(&[])),
        (vec!["//app:gen"], files(&[])),
        (vec!["//app:lib.rs"], files(&["app/lib.rs"])),
        (
            vec!["//fixture:lib"],
            files(&["fixture/lib.rs", "fixture/util.rs"]),
        ),
        (vec!["//fixture:corpus"], files(&[])),
        (vec!["//fixture:both"], files(&["fixture/main.rs"])),
        (vec!["//fixture:embeds"], files(&["fixture/main.rs"])),
        (
            vec!["//fixture:picked"],
            files(&["fixture/main.rs", "fixture/testdata/b.cc"]),
        ),
        (
            vec!["//fixture:suite"],
            files(&["fixture/lib.rs", "fixture/util.rs"]),
        ),
        (
            vec!["//fixture/..."],
            files(&[
                "config/policy.toml",
                "fixture/lib.rs",
                "fixture/main.rs",
                "fixture/testdata/b.cc",
                "fixture/util.rs",
            ]),
        ),
        (
            vec!["//fixture:forwarded"],
            files(&["fixture/lib.rs", "fixture/util.rs"]),
        ),
        (
            vec!["//fixture:hinted"],
            files(&["config/policy.toml", "fixture/main.rs"]),
        ),
        (vec!["//fixture:extracted"], files(&[])),
        (vec!["//far:test"], None),
        (vec!["//broken:lib", "//app:gen"], None),
        (vec!["//app:empty"], None),
        (vec!["//..."], None),
    ] {
        assert_eq!(
            widened(&strings(&scopes), root, &graph).owned_files,
            owned,
            "{scopes:?}"
        );
    }
}

#[test]
fn a_folder_scope_knows_the_files_its_targets_place_also_on_a_second_lookup() {
    let scratch = workspace();
    let graph = GraphQuery::new();
    let mut memo = ScopedSources::default();
    for _ in 0i32..2i32 {
        let placed = widen(
            &mut memo,
            &strings(&["//other/..."]),
            scratch.path(),
            &graph,
        )
        .placed;
        assert_eq!(
            placed,
            Some(Placed {
                complete: true,
                files: BTreeSet::from(["other/a.py".to_owned()]),
                ..Placed::default()
            })
        );
    }
    let named = widen(
        &mut memo,
        &strings(&["//other:lib"]),
        scratch.path(),
        &graph,
    );
    assert_eq!(named.placed, None);
}

#[test]
fn levels_the_lookahead_already_holds_are_not_queried_again() {
    let scratch = workspace();
    let root = scratch.path();
    let graph = GraphQuery::new();
    let scope = strings(&["//app:lib"]);
    let found = widened(&scope, root, &graph);
    let runs = graph.take_runs();
    let listed = runs.iter().filter(|run| run.starts_with("set(")).count();
    assert_eq!(listed, 1, "only the scope itself is listed alone: {runs:?}");
    let files = found.owned_files.expect("every input resolved");
    assert!(
        files.contains(&"shared/b.json".to_owned()),
        "a source two filegroups down is owned: {files:?}"
    );
}
