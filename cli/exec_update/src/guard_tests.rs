use super::{ApplyGuard, FileGuard};
use dx_adopt::dependency_sets::{Ecosystem, ResolvedSet, ResolvedTarget, Selection};
use dx_test_scratch::{read_file, tempdir, write_file};
use std::fs;
use std::path::Path;

const LOCK: &str = "app/app.lock";

struct Case {
    after: Option<&'static str>,
    before: Option<&'static str>,
    name: &'static str,
    summary: Option<&'static str>,
}

fn set_file(root: &Path, text: Option<&str>) {
    match text {
        Some(content) => write_file(root, LOCK, content),
        None => {
            let _missing = fs::remove_file(root.join(LOCK));
        }
    }
}

#[test]
fn restore_puts_back_only_what_changed() {
    let cases = [
        Case {
            name: "untouched",
            before: Some("old\n"),
            after: Some("old\n"),
            summary: None,
        },
        Case {
            name: "rewritten",
            before: Some("old\n"),
            after: Some("partial"),
            summary: Some("app/app.lock (restored)"),
        },
        Case {
            name: "deleted",
            before: Some("old\n"),
            after: None,
            summary: Some("app/app.lock (restored)"),
        },
        Case {
            name: "created",
            before: None,
            after: Some("partial"),
            summary: Some("app/app.lock (restored)"),
        },
        Case {
            name: "still missing",
            before: None,
            after: None,
            summary: None,
        },
    ];
    for case in cases {
        let scratch = tempdir("file-guard-");
        let root = scratch.path();
        write_file(root, "app/app.toml", "manifest\n");
        set_file(root, case.before);
        let guard = FileGuard::take(root, [LOCK, "app/app.toml", LOCK]);
        set_file(root, case.after);
        let changed: &[&str] = if case.summary.is_some() { &[LOCK] } else { &[] };
        assert_eq!(guard.changed(root), changed, "{}", case.name);
        assert_eq!(
            guard.restore(root).summary().as_deref(),
            case.summary,
            "{}",
            case.name
        );
        assert_eq!(
            root.join(LOCK).exists(),
            case.before.is_some(),
            "{}",
            case.name
        );
        if let Some(text) = case.before {
            assert_eq!(read_file(root, LOCK), text, "{}", case.name);
        }
        assert!(guard.changed(root).is_empty(), "{}", case.name);
    }
}

#[test]
fn a_file_that_cannot_be_put_back_is_named_with_the_next_step() {
    for (before, want) in [(Some("old\n"), "(not restored: "), (None, "(not removed: ")] {
        let scratch = tempdir("file-guard-stuck-");
        let root = scratch.path();
        write_file(root, "app/app.toml", "manifest\n");
        set_file(root, before);
        let guard = FileGuard::take(root, [LOCK]);
        set_file(root, None);
        write_file(root, "app/app.lock/child", "in the way\n");
        let summary = guard.restore(root).summary().expect("summary");
        assert!(
            summary.starts_with(&format!("{LOCK} {want}")),
            "{before:?}: {summary}"
        );
        assert_eq!(read_file(root, "app/app.lock/child"), "in the way\n");
    }
}

#[test]
fn a_file_that_cannot_be_read_is_left_alone() {
    let scratch = tempdir("file-guard-unread-");
    let root = scratch.path();
    write_file(root, "app/app.lock/child", "kept\n");
    let guard = FileGuard::take(root, [LOCK]);
    write_file(root, "app/app.lock/child", "changed\n");
    assert_eq!(guard.restore(root).summary(), None);
    assert_eq!(read_file(root, "app/app.lock/child"), "changed\n");
}

