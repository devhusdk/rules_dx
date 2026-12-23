use super::*;
#[cfg(unix)]
use crate::lifecycle::{
    CleanupBudget, EnvPolicy, StreamGroup, StreamOutcome, StreamOutput, StreamSpec, StreamStdin,
    run_streamed_in,
};
#[cfg(unix)]
use crate::procs_tests::zombie_child;
#[cfg(unix)]
use core::cell::Cell;
#[cfg(unix)]
use dx_test_scratch::KillOnDrop;
#[cfg(unix)]
use std::ffi::OsString;
use std::io::Read as _;
#[cfg(unix)]
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
#[cfg(unix)]
use std::process::{Child, ExitStatus};
use std::sync::Mutex;

#[cfg(unix)]
const QUICK: CleanupBudget = CleanupBudget {
    graceful: Duration::from_millis(500),
    forced: Duration::from_millis(500),
    drain: Duration::from_millis(500),
};

static STOPPED: Mutex<Vec<i32>> = Mutex::new(Vec::new());

#[cfg(unix)]
fn sleeper() -> KillOnDrop {
    KillOnDrop::new(
        Command::new(dx_testing::process_probe())
            .arg("--hold")
            .process_group(0)
            .spawn()
            .expect("sleeper starts"),
    )
}

#[cfg(unix)]
fn reap_and_wait(dir: &Path, child: &mut Child) -> (Vec<Reaped>, ExitStatus) {
    thread::scope(|scope| {
        let waiter = scope.spawn(|| child.wait().expect("child exits"));
        let reaped = reap_in(dir);
        (reaped, waiter.join().expect("waiter"))
    })
}

#[cfg(unix)]
#[test]
fn a_lease_without_a_live_dx_stops_its_group() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-dead-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let mut child = sleeper();
    let pgid = child.id().cast_signed();
    fs::write(
        dir.join("424242-0.lock"),
        format!("{}\n", lease_line(pgid).expect("line")),
    )
    .expect("lease");
    let (reaped, _status) = reap_and_wait(&dir, &mut child);
    assert_eq!(reaped, vec![Reaped { pid: 424_242, pgid }]);
    assert!(!group_alive(pgid));
    assert!(!dir.join("424242-0.lock").exists());
    assert_eq!(reap_in(&dir), Vec::<Reaped>::new());
}

#[cfg(unix)]
#[test]
fn a_lease_held_by_a_live_dx_is_left_alone() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-live-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let mut child = sleeper();
    let pgid = child.id().cast_signed();
    let path = dir.join("424243-0.lock");
    let held = lease::try_lock_file(&path, true)
        .expect("lock")
        .expect("free");
    fs::write(&path, format!("{}\n", lease_line(pgid).expect("line"))).expect("lease");
    assert_eq!(reap_in(&dir), Vec::<Reaped>::new());
    assert!(group_alive(pgid));
    sys::signal_group(pgid, 9);
    drop(child.wait());
    drop(held);
}

#[cfg(unix)]
#[test]
fn a_lease_for_a_finished_group_is_dropped_quietly() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-gone-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let mut child = Command::new(dx_testing::process_probe())
        .process_group(0)
        .spawn()
        .expect("probe");
    let pgid = child.id().cast_signed();
    let line = lease_line(pgid).expect("line");
    drop(child.wait());
    fs::write(dir.join("424244-0.lock"), format!("{line}\n")).expect("lease");
    assert_eq!(reap_in(&dir), Vec::<Reaped>::new());
    assert!(!dir.join("424244-0.lock").exists());
}

#[cfg(unix)]
#[test]
fn a_lease_for_a_group_of_zombies_is_dropped_without_a_stop() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-zombie-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let mut child = zombie_child(Command::new(dx_testing::process_probe()).process_group(0));
    let line = lease_line(child.id().cast_signed()).expect("line");
    fs::write(dir.join("424254-0.lock"), format!("{line}\n")).expect("lease");
    let reaped = reap_in(&dir);
    drop(child.wait());
    assert_eq!(reaped, Vec::<Reaped>::new());
    assert!(!dir.join("424254-0.lock").exists());
}

