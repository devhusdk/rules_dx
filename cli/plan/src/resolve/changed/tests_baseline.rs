use super::baseline::{
    self, Baseline, BaselineStore as _, Comparison, LocalBaselineStore, ModuleState, RcScope,
    RcState, baseline_id, baseline_key,
};
use super::repo_digest::{RepoDigests, repo_digests};
use super::workspace_inputs::ModuleInputCache;
use crate::resolve::wrapper_probe::probe_wrapper;
use crate::resolve::{FakeQuery, NeverQuery, QueryResult, QueryRunner, RuleDigests};
use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::Cell;
use dx_adopt::dependency_sets::Ecosystem;
use dx_test_scratch::write;
use dx_testing::cli::strings;
use dx_tree_digest::digest_table::{StatCache, Table, scan_with};
use dx_tree_digest::stamp_key::Host;
use std::io;
use std::path::Path;
use std::time::SystemTime;

const HUB: &str = "aspect_rules_js++npm+npm__lodash";
const OTHER: &str = "aspect_rules_js++npm+npm__left-pad";

fn table(root: &Path) -> Table {
    scan_with(root, &mut StatCache::default(), SystemTime::now())
        .expect("scan")
        .0
}

fn repos(entries: &[(&str, &str)]) -> RepoDigests {
    RepoDigests::from_map(
        entries
            .iter()
            .map(|entry| (entry.0.to_owned(), entry.1.to_owned()))
            .collect(),
    )
}

fn state(entries: &[(&str, &str)]) -> Baseline {
    Baseline {
        module: ModuleState {
            repos: repos(entries),
            ..ModuleState::default()
        },
        ..Baseline::default()
    }
}

fn head_state(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    previous: Option<&Baseline>,
) -> Result<Baseline, dx_error::DxError> {
    let inputs = ModuleInputCache::new(workspace);
    baseline::head_state(
        workspace,
        runner,
        startup_options,
        previous,
        &inputs,
        RcScope::default(),
    )
}

fn compare(base: &Baseline, head: &Baseline, workspace: &Path) -> Comparison {
    baseline::compare(base, head, workspace, &ModuleInputCache::new(workspace))
}

fn reasons(base: &Baseline, head: &Baseline, workspace: &Path) -> Vec<String> {
    compare(base, head, workspace).full_run
}

#[test]
fn a_baseline_round_trips_and_rejects_other_versions() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-blob-");
    write(
        scratch.path(),
        "pkg/BUILD.bazel",
        "filegroup(name = \"a\")\n",
    )
    .unwrap();
    let baseline = Baseline {
        builds: BTreeMap::from([(
            "pkg/BUILD.bazel".to_owned(),
            "filegroup(name = \"a\")\n".to_owned(),
        )]),
        config: "c".to_owned(),
        outside: BTreeMap::from([("../shared".to_owned(), "d".to_owned())]),
        rc: RcState {
            coverage: Some("v".to_owned()),
            files: BTreeMap::from([(".bazelrc".to_owned(), "f".to_owned())]),
            model: Some("m".to_owned()),
            options: BTreeMap::from([("build".to_owned(), "o".to_owned())]),
        },
        rules: Some(RuleDigests {
            digests: BTreeMap::from([("//pkg:a".to_owned(), "r".to_owned())]),
            toolchains: BTreeSet::from(["//pkg:tc".to_owned()]),
            package_groups: Some(BTreeMap::from([("//pkg:g".to_owned(), "g".to_owned())])),
            uncached: BTreeSet::from(["//pkg:t".to_owned()]),
            env_inherit: BTreeMap::from([(
                "TOKEN".to_owned(),
                BTreeSet::from(["//pkg:t".to_owned()]),
            )]),
            env: BTreeMap::from([("TOKEN".to_owned(), "d".to_owned())]),
            manual: BTreeSet::from(["//pkg:t".to_owned()]),
        }),
        table: table(scratch.path()),
        unverified: BTreeMap::from([("test".to_owned(), strings(&["//pkg:a"]))]),
        ..state(&[(HUB, "1")])
    };
    let blob = baseline.encode();
    assert_eq!(Baseline::decode(&blob).expect("decodes"), baseline);
    assert_eq!(baseline_id(&blob).len(), 12);
    let mut newer = blob.clone();
    newer[4] = 4;
    let error = Baseline::decode(&newer).expect_err("other version");
    assert!(error.message().contains("not version 3"), "{error}");
    drop(Baseline::decode(&blob[..blob.len() - 1]).expect_err("truncated"));
    drop(Baseline::decode(b"DXBL").expect_err("short"));
}

