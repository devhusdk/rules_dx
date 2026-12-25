use crate::ModuleError;
use crate::{IgnoredDirs, with_ignored_dirs};
use dx_test_scratch::{TempDir, tempdir};
use std::fs;

fn workspace(files: &[(&str, &str)]) -> TempDir {
    let dir = tempdir("dx-ignored-");
    for &(name, text) in files {
        fs::write(dir.path().join(name), text).expect("write");
    }
    dir
}

fn read(files: &[(&str, &str)]) -> IgnoredDirs {
    IgnoredDirs::read(workspace(files).path()).expect("reads")
}

fn error(repo: &str) -> String {
    IgnoredDirs::read(workspace(&[("REPO.bazel", repo)]).path())
        .expect_err("is refused")
        .to_string()
}

#[test]
fn patterns_match_the_directories_bazel_ignores() {
    for (pattern, hits, misses) in [
        (
            "**/node_modules",
            &["node_modules", "a/node_modules", "a/.b/node_modules/c"][..],
            &["a", "a/node_modules_2", "node_modules2/a"][..],
        ),
        (
            "*/tests/consumer",
            &[
                "go/tests/consumer",
                ".x/tests/consumer",
                "go/tests/consumer/pkg",
            ],
            &["tests/consumer", "a/go/tests/consumer", "go/tests"],
        ),
        (
            "bazel-*",
            &["bazel-bin", "bazel-", "bazel-out/x"],
            &["a/bazel-bin"],
        ),
        (
            "**/tests/**/repo",
            &["tests/repo", "a/tests/b/c/repo"],
            &["a/repo", "a/tests"],
        ),
        ("*cache", &["cache", "my_cache"], &[".cache"]),
        ("?x", &["ax"], &[".x", "x", "abx"]),
        ("a/**", &["a", "a/b"], &["b"]),
        ("*", &["a", ".git", "a/b"], &[""]),
        ("app/(group)", &["app/(group)/x"], &["app/group"]),
    ] {
        let ignored = read(&[(
            "REPO.bazel",
            &format!("repo(default_visibility = [])\nignore_directories([\"{pattern}\"])\n"),
        )]);
        for hit in hits {
            assert!(ignored.ignores(hit), "{pattern} ignores {hit}");
        }
        for miss in misses {
            assert!(!ignored.ignores(miss), "{pattern} keeps {miss}");
        }
    }
}

#[test]
fn a_file_is_ignored_by_its_directory_only() {
    let ignored = read(&[
        ("REPO.bazel", "ignore_directories([\"**/build*\"])\n"),
        (".bazelignore", "vendor\n"),
    ]);
    assert!(ignored.ignores_file("a/build-out/x.rs"));
    assert!(ignored.ignores_file("vendor/x.rs"));
    assert!(!ignored.ignores_file("a/build.rs"));
    assert!(!ignored.ignores_file("vendored/x.rs"));
    assert!(!ignored.ignores_file("vendor"));
}

#[test]
fn bazelignore_adds_literal_directories() {
    let ignored = read(&[
        ("REPO.bazel", "ignore_directories([\"out\"])\n"),
        (
            ".bazelignore",
            "# comment\n\n./vendor/\r\n  third_party/big//\n.\n/\na*\n",
        ),
    ]);
    for dir in ["out", "vendor", "vendor/x", "third_party/big", "a*"] {
        assert!(ignored.ignores(dir), "{dir}");
    }
    for dir in ["vendored", "third_party", "ab", "# comment"] {
        assert!(!ignored.ignores(dir), "{dir}");
    }
    assert_eq!(read(&[]), IgnoredDirs::default());
    assert_eq!(
        read(&[("REPO.bazel", "repo(features = [\"x\"])\n")]),
        IgnoredDirs::default()
    );
}

