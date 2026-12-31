use crate::case::{Case, case, files_under, shared_case};
use crate::config::Config;
use crate::consumer::consumer_module;
use crate::layout::USER_ROOT;
use crate::registry_hashes::STORE;
use crate::session::{configure, release};
use crate::testkit::{config, recorder};
use serde_json::{Value, json};
use std::env;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

static SESSION: Mutex<()> = Mutex::new(());

#[test]
fn profiles_outlive_the_server_that_wrote_them() {
    let _session = SESSION.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = dx_test_scratch::tempdir("nested-profiles-");
    let (bazel, _) = recorder(dir.path());
    let outputs = dir.path().join("outputs");
    let base = dir.path().join("base");
    fs::create_dir_all(&outputs).expect("mkdir");
    configure(Config {
        outputs: Some(outputs.clone()),
        ..config(&base, &bazel)
    });
    let saved = || {
        files_under(&outputs)
            .into_iter()
            .map(|(path, bytes)| (path.display().to_string(), bytes))
            .collect::<Vec<_>>()
    };
    let first = case("profiles");
    let output_base = base.join(USER_ROOT).join("output-base");
    fs::create_dir_all(&output_base).expect("mkdir");
    fs::write(output_base.join("command-1.profile.gz"), "part").expect("write");
    fs::write(output_base.join("java.log"), "log").expect("write");
    let run = first.capture(first.bazel_command(&["info"]), "bazel");
    assert!(run.status.success(), "{}", run.combined());
    assert_eq!(
        saved(),
        [("command-1.profile.gz".to_owned(), b"part".to_vec())]
    );

    fs::write(output_base.join("command-1.profile.gz"), "complete").expect("write");
    fs::write(output_base.join("command-2.profile.gz"), "last").expect("write");
    drop(first);
    release();
    assert_eq!(
        saved(),
        [
            ("command-1.profile.gz".to_owned(), b"complete".to_vec()),
            ("command-2.profile.gz".to_owned(), b"last".to_vec())
        ]
    );
}

#[test]
fn cases_reuse_one_workspace_and_a_kept_shared_case_keeps_it() {
    let _session = SESSION.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = dx_test_scratch::tempdir("nested-reuse-");
    let (bazel, _) = recorder(dir.path());
    configure(config(&dir.path().join("base"), &bazel));
    let first_root = {
        let first = case("first");
        first.write("MODULE.bazel", "");
        first.root
    };
    {
        let second = case("second");
        assert_eq!(second.root, first_root);
        assert!(!second.root.join("MODULE.bazel").exists());
        drop(second);
    }
    {
        let (first, fresh) = shared_case("shared");
        assert!(fresh);
        first.write("MODULE.bazel", "");
        drop(first);
    }
    {
        let (second, fresh) = shared_case("shared");
        assert!(fresh);
        assert!(!second.root.join("MODULE.bazel").exists());
        second.write("MODULE.bazel", "");
        second.keep("shared");
        drop(second);
    }
    {
        let (third, fresh) = shared_case("shared");
        assert!(!fresh);
        assert!(third.root.join("MODULE.bazel").exists());
        drop(third);
    }
    {
        let other = case("other");
        assert!(!other.root.join("MODULE.bazel").exists());
        drop(other);
    }
    {
        let (again, fresh) = shared_case("shared");
        assert!(fresh);
        drop(again);
    }
    release();
}