#[test]
fn baseline_keys_differ_per_part() {
    assert_eq!(
        baseline_key(&["test", "//..."]),
        baseline_key(&["test", "//..."])
    );
    assert_ne!(
        baseline_key(&["test", "//..."]),
        baseline_key(&["build", "//..."])
    );
    assert_ne!(baseline_key(&["a", "bc"]), baseline_key(&["ab", "c"]));
}

#[test]
fn the_local_store_misses_then_returns_what_it_saved() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-store-");
    let store = LocalBaselineStore::new(scratch.path());
    assert_eq!(store.load("k").expect("load"), None);
    store.save("k", b"one").expect("save");
    store.save("k", b"two").expect("overwrite");
    assert_eq!(store.load("k").expect("load"), Some(b"two".to_vec()));
    assert!(
        dx_path::state::affected_baseline_dir(scratch.path())
            .join("k")
            .is_file()
    );
}

#[test]
fn an_unchanged_tree_reuses_the_module_state_without_bazel() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-reuse-");
    write(scratch.path(), "MODULE.bazel", "module(name = \"root\")\n").unwrap();
    write(scratch.path(), "pkg/BUILD.bazel", "").unwrap();
    write(scratch.path(), "pkg/a.py", "x = 1\n").unwrap();
    let seed = Baseline {
        table: table(scratch.path()),
        ..state(&[(HUB, "1")])
    };
    let base = head_state(scratch.path(), &NeverQuery, &[], Some(&seed)).expect("base");
    write(scratch.path(), "pkg/a.py", "x = 2\n").unwrap();
    let head = head_state(scratch.path(), &NeverQuery, &[], Some(&base)).expect("head");
    assert_eq!(head.module, base.module);
    assert_eq!(head.builds.keys().collect::<Vec<_>>(), ["pkg/BUILD.bazel"]);
    let comparison = compare(&base, &head, scratch.path());
    assert_eq!(comparison.full_run, Vec::<String>::new());
    assert!(comparison.repos.is_empty());
    let paths: Vec<&str> = comparison
        .changes
        .iter()
        .map(|change| change.path.as_str())
        .collect();
    assert_eq!(paths, ["pkg/a.py"]);
}

#[test]
fn a_module_edit_asks_bazel_for_the_mapping_and_repos() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-module-");
    write(
        scratch.path(),
        "MODULE.bazel",
        "module(name = \"root\")\nregister_toolchains(\n    \"@rules_go//go:all\",\n)\n",
    )
    .unwrap();
    let repo = serde_json::json!({
        "canonicalName": "rules_go+",
        "repoRuleName": "http_archive",
        "attribute": [{"name": "urls", "type": "STRING_LIST", "stringListValue": ["u"]}],
    });
    let query = FakeQuery::new(vec![
        FakeQuery::ok(&repo.to_string()),
        FakeQuery::ok(
            "{\"\": \"\", \"rules_go\": \"rules_go+\"}\n{\"skylib\": \"bazel_skylib+\"}\n",
        ),
    ]);
    let head = head_state(scratch.path(), &query, &[], None).expect("head");
    let calls = query.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1]
            .0
            .ends_with(&strings(&["dump_repo_mapping", "", "rules_go+"])),
        "the main mapping call also maps each module repo: {calls:?}"
    );
    assert_eq!(
        head.module.mapping,
        BTreeMap::from([
            (String::new(), String::new()),
            ("rules_go".to_owned(), "rules_go+".to_owned()),
        ])
    );
    assert_eq!(
        head.module.registrations,
        ["register_toolchains( \"@rules_go//go:all\", )"]
    );
    assert_eq!(
        head.module.repos.map().keys().collect::<Vec<_>>(),
        ["rules_go+"]
    );
}

