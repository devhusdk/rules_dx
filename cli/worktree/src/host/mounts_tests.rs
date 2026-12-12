use super::mounts::{Mount, host_paths, parse_mounts};
use super::processes::verdict_at;
use super::{Foreign, Mounted, Processes, Seen};
use std::path::{Path, PathBuf};

#[test]
fn mounts_outside_the_own_namespace_map_back_to_host_directories() {
    let own = parse_mounts(
        "1 0 259:5 / / rw - ext4 /dev/sda1 rw\n2 1 259:6 / /home rw - ext4 /dev/sda2 rw\n",
    );
    let theirs = parse_mounts(
        "1 0 0:90 / / rw - overlay overlay rw\n\
         2 1 259:6 /me/wt /workspace rw - ext4 /dev/sda2 rw\n\
         3 1 259:5 /srv/my\\040dir /data rw - ext4 /dev/sda1 rw\n\
         4 1 259:6 / /home rw - ext4 /dev/sda2 rw\n",
    );
    assert_eq!(
        host_paths(&theirs, &own),
        vec![
            Mounted::new(PathBuf::from("/home/me/wt"), true),
            Mounted::new(PathBuf::from("/srv/my dir"), true),
            Mounted::new(PathBuf::from("/home"), true)
        ]
    );
    assert_eq!(host_paths(&own, &own), Vec::<Mounted>::new());
    let sandboxed = parse_mounts(
        "1 0 259:5 / / rw - ext4 /dev/sda1 rw\n\
         2 1 259:6 / /home rw - ext4 /dev/sda2 rw\n\
         3 1 0:40 / /tmp rw - tmpfs tmpfs rw\n",
    );
    assert_eq!(host_paths(&sandboxed, &own), Vec::<Mounted>::new());
}

#[test]
fn a_container_mount_maps_through_the_host_mount_with_the_longest_root() {
    let own = parse_mounts(
        "1 0 259:5 /@ / rw - btrfs /dev/sda1 rw\n\
         2 1 259:5 / /mnt/pool rw - btrfs /dev/sda1 rw\n\
         3 1 259:5 /@home /home rw - btrfs /dev/sda1 rw\n",
    );
    let theirs = parse_mounts(
        "1 0 0:90 / / rw - overlay overlay rw\n\
         2 1 259:5 /@home/me/wt /workspace rw - btrfs /dev/sda1 rw\n",
    );
    assert_eq!(
        host_paths(&theirs, &own),
        vec![Mounted::new(PathBuf::from("/home/me/wt"), true)]
    );
}

#[test]
fn an_overlay_with_a_layer_inside_the_worktree_holds_it() {
    let own = parse_mounts("1 0 259:5 / / rw - ext4 /dev/sda1 rw\n");
    let worktree = Path::new("/home/me/.cache/dx/worktrees/app/3");
    let verdict = |options: &str| {
        let theirs = parse_mounts(&format!("1 0 0:90 / / rw - overlay overlay rw,{options}\n"));
        Processes::known(vec![Seen::Foreign(Foreign::new(
            0,
            Vec::new(),
            host_paths(&theirs, &own),
        ))])
        .inside(worktree)
    };
    let cases = [
        (
            "lowerdir=/var/lib/x/l1:/home/me/.cache/dx/worktrees/app/3/out",
            true,
        ),
        (
            "lowerdir=/var/lib/x/l1,upperdir=/home/me/.cache/dx/worktrees/app/3/up",
            true,
        ),
        (
            "lowerdir=/var/lib/x/l1,upperdir=/var/lib/x/up,workdir=/home/me/.cache/dx/worktrees/app/3/w",
            true,
        ),
        (
            "lowerdir=/home/me/.cache/dx/worktrees/app/3/my\\054dir",
            true,
        ),
        (
            "lowerdir=/home/me:/var/lib/x/l1,upperdir=/var/lib/x/up,workdir=/var/lib/x/w",
            false,
        ),
        ("lowerdir=l/ABC:l/DEF,upperdir=/var/lib/x/up", false),
    ];
    for (options, want) in cases {
        assert_eq!(verdict(options), Some(want), "{options}");
    }
}

#[test]
fn a_read_only_bind_of_a_parent_does_not_hold_the_worktree() {
    let own = parse_mounts("1 0 259:5 / / rw,relatime - ext4 /dev/sda1 rw\n");
    let protect_home = parse_mounts(
        "1 0 259:5 / / rw,relatime - ext4 /dev/sda1 rw\n\
         2 1 259:5 /home /home ro,nosuid,nodev,relatime - ext4 /dev/sda1 rw\n",
    );
    let read_only_fs = parse_mounts(
        "1 0 259:5 / / rw,relatime - ext4 /dev/sda1 rw\n\
         2 1 259:5 /home /home rw,relatime - ext4 /dev/sda1 ro\n",
    );
    let container = parse_mounts(
        "1 0 0:90 / / rw - overlay overlay rw\n\
         2 1 259:5 /home /home rw,relatime - ext4 /dev/sda1 rw\n",
    );
    let worktree = Path::new("/home/me/.cache/dx/worktrees/app/3");
    let elsewhere = Path::new("/srv/other-home");
    let verdict = |theirs: &[Mount]| {
        let seen = [Seen::Foreign(Foreign::new(
            0,
            Vec::new(),
            host_paths(theirs, &own),
        ))];
        verdict_at(seen.iter(), worktree, Some(elsewhere))
    };
    assert_eq!(verdict(&protect_home), Some(false));
    assert_eq!(verdict(&read_only_fs), Some(false));
    assert_eq!(verdict(&container), Some(true));
}
