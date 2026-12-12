use dx_worktree::ops::{self, PrunePlan};

use super::add::render;
use super::prune::{pruned, run_prune_output};
use super::release::render_release;
use super::support::built;

#[test]
fn quiet_add_prints_only_the_path() {
    let (out, err) = render(&["worktree", "add", "x", "-q"]);
    assert_eq!(out, "/cache/slots/3\n");
    assert!(err.contains("cannot fetch origin"), "{err}");
}

#[test]
fn quiet_release_prints_nothing() {
    assert_eq!(render_release(&["worktree", "release", "-q"]), "");
}

#[test]
fn quiet_prune_prints_nothing_and_keeps_the_exit_code() {
    let (code, text) = run_prune_output(&["worktree", "prune", "-q"], &pruned());
    assert_eq!(text, "");
    assert_eq!(code, 1i32);
    let (quiet_code, quiet_text) =
        run_prune_output(&["worktree", "prune", "--apply", "-q"], &pruned());
    assert_eq!((quiet_code, quiet_text.as_str()), (0i32, ""));
}

#[test]
fn prune_output_prints_kept_externals_with_nothing_to_prune() {
    let only_kept = built(|item0: &mut ops::Pruned| {
        item0.plan = built(|item1: &mut PrunePlan| {
            item1.kept_externals = pruned().plan.kept_externals;
        });
    });
    for words in [
        &["worktree", "prune"][..],
        &["worktree", "prune", "--apply"],
    ] {
        let (code, text) = run_prune_output(words, &only_kept);
        assert_eq!(code, 0i32, "{words:?}");
        assert_eq!(
            text,
            "kept external worktree (detached) (recent): /agent\n\
             kept external worktree o (unmerged): /open\n\
             dx worktree: nothing to prune\n",
            "{words:?}"
        );
    }
}