#[test]
fn a_rerun_on_the_same_module_files_reuses_the_module_state_bazel_gave_last() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-module-rerun-");
    write(scratch.path(), "MODULE.bazel", "module(name = \"root\")\n").unwrap();
    write(scratch.path(), "pkg/a.py", "x = 1\n").unwrap();
    let repo = serde_json::json!({"canonicalName": "rules_go+", "repoRuleName": "http_archive"});
    let answers = || {
        FakeQuery::new(vec![
            FakeQuery::ok(&repo.to_string()),
            FakeQuery::ok("{\"\": \"\", \"rules_go\": \"rules_go+\"}"),
        ])
    };
    let first = head_state(scratch.path(), &answers(), &[], None).expect("first");
    write(scratch.path(), "pkg/a.py", "x = 2\n").unwrap();
    let rerun = head_state(scratch.path(), &NeverQuery, &[], None).expect("rerun");
    assert_eq!(rerun.module, first.module);
    write(
        scratch.path(),
        "MODULE.bazel",
        "module(name = \"root\")\nbazel_dep(name = \"rules_go\")\n",
    )
    .unwrap();
    let query = answers();
    let edited = head_state(scratch.path(), &query, &[], None).expect("edited");
    assert_eq!(query.calls().len(), 2, "a module edit asks bazel again");
    assert_eq!(edited.module, first.module);
}

#[test]
fn the_module_state_key_follows_bazel_inputs_not_the_dx_build() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-module-key-");
    let root = scratch.path();
    write(root, ".bazelversion", "9.0.0\n").unwrap();
    let key = |exe: &str| {
        let vars = vec![("PATH".to_owned(), "/nowhere".to_owned())];
        let host = Host::new(vars, Some(root.join(exe)));
        baseline::ModuleHead::new(root, &[], host).key
    };
    write(root, "dx-1", "dx 1\n").unwrap();
    write(root, "dx-2", "dx 2\n").unwrap();
    let first = key("dx-1");
    assert!(first.is_some());
    assert_eq!(key("dx-2"), first, "a new dx build keeps the module state");
    write(root, ".bazelversion", "9.1.0\n").unwrap();
    assert_ne!(key("dx-2"), first, "a bazel version bump drops it");
}

#[test]
fn a_bazel_wrapper_keeps_no_module_state() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-module-wrapper-");
    let root = scratch.path();
    let key = || baseline::ModuleHead::new(root, &[], Host::current()).key;
    assert!(key().is_some());
    write(root, "tools/bazel", "x\n").unwrap();
    assert_eq!(key(), None);
}

#[test]
fn every_verb_the_run_uses_must_match_the_options_the_baseline_saw() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-options-");
    let with = |options: &[(&str, &str)]| Baseline {
        rc: RcState {
            options: options
                .iter()
                .map(|&(verb, digest)| (verb.to_owned(), digest.to_owned()))
                .collect(),
            ..RcState::default()
        },
        ..state(&[(HUB, "1")])
    };
    let changed = "a Bazel wrapper or the options it passes changed";
    let unread = "dx could not read the options a Bazel wrapper passes";
    for (base, head, full_run) in [
        (&[][..], &[][..], &[][..]),
        (&[("build", "a")], &[("build", "a")], &[]),
        (&[("build", "a"), ("test", "t")], &[("build", "a")], &[]),
        (&[("build", "a")], &[("build", "b")], &[changed]),
        (
            &[("build", "a")],
            &[("build", "a"), ("run", "r")],
            &[changed],
        ),
        (&[], &[("build", "a")], &[changed]),
        (&[("build", "a")], &[], &[changed]),
        (&[("build", "")], &[("build", "a")], &[changed]),
        (&[("build", "a")], &[("build", "")], &[unread]),
    ] {
        assert_eq!(
            reasons(&with(base), &with(head), scratch.path()),
            strings(full_run),
            "{base:?} -> {head:?}"
        );
    }
}

struct Probes {
    ci: Cell<bool>,
    probes: Cell<usize>,
}

impl QueryRunner for Probes {
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        NeverQuery.run_query(argv, cwd)
    }

    fn effective_options(&self, argv: &[String], _cwd: &Path) -> Option<dx_bep::ParsedOptions> {
        self.probes.set(self.probes.get().saturating_add(1));
        let mut command = strings(&["--define=c=1"]);
        let mut command_args = argv
            .iter()
            .skip_while(|arg| !matches!(arg.as_str(), "build" | "test" | "run"))
            .skip(1)
            .cloned()
            .collect::<Vec<_>>();
        command.extend(command_args.iter().cloned());
        if self.ci.get() {
            command.extend(strings(&["--config=ci", "--define=ci=1"]));
            command_args.insert(0, "--config=ci".to_owned());
        }
        Some(dx_bep::ParsedOptions {
            command,
            command_args,
            ..dx_bep::ParsedOptions::default()
        })
    }
}