#[test]
fn unrelated_files_are_ignored() {
    let scratch = dx_test_scratch::tempdir("dx-groups-other-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    fs::write(dir.join("notes.txt"), "1\n").expect("file");
    assert_eq!(reap_in(&dir), Vec::<Reaped>::new());
    assert!(dir.join("notes.txt").exists());
}

#[cfg(unix)]
#[test]
fn a_lease_naming_a_reused_group_number_is_dropped_without_a_signal() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-reused-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let mut child = sleeper();
    let pgid = child.id().cast_signed();
    let line = format!("{pgid} {} 1 {}", sys::namespace(), sys::boot_id());
    fs::write(dir.join("424245-0.lock"), format!("{line}\n")).expect("lease");
    let reaped = reap_in(&dir);
    let alive = group_alive(pgid);
    sys::signal_group(pgid, 9);
    drop(child.wait());
    assert_eq!(reaped, Vec::<Reaped>::new());
    assert!(alive, "an unrelated group must survive");
    assert!(!dir.join("424245-0.lock").exists());
}

#[cfg(unix)]
#[test]
fn a_lease_from_another_pid_namespace_is_left_alone() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-namespace-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let mut child = sleeper();
    let pgid = child.id().cast_signed();
    let path = dir.join("424246-0.lock");
    fs::write(&path, format!("{pgid} pid:[1] 77 boot-a\n")).expect("lease");
    assert_eq!(reap_in(&dir), Vec::<Reaped>::new());
    let alive = group_alive(pgid);
    sys::signal_group(pgid, 9);
    drop(child.wait());
    assert!(alive);
    assert!(path.exists());
}

#[cfg(unix)]
#[test]
fn a_lease_dropped_with_its_group_still_running_leaves_nothing_to_reap() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-drop-");
    let dir = scratch.path().join("groups");
    let mut child = sleeper();
    let pgid = child.id().cast_signed();
    let lease = GroupLease::acquire_in(&dir).expect("lease");
    lease.record(pgid).expect("record");
    drop(lease);
    assert_eq!(reap_in(&dir), Vec::<Reaped>::new());
    let alive = group_alive(pgid);
    sys::signal_group(pgid, 9);
    drop(child.wait());
    assert!(
        alive,
        "a clean exit must not hand the group to the next run"
    );
}

#[cfg(unix)]
fn leases(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "lock"))
        .collect()
}

#[cfg(unix)]
fn probe_spec(cwd: &Path, args: &[&str], group: StreamGroup) -> StreamSpec {
    let mut command_line = vec![dx_testing::process_probe().into_os_string()];
    command_line.extend(args.iter().map(OsString::from));
    StreamSpec {
        argv: command_line,
        cwd: cwd.to_path_buf(),
        env: EnvPolicy::Inherited { extra: Vec::new() },
        stdin: StreamStdin::Null,
        stdout: StreamOutput::Inherit,
        stderr: StreamOutput::Inherit,
        group,
        held: Vec::new(),
    }
}

#[cfg(unix)]
#[test]
fn an_owned_run_holds_a_lease_naming_its_group_and_removes_it() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-run-");
    let dir = scratch.path().join("groups");
    let pgid = Cell::new(0i32);
    let reaped_none = Cell::new(false);
    let alive = Cell::new(false);
    let started = Instant::now();
    let limit = dx_test_wait::time_left();
    let withdraw = || {
        let recorded = leases(&dir)
            .first()
            .and_then(|path| fs::read_to_string(path).ok())
            .as_deref()
            .and_then(parse_lease);
        if let Some(ref entry) = recorded {
            pgid.set(entry.pgid);
            reaped_none.set(reap_in(&dir).is_empty());
            alive.set(group_alive(entry.pgid));
        }
        recorded.is_some() || started.elapsed() >= limit
    };
    let outcome = run_streamed_in(
        probe_spec(scratch.path(), &["--hold"], StreamGroup::Owned),
        QUICK,
        &|| None,
        &withdraw,
        Some(&dir),
    )
    .expect("probe runs");
    let leased = pgid.get();
    assert_eq!(outcome, StreamOutcome::Withdrawn);
    assert!(leased > 1i32, "the lease names the child group");
    assert_ne!(leased, process::id().cast_signed());
    assert!(reaped_none.get(), "a held lease is not reaped");
    assert!(alive.get(), "the group runs while the lease is held");
    assert_eq!(leases(&dir), Vec::<PathBuf>::new());
    assert!(!group_alive(leased));
}

