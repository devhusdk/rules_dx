use super::*;
#[cfg(unix)]
use std::fs::Permissions;

const GIB: u64 = 1 << 30i32;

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
    fs::write(&path, "").expect("file");
    let mut permissions = fs::metadata(&path).expect("metadata").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions.clone()).expect("read-only");
    let reserve = hold_reserve(scratch.path(), 0..1);
    assert_eq!((reserve.held.len(), reserve.busy.len()), (1, 0));
    drop(reserve);
    #[expect(
        clippy::permissions_set_readonly_false,
        reason = "the test restores write access"
    )]
    permissions.set_readonly(false);
    fs::set_permissions(&path, permissions).expect("writable again");
}

#[test]
fn the_slot_directory_sits_under_the_user_cache() {
    let env = |name: &str| (name == "HOME").then(|| "/home/someone".to_owned());
    if let Some(dir) = slots_dir(&env) {
        assert!(dir.ends_with("dx/slots") || dir.ends_with("dx\\slots"));
    }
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
fn meminfo_text_gives_available_bytes() {
    let text = "MemTotal: 4096 kB\nMemAvailable:    2048 kB\n";
    assert_eq!(parse_mem_available(text), Some(2 << 20i32));
    assert_eq!(parse_mem_available("MemAvailable: x kB\n"), None);
    assert_eq!(parse_mem_available("MemTotal: 1 kB\n"), None);
}

#[test]
fn cgroup_limits_ignore_unlimited_and_junk() {
    assert_eq!(parse_cgroup_limit("1073741824\n"), Some(1 << 30i32));
    assert_eq!(parse_cgroup_limit("max\n"), None);
    assert_eq!(parse_cgroup_limit("9223372036854771712"), None);
}

#[test]
fn the_tightest_limit_up_the_cgroup_tree_wins() {
    let scratch = dx_test_scratch::scratch("dx-slot-pool-cgroup-v2-").unwrap();
    let root = scratch.path();
    let leaf = root.join("a").join("b");
    fs::create_dir_all(&leaf).expect("dirs");
    fs::write(root.join("a").join("memory.max"), "4000\n").expect("parent");
    fs::write(leaf.join("memory.max"), "9000\n").expect("leaf");
    assert_eq!(cgroup_limit_in("0::/a/b\n", root), Some(4000));
    fs::write(leaf.join("memory.max"), "max\n").expect("leaf");
    assert_eq!(cgroup_limit_in("0::/a/b\n", root), Some(4000));
    fs::write(root.join("a").join("memory.max"), "max\n").expect("parent");
    assert_eq!(cgroup_limit_in("0::/a/b\n", root), None);
}

#[test]
fn a_v1_memory_controller_limit_combines_with_v2() {
    let scratch = dx_test_scratch::scratch("dx-slot-pool-cgroup-v1-").unwrap();
    let root = scratch.path();
    let group = root.join("memory").join("g");
    fs::create_dir_all(&group).expect("dirs");
    fs::write(group.join("memory.limit_in_bytes"), "5000\n").expect("v1");
    let own = "4:cpu:/x\n3:memory:/g\n";
    assert_eq!(cgroup_limit_in(own, root), Some(5000));
    fs::write(root.join("memory.max"), "3000\n").expect("v2");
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
    fs::write(&blocker, "").expect("file");
    let reserve = hold_reserve(&blocker.join("slots"), 0..3);
    assert_eq!(reserve.busy, vec![0, 1, 2]);
}

#[test]
fn a_missing_or_non_file_slot_keeps_the_open_error() {
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::scratch("dx-slot-pool-odd-").unwrap();
    let missing = slot_path(scratch.path(), 0);
    let _lock = lock_slot(&missing, true).expect("lock a missing path");
    let dir = slot_path(scratch.path(), 1);
    fs::create_dir_all(&dir).expect("dir");
    let _error = lock_slot(&dir, false).expect_err("lock a directory");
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
    use std::os::unix::fs::PermissionsExt as _;
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::scratch("dx-slot-pool-unreadable-").unwrap();
    let path = slot_path(scratch.path(), 0);
    fs::write(&path, "").expect("file");
    fs::set_permissions(&path, Permissions::from_mode(0o000)).expect("chmod");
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
    fs::write(&path, "").expect("file");
    let mut permissions = fs::metadata(&path).expect("metadata").permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions.clone()).expect("read-only");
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
    fs::set_permissions(&path, permissions).expect("writable again");
}

fn budget(gib: u64, with_nested: bool, setting: Option<usize>) -> Budget {
    let nested = if with_nested { 6 * GIB } else { 0 };
    Budget::new(
        Some(gib.saturating_mul(GIB)),
        nested,
        BYTES_PER_SLOT,
        setting.and_then(NonZeroUsize::new),
    )
}

