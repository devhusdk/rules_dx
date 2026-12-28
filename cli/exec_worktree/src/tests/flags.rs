use super::support::parsed;
use crate::invocation::misplaced_flag;

#[test]
fn every_flag_is_rejected_outside_its_own_subcommands() {
    const LINES: [&[&str]; 6] = [
        &["worktree", "add", "x"],
        &["worktree", "hook", "create"],
        &["worktree", "list"],
        &["worktree", "path", "x"],
        &["worktree", "release"],
        &["worktree"],
    ];
    for (flag, owners) in [
        ("--create=origin/main", &["add"][..]),
        ("--disk", &["list"]),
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
