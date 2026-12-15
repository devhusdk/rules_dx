use crate::case::{case, files_under, shared_case};
use crate::compose;
use crate::consumer::consumer_module;
use crate::session::{configure, release};
use crate::testkit::{config, recorder};
#[cfg(unix)]
use std::env;
#[cfg(unix)]
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

static SESSION: Mutex<()> = Mutex::new(());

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

#[cfg(unix)]
#[test]
fn refetched_runs_bazel_with_the_rules_log_flag_and_reads_no_fetch_from_a_missing_log() {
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
        format!(
            "module(name = \"consumer\")\n\nbazel_dep(name = \"rules_dx\", version = \"1.2.3\")\nlocal_path_override(\n    module_name = \"rules_dx\",\n    path = \"/src/rules_dx\",\n)\n{}\nuse_repo(x)\n",
            compose::rules_dx_from_source("rules_dx")
        )
    );
}