#[cfg(unix)]
#[test]
fn a_terminal_run_takes_no_lease() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-terminal-");
    let dir = scratch.path().join("groups");
    let outcome = run_streamed_in(
        probe_spec(scratch.path(), &["--exit-code=0"], StreamGroup::Terminal),
        QUICK,
        &|| None,
        &|| false,
        Some(&dir),
    )
    .expect("probe runs");
    assert!(matches!(outcome, StreamOutcome::Exited(_)));
    assert!(
        !dir.exists(),
        "a Terminal run must not call GroupLease::acquire_in, which creates the lease dir"
    );
}

#[cfg(unix)]
#[test]
fn a_failed_owned_spawn_leaves_no_lease() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-missing-");
    let dir = scratch.path().join("groups");
    let mut spec = probe_spec(scratch.path(), &[], StreamGroup::Owned);
    spec.argv = vec![scratch.path().join("missing-binary").into_os_string()];
    let result = run_streamed_in(spec, QUICK, &|| None, &|| false, Some(&dir));
    let _unused: io::Error = result.expect_err("a missing binary fails");
    assert_eq!(leases(&dir), Vec::<PathBuf>::new());
}

fn backdate(path: &Path) {
    File::options()
        .write(true)
        .open(path)
        .expect("open lease")
        .set_modified(
            SystemTime::now()
                .checked_sub(STALE_EMPTY.saturating_add(Duration::from_secs(60)))
                .expect("a past time"),
        )
        .expect("backdate lease");
}