#[test]
fn a_baseline_from_an_environment_where_the_wrapper_passed_more_runs_everything() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-wrapper-env-");
    let root = scratch.path();
    let probes = Probes {
        ci: Cell::new(true),
        probes: Cell::new(0),
    };
    let previous = state(&[(HUB, "1")]);
    let head = |verbs: &[&str]| {
        let mut head = head_state(root, &probes, &[], Some(&previous)).expect("head");
        head.rc.options = probe_wrapper(root, &probes, &[], verbs)
            .map_or_else(BTreeMap::new, |probed| probed.options);
        head
    };
    let unwrapped = head(&["build", "test"]);
    assert!(unwrapped.rc.options.is_empty());
    assert_eq!(
        probes.probes.get(),
        0,
        "an unwrapped workspace runs no probe"
    );
    write(root, "tools/bazel", "x\n").unwrap();
    let ci = head(&["build", "test"]);
    assert_eq!(probes.probes.get(), 2);
    assert_eq!(
        reasons(&ci, &head(&["build", "test"]), root),
        Vec::<String>::new()
    );
    assert_eq!(reasons(&ci, &head(&["test"]), root), Vec::<String>::new());
    probes.ci.set(false);
    let changed = strings(&["a Bazel wrapper or the options it passes changed"]);
    assert_eq!(reasons(&ci, &head(&["build", "test"]), root), changed);
    assert_eq!(reasons(&ci, &head(&["test"]), root), changed);
    assert_eq!(reasons(&unwrapped, &ci, root), changed);
    assert_eq!(reasons(&ci, &unwrapped, root), changed);
    write(root, "tools/bazel", "y\n").unwrap();
    probes.ci.set(true);
    assert_eq!(reasons(&ci, &head(&["build", "test"]), root), changed);
}

#[test]
fn reordering_toolchain_registrations_runs_everything() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-order-");
    let root = scratch.path();
    let module = "module(name = \"root\")\n";
    let go = "register_toolchains(\"@rules_go//go:all\")\n";
    let include = "include(\"//tc:tc.MODULE.bazel\")\n";
    let nest = "include(\"//tc:nested.MODULE.bazel\")\n";
    let tc = "register_toolchains(\"//tc:a\")\nregister_toolchains(\"//tc:b\")\n";
    let nested = "register_execution_platforms(\"//tc:host\")\n";
    let registered = |root_text: &str, included: &str, inner: &str| {
        write(root, "MODULE.bazel", root_text).unwrap();
        write(root, "tc/tc.MODULE.bazel", included).unwrap();
        write(root, "tc/nested.MODULE.bazel", inner).unwrap();
        let repo = serde_json::json!({
            "canonicalName": "rules_go+",
            "repoRuleName": "http_archive",
            "attribute": [{"name": "urls", "type": "STRING_LIST", "stringListValue": ["u"]}],
        });
        let query = FakeQuery::new(vec![
            FakeQuery::ok(&repo.to_string()),
            FakeQuery::ok("{\"\": \"\", \"rules_go\": \"rules_go+\"}\n"),
        ]);
        head_state(root, &query, &[], None).expect("head")
    };
    let rooted = format!("{module}{go}{include}");
    let base = registered(&rooted, &format!("{tc}{nest}"), nested);
    for (name, root_text, included, inner, runs_everything) in [
        (
            "the same order",
            rooted.clone(),
            format!("{tc}{nest}"),
            nested,
            false,
        ),
        (
            "an include moved before a registration",
            format!("{module}{include}{go}"),
            format!("{tc}{nest}"),
            nested,
            true,
        ),
        (
            "swapped registrations in an included file",
            rooted.clone(),
            format!("register_toolchains(\"//tc:b\")\nregister_toolchains(\"//tc:a\")\n{nest}"),
            nested,
            true,
        ),
        (
            "a changed registration in an included file",
            rooted.clone(),
            format!(
                "register_toolchains(\"//tc:a\")\nregister_execution_platforms(\"//tc:b\")\n{nest}"
            ),
            nested,
            true,
        ),
        (
            "a nested include moved before the registrations of its parent",
            rooted.clone(),
            format!("{nest}{tc}"),
            nested,
            true,
        ),
        (
            "a changed registration in a nested include",
            rooted.clone(),
            format!("{tc}{nest}"),
            "register_execution_platforms(\"//tc:other\")\n",
            true,
        ),
        (
            "an unrelated call added to an included file",
            rooted,
            format!("{tc}{nest}use_repo_rule(\"//tc:defs.bzl\", \"tc_repo\")\n"),
            nested,
            false,
        ),
    ] {
        let head = registered(&root_text, &included, inner);
        assert_eq!(
            reasons(&base, &head, root)
                .iter()
                .any(|reason| reason == "toolchain registration changed"),
            runs_everything,
            "{name}"
        );
    }
}

