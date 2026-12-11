use super::*;

const GIB: u64 = 1 << 30i32;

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

#[cfg(target_os = "linux")]
#[test]
fn the_tighter_of_memory_and_cgroup_limit_wins() {
    assert_eq!(tightest(Some(8), Some(4)), Some(4));
    assert_eq!(tightest(Some(4), Some(8)), Some(4));
    assert_eq!(tightest(Some(8), None), Some(8));
    assert_eq!(tightest(None, Some(4)), Some(4));
    assert_eq!(tightest(None, None), None);
}

fn budget(gib: u64) -> Budget {
    Budget::new(Some(gib.saturating_mul(GIB)), BYTES_PER_SLOT)
}

#[test]
fn the_budget_splits_memory_into_lanes_heaps_and_workers() {
    for (gib, usable_mib, lanes, heap, workers) in [
        (16u64, 14_336u64, 1usize, 8u64, 2_867u64),
        (30, 26_880, 3, 5, 1_792),
        (64, 57_344, 7, 5, 1_638),
    ] {
        let got = budget(gib);
        assert_eq!(
            (got.usable >> 20i32, got.lanes, got.heap_gib, got.worker_mb),
            (usable_mib, lanes, heap, workers),
            "{gib} GiB"
        );
        let lane = got.heap_bytes() + got.worker_bytes();
        assert!(
            lane.saturating_mul(u64::try_from(lanes).unwrap()) <= got.usable,
            "{gib} GiB"
        );
    }
}

#[test]
fn little_memory_still_runs_one_lane() {
    let small = budget(4);
    assert_eq!((small.lanes, small.usable), (1, 2 * GIB));
    assert_eq!(budget(4096).lanes, MAX_SLOTS);
    assert_eq!(small.heap_gib, MIN_HEAP_GIB);
}

#[test]
fn unknown_memory_keeps_a_fixed_heap() {
    let unknown = Budget::new(None, BYTES_PER_SLOT);
    assert_eq!(
        (unknown.heap_gib, unknown.lanes, unknown.usable),
        (UNKNOWN_MEMORY_HEAP_GIB, 1, 0)
    );
}

#[test]
fn a_cgroup_cap_sizes_the_budget_like_a_smaller_machine() {
    let scratch = dx_test_scratch::scratch("dx-slot-pool-cgroup-budget-").unwrap();
    fs::write(scratch.path().join("memory.max"), format!("{}\n", 16 * GIB)).expect("cap");
    let cap = cgroup_limit_in("0::/\n", scratch.path());
    let capped = Budget::new(cap, BYTES_PER_SLOT);
    assert_eq!(capped, budget(16));
    assert_eq!((capped.lanes, capped.heap_gib), (1, 8));
}

#[test]
fn a_smaller_lane_runs_more_lanes_with_smaller_heaps() {
    let wide = Budget::new(Some(64 * GIB), 4 * GIB);
    assert_eq!((wide.lanes, wide.heap_gib), (14, MIN_HEAP_GIB));
    assert_eq!(Budget::new(Some(0), BYTES_PER_SLOT).lanes, 1);
    assert_eq!(Budget::new(Some(u64::MAX), BYTES_PER_SLOT).lanes, MAX_SLOTS);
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
    let memory = Some(30u64 << 30i32);
    assert_eq!(Budget::new(memory, 6 << 30i32).lanes, 4);
    assert_eq!(Budget::new(memory, 1 << 30i32).lanes, MAX_SLOTS);
}

#[test]
fn a_worktree_slot_server_idles_for_half_an_hour() {
    assert!((1500..=1800).contains(&SLOT_MAX_IDLE_SECS));
}