#[test]
fn a_repo_file_that_is_not_one_literal_list_is_an_error() {
    for repo in [
        "ignore_directories([\"a\"] + [\"b\"])\n",
        "ignore_directories([\"a\" + \"b\"])\n",
        "DIRS = [\"a\"]\nignore_directories(DIRS)\n",
        "ignore_directories(\"a\")\n",
        "ignore_directories()\n",
        "ignore_directories(*[[\"a\"]])\n",
        "ignore_directories([\"a\"])\nignore_directories([\"b\"])\n",
        "f = ignore_directories\nf([\"a\"])\n",
        "[ignore_directories([d]) for d in [\"a\"]]\n",
    ] {
        let message = error(repo);
        assert!(message.contains("REPO.bazel"), "{repo}: {message}");
        assert!(message.contains("string literals"), "{repo}: {message}");
    }
    assert!(error("ignore_directories([\n").contains("does not parse"));
}

#[test]
fn a_pattern_bazel_and_gazelle_read_differently_is_an_error() {
    for pattern in [
        "", "/a", "a/", "a//b", "./a", "a/../b", "a**", "**b/c", "a[bc]", "{a,b}", "a\\\\b", "(a)*",
    ] {
        let message = error(&format!("ignore_directories([\"ok\", \"{pattern}\"])\n"));
        assert!(message.contains("alike"), "{pattern}: {message}");
    }
}

#[test]
fn missing_patterns_are_added_and_the_rest_is_kept() {
    const WANTED: &[&str] = &["**/node_modules", ".cache/dx"];
    for (before, after) in [
        (
            "",
            "ignore_directories([\n    \"**/node_modules\",\n    \".cache/dx\",\n])\n",
        ),
        (
            "repo(features = [\"x\"])",
            "repo(features = [\"x\"])\n\nignore_directories([\n    \"**/node_modules\",\n    \".cache/dx\",\n])\n",
        ),
        (
            "# mine\nrepo()\r\n",
            "# mine\nrepo()\r\n\r\nignore_directories([\r\n    \"**/node_modules\",\r\n    \".cache/dx\",\r\n])\r\n",
        ),
        (
            "ignore_directories([\"a\", \"**/node_modules\"])\n",
            "ignore_directories([\".cache/dx\", \"a\", \"**/node_modules\"])\n",
        ),
        (
            "ignore_directories([\n    # why\n    \".cache\",  # all\n])\n",
            "ignore_directories([\n    \"**/node_modules\",\n    # why\n    \".cache\",  # all\n])\n",
        ),
        (
            "ignore_directories([\n    \"**/node_*\",\n    \"**/.cache\",\n])\n",
            "ignore_directories([\n    \"**/node_*\",\n    \"**/.cache\",\n])\n",
        ),
    ] {
        let added = with_ignored_dirs(before, WANTED).expect("adds");
        assert_eq!(added, after, "{before}");
        assert_eq!(with_ignored_dirs(&added, WANTED).expect("settles"), added);
    }
    let empty = with_ignored_dirs("ignore_directories([])\n", WANTED).expect("adds");
    assert_eq!(with_ignored_dirs(&empty, WANTED).expect("settles"), empty);
    assert_eq!(
        with_ignored_dirs("ignore_directories(DIRS)\n", WANTED),
        Err(ModuleError::ComputedIgnore { line: 1 })
    );
}

#[test]
fn a_wanted_pattern_is_added_unless_the_file_covers_all_it_matches() {
    for (existing, wanted, covered) in [
        ("*/node_modules", "**/node_modules", false),
        ("*", "**/node_modules", false),
        ("node_modules", "**/node_modules", false),
        ("a/**/node_modules", "**/node_modules", false),
        ("**/node_modules/x", "**/node_modules", false),
        ("**/node_modules", "**/node_modules", true),
        ("**/node_*", "**/node_modules", true),
        ("**/*", "**/node_modules", true),
        ("**", "**/node_modules", true),
        (".cache", ".cache/dx", true),
        ("**/dx", ".cache/dx", true),
        ("*/dx", ".cache/dx", true),
        (".cache/dx/x", ".cache/dx", false),
        ("bazel-?", "bazel-*", false),
        ("bazel-*", "bazel-*", true),
        ("*", "bazel-*", true),
    ] {
        let before = format!("ignore_directories([\"{existing}\"])\n");
        let after = with_ignored_dirs(&before, &[wanted]).expect("adds");
        assert_eq!(after == before, covered, "{existing} covers {wanted}");
        assert!(after.contains(&format!("\"{existing}\"")), "{after}");
        assert!(
            covered || after.contains(&format!("\"{wanted}\"")),
            "{after}"
        );
    }
}
