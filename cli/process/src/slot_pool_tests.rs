use super::*;

const GIB: u64 = 1 << 30;

#[test]
fn the_reserve_is_empty_for_no_servers() {
    for memory in [8 * GIB, 16 * GIB, 64 * GIB] {
        assert!(reserve_range(memory, 0).is_empty());
    }
}

#[test]
fn the_reserve_range_matches_the_hand_computed_bounds() {
    assert_eq!(reserve_range(8 * GIB, 3), 1..1);
    assert_eq!(reserve_range(89 * GIB, 3), 3..4);
    assert_eq!(reserve_range(64 * GIB, 3), 2..3);
    assert_eq!(reserve_range(64 * GIB, 8), 2..3);
    assert_eq!(reserve_range(400 * GIB, 3), 16..16);
}

#[test]
fn two_holders_share_the_reserve() {
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::scratch("dx-slot-pool-shared-").unwrap();
    let first = hold_reserve(scratch.path(), 0..3);
    let second = hold_reserve(scratch.path(), 1..3);
    assert_eq!((first.held.len(), first.busy.len()), (3, 0));
    assert_eq!((second.held.len(), second.busy.len()), (2, 0));
    assert!(matches!(
        lock_slot(&slot_path(scratch.path(), 1), false),
        Ok(None)
    ));
}

#[test]
fn an_exclusively_held_index_is_busy_and_not_waited_on() {
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::scratch("dx-slot-pool-busy-").unwrap();
    let _held = lock_slot(&slot_path(scratch.path(), 0), false)
        .expect("lock")
        .expect("free");
    let reserve = hold_reserve(scratch.path(), 0..2);
    assert_eq!(reserve.busy, vec![0]);
    assert_eq!(reserve.held.len(), 1);
}

#[test]
fn a_read_only_slot_file_still_takes_a_shared_lock() {
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::scratch("dx-slot-pool-readonly-").unwrap();
    let path = slot_path(scratch.path(), 0);
    std::fs::write(&path, "").expect("file");
    let mut permissions = std::fs::metadata(&path).expect("metadata").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&path, permissions.clone()).expect("read-only");
    let reserve = hold_reserve(scratch.path(), 0..1);
    assert_eq!((reserve.held.len(), reserve.busy.len()), (1, 0));
    drop(reserve);
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "the test restores write access"
    )]
    permissions.set_readonly(false);
    std::fs::set_permissions(&path, permissions).expect("writable again");
}

#[test]
fn slot_counts_follow_memory() {
    assert_eq!(slot_count(0, 0), 1);
    assert_eq!(slot_count(16 * GIB, 6 * GIB), 1);
    assert_eq!(slot_count(48 * GIB, 6 * GIB), 2);
    assert_eq!(slot_count(63 * GIB, 0), 3);
    assert_eq!(slot_count(u64::MAX, 0), MAX_SLOTS);
}

#[test]
fn the_slot_directory_sits_under_the_user_cache() {
    let env = |name: &str| (name == "HOME").then(|| "/home/someone".to_string());
    slots_dir(&env).into_iter().for_each(|dir| {
        assert!(dir.ends_with("dx/slots") || dir.ends_with("dx\\slots"));
    });
    assert!(slots_dir(&|_: &str| None).is_none());
}

#[test]
fn meminfo_text_gives_total_bytes() {
    assert_eq!(
        parse_meminfo("MemFree: 1 kB\nMemTotal:       2048 kB\n"),
        Some(2048 * 1024)
    );
    assert_eq!(parse_meminfo("MemFree: 1 kB\n"), None);
    assert_eq!(parse_meminfo("MemTotal: lots kB\n"), None);
    assert_eq!(parse_meminfo("MemTotal:\n"), None);
    assert_eq!(parse_meminfo(&format!("MemTotal: {} kB\n", u64::MAX)), None);
}

#[test]
fn cgroup_limits_ignore_unlimited_and_junk() {
    assert_eq!(parse_cgroup_limit("1073741824\n"), Some(1 << 30));
    assert_eq!(parse_cgroup_limit("max\n"), None);
    assert_eq!(parse_cgroup_limit("9223372036854771712"), None);
}

#[test]
fn the_tightest_limit_up_the_cgroup_tree_wins() {
    let scratch = dx_test_scratch::scratch("dx-slot-pool-cgroup-v2-").unwrap();
    let root = scratch.path();
    let leaf = root.join("a").join("b");
    std::fs::create_dir_all(&leaf).expect("dirs");
    std::fs::write(root.join("a").join("memory.max"), "4000\n").expect("parent");
    std::fs::write(leaf.join("memory.max"), "9000\n").expect("leaf");
    assert_eq!(cgroup_limit_in("0::/a/b\n", root), Some(4000));
    std::fs::write(leaf.join("memory.max"), "max\n").expect("leaf");
    assert_eq!(cgroup_limit_in("0::/a/b\n", root), Some(4000));
    std::fs::write(root.join("a").join("memory.max"), "max\n").expect("parent");
    assert_eq!(cgroup_limit_in("0::/a/b\n", root), None);
}