#[test]
fn config_registration_and_outside_override_changes_run_everything() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-full-");
    let base = state(&[(HUB, "1")]);
    let mut head = base.clone();
    head.config = "other".to_owned();
    head.module.registrations = strings(&["register_toolchains(\"//tc:all\")"]);
    head.outside = BTreeMap::from([("../shared".to_owned(), "d".to_owned())]);
    assert_eq!(
        reasons(&base, &head, scratch.path()),
        strings(&[
            ".dx config changed",
            "local_path_override ../shared",
            "toolchain registration changed",
        ])
    );
}

#[test]
fn a_changed_repo_of_a_registered_platform_module_runs_everything() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-platform-");
    let mut base = state(&[("rules_go++go_sdk+go_sdk", "1"), (HUB, "1")]);
    base.module.registrations = strings(&["register_execution_platforms(\"@rules_go//go:all\")"]);
    base.module.mapping = BTreeMap::from([("rules_go".to_owned(), "rules_go+".to_owned())]);
    let mut head = base.clone();
    head.module.repos = repos(&[("rules_go++go_sdk+go_sdk", "2"), (HUB, "1")]);
    assert_eq!(
        reasons(&base, &head, scratch.path()),
        strings(&["changed execution platform repo @@rules_go++go_sdk+go_sdk"])
    );
    head.module.repos = repos(&[("rules_go++go_sdk+go_sdk", "1"), (HUB, "2")]);
    let comparison = compare(&base, &head, scratch.path());
    assert_eq!(comparison.full_run, Vec::<String>::new());
    assert_eq!(comparison.repos.into_iter().collect::<Vec<_>>(), [HUB]);
}

#[test]
fn a_root_extension_platform_repo_ignores_other_root_extensions() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-root-platform-");
    let mut base = state(&[
        ("+bazel_version+dx_bazel_version", "1"),
        ("+platforms+dx_platforms", "1"),
    ]);
    base.module.registrations = strings(&["register_execution_platforms(\"@dx_platforms//:all\")"]);
    base.module.mapping = BTreeMap::from([(
        "dx_platforms".to_owned(),
        "+platforms+dx_platforms".to_owned(),
    )]);
    let mut head = base.clone();
    head.module.repos = repos(&[
        ("+bazel_version+dx_bazel_version", "2"),
        ("+platforms+dx_platforms", "1"),
    ]);
    assert_eq!(reasons(&base, &head, scratch.path()), Vec::<String>::new());
}

#[test]
fn a_changed_repo_of_a_registered_toolchain_module_does_not_run_everything() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-toolchain-");
    let mut base = state(&[("rules_go++go_sdk+go_sdk", "1"), (HUB, "1")]);
    base.module.registrations = strings(&["register_toolchains(\"@rules_go//go:all\")"]);
    base.module.mapping = BTreeMap::from([("rules_go".to_owned(), "rules_go+".to_owned())]);
    let mut head = base.clone();
    head.module.repos = repos(&[("rules_go++go_sdk+go_sdk", "2"), (HUB, "1")]);
    let comparison = compare(&base, &head, scratch.path());
    assert_eq!(comparison.full_run, Vec::<String>::new());
    assert_eq!(
        comparison.repos.into_iter().collect::<Vec<_>>(),
        ["rules_go++go_sdk+go_sdk"]
    );
}

#[test]
fn a_removed_hub_repo_selects_its_hub_and_a_removed_plain_repo_runs_everything() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-removed-");
    let base = state(&[(HUB, "1"), (OTHER, "1"), ("zlib+", "1")]);
    let head = state(&[(OTHER, "1"), ("zlib+", "1")]);
    let comparison = compare(&base, &head, scratch.path());
    assert_eq!(comparison.full_run, Vec::<String>::new());
    assert_eq!(comparison.repos.into_iter().collect::<Vec<_>>(), [OTHER]);
    let without_zlib = state(&[(HUB, "1"), (OTHER, "1")]);
    assert_eq!(
        reasons(&base, &without_zlib, scratch.path()),
        strings(&["removed external repo @@zlib+"])
    );
}