#[test]
fn a_consumer_lock_holds_the_hashes_of_the_root_lock_and_of_the_store() {
    let _session = SESSION.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = dx_test_scratch::tempdir("nested-seeded-");
    let (bazel, _) = recorder(dir.path());
    let shared = dir.path().join("shared");
    let rules = dir.path().join("rules");
    let own = "https://bcr.bazel.build/modules/a/1/MODULE.bazel";
    let learned = "https://bcr.bazel.build/modules/b/1/source.json";
    let (first, second) = ("a".repeat(64), "b".repeat(64));
    dx_testing::write(
        &shared.join(STORE),
        json!({own: second, learned: second}).to_string(),
    );
    dx_testing::write(&rules.join(".bazelversion"), "1.2.3\n");
    dx_testing::write(
        &rules.join("MODULE.bazel"),
        "module(\n    name = \"rules_dx\",\n    version = \"1.2.3\",\n)\n",
    );
    dx_testing::write(
        &rules.join("MODULE.bazel.lock"),
        json!({
            "lockFileVersion": 26,
            "registryFileHashes": {own: first},
            "facts": {"@@rules//:extension.bzl%tool": {"version": "1"}},
        })
        .to_string(),
    );
    configure(Config {
        shared: Some(shared),
        ..config(&dir.path().join("base"), &bazel)
    });
    let consumer = Case::consumer_at("seeded", &rules, "");
    let lock = fs::read(consumer.root().join("MODULE.bazel.lock")).expect("lock");
    let seeded: Value = serde_json::from_slice(&lock).expect("json");
    assert_eq!(
        seeded["registryFileHashes"],
        json!({own: first, learned: second})
    );
    drop(consumer);
    release();
}

#[test]
fn refetched_runs_bazel_with_the_rules_log_flag_and_reads_no_fetch_from_an_empty_log() {
    let _session = SESSION.lock().unwrap_or_else(PoisonError::into_inner);
    let dir = dx_test_scratch::tempdir("nested-refetch-");
    let (bazel, log) = recorder(dir.path());
    configure(config(&dir.path().join("base"), &bazel));
    let tmpdir = PathBuf::from(env::var_os("TEST_TMPDIR").expect("TEST_TMPDIR"));
    let case = case("refetch-plumbing");
    case.write("MODULE.bazel", "module(name = \"plumbing\")\n");
    let fetched = case.refetched(&["query", "@probe//:all"], "plumbing.log");
    assert!(fetched.is_empty(), "{fetched:?}");
    let calls = fs::read_to_string(&log).expect("log");
    let flag = format!(
        "query @probe//:all --experimental_workspace_rules_log_file={}\n",
        tmpdir.join("plumbing.log").display()
    );
    assert!(calls.ends_with(&flag), "{calls}");
    drop(case);
    release();
}

#[test]
fn files_skip_bazel_links_and_lockfile() {
    let dir = dx_test_scratch::tempdir("dx-tools-testing-nested-");
    let root = dir.path();
    dx_testing::write(&root.join("BUILD.bazel"), "");
    dx_testing::write(&root.join("MODULE.bazel.lock"), "lock");
    dx_testing::write(&root.join("bazel-out/x"), "out");
    dx_testing::write(&root.join("bazel-bin"), "bin");
    dx_testing::write(&root.join("sub/MODULE.bazel.lock"), "kept");
    let names: Vec<PathBuf> = files_under(root)
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    assert_eq!(
        names,
        vec![
            PathBuf::from("BUILD.bazel"),
            PathBuf::from("sub/MODULE.bazel.lock")
        ]
    );
}

#[test]
fn files_are_sorted() {
    let dir = dx_test_scratch::tempdir("dx-tools-testing-nested-");
    let root = dir.path();
    dx_testing::write(&root.join("c"), "3");
    dx_testing::write(&root.join("a/b"), "2");
    dx_testing::write(&root.join("a/a"), "1");
    assert_eq!(
        files_under(root),
        vec![
            (PathBuf::from("a/a"), b"1".to_vec()),
            (PathBuf::from("a/b"), b"2".to_vec()),
            (PathBuf::from("c"), b"3".to_vec()),
        ]
    );
}

#[test]
fn consumer_module_appends_extra_after_override() {
    let text = consumer_module(Path::new("/src/rules_dx"), "1.2.3", "\nuse_repo(x)\n");
    assert_eq!(
        text,
        "module(name = \"consumer\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\nlocal_path_override(\n    module_name = \"rules_dx\",\n    path = \"/src/rules_dx\",\n)\n\nuse_repo(x)\n"
    );
}