#[test]
fn a_v1_memory_controller_limit_combines_with_v2() {
    let scratch = dx_test_scratch::scratch("dx-slot-pool-cgroup-v1-").unwrap();
    let root = scratch.path();
    let group = root.join("memory").join("g");
    std::fs::create_dir_all(&group).expect("dirs");
    std::fs::write(group.join("memory.limit_in_bytes"), "5000\n").expect("v1");
    let own = "4:cpu:/x\n3:memory:/g\n";
    assert_eq!(cgroup_limit_in(own, root), Some(5000));
    std::fs::write(root.join("memory.max"), "3000\n").expect("v2");
    let both = "0::/\n3:cpu,memory:/g\n";
    assert_eq!(cgroup_limit_in(both, root), Some(3000));
    assert_eq!(cgroup_limit_in("", root), Some(3000));
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
#[test]
fn available_memory_reports_something() {
    assert!(available_memory().is_some_and(|bytes| bytes > 0));
}

#[test]
fn an_empty_range_holds_nothing() {
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::scratch("dx-slot-pool-empty-").unwrap();
    let reserve = hold_reserve(scratch.path(), 2..2);
    assert!(reserve.held.is_empty() && reserve.busy.is_empty());
}

#[test]
fn an_unusable_directory_makes_every_index_busy() {
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::scratch("dx-slot-pool-nodir-").unwrap();
    let blocker = scratch.path().join("file");
    std::fs::write(&blocker, "").expect("file");
    let reserve = hold_reserve(&blocker.join("slots"), 0..3);
    assert_eq!(reserve.busy, vec![0, 1, 2]);
}

#[test]
fn a_missing_or_non_file_slot_keeps_the_open_error() {
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::scratch("dx-slot-pool-odd-").unwrap();
    let missing = slot_path(scratch.path(), 0);
    assert!(lock_slot(&missing, true).is_ok());
    let dir = slot_path(scratch.path(), 1);
    std::fs::create_dir_all(&dir).expect("dir");
    assert!(lock_slot(&dir, false).is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn the_tighter_of_memory_and_cgroup_limit_wins() {
    assert_eq!(tightest(Some(8), Some(4)), Some(4));
    assert_eq!(tightest(Some(4), Some(8)), Some(4));
    assert_eq!(tightest(Some(8), None), Some(8));
    assert_eq!(tightest(None, Some(4)), Some(4));
    assert_eq!(tightest(None, None), None);
}

#[cfg(unix)]
#[test]
fn an_unreadable_slot_file_keeps_the_permission_error() {
    let _hold = dx_testing::holding();
    use std::os::unix::fs::PermissionsExt;
    let scratch = dx_test_scratch::scratch("dx-slot-pool-unreadable-").unwrap();
    let path = slot_path(scratch.path(), 0);
    std::fs::write(&path, "").expect("file");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    let result = lock_slot(&path, true);
    if dx_test_scratch::running_as_root() {
        assert!(matches!(result, Ok(Some(_))));
        return;
    }
    let error = result.expect_err("no access");
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
}

#[test]
fn a_read_only_slot_file_locks_exclusive_and_reports_contention() {
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::scratch("dx-slot-pool-readonly-exclusive-").unwrap();
    let path = slot_path(scratch.path(), 0);
    std::fs::write(&path, "").expect("file");
    let mut permissions = std::fs::metadata(&path).expect("metadata").permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&path, permissions.clone()).expect("read-only");
    let first = lock_slot(&path, false).expect("lock").expect("held");
    assert!(matches!(lock_slot(&path, false), Ok(None)));
    assert!(matches!(lock_slot(&path, true), Ok(None)));
    drop(first);
    assert!(matches!(lock_slot(&path, true), Ok(Some(_))));
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "the test restores write access"
    )]
    permissions.set_readonly(false);
    std::fs::set_permissions(&path, permissions).expect("writable again");
}

#[test]
fn a_slot_is_its_heap_plus_its_action_memory() {
    assert_eq!(BYTES_PER_SLOT, SLOT_HEAP_BYTES + ACTION_BYTES_PER_SLOT);
    assert_eq!(SLOT_HEAP_BYTES, SLOT_HEAP_GIB * GIB);
    assert_eq!(slot_count(BYTES_PER_SLOT - 1, 0), 1);
    assert_eq!(slot_count(2 * BYTES_PER_SLOT, 0), 2);
}

#[test]
fn the_heap_flag_is_one_stable_whole_gib_value() {
    assert_eq!(
        slot_heap_arg(),
        format!("--host_jvm_args=-Xmx{SLOT_HEAP_GIB}g")
    );
    assert_eq!(slot_heap_arg(), slot_heap_arg());
}

#[test]
fn the_heap_covers_the_measured_peak_with_a_quarter_to_spare() {
    const MEASURED_PEAK_GIB: f64 = 13.8;
    assert!(f64::from(u32::try_from(SLOT_HEAP_GIB).unwrap()) >= MEASURED_PEAK_GIB * 1.25);
    assert!(f64::from(u32::try_from(SLOT_HEAP_GIB - 1).unwrap()) < MEASURED_PEAK_GIB * 1.25);
}