#[test]
fn a_remapped_apparent_name_changes_both_repos() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-mapping-");
    let mut base = state(&[("zlib+", "1"), ("zlib2+", "1")]);
    base.module.mapping = BTreeMap::from([("zlib".to_owned(), "zlib+".to_owned())]);
    let mut head = base.clone();
    head.module.mapping = BTreeMap::from([("zlib".to_owned(), "zlib2+".to_owned())]);
    let comparison = compare(&base, &head, scratch.path());
    assert_eq!(
        comparison.repos.into_iter().collect::<Vec<_>>(),
        ["zlib+", "zlib2+"]
    );
}

#[test]
fn a_lock_file_change_without_a_changed_repo_runs_everything() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-lock-");
    let workspace = scratch.path();
    let lock = Ecosystem::Cargo.lockfile();
    write(
        workspace,
        "MODULE.bazel",
        &format!(
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(cargo_lock = \"//:{lock}\")\n"
        ),
    )
    .unwrap();
    write(workspace, lock, "version = 3\n").unwrap();
    let base = Baseline {
        table: table(workspace),
        ..state(&[(HUB, "1")])
    };
    write(workspace, lock, "version = 4\n").unwrap();
    let mut head = Baseline {
        table: table(workspace),
        ..base.clone()
    };
    assert_eq!(
        reasons(&base, &head, workspace),
        [format!("{lock} changed, but no external repo did")]
    );
    head.module.repos = repos(&[(HUB, "2")]);
    let comparison = compare(&base, &head, workspace);
    assert_eq!(comparison.full_run, Vec::<String>::new());
    assert_eq!(comparison.repos.into_iter().collect::<Vec<_>>(), [HUB]);
}

#[test]
fn a_changed_bzl_selects_the_repos_whose_main_repo_rule_loads_it() {
    let scratch = dx_test_scratch::tempdir("dx-baseline-repo-rule-");
    let root = scratch.path();
    write(root, "MODULE.bazel", "module(name = \"demo\")\n").unwrap();
    write(root, "tools/BUILD.bazel", "").unwrap();
    write(root, "tools/repo.bzl", "load(\":versions.bzl\", \"V\")\n").unwrap();
    write(root, "tools/versions.bzl", "V = 1\n").unwrap();
    write(root, "tools/other.bzl", "O = 1\n").unwrap();
    let show_repo = [
        ("+ext+mine", "@@//tools:repo.bzl"),
        ("rules_x+", "@@rules_x+//:repo.bzl"),
    ]
    .map(|(name, rule)| {
        serde_json::json!({"canonicalName": name, "repoRuleBzlLabel": rule}).to_string()
    })
    .join("\n");
    let query = FakeQuery::new(vec![FakeQuery::ok(&show_repo)]);
    let digests = repo_digests(root, &query, &[]).expect("digests");
    assert_eq!(
        digests.rules(),
        &BTreeMap::from([("+ext+mine".to_owned(), "tools/repo.bzl".to_owned())])
    );
    let base = Baseline {
        module: ModuleState {
            repos: digests,
            ..ModuleState::default()
        },
        table: table(root),
        ..Baseline::default()
    };
    write(root, "tools/other.bzl", "O = 2\n").unwrap();
    let mut head = base.clone();
    head.table = table(root);
    assert!(compare(&base, &head, root).repos.is_empty());
    write(root, "tools/versions.bzl", "V = 2\n").unwrap();
    head.table = table(root);
    let comparison = compare(&base, &head, root);
    assert_eq!(comparison.full_run, Vec::<String>::new());
    assert_eq!(
        comparison.repos.into_iter().collect::<Vec<_>>(),
        ["+ext+mine"]
    );
}

