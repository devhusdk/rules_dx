use std::fs;
use std::path::Path;

use crate::index::is_plain;

const BLOB: &str = "ce013625030ba8dba906f756967f9e9ca394464a";

fn plain_after(init: &[&str], steps: &[&[&str]]) -> bool {
    let scratch = dx_test_scratch::tempdir("dx-worktree-index-");
    let repo = scratch.path();
    let git = |args: &[&str]| drop(dx_test_git::git_ok(repo, repo, args));
    git(&[&["init", "--quiet"][..], init].concat());
    fs::create_dir_all(repo.join("dir")).expect("dir");
    for name in ["a.txt", "dir/b.txt", "dir/bc.txt", "dir/new.txt"] {
        fs::write(repo.join(name), "hello\n").expect(name);
    }
    git(&["add", "a.txt", "dir/b.txt", "dir/bc.txt"]);
    for args in steps {
        git(args);
    }
    is_plain(&index_of(repo))
}

fn index_of(repo: &Path) -> Vec<u8> {
    fs::read(repo.join(".git/index")).expect("index")
}

#[test]
fn an_index_with_ordinary_files_is_plain_in_every_version() {
    let long = format!("dir/{}", "n".repeat(5000));
    let cached = format!("100755,{BLOB},{long}");
    let link = format!("120000,{BLOB},link");
    let steps: [&[&[&str]]; 5] = [
        &[],
        &[&["update-index", "--index-version", "4"]],
        // Version 3, because only such an entry needs the second flag word.
        &[&["add", "-N", "dir/new.txt"]],
        &[
            &["update-index", "--add", "--cacheinfo", &cached],
            &["update-index", "--add", "--cacheinfo", &link],
        ],
        &[
            &["update-index", "--add", "--cacheinfo", &cached],
            &["update-index", "--index-version", "4"],
        ],
    ];
    for (case, commands) in steps.into_iter().enumerate() {
        assert!(plain_after(&[], commands), "case {case}");
    }
}

#[test]
fn an_index_that_hides_something_from_git_status_is_not_plain() {
    let submodule = format!("160000,{BLOB},sub");
    for version in ["2", "4"] {
        for step in [
            &["update-index", "--assume-unchanged", "dir/bc.txt"][..],
            &["update-index", "--skip-worktree", "dir/bc.txt"],
            &["update-index", "--add", "--cacheinfo", &submodule],
        ] {
            let set_version = ["update-index", "--index-version", version];
            assert!(
                !plain_after(&[], &[&set_version, step]),
                "version {version}: {step:?}"
            );
        }
    }
}

#[test]
fn an_index_that_cannot_be_read_to_its_end_is_not_plain() {
    assert!(!plain_after(&[], &[&["update-index", "--split-index"]]));
    assert!(!plain_after(&["--object-format=sha256"], &[]));

    let scratch = dx_test_scratch::tempdir("dx-worktree-index-");
    let repo = scratch.path();
    drop(dx_test_git::git_ok(repo, repo, &["init", "--quiet"]));
    fs::write(repo.join("a.txt"), "hello\n").expect("file");
    drop(dx_test_git::git_ok(repo, repo, &["add", "a.txt"]));
    let whole = index_of(repo);
    assert!(is_plain(&whole));
    for len in 0..whole.len() {
        assert!(!is_plain(&whole[..len]), "{len} of {} bytes", whole.len());
    }
}
