use super::support::parsed;
use crate::invocation::misplaced_flag;

#[test]
fn download_age_is_rejected_on_every_subcommand_but_prune() {
    for words in [
        &["worktree", "add", "x", "--download-age=7"][..],
        &["worktree", "list", "--download-age=7"],
    ] {
        assert_eq!(
            misplaced_flag(&parsed(words), words[1]),
            Some("--download-age"),
            "{words:?}"
        );
    }
    assert_eq!(
        misplaced_flag(&parsed(&["worktree", "prune", "--download-age=7"]), "prune"),
        None
    );
}

#[test]
fn bases_is_rejected_on_every_subcommand_but_prune() {
    for words in [
        &["worktree", "add", "x", "--bases"][..],
        &["worktree", "release", "--bases"],
        &["worktree", "list", "--bases"],
        &["worktree", "path", "x", "--bases"],
    ] {
        assert_eq!(
            misplaced_flag(&parsed(words), words[1]),
            Some("--bases"),
            "{words:?}"
        );
    }
    assert_eq!(
        misplaced_flag(&parsed(&["worktree", "prune", "--bases"]), "prune"),
        None
    );
}

#[test]
fn disk_is_rejected_on_every_subcommand_but_list() {
    for words in [
        &["worktree", "prune", "--disk"][..],
        &["worktree", "release", "--disk"],
        &["worktree", "path", "x", "--disk"],
        &["worktree", "add", "x", "--disk"],
    ] {
        assert_eq!(
            misplaced_flag(&parsed(words), words[1]),
            Some("--disk"),
            "{words:?}"
        );
    }
    assert_eq!(
        misplaced_flag(&parsed(&["worktree", "list", "--disk"]), "list"),
        None
    );
    assert_eq!(
        misplaced_flag(&parsed(&["worktree", "--disk"]), "list"),
        None
    );
}
