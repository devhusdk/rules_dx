use crate::WorktreeError;
use crate::git::fetched_from;
use crate::keep::{Keep, keep_on_reuse};
use crate::ops;
use crate::pool::Pool;
use dx_error::code::ErrorCode;
use std::fs;
use std::path::{Path, PathBuf};

use super::*;

type SlotCase = (&'static str, fn(&Parent, &Path));
type ParentCase = (&'static str, fn(&Parent));

struct Parent {
    fixture: Fixture,
    host: FakeHost,
    library: PathBuf,
    pool: Pool,
    url: String,
}

const SUB_URL: &str = "submodule.libs/sub.url";

// Why: `git submodule` is a shell script that the pinned Git of the Windows tests does not have.
fn clone_sub(checkout: &Path, url: &str) -> PathBuf {
    let sub = checkout.join("sub");
    let git_dir = git_in(checkout, &["rev-parse", "--absolute-git-dir"]);
    let modules = format!("{git_dir}/modules/libs/sub");
    fs::create_dir_all(Path::new(&modules).parent().expect("libs")).expect("modules");
    drop(git_in(
        checkout,
        &[
            "clone",
            "--quiet",
            "--separate-git-dir",
            &modules,
            url,
            "sub",
        ],
    ));
    let config = Path::new(&modules).join("config");
    let text = fs::read_to_string(&config).expect("sub config");
    let worktree = dx_path::posix(&sub);
    fs::write(
        &config,
        format!("{text}[core]\n\tworktree = \"{worktree}\"\n"),
    )
    .expect("sub config");
    sub
}

fn add_sub(checkout: &Path, url: &str) {
    drop(clone_sub(checkout, url));
    drop(git_in(checkout, &["config", SUB_URL, url]));
    fs::write(
        checkout.join(".gitmodules"),
        "[submodule \"libs/sub\"]\n\tpath = sub\n\turl = ../library\n\tbranch = main\n",
    )
    .expect("gitmodules");
    drop(git_in(checkout, &["add", ".gitmodules", "sub"]));
}

fn check_out_sub(checkout: &Path, url: &str) {
    let sub = clone_sub(checkout, url);
    let pin = git_in(checkout, &["rev-parse", "HEAD:sub"]);
    let detach = ["checkout", "--quiet", "--detach", &pin];
    // Why: like `git submodule update`, which fetches a pin by its id only when the clone does not have it.
    if dx_test_git::git(&sub, &sub, &detach).is_err() {
        drop(git_in(&sub, &["fetch", "--quiet", "origin", &pin]));
        drop(git_in(&sub, &detach));
    }
}

fn empty_sub(checkout: &Path) {
    let sub = checkout.join("sub");
    fs::remove_dir_all(&sub).expect("delete sub");
    fs::create_dir_all(&sub).expect("empty sub");
    drop(git_in(checkout, &["config", "--unset", SUB_URL]));
}

fn publish(main: &Path, message: &str) {
    dx_test_git::commit_all(main, main, message);
    drop(git_in(main, &["push", "--quiet", "origin", "HEAD:main"]));
}

fn library_url(library: &Path) -> String {
    // Why: a clone from a plain path copies every object, also those that no branch or tag of the library holds.
    let posix = dx_path::posix(library);
    format!("file:///{}", posix.trim_start_matches('/'))
}

fn build_parent(root: &Path) {
    build_template(root);
    let main = root.join("repo");
    let library = root.join("library");
    fs::create_dir_all(&library).expect("library");
    dx_test_git::init_main(&library, &library);
    let allow_fetch_by_commit_id = ["config", "uploadpack.allowAnySHA1InWant", "true"];
    drop(git_in(&library, &allow_fetch_by_commit_id));
    fs::write(library.join(".gitignore"), "*.env\n.cache/dx/\n").expect("ignore");
    fs::write(library.join("lib.txt"), "l\n").expect("lib");
    dx_test_git::commit_all(&library, &library, "library");
    drop(git_in(&library, &["checkout", "--quiet", "-b", "side"]));
    commit_in(&library, "side.txt");
    drop(git_in(&library, &["checkout", "--quiet", "main"]));
    add_sub(&main, &library_url(&library));
    publish(&main, "add sub");
}

fn canonical(path: &Path) -> PathBuf {
    dx_path::without_verbatim(&fs::canonicalize(path).expect("canonical"))
}

impl Parent {
    fn new() -> Self {
        let built = dx_testing::cached_tree("dx-worktree-parent-", |root| {
            build_parent(&canonical(root));
        });
        let template = canonical(built);
        let fixture = Fixture::copy_of(&template);
        let root = fixture.cache.parent().expect("root");
        let library = root.join("library");
        dx_testing::copy_tree(&template.join("library"), &library);
        for file in [".git/modules/libs/sub/config", "sub/.git"] {
            move_paths(&fixture.main.join(file), &template, root);
        }
        Self {
            host: FakeHost::new(),
            url: library_url(&library),
            library,
            pool: fixture.pool(),
            fixture,
        }
    }

    fn pin_side_commit_and_delete_its_branch(&self) {
        let sub = self.fixture.main.join("sub");
        drop(git_in(
            &sub,
            &["checkout", "--quiet", "--detach", "origin/side"],
        ));
        publish(&self.fixture.main, "pin side");
        drop(git_in(&self.library, &["branch", "--quiet", "-D", "side"]));
    }

    fn slot(&self, checked_out: bool) -> ops::Added {
        let me = who("s1", 10);
        let added = ops::add(&self.pool, &self.host, &me, &from_head("feature/a")).expect("slot");
        if checked_out {
            check_out_sub(&added.path, &self.url);
        }
        added
    }

    fn release(&self, slot: &ops::Added) -> Result<ops::Released, WorktreeError> {
        ops::release(&self.pool, &self.host, &who("s1", 10), &slot.path, false)
    }
}

fn push_pin(slot: &Path) {
    dx_test_git::commit_all(slot, slot, "pin mine");
    drop(git_in(
        slot,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    ));
}

fn leave_in_a_tag(sub: &Path) {
    commit_in(sub, "mine.txt");
    drop(git_in(sub, &["tag", "mine"]));
    drop(git_in(
        sub,
        &["checkout", "--quiet", "--detach", "origin/main"],
    ));
}

#[test]
fn release_keeps_a_slot_whose_submodule_has_the_only_copy_of_a_commit() {
    let cases: [SlotCase; 8] = [
        ("pinned by a pushed commit", |_, slot| {
            commit_in(&slot.join("sub"), "mine.txt");
            push_pin(slot);
        }),
        (
            "pinned by a pushed commit and in a packed tag",
            |_, slot| {
                let sub = slot.join("sub");
                commit_in(&sub, "mine.txt");
                drop(git_in(&sub, &["tag", "mine"]));
                drop(git_in(&sub, &["pack-refs", "--all"]));
                push_pin(slot);
            },
        ),
        ("in a tag", |_, slot| leave_in_a_tag(&slot.join("sub"))),
        ("in a packed tag", |_, slot| {
            let sub = slot.join("sub");
            leave_in_a_tag(&sub);
            drop(git_in(&sub, &["pack-refs", "--all"]));
        }),
        ("fetched from another clone", |parent, slot| {
            let other = parent.library.with_file_name("other");
            let to = other.to_string_lossy();
            drop(git_in(
                slot,
                &["clone", "--quiet", &parent.library.to_string_lossy(), &to],
            ));
            commit_in(&other, "mine.txt");
            let sub = slot.join("sub");
            drop(git_in(&sub, &["fetch", "--quiet", &to, "main"]));
            drop(git_in(
                &sub,
                &["checkout", "--quiet", "--detach", "FETCH_HEAD"],
            ));
            push_pin(slot);
        }),
        ("on another branch", |_, slot| {
            let sub = slot.join("sub");
            drop(git_in(&sub, &["checkout", "--quiet", "-b", "mine"]));
            commit_in(&sub, "mine.txt");
            drop(git_in(
                &sub,
                &["checkout", "--quiet", "--detach", "origin/main"],
            ));
        }),
        ("in a stash", |_, slot| {
            let sub = slot.join("sub");
            fs::write(sub.join("lib.txt"), "mine\n").expect("edit");
            drop(git_in(&sub, &["stash", "--quiet"]));
        }),
        ("not checked out any more", |_, slot| {
            let sub = slot.join("sub");
            drop(git_in(&sub, &["checkout", "--quiet", "-b", "mine"]));
            commit_in(&sub, "mine.txt");
            empty_sub(slot);
        }),
    ];
    for (name, work) in cases {
        let parent = Parent::new();
        let slot = parent.slot(true);
        work(&parent, &slot.path);
        assert_eq!(git_in(&slot.path, &["status", "--porcelain"]), "", "{name}");
        assert_eq!(
            git_in(
                &slot.path,
                &["rev-list", "--count", "HEAD", "--not", "--remotes"]
            ),
            "0",
            "{name}"
        );

        let refused = parent.release(&slot).expect_err(name);

        assert_eq!(refused.code, ErrorCode::UnpushedCommits, "{name}");
    }
}

#[test]
fn release_keeps_a_slot_whose_submodule_pin_only_a_tag_holds() {
    let parent = Parent::new();
    drop(git_in(&parent.library, &["tag", "v1", "side"]));
    parent.pin_side_commit_and_delete_its_branch();
    let slot = parent.slot(true);
    let refused = parent.release(&slot).expect_err("only a tag");
    assert_eq!(refused.code, ErrorCode::UnpushedCommits);
}

#[test]
fn release_frees_a_slot_whose_submodule_commits_are_all_on_the_remote() {
    let cases: [ParentCase; 2] = [
        ("on a branch", |_| {}),
        (
            "held by nothing",
            Parent::pin_side_commit_and_delete_its_branch,
        ),
    ];
    for (name, pin) in cases {
        let parent = Parent::new();
        pin(&parent);
        let slot = parent.slot(true);
        let released = parent.release(&slot).expect(name);
        assert!(!released.already_free, "{name}");

        commit_in(&slot.path.join("sub"), "mine.txt");
        dx_test_git::commit_all(&slot.path, &slot.path, "pin mine");
        drop(git_in(
            &slot.path,
            &["push", "--quiet", "origin", "HEAD:refs/heads/mine"],
        ));
        assert_eq!(
            keep_on_reuse(&parent.host, &parent.pool.main, &slot.path),
            Some(Keep::Unpushed),
            "{name}"
        );
    }
}

#[test]
fn a_fetch_counts_as_one_from_origin_only_when_git_recorded_the_url_of_origin() {
    let origin = "https://example.com/org/lib.git";
    for (source, url, same) in [
        ("https://example.com/org/lib", origin, true),
        (
            "https://example.com/org/lib",
            "https://me@example.com/org/lib/",
            true,
        ),
        (
            "'ab12' of example.com:org/lib",
            "git@example.com:org/lib.git",
            true,
        ),
        ("branch 'main' of /src/my lib", "/src/my lib", true),
        ("branch 'main' of /home/me/src/lib", "/src/lib", false),
        ("branch 'main' of ../other", origin, false),
        ("branch 'main' of .", origin, false),
    ] {
        assert_eq!(
            fetched_from(&format!("ab12\t\t{source}"), url),
            same,
            "{source} {url}"
        );
    }
}

#[test]
fn a_missing_slot_is_kept_for_what_git_holds_of_its_submodules() {
    let cases: [(&str, Work, Option<ErrorCode>); 3] = [
        ("nothing", |_| {}, None),
        (
            "a commit",
            |sub| commit_in(sub, "mine.txt"),
            Some(ErrorCode::NotACheckout),
        ),
        (
            "a staged file",
            |sub| {
                fs::write(sub.join("mine.txt"), "mine\n").expect("file");
                drop(git_in(sub, &["add", "mine.txt"]));
            },
            Some(ErrorCode::NotACheckout),
        ),
    ];
    for (name, work, code) in cases {
        let parent = Parent::new();
        let slot = parent.slot(true);
        work(&slot.path.join("sub"));
        fs::remove_dir_all(&slot.path).expect("delete slot");
        let refused = parent.release(&slot).err().map(|error| error.code);
        assert_eq!(refused, code, "{name}");
    }
}

#[test]
fn ignored_files_in_a_submodule_count_like_those_in_the_checkout() {
    for (checked_out, file, named) in [
        (true, ".cache/dx/generated/out.txt", None),
        (
            true,
            ".cache/dx/launcher/mine",
            Some("sub/.cache/dx/launcher/mine"),
        ),
        (true, "k.env", Some("sub/k.env")),
        (false, "note.txt", Some("sub/")),
    ] {
        let parent = Parent::new();
        let slot = parent.slot(checked_out);
        dx_testing::write(&slot.path.join("sub").join(file), "x\n");
        let refused = parent.release(&slot).err();
        assert_eq!(
            refused.as_ref().map(|error| error.code),
            named.map(|_| ErrorCode::IgnoredFiles),
            "{file}"
        );
        let blocking = refused
            .as_ref()
            .and_then(|error| error.message.rsplit_once(": "))
            .map(|(_, files)| files);
        assert_eq!(blocking, named, "{file}");
    }
}

#[test]
fn add_keeps_a_free_slot_with_files_that_git_status_hides_in_a_submodule() {
    for (name, checked_out, file, reason) in [
        ("ignored", true, "k.env", Some(Keep::Ignored)),
        ("edited", true, "lib.txt", Some(Keep::Dirty)),
        ("not checked out", false, "note.txt", Some(Keep::Ignored)),
        ("clean", true, "", None),
    ] {
        let parent = Parent::new();
        let in_main = |args: &[&str]| git_in(&parent.fixture.main, args);
        drop(in_main(&["config", "submodule.libs/sub.ignore", "dirty"]));
        let old = parent.slot(checked_out);
        let _released = parent.release(&old).expect("release");
        let hidden = old.path.join("sub").join(file);
        if reason.is_some() {
            fs::write(&hidden, "mine\n").expect("hidden file");
        }
        assert_eq!(
            git_in(&old.path, &["status", "--porcelain", "--ignored"]),
            "",
            "{name}"
        );
        drop(in_main(&["rm", "--quiet", "-f", "sub"]));
        drop(in_main(&["commit", "--quiet", "-m", "drop sub"]));

        let next = ops::add(
            &parent.pool,
            &parent.host,
            &who("s1", 10),
            &from_head("feature/b"),
        )
        .expect("add");

        assert_eq!(
            keep_on_reuse(&parent.host, &parent.pool.main, &old.path),
            reason,
            "{name}"
        );
        assert_eq!(next.path == old.path, reason.is_none(), "{name}");
        if reason.is_some() {
            assert_eq!(fs::read_to_string(&hidden).expect(name), "mine\n");
        }
    }
}
