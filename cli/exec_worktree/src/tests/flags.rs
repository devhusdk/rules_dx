use super::support::parsed;
use crate::invocation::misplaced_flag;

#[test]
fn every_flag_is_rejected_outside_its_own_subcommands() {
    const LINES: [&[&str]; 7] = [
        &["worktree", "add", "x"],
        &["worktree", "hook", "create"],
        &["worktree", "list"],
        &["worktree", "path", "x"],
        &["worktree", "prune"],
        &["worktree", "release"],
        &["worktree"],
    ];
    for (flag, owners) in [
        ("--apply", &["prune"][..]),
        ("--bases", &["prune"]),
        ("--create=origin/main", &["add"]),
        ("--disk", &["list"]),
        ("--download-age=7", &["prune"]),
        ("--force", &["add", "release"]),
        ("--path-only", &["add"]),
    ] {
        for line in LINES {
            let sub = line.get(1).copied().unwrap_or("list");
            let invocation = parsed(&[line, &[flag]].concat());
            assert_eq!(
                misplaced_flag(&invocation, sub),
                (!owners.contains(&sub)).then(|| flag.split('=').next().unwrap_or(flag)),
                "{sub} {flag}"
            );
        }
    }
}