#[test]
fn the_budget_splits_memory_into_lanes_heaps_and_workers() {
    for (gib, nested, usable_mib, lanes, heap, workers) in [
        (16u64, false, 14_336u64, 1usize, 8u64, 2_867u64),
        (16, true, 8_192, 1, 5, 1_638),
        (30, false, 26_880, 3, 5, 1_792),
        (30, true, 20_736, 2, 6, 2_073),
        (64, false, 57_344, 7, 5, 1_638),
        (64, true, 51_200, 6, 5, 1_706),
    ] {
        let got = budget(gib, nested, None);
        assert_eq!(
            (got.usable >> 20i32, got.lanes, got.heap_gib, got.worker_mb),
            (usable_mib, lanes, heap, workers),
            "{gib} GiB, nested {nested}"
        );
        let lane = got.heap_bytes() + got.worker_bytes();
        assert!(
            lane.saturating_mul(u64::try_from(lanes).unwrap()) <= got.usable,
            "{gib} GiB"
        );
    }
}

#[test]
fn a_lane_count_setting_wins_and_widens_the_heap() {
    let one = budget(30, false, Some(1));
    assert_eq!((one.lanes, one.heap_gib), (1, 15));
    assert_eq!(budget(64, false, Some(40)).lanes, 40);
    assert_eq!(budget(512, false, Some(1)).heap_gib, MAX_HEAP_GIB);
}

#[test]
fn little_memory_still_runs_one_lane() {
    let small = budget(4, false, None);
    assert_eq!((small.lanes, small.usable), (1, 2 * GIB));
    assert_eq!(budget(4096, false, None).lanes, MAX_SLOTS);
    assert_eq!(small.heap_gib, MIN_HEAP_GIB);
}

#[test]
fn unknown_memory_keeps_a_fixed_heap() {
    let unknown = Budget::new(None, 0, BYTES_PER_SLOT, None);
    assert_eq!(
        (unknown.heap_gib, unknown.lanes, unknown.usable),
        (UNKNOWN_MEMORY_HEAP_GIB, 1, 0)
    );
    let counted = Budget::new(None, 0, BYTES_PER_SLOT, NonZeroUsize::new(3));
    assert_eq!(counted.lanes, 3);
}

#[test]
fn a_cgroup_cap_sizes_the_budget_like_a_smaller_machine() {
    let scratch = dx_test_scratch::scratch("dx-slot-pool-cgroup-budget-").unwrap();
    fs::write(scratch.path().join("memory.max"), format!("{}\n", 16 * GIB)).expect("cap");
    let cap = cgroup_limit_in("0::/\n", scratch.path());
    let capped = Budget::new(cap, 0, BYTES_PER_SLOT, None);
    assert_eq!(capped, budget(16, false, None));
    assert_eq!((capped.lanes, capped.heap_gib), (1, 8));
}

#[test]
fn a_smaller_lane_runs_more_lanes_with_smaller_heaps() {
    let wide = Budget::new(Some(64 * GIB), 0, 4 * GIB, None);
    assert_eq!((wide.lanes, wide.heap_gib), (14, MIN_HEAP_GIB));
    assert_eq!(slot_count(64 * GIB, 0, 4 * GIB), 14);
    assert_eq!(slot_count(0, 0, BYTES_PER_SLOT), 1);
    assert_eq!(slot_count(u64::MAX, 0, BYTES_PER_SLOT), MAX_SLOTS);
}

#[test]
fn the_heap_flag_is_whole_gib_and_returns_unused_heap() {
    let args = Lane::new(900, BYTES_PER_SLOT).heap_args(Some(16 * GIB));
    assert_eq!(
        args.first().map(String::as_str),
        Some("--host_jvm_args=-Xmx8g")
    );
    assert_eq!(
        args.get(1..),
        Some(&HEAP_RETURN_ARGS.map(str::to_owned)[..])
    );
    assert_eq!(Lane::new(900, BYTES_PER_SLOT).worker_mb(30 * GIB), 1_792);
    assert_eq!(slot_heap_gib(None, BYTES_PER_SLOT), UNKNOWN_MEMORY_HEAP_GIB);
}

#[test]
fn the_heap_ignores_the_lane_setting_and_the_nested_reserve() {
    assert_eq!(budget(30, false, Some(1)).heap_gib, 15);
    assert_eq!(slot_heap_gib(Some(30 * GIB), BYTES_PER_SLOT), 5);
    assert_eq!(budget(30, true, None).heap_gib, 6);
}

#[test]
fn slot_memory_parses_sizes_and_scales_counts() {
    assert_eq!(parse_slot_memory("4g"), Some(4 << 30i32));
    assert_eq!(parse_slot_memory(" 512M "), Some(512 << 20i32));
    assert_eq!(parse_slot_memory("2048"), Some(2048 << 20i32));
    for bad in ["", "0", "g", "-1g", "1.5g", "4x"] {
        assert_eq!(parse_slot_memory(bad), None, "{bad}");
    }
    let env =
        |value: &'static str| move |name: &str| (name == SLOT_MEMORY_ENV).then(|| value.to_owned());
    assert_eq!(slot_bytes(&env("6g")), 6 << 30i32);
    assert_eq!(slot_bytes(&env("nope")), BYTES_PER_SLOT);
    assert_eq!(slot_bytes(&|_: &str| None), BYTES_PER_SLOT);
    let memory = 30u64 << 30i32;
    assert_eq!(slot_count(memory, 0, 6 << 30i32), 4);
    assert_eq!(slot_count(memory, 0, 1 << 30i32), MAX_SLOTS);
}

#[test]
fn a_worktree_slot_server_idles_for_half_an_hour() {
    assert!((1500..=1800).contains(&SLOT_MAX_IDLE_SECS));
}
