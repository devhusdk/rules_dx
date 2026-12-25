use super::{MODULE, expand, plan};
#[cfg(unix)]
use crate::AdoptError;
use crate::lock_hubs::{LockHubs, MODULE_FILE, plan_lock_hubs};
use dx_test_scratch::{TempDir, tempdir, write};
use std::fs;

fn locked_web() -> TempDir {
    let dir = tempdir("lock_hubs_excludes");
    for (rel, text) in [
        (MODULE_FILE, MODULE),
        (expand("web/<npm:lock>"), ""),
        (
            expand("web/<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
    ] {
        write(dir.path(), rel, text).unwrap();
    }
    dir
}

#[test]
fn a_nested_exclude_resolves_from_its_package() {
    let hubs = plan(&[
        (
            "a/BUILD.bazel",
            "# gazelle:exclude web\n# gazelle:exclude *\n",
        ),
        (expand("a/web/<npm:lock>"), ""),
        (
            expand("a/web/<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
    ]);
    assert_eq!(hubs, LockHubs::default());
}

#[test]
fn an_exclude_is_cleaned_like_gazelle_cleans_it() {
    for exclude in ["web/", "./web", "./web/"] {
        let hubs = plan(&[
            ("BUILD.bazel", &format!("# gazelle:exclude {exclude}\n")),
            (expand("web/<npm:lock>"), ""),
            (
                expand("web/<npm:manifest>"),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
        ]);
        assert_eq!(hubs, LockHubs::default(), "{exclude}");
    }
}

#[test]
fn an_excluded_folder_is_not_planned() {
    let hubs = plan(&[
        ("BUILD.bazel", "# gazelle:exclude web\n"),
        (expand("web/<npm:lock>"), ""),
        (
            expand("web/<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
    ]);
    assert_eq!(hubs, LockHubs::default());
}

#[test]
fn an_exclude_glob_counts() {
    for (build, exclude, planned) in [
        ("BUILD.bazel", "*/web", false),
        ("BUILD.bazel", "**/web", false),
        ("BUILD.bazel", "*", false),
        ("BUILD.bazel", "**", false),
        ("BUILD.bazel", "apps/web/**", false),
        ("BUILD.bazel", "apps/web/**/**", false),
        ("BUILD.bazel", "apps/**/web/**", false),
        ("BUILD.bazel", "{docs,apps/web/**}", false),
        ("apps/web/BUILD.bazel", "**", false),
        ("BUILD.bazel", "*/api", true),
        ("BUILD.bazel", "apps/web/*", true),
        ("BUILD.bazel", "apps/we/**", true),
        ("apps/web/BUILD.bazel", "*", true),
    ] {
        let hubs = plan(&[
            (build, &format!("# gazelle:exclude {exclude}\n")),
            (expand("apps/web/<npm:lock>"), ""),
            (
                expand("apps/web/<npm:manifest>"),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
        ]);
        assert_eq!(hubs != LockHubs::default(), planned, "{build}: {exclude}");
    }
}

#[test]
fn an_ignored_folder_is_not_planned() {
    let hubs = plan(&[
        ("REPO.bazel", "ignore_directories([\"web\"])\n"),
        (expand("web/<npm:lock>"), ""),
        (
            expand("web/<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
    ]);
    assert_eq!(hubs, LockHubs::default());
}

#[test]
fn an_exclude_counts_in_a_build_file_that_is_not_utf8() {
    for name in ["BUILD.bazel", "BUILD"] {
        let dir = locked_web();
        fs::write(dir.path().join(name), b"# caf\xe9\n# gazelle:exclude web\n").expect("latin1");
        let hubs = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect("plan");
        assert_eq!(hubs, LockHubs::default(), "{name}");
    }
}

#[cfg(unix)]
#[test]
fn a_build_file_it_cannot_read_stops_the_plan() {
    let dir = locked_web();
    let build = dir.path().join("BUILD.bazel");
    std::os::unix::fs::symlink(&build, &build).expect("symlink loop");
    write(dir.path(), "BUILD", "").unwrap();
    let error = plan_lock_hubs(&crate::SourceTree::changing(dir.path())).expect_err("unreadable");
    assert!(
        matches!(error, AdoptError::ReadFile { ref path, .. } if path == "BUILD.bazel"),
        "{error}"
    );
}
