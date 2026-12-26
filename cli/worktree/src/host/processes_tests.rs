use super::paths::resolved;
use super::processes::verdict_at;
use super::{Foreign, Mounted, Processes, Seen};
use std::path::{Path, PathBuf};

fn rooted(path: &str) -> PathBuf {
    resolved(&Path::new("/").join(path.trim_start_matches('/')))
}

#[test]
fn a_writable_mount_of_the_whole_home_does_not_hold_every_slot() {
    let slot = &rooted("/home/me/.cache/dx/worktrees/rules_dx/3");
    let home = &rooted("/home/me");
    let seen = |mounted: &str| {
        vec![Seen::Foreign(Foreign::new(
            0,
            Vec::new(),
            vec![Mounted::new(rooted(mounted), true)],
        ))]
    };
    let verdict = |mounted: &str| verdict_at(seen(mounted).iter(), slot, Some(home));
    assert_eq!(verdict("/home"), Some(false));
    assert_eq!(verdict("/home/me"), Some(false));
    assert_eq!(verdict("/home/me/.cache/dx/worktrees/rules_dx"), Some(true));
    assert_eq!(
        verdict("/home/me/.cache/dx/worktrees/rules_dx/3"),
        Some(true)
    );
}

#[test]
fn an_unreadable_process_means_the_scan_cannot_tell() {
    let root = &rooted("/pool/3");
    let inside = || Seen::Paths(vec![rooted("/pool/3/src/a.rs")]);
    let outside = || Seen::Paths(vec![rooted("/pool/30")]);
    let verdict = |seen: Vec<Seen>| Processes::known(seen).inside(root);
    assert_eq!(verdict(vec![outside()]), Some(false));
    assert_eq!(verdict(vec![outside(), Seen::Unknown]), None);
    assert_eq!(verdict(vec![Seen::Unknown, inside()]), Some(true));
    assert_eq!(verdict(Vec::new()), Some(false));
    assert_eq!(Processes::unknown().inside(root), None);
    assert_eq!(Processes::unknown().inside_besides_ancestors(root), None);
}

#[test]
fn only_the_besides_ancestors_question_leaves_out_ancestors() {
    let root = &rooted("/pool/3");
    let shell =
        Processes::known(Vec::new()).with_ancestors(vec![Seen::Paths(vec![rooted("/pool/3/src")])]);
    assert_eq!(shell.inside(root), Some(true));
    assert_eq!(shell.inside_besides_ancestors(root), Some(false));
    let unreadable = Processes::known(Vec::new()).with_ancestors(vec![Seen::Unknown]);
    assert_eq!(unreadable.inside(root), None);
    assert_eq!(unreadable.inside_besides_ancestors(root), Some(false));
}

#[cfg(unix)]
mod unix {
    use crate::host::paths::resolved;
    use crate::host::processes::mode_lets_in;
    use crate::host::{Foreign, Mounted, Processes, Seen};
    use std::fs;

    #[test]
    fn another_users_process_counts_when_it_mounts_or_may_enter_the_directory() {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
        let scratch = dx_test_scratch::tempdir("dx-wt-foreign-");
        let slot = resolved(&scratch.path().join("pool/3"));
        fs::create_dir_all(&slot).expect("slot");
        let meta = fs::metadata(&slot).expect("meta");
        let owner = meta.uid();
        let stranger = owner + 1;
        let verdict =
            |foreign: Foreign| Processes::known(vec![Seen::Foreign(foreign)]).inside(&slot);
        let mounting =
            |uid: u32| Foreign::new(uid, Vec::new(), vec![Mounted::new(slot.join("src"), false)]);
        let plain = |uid: u32, groups: Vec<u32>| Foreign {
            ids: Some((uid, groups)),
            mounts: Vec::new(),
        };
        fs::set_permissions(&slot, fs::Permissions::from_mode(0o700)).expect("private");
        assert_eq!(verdict(mounting(0)), Some(true));
        assert_eq!(verdict(mounting(stranger)), Some(true));
        assert_eq!(
            verdict(Foreign::new(0, Vec::new(), Vec::new())),
            Some(false)
        );
        assert_eq!(verdict(plain(stranger, vec![meta.gid()])), Some(false));
        assert_eq!(verdict(plain(owner, Vec::new())), None);
        fs::set_permissions(&slot, fs::Permissions::from_mode(0o710)).expect("group");
        assert_eq!(verdict(plain(stranger, Vec::new())), Some(false));
        fs::set_permissions(&slot, fs::Permissions::from_mode(0o600)).expect("closed");
        assert_eq!(verdict(plain(owner, Vec::new())), Some(false));
        assert_eq!(
            verdict(Foreign::new(
                0,
                Vec::new(),
                vec![Mounted::new(scratch.path().to_path_buf(), true)]
            )),
            Some(true)
        );
        assert_eq!(
            verdict(Foreign::new(
                0,
                Vec::new(),
                vec![Mounted::new(scratch.path().to_path_buf(), false)]
            )),
            Some(false)
        );
        assert_eq!(
            verdict(Foreign::new(
                0,
                Vec::new(),
                vec![Mounted::new(slot.clone(), false)]
            )),
            Some(true)
        );
        let sibling = slot.with_file_name("30");
        assert_eq!(
            verdict(Foreign::new(
                0,
                Vec::new(),
                vec![
                    Mounted::new(sibling.clone(), true),
                    Mounted::new(sibling.join("src"), true)
                ]
            )),
            Some(false)
        );
        fs::set_permissions(&slot, fs::Permissions::from_mode(0o755)).expect("restore");
    }

    #[test]
    fn only_a_root_process_is_never_asked_whether_it_may_enter() {
        let ids = |uid: u32| Foreign::new(uid, vec![20], Vec::new()).ids;
        assert_eq!(ids(0), None);
        assert_eq!(ids(1000), Some((1000, vec![20])));
    }

    #[test]
    fn another_user_lets_itself_in_through_the_execute_bit_of_its_class() {
        let owner = (1000, 1000);
        let cases = [
            (0o700, 1000, &[][..], true),
            (0o600, 1000, &[], false),
            (0o710, 2000, &[1000][..], true),
            (0o701, 2000, &[1000][..], false),
            (0o711, 2000, &[], true),
            (0o751, 2000, &[1000][..], true),
            (0o704, 2000, &[], false),
            (0o770, 2000, &[], false),
            (0o755, 2000, &[], true),
        ];
        for (mode, uid, groups, want) in cases {
            assert_eq!(
                mode_lets_in(mode, owner, uid, groups),
                want,
                "{mode:o} {uid}"
            );
        }
    }
}