#[test]
fn an_old_empty_lease_is_removed() {
    let scratch = dx_test_scratch::tempdir("dx-groups-old-empty-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("424247-0.lock");
    fs::write(&path, "").expect("lease");
    backdate(&path);
    assert_eq!(reap_in(&dir), Vec::<Reaped>::new());
    assert!(!path.exists());
}

#[test]
fn a_fresh_empty_lease_is_kept() {
    let scratch = dx_test_scratch::tempdir("dx-groups-fresh-empty-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("424248-0.lock");
    fs::write(&path, "").expect("lease");
    assert_eq!(reap_in(&dir), Vec::<Reaped>::new());
    assert!(path.exists());
}

#[test]
fn an_old_empty_lease_held_by_a_live_dx_is_kept() {
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::tempdir("dx-groups-held-empty-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("424249-0.lock");
    let held = lease::try_lock_file(&path, true)
        .expect("lock")
        .expect("free");
    backdate(&path);
    assert_eq!(reap_in(&dir), Vec::<Reaped>::new());
    assert!(path.exists());
    drop(held);
}

fn recorded(start: &str) -> Recorded {
    Recorded {
        pgid: 4000,
        namespace: "pid:[1]".to_owned(),
        start: start.to_owned(),
        boot: "boot-a".to_owned(),
    }
}

fn observed() -> Observed {
    Observed {
        namespace: "pid:[1]".to_owned(),
        group_alive: true,
        leader: Leader::Present("77".to_owned()),
        boot: "boot-a".to_owned(),
        own: vec![10i32, 11i32, 12i32],
    }
}

#[test]
fn verdict_table() {
    let ok = recorded("77");
    assert_eq!(verdict(&ok, &observed()), Verdict::Stop);
    let mut other_namespace = observed();
    other_namespace.namespace = "pid:[2]".to_owned();
    assert_eq!(verdict(&ok, &other_namespace), Verdict::Keep);
    let mut dead = observed();
    dead.group_alive = false;
    assert_eq!(verdict(&ok, &dead), Verdict::Drop);
    assert_eq!(verdict(&recorded("-"), &observed()), Verdict::Drop);
    let mut other_boot = observed();
    other_boot.boot = "boot-b".to_owned();
    assert_eq!(verdict(&ok, &other_boot), Verdict::Drop);
    let mut own_group = observed();
    own_group.own = vec![4000i32];
    assert_eq!(verdict(&ok, &own_group), Verdict::Drop);
    let mut leader = observed();
    leader.leader = Leader::Present("78".to_owned());
    assert_eq!(verdict(&ok, &leader), Verdict::Drop);
    leader.leader = Leader::Unknown;
    assert_eq!(verdict(&ok, &leader), Verdict::Keep);
    leader.leader = Leader::Absent;
    assert_eq!(verdict(&ok, &leader), Verdict::Stop);
}

#[test]
fn a_lease_written_in_one_locale_still_stops_its_group() {
    let start = "Di 4 Nov 10:00:00 2026";
    let mut now = observed();
    now.leader = Leader::Present(start.to_owned());
    assert_eq!(verdict(&recorded(start), &now), Verdict::Stop);
}

#[cfg(target_os = "linux")]
#[test]
fn verdict_drops_a_dash_namespace_on_linux() {
    let mut rec = recorded("77");
    rec.namespace = "-".to_owned();
    let mut now = observed();
    now.namespace = "-".to_owned();
    assert_eq!(verdict(&rec, &now), Verdict::Drop);
}

#[cfg(unix)]
#[test]
fn a_lease_with_unknown_start_is_dropped_without_a_signal() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-unknown-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let mut child = sleeper();
    let pgid = child.id().cast_signed();
    let path = dir.join("424250-0.lock");
    let line = format!("{pgid} {} - {}", sys::namespace(), sys::boot_id());
    fs::write(&path, format!("{line}\n")).expect("lease");
    let reaped = reap_in(&dir);
    let alive = group_alive(pgid);
    sys::signal_group(pgid, 9);
    drop(child.wait());
    assert_eq!(reaped, Vec::<Reaped>::new());
    assert!(alive);
    assert!(!path.exists());
}

#[cfg(target_os = "linux")]
#[test]
fn a_lease_from_another_boot_is_dropped_without_a_signal() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-boot-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let mut child = sleeper();
    let pgid = child.id().cast_signed();
    let line = lease_line(pgid).expect("line");
    let mut fields: Vec<&str> = line.split(' ').collect();
    fields[3] = "not-this-boot";
    let path = dir.join("424251-0.lock");
    fs::write(&path, format!("{}\n", fields.join(" "))).expect("lease");
    let reaped = reap_in(&dir);
    let alive = group_alive(pgid);
    sys::signal_group(pgid, 9);
    drop(child.wait());
    assert_eq!(reaped, Vec::<Reaped>::new());
    assert!(alive);
    assert!(!path.exists());
}

#[test]
fn a_three_field_lease_is_unparseable() {
    assert!(parse_lease("4242 pid:[1] 77").is_none());
    assert!(parse_lease("4242 pid:[1] 77 boot-a").is_some());
}

#[cfg(unix)]
#[test]
fn a_stop_is_written_to_the_reap_log() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-log-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let mut child = sleeper();
    let pgid = child.id().cast_signed();
    fs::write(
        dir.join("424253-0.lock"),
        format!("{}\n", lease_line(pgid).expect("line")),
    )
    .expect("lease");
    let _unused = reap_and_wait(&dir, &mut child);
    let log = fs::read_to_string(dir.join("reaped.log")).expect("log");
    assert!(log.contains(&format!("stop reaper={}", process::id())));
    assert!(log.contains(&format!("pgid={pgid}")));
}

#[test]
fn record_writes_no_line_when_the_start_is_unknown() {
    assert!(lease_line(i32::MAX).is_none());
}

#[test]
fn the_reap_message_names_the_group_and_the_dead_run() {
    let message = reaped_message(&Reaped { pid: 12, pgid: 34 });
    assert!(message.contains("process group 34"), "{message}");
    assert!(message.contains("dx run 12"), "{message}");
}

#[test]
fn the_lease_root_names_the_groups_directory() {
    assert_eq!(reap_orphans(), Vec::<Reaped>::new());
    let scratch = dx_test_scratch::tempdir("dx-groups-root-");
    set_lease_root(scratch.path());
    let dir = lease_dir().expect("set");
    assert!(dir.ends_with(GROUPS_DIR_NAME));
    assert_eq!(reap_orphans(), Vec::<Reaped>::new());
}