#[cfg(unix)]
#[test]
fn a_lock_replaced_by_an_escaping_link_is_restored_without_touching_the_target() {
    use std::os::unix::fs::symlink;
    for before in [Some("old\n"), None] {
        let outside = tempdir("file-guard-outside-");
        write_file(outside.path(), "theirs", "theirs\n");
        let scratch = tempdir("file-guard-link-");
        let root = scratch.path();
        write_file(root, "app/app.toml", "manifest\n");
        set_file(root, before);
        let guard = FileGuard::take(root, [LOCK]);
        set_file(root, None);
        symlink(outside.path().join("theirs"), root.join(LOCK)).expect("link");
        assert_eq!(
            guard.restore(root).summary().as_deref(),
            Some("app/app.lock (restored)"),
            "{before:?}"
        );
        match (before, fs::symlink_metadata(root.join(LOCK))) {
            (Some(text), Ok(found)) => {
                assert!(found.is_file(), "{found:?}");
                assert_eq!(read_file(root, LOCK), text);
            }
            (None, Err(_)) => {}
            (_, found) => panic!("{before:?}: {found:?}"),
        }
        assert_eq!(read_file(outside.path(), "theirs"), "theirs\n");
    }
}

#[test]
fn restore_all_puts_back_a_manifest_that_sets_share() {
    let sets = [
        ("maven", Ecosystem::Maven, "MODULE.bazel", "maven.json"),
        (
            "web",
            Ecosystem::Npm,
            "web/package.json",
            "web/pnpm-lock.yaml",
        ),
    ];
    let targets = sets.map(|(name, ecosystem, manifest, lock)| ResolvedTarget {
        request: Selection::Full,
        set: ResolvedSet {
            dir: ".".to_owned(),
            ecosystem,
            locks: vec![lock.to_owned()],
            manifests: vec![manifest.to_owned()],
            name: name.to_owned(),
            repository: None,
            unread: None,
        },
    });
    let scratch = tempdir("apply-guard-");
    let root = scratch.path();
    let files = [
        ("MODULE.bazel", "old"),
        ("MODULE.bazel.lock", "old"),
        ("maven.json", "old"),
        ("web/package.json", "old"),
        ("web/pnpm-lock.yaml", "old"),
    ];
    for (rel, _) in files {
        write_file(root, rel, "old");
    }
    let guard = ApplyGuard::take(root, &targets);
    for (rel, _) in files {
        write_file(root, rel, "new");
    }
    assert_eq!(
        guard.changed_in(root, "maven"),
        ["maven.json", "MODULE.bazel", "MODULE.bazel.lock"]
    );
    assert_eq!(
        guard.restore_all(root).summary().as_deref(),
        Some(
            "maven.json, web/package.json, web/pnpm-lock.yaml, MODULE.bazel, MODULE.bazel.lock (restored)"
        )
    );
    for (rel, want) in files {
        assert_eq!(read_file(root, rel), want, "{rel}");
    }
}

#[test]
fn restore_installs_undoes_one_set_and_reports_a_manifest_it_cannot_split() {
    const HEAD: &str =
        "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\n";
    let module = |app: &str, tool: &str| {
        format!(
            "{HEAD}maven.install(name = \"app\", artifacts = [{app}])\nmaven.install(name = \"tool\", artifacts = [{tool}])\n"
        )
    };
    let before = module("\"a:a:1\"", "\"b:b:1\"");
    let targets = ["app", "tool"].map(|name| ResolvedTarget {
        request: Selection::Full,
        set: ResolvedSet {
            dir: ".".to_owned(),
            ecosystem: Ecosystem::Maven,
            locks: vec![format!("{name}.json")],
            manifests: vec!["MODULE.bazel".to_owned()],
            name: name.to_owned(),
            repository: Some(name.to_owned()),
            unread: None,
        },
    });
    let undone = "MODULE.bazel (this set's edits undone)";
    let unsplit = "MODULE.bazel (not restored: cannot insert into MODULE.bazel: 0 maven.install tags feed the @app repository, there were 1; check it with `git diff`)";
    for (now, note, want) in [
        (module("", ""), Some(undone), module("\"a:a:1\"", "")),
        (module("\"a:a:1\"", ""), None, module("\"a:a:1\"", "")),
        (HEAD.to_owned(), Some(unsplit), HEAD.to_owned()),
    ] {
        let scratch = tempdir("restore-installs-");
        let root = scratch.path();
        write_file(root, "MODULE.bazel", &before);
        let guard = ApplyGuard::take(root, &targets);
        write_file(root, "MODULE.bazel", &now);
        assert_eq!(guard.restore_installs(root, "app").as_deref(), note);
        assert_eq!(read_file(root, "MODULE.bazel"), want);
    }
}