#[test]
fn an_rc_edit_runs_everything_only_when_bazel_or_dx_reads_other_flags() {
    let preset = "build --p\nstartup --s\n";
    let root_rc = "try-import %workspace%/.dx/bazelrc\nbuild --a\ntest --t\n";
    for (name, edits, full_run, targets) in [
        (
            "a comment in the preset",
            &[(".dx/bazelrc", "# preset\nbuild --p\nstartup --s\n")][..],
            &[][..],
            &[][..],
        ),
        (
            "lines of different commands swap",
            &[(
                ".bazelrc",
                "# tuned\ntry-import %workspace%/.dx/bazelrc\ntest --t\nbuild --a\n",
            )][..],
            &[],
            &[],
        ),
        (
            "a line moves from the root rc into the preset",
            &[
                (".bazelrc", "try-import %workspace%/.dx/bazelrc\ntest --t\n"),
                (".dx/bazelrc", "build --p\nstartup --s\nbuild --a\n"),
            ][..],
            &[],
            &[],
        ),
        (
            "a preset value",
            &[(".dx/bazelrc", "build --q\nstartup --s\n")][..],
            &[".dx config changed"][..],
            &[],
        ),
        (
            "a root rc value",
            &[(
                ".bazelrc",
                "try-import %workspace%/.dx/bazelrc\nbuild --a=2\ntest --t\n",
            )][..],
            &[],
            &["//..."][..],
        ),
        (
            "a comment beside a bazel version bump",
            &[
                (
                    ".bazelrc",
                    "# tuned\ntry-import %workspace%/.dx/bazelrc\nbuild --a\ntest --t\n",
                ),
                (".bazelversion", "9.1.0\n"),
            ][..],
            &[],
            &["//..."],
        ),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-baseline-rc-");
        let root = scratch.path();
        write(root, "pkg/BUILD.bazel", "").unwrap();
        write(root, ".bazelversion", "9.0.0\n").unwrap();
        write(root, ".bazelrc", root_rc).unwrap();
        write(root, ".dx/bazelrc", preset).unwrap();
        let seed = Baseline {
            table: table(root),
            ..state(&[(HUB, "1")])
        };
        let base = head_state(root, &NeverQuery, &[], Some(&seed)).expect("base");
        for (path, text) in edits {
            write(root, path, text).unwrap();
        }
        let head = head_state(root, &NeverQuery, &[], Some(&base)).expect("head");
        let comparison = compare(&base, &head, root);
        assert_eq!(comparison.full_run, strings(full_run), "{name}");
        if !full_run.is_empty() {
            continue;
        }
        let changed: BTreeSet<&str> = comparison
            .changes
            .iter()
            .map(|change| change.path.as_str())
            .collect();
        assert_eq!(changed, edits.iter().map(|edit| edit.0).collect(), "{name}");
        let selection = super::affected::resolve_affected(
            &comparison,
            &NeverQuery,
            &[],
            &[],
            Some(&base),
            &ModuleInputCache::new(root),
        )
        .expect("resolves");
        assert_eq!(selection.targets, strings(targets), "{name}");
    }
}