#[test]
fn the_reap_log_rotates_once_it_passes_its_cap() {
    let scratch = dx_test_scratch::tempdir("dx-groups-rotate-");
    let dir = scratch.path();
    fs::write(
        dir.join(LOG_NAME),
        vec![b'x'; usize::try_from(LOG_CAP).expect("cap") + 1],
    )
    .expect("big log");
    log_decision(dir, "stop", 1, &recorded("77"), &observed());
    assert!(dir.join(format!("{LOG_NAME}.1")).is_file());
    let fresh = fs::read_to_string(dir.join(LOG_NAME)).expect("fresh log");
    assert_eq!(fresh.lines().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_group_that_ignores_the_first_signal_is_killed() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-kill-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let armed = scratch.path().join("armed");
    let mut child = KillOnDrop::new(
        Command::new(dx_testing::process_probe())
            .args(["--ignore-sigterm", "--hold"])
            .arg(format!("--alive-lock={}", armed.display()))
            .process_group(0)
            .spawn()
            .expect("probe starts"),
    );
    dx_testing::wait_armed(&armed);
    let pgid = child.id().cast_signed();
    fs::write(
        dir.join("424260-0.lock"),
        format!("{}\n", lease_line(pgid).expect("line")),
    )
    .expect("lease");
    let (reaped, status) = reap_and_wait(&dir, &mut child);
    assert_eq!(reaped.len(), 1);
    assert_eq!(status.signal(), Some(9i32));
}

#[test]
fn recording_a_group_with_an_unknown_start_leaves_the_lease_empty() {
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::tempdir("dx-groups-empty-");
    let lease = GroupLease::acquire_in(scratch.path()).expect("lease");
    lease.record(i32::MAX).expect("record");
    assert_eq!(fs::metadata(&lease.path).expect("lease file").len(), 0);
}

#[cfg(unix)]
#[test]
fn a_leader_matches_only_when_present_with_the_recorded_start_or_gone() {
    assert!(leader_matches(&Leader::Present("7".to_owned()), "7"));
    assert!(!leader_matches(&Leader::Present("8".to_owned()), "7"));
    assert!(leader_matches(&Leader::Absent, "7"));
    assert!(!leader_matches(&Leader::Unknown, "7"));
}

#[cfg(unix)]
#[test]
fn a_gone_leader_still_counts_as_the_recorded_one() {
    let mut rec = recorded("77");
    rec.pgid = i32::MAX;
    assert!(still_recorded(&rec));
}

#[cfg(target_os = "linux")]
#[test]
fn a_stat_read_is_classified_by_its_outcome() {
    let fields = (0i32..18i32)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    let stat = format!("1 (a b) S {fields} 4242 0");
    assert_eq!(
        sys::leader_from_stat(Ok(stat)),
        Leader::Present("4242".to_owned())
    );
    assert_eq!(
        sys::leader_from_stat(Ok("short".to_owned())),
        Leader::Unknown
    );
    assert_eq!(
        sys::leader_from_stat(Err(io::Error::from(io::ErrorKind::NotFound))),
        Leader::Absent
    );
    assert_eq!(
        sys::leader_from_stat(Err(io::Error::from(io::ErrorKind::PermissionDenied))),
        Leader::Unknown
    );
}

#[cfg(target_os = "linux")]
#[test]
fn an_unreadable_stat_of_a_gone_leader_is_absent() {
    assert_eq!(sys::settle_leader(Leader::Unknown, || true), Leader::Absent);
    assert_eq!(
        sys::settle_leader(Leader::Unknown, || false),
        Leader::Unknown
    );
    assert_eq!(
        sys::settle_leader(Leader::Present("7".to_owned()), || true),
        Leader::Present("7".to_owned())
    );
    assert_eq!(sys::settle_leader(Leader::Absent, || false), Leader::Absent);
    assert!(!sys::gone(process::id().cast_signed()));
}

#[cfg(not(unix))]
#[test]
fn without_unix_groups_only_start_times_are_known_and_a_lease_is_dropped() {
    assert!(!group_alive(4000));
    stop_group(&recorded("77"));
    assert_eq!(sys::cmdline(4000), "");
    assert!(sys::start_time(-1).is_none());
    assert!(sys::start_time(process::id().cast_signed()).is_some());
    assert_eq!(sys::own_groups(), Vec::<i32>::new());
    assert_eq!(sys::leader(4000), Leader::Unknown);
    assert!(lease_line(-1).is_none());
    let scratch = dx_test_scratch::tempdir("dx-groups-portable-");
    let dir = scratch.path().join("groups");
    fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("424260-0.lock");
    fs::write(&path, "4000 - 77 -\n").expect("lease");
    assert_eq!(reap_in(&dir), Vec::<Reaped>::new());
    assert!(!path.exists());
}

#[test]
fn a_recorded_line_replaces_the_lease_text() {
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::tempdir("dx-groups-line-");
    let mut lease = GroupLease::acquire_in(scratch.path()).expect("lease");
    lease
        .write_line(Some(lease_text(4000, "77")))
        .expect("write");
    lease
        .write_line(Some(lease_text(4001i32, "78")))
        .expect("write");
    let mut text = String::new();
    let _: u64 = lease.file.seek(SeekFrom::Start(0)).expect("rewind");
    let _: usize = lease.file.read_to_string(&mut text).expect("lease text");
    let recorded = parse_lease(&text).expect("parses");
    assert_eq!((recorded.pgid, recorded.start.as_str()), (4001i32, "78"));
}

fn fake_stop(recorded: &Recorded) {
    STOPPED.lock().unwrap().push(recorded.pgid);
}

fn orphaned(_recorded: &Recorded) -> Observed {
    observed()
}

fn unreadable_leader(_recorded: &Recorded) -> Observed {
    Observed {
        leader: Leader::Unknown,
        ..observed()
    }
}

fn one_lease(dir: &Path) -> PathBuf {
    let path = dir.join("424270-0.lock");
    fs::write(&path, "4000 pid:[1] 77 boot-a\n").expect("lease");
    path
}

#[test]
fn a_provably_orphaned_group_is_stopped_and_its_lease_removed() {
    let scratch = dx_test_scratch::tempdir("dx-groups-orphan-");
    let path = one_lease(scratch.path());
    let reaped = reap_with(scratch.path(), orphaned, fake_stop);
    assert_eq!(
        reaped,
        vec![Reaped {
            pid: 424_270,
            pgid: 4000
        }]
    );
    assert!(!path.exists());
    assert!(STOPPED.lock().unwrap().contains(&4000i32));
    let log = fs::read_to_string(scratch.path().join(LOG_NAME)).expect("log");
    assert!(log.contains(" stop "));
}

#[test]
fn a_group_with_an_unreadable_leader_keeps_its_lease_and_is_logged() {
    let scratch = dx_test_scratch::tempdir("dx-groups-unknown-");
    let path = one_lease(scratch.path());
    assert_eq!(
        reap_with(scratch.path(), unreadable_leader, fake_stop),
        Vec::<Reaped>::new()
    );
    assert!(path.exists());
    let log = fs::read_to_string(scratch.path().join(LOG_NAME)).expect("log");
    assert!(log.contains(" keep-unknown "));
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_child_replaces_its_lease_text_before_spawn_returns() {
    let _fork = dx_testing::forking();
    let scratch = dx_test_scratch::tempdir("dx-groups-child-");
    let lease = GroupLease::acquire_in(scratch.path()).expect("lease");
    fs::write(&lease.path, format!("{}\n", "9".repeat(200))).expect("stale text");
    let mut command = Command::new(dx_testing::process_probe());
    let _: &mut Command = command.arg("--hold").process_group(0);
    lease.record_from_child(&mut command);
    let mut child = KillOnDrop::new(command.spawn().expect("child starts"));
    let text = fs::read_to_string(&lease.path).expect("lease text");
    let pgid = child.id().cast_signed();
    let start = sys::start_time(pgid);
    sys::signal_group(pgid, 9);
    drop(child.wait());
    assert_eq!(
        text,
        format!("{}\n", lease_text(pgid, &start.expect("start")))
    );
}

#[test]
fn a_written_lease_is_not_recorded_again() {
    let _hold = dx_testing::holding();
    let scratch = dx_test_scratch::tempdir("dx-groups-written-");
    let lease = GroupLease::acquire_in(scratch.path()).expect("lease");
    let line = lease_line(process::id().cast_signed()).expect("line");
    lease
        .record_unwritten(process::id().cast_signed())
        .expect("record");
    assert_eq!(held_text(&lease), format!("{line}\n"));
    lease.record_unwritten(i32::MAX).expect("record");
    assert_eq!(held_text(&lease), format!("{line}\n"));
}

fn held_text(lease: &GroupLease) -> String {
    let mut text = String::new();
    let _: u64 = (&lease.file).seek(SeekFrom::Start(0)).expect("rewind");
    let _: usize = (&lease.file).read_to_string(&mut text).expect("lease text");
    text
}