#[test]
fn a_preset_edit_runs_everything_only_when_it_can_change_what_the_run_computes() {
    let preset = "build --p\nstartup --s\ncoverage:ci --c\nbuild:release --config=freebsd\n";
    let host = std::env::consts::OS;
    let ci = strings(&["--config=ci"]);
    let openbsd = strings(&["--config=openbsd"]);
    let widened = &[".dx config changed"][..];
    for (name, added, options, (saved_with, run_with), full_run) in [
        (
            "the cache sizes",
            "common --repo_contents_cache_gc_max_size=40G\ncommon --experimental_disk_cache_gc_max_size=20G\n".to_owned(),
            &[][..],
            (false, false),
            &[][..],
        ),
        (
            "the job count, remote timeout and credential helper",
            "common --jobs=8 --remote_timeout=60s\ncommon:ci --credential_helper=cache.example=%workspace%/helper.sh\n".to_owned(),
            &ci,
            (false, false),
            &[],
        ),
        (
            "the Bazel server heap and its native heap trimming",
            "startup --host_jvm_args=-Xmx8g\nstartup --host_jvm_args=-XX:TrimNativeHeapInterval=10000\n".to_owned(),
            &[],
            (false, false),
            &[],
        ),
        (
            "a flag of another host's platform config",
            "build:openbsd --f\ntest:openbsd --g\nstartup:openbsd --h\n".to_owned(),
            &[],
            (false, false),
            &[],
        ),
        (
            "a coverage flag, for runs without coverage",
            "coverage:ci --d\n".to_owned(),
            &ci,
            (false, false),
            &[],
        ),
        (
            "a coverage flag, for a run without coverage on what a coverage run saved",
            "coverage:ci --d\n".to_owned(),
            &ci,
            (true, false),
            &[],
        ),
        (
            "a coverage flag, for runs with coverage",
            "coverage:ci --d\n".to_owned(),
            &ci,
            (true, true),
            widened,
        ),
        (
            "a flag of this host's platform config",
            format!("build:{host} --f\n"),
            &[],
            (false, false),
            widened,
        ),
        (
            "a flag of another host's platform config that the run names",
            "build:openbsd --f\n".to_owned(),
            &openbsd,
            (false, false),
            widened,
        ),
        (
            "a flag of another host's platform config that an rc line names",
            "build:freebsd --f\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "a startup flag that is not heap tuning",
            "startup --host_jvm_args=-Dfile.encoding=UTF-8\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "a cache flag beside a build flag",
            "common --jobs=8 --q\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "a cache flag with its value in the next word",
            "common --jobs 8\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "the remote execution image",
            "common:ci --remote_default_exec_properties=container-image=docker://img\n".to_owned(),
            &ci,
            (false, false),
            widened,
        ),
        (
            "the remote executor",
            "common --remote_executor=grpcs://exec.example\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "negated cache upload and kept-going flags",
            "common --noremote_upload_local_results --nokeep_going\n".to_owned(),
            &[],
            (false, false),
            &[],
        ),
        (
            "the JVM's initial heap and object headers",
            "startup --host_jvm_args=-Xms512m\nstartup --host_jvm_args=-XX:+UseCompactObjectHeaders\n".to_owned(),
            &[],
            (false, false),
            &[],
        ),
        (
            "the remote scrubbing config",
            "common --experimental_remote_scrubbing_config=tools/scrub.cfg\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "the remote instance name",
            "common:ci --remote_instance_name=projects/x/instances/main\n".to_owned(),
            &ci,
            (false, false),
            widened,
        ),
        (
            "a remote execution header",
            "common --remote_exec_header=x-pool=large\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "a remote header",
            "common --remote_header=x-pool=large\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "the remote local fallback",
            "common --remote_local_fallback\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "the remote local fallback strategy",
            "common --remote_local_fallback_strategy=sandboxed\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "marking remote tool inputs",
            "common --experimental_remote_mark_tool_inputs\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "a flag nobody classified",
            "common --sandbox_base=/dev/shm\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "a JVM options file",
            "startup --host_jvm_args=-XX:VMOptionsFile=tools/jvm.opts\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "a JVM option that is not heap tuning",
            "startup --host_jvm_args=-XX:+UnlockDiagnosticVMOptions\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "a heap size that is not a size",
            "startup --host_jvm_args=-Xmx8g:x\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
        (
            "a test flag",
            "test --test_timeout=5\n".to_owned(),
            &[],
            (false, false),
            widened,
        ),
    ] {
        let scratch = dx_test_scratch::tempdir("dx-baseline-rc-noise-");
        let root = scratch.path();
        write(root, "pkg/BUILD.bazel", "").unwrap();
        write(root, ".bazelrc", "try-import %workspace%/.dx/bazelrc\n").unwrap();
        write(root, ".dx/bazelrc", preset).unwrap();
        let inputs = ModuleInputCache::new(root);
        let seed = Baseline {
            table: table(root),
            ..state(&[(HUB, "1")])
        };
        let saved = RcScope::new(options, saved_with);
        let base = baseline::head_state(root, &NeverQuery, &[], Some(&seed), &inputs, saved)
            .expect("base");
        write(root, ".dx/bazelrc", &format!("{preset}{added}")).unwrap();
        let run = RcScope::new(options, run_with);
        let head = baseline::head_state(root, &NeverQuery, &[], Some(&base), &inputs, run)
            .expect("head");
        let comparison = compare(&base, &head, root);
        assert_eq!(comparison.full_run, strings(full_run), "{name}");
        if !full_run.is_empty() {
            continue;
        }
        let changed: BTreeSet<&str> = comparison
            .changes
            .iter()
            .map(|change| change.path.as_str())
            .collect();
        assert_eq!(changed, BTreeSet::from([".dx/bazelrc"]), "{name}");
        let selection = super::affected::resolve_affected(
            &comparison,
            &NeverQuery,
            &[],
            &[],
            Some(&base),
            &inputs,
        )
        .expect("resolves");
        assert_eq!(selection.targets, Vec::<String>::new(), "{name}");
    }
}
