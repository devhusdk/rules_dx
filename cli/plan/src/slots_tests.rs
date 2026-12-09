use super::*;
use alloc::rc::Rc;
use core::sync::atomic::AtomicBool;
use core::sync::atomic::AtomicU64;
use core::sync::atomic::AtomicUsize;
use core::sync::atomic::Ordering;
#[cfg(unix)]
use dx_os_sys::process;
#[cfg(unix)]
use dx_os_sys::process::Presence;
use dx_process::rc::sections::StartupPaths;
use dx_process::slot_pool;
#[cfg(unix)]
use std::fs::Permissions;
use std::io::Read;
use std::process::Command as Process;
use std::sync::mpsc;

const DEFAULT_NESTED_BAZEL_SLOTS: u64 = nested_bazel::SERVERS as u64;

const HOST: HostResources = HostResources {
    memory: 30 << 30,
    cpus: 16,
};

const ALONE_ENV: &str = "DX_SLOT_TEST_ALONE";

const HOLD_ENV: &str = "DX_SLOT_TEST_HOLD";

const RECLAIMED: &str =
    "low disk: 5.0 GiB free; removed the output bases of free slot(s) 2; 30.0 GiB free now";

const ANNOUNCE_TIMEOUT: Duration = Duration::from_secs(30);

const BASE: &str = "0123456789abcdef0123456789abcdef";

static SCANS: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug)]
struct Fixed(Option<bool>);

impl Pressure for Fixed {
    fn high(&self) -> Option<bool> {
        self.0
    }
}

#[derive(Debug)]
struct Switch(AtomicBool);

impl Pressure for Switch {
    fn high(&self) -> Option<bool> {
        Some(self.0.load(Ordering::SeqCst))
    }
}

type Recorded = (&'static str, Vec<(String, String)>);

#[derive(Default)]
struct EnvRecorder {
    seen: RefCell<Vec<Recorded>>,
}

impl EnvRecorder {
    fn record(&self, method: &'static str, env: &[(&str, &str)]) {
        let env = env
            .iter()
            .map(|&(key, value)| (key.to_owned(), value.to_owned()))
            .collect();
        self.seen.borrow_mut().push((method, env));
    }
}

impl dx_process::Runner for EnvRecorder {
    fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
        Some(9)
    }

    fn pinned_tool(&self, _var: &str) -> dx_process::PinnedVar {
        dx_process::PinnedVar::NotAbsolute
    }

    fn run(
        &self,
        _argv: &[String],
        _cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        self.record("run", env);
        Ok(dx_process::ChildStatus::exited(0))
    }

    fn run_hermetic(
        &self,
        _argv: &[String],
        _cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        self.record("run_hermetic", env);
        Ok(dx_process::ChildStatus::exited(3))
    }

    fn run_withdrawable(
        &self,
        _argv: &[String],
        _cwd: &Path,
        env: &[(&str, &str)],
        _withdraw: &dyn Fn() -> bool,
    ) -> io::Result<Option<dx_process::ChildStatus>> {
        self.record("run_withdrawable", env);
        Ok(Some(dx_process::ChildStatus::exited(4)))
    }
}

struct Announce {
    buf: Vec<u8>,
    signal: Option<mpsc::Sender<()>>,
}

impl Announce {
    fn new() -> (Self, mpsc::Receiver<()>) {
        let (signal, rx) = mpsc::channel();
        let announce = Self {
            buf: Vec::new(),
            signal: Some(signal),
        };
        (announce, rx)
    }

    fn text(self) -> String {
        String::from_utf8(self.buf).expect("utf8")
    }
}

impl Write for Announce {
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(buf);
        if let Some(signal) = self.signal.take() {
            signal.send(()).expect("the test thread is waiting");
        }
        Ok(buf.len())
    }
}

type Reaps = Arc<Mutex<Vec<(Vec<PathBuf>, u64)>>>;

#[derive(Default)]
struct FakeLog {
    dead: bool,
    lookups: usize,
    pings: usize,
    running: bool,
    stopped: usize,
}

struct FakeWarm {
    log: Rc<RefCell<FakeLog>>,
    server: Option<(u32, Option<u64>)>,
}

impl Warm for FakeWarm {
    type Ping = ();

    fn alive(&self, _pid: u32) -> bool {
        !self.log.borrow().dead
    }

    fn finished(&self, _ping: &mut ()) -> bool {
        !self.log.borrow().running
    }

    fn own_server(&self) -> Option<(u32, Option<u64>)> {
        self.log.borrow_mut().lookups += 1;
        self.server
    }

    fn ping(&self) -> Option<()> {
        let mut log = self.log.borrow_mut();
        assert!(!log.running, "pings overlap");
        log.pings += 1;
        log.running = true;
        Some(())
    }

    fn stop(&self, _ping: ()) {
        let mut log = self.log.borrow_mut();
        log.stopped += 1;
        log.running = false;
    }
}

struct ReleasingWarm {
    holder: RefCell<Option<Slot>>,
    inner: FakeWarm,
}

impl Warm for ReleasingWarm {
    type Ping = ();

    fn alive(&self, pid: u32) -> bool {
        self.inner.alive(pid)
    }

    fn finished(&self, ping: &mut ()) -> bool {
        self.inner.finished(ping)
    }

    fn own_server(&self) -> Option<(u32, Option<u64>)> {
        self.inner.own_server()
    }

    fn ping(&self) -> Option<()> {
        let ping = self.inner.ping();
        drop(self.holder.borrow_mut().take());
        ping
    }

    fn stop(&self, ping: ()) {
        self.inner.stop(ping);
    }
}

#[test]
fn take_runs_the_reclaimer_once_and_reports_it() {
    for json in [true, false] {
        let scratch = dx_test_scratch::scratch("dx-slots-reclaim-").unwrap();
        let (calls, reclaim) = counting(Some(RECLAIMED));
        let gate =
            Gate::new(scratch.path().join("slots"), 1, "me".to_owned(), json).reclaiming(reclaim);
        let (_slot, err, events) = take_gate(&gate);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(err, format!("dx: {RECLAIMED}\n"));
        if !json {
            assert!(events.is_empty(), "text mode writes no events");
            continue;
        }
        let notices: Vec<serde_json::Value> = events
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        assert_eq!(notices.len(), 1, "{events}");
        assert_eq!(notices[0]["event"], "notice");
        assert_eq!(notices[0]["severity"], "warning");
        assert_eq!(notices[0]["code"], "disk_low");
        assert_eq!(notices[0]["message"], RECLAIMED);
        assert_eq!(notices[0]["related_command"], "test");
    }
}

fn gate_on_host(
    workspace: &Path,
    env_get: &dyn Fn(&str) -> Option<String>,
    json: bool,
    setting: BuildSlots,
) -> Option<Gate> {
    Gate::from_args(workspace, env_get, json, setting, HOST, &[])
}

fn hold(
    command: Command,
    workspace: &Path,
    env_get: &dyn Fn(&str) -> Option<String>,
    err: &mut dyn Write,
    json: bool,
    events: &mut dyn Write,
) -> Result<Option<Slot>, Stop> {
    gate_on_host(workspace, env_get, json, BuildSlots::Auto)
        .map(|gate| gate.with_pressure(Arc::new(Fixed(Some(false)))))
        .map_or(Ok(None), |gate| gate.hold(command, err, events))
}

fn alone(test: &str, body: impl FnOnce()) {
    if env::var_os(ALONE_ENV).is_some() {
        body();
        return;
    }
    let status = Process::new(env::current_exe().expect("exe"))
        .arg(format!("slots::tests::{test}"))
        .arg("--exact")
        .env(ALONE_ENV, "1")
        .stdout(Stdio::null())
        .status()
        .expect("spawn");
    assert!(status.success(), "{test} failed in its own process");
}

#[test]
fn slot_holder_helper() {
    let Ok(dir) = env::var(HOLD_ENV) else {
        return;
    };
    let _slot = acquire(Path::new(&dir), 1, "helper-tree", &mut |_| {}).expect("slot");
    fs::write(Path::new(&dir).join("held"), b"1").expect("marker");
    drop(Read::read_to_end(&mut io::stdin(), &mut Vec::new()));
}

fn another_pass<T>(dir: &Path, waiter: &thread::JoinHandle<T>) {
    let mut seen = SystemTime::now();
    let mut passes = 0i32;
    let outcome = dx_test_wait::watch_until(
        &queue_dir(dir).join("ticket"),
        "another waiter pass",
        ANNOUNCE_TIMEOUT,
        || {
            let latest = tickets(dir)
                .iter()
                .filter_map(|entry| {
                    let path = &entry.1;
                    path.metadata().ok()?.modified().ok()
                })
                .max();
            if let Some(latest) = latest.filter(|latest| *latest > seen) {
                seen = latest;
                passes += 1i32;
            }
            passes >= 2i32 || waiter.is_finished()
        },
    );
    if let Err(error) = outcome {
        panic!("waiter never polled: {error:?}");
    }
}

fn spawn_holder(dir: &Path) -> Child {
    let child = Process::new(env::current_exe().expect("exe"))
        .arg("slots::tests::slot_holder_helper")
        .arg("--exact")
        .env(HOLD_ENV, dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("spawn");
    let held = dx_test_wait::path_appears(&dir.join("held"), Duration::from_secs(30));
    if let Err(error) = held {
        panic!("holder never took the slot: {error:?}");
    }
    child
}

fn free(dir: &Path, index: usize) -> bool {
    matches!(lock_slot(&slot_path(dir, index), false), Ok(Some(_)))
}

#[test]
fn a_slot_without_a_holder_file_still_counts_as_held() {
    let scratch = dx_test_scratch::scratch("dx-slots-no-holder-").unwrap();
    let dir = scratch.path().join("slots");
    let slot = try_take(&dir, 2, "busy").expect("try").expect("slot");
    fs::remove_file(holder_path(&dir, slot.index)).expect("remove holder");
    assert_eq!(held(&dir, 0..2, usize::MAX), 2);
}

fn fake_clock() -> (
    impl Fn() -> Instant + Send + Sync + 'static,
    Arc<Mutex<Duration>>,
) {
    let start = Instant::now();
    let offset = Arc::new(Mutex::new(Duration::ZERO));
    let read = Arc::clone(&offset);
    (move || start + *read.lock().expect("clock"), offset)
}

#[test]
fn a_new_gate_reads_no_host_pressure() {
    let gate = Gate::new(PathBuf::from("/slots"), 1, "g".to_owned(), false);
    assert_eq!(gate.pressure.high(), None);
}

fn base_gate(dir: &Path, high: Arc<dyn Pressure>) -> Gate {
    Gate::new(dir.to_path_buf(), 2, "gate".to_owned(), true).with_pressure(high)
}

#[test]
fn a_free_base_slot_waits_under_pressure_while_another_is_held() {
    let scratch = dx_test_scratch::scratch("dx-slots-base-pressure-").unwrap();
    let dir = scratch.path().join("slots");
    let fill = try_take(&dir, 2, "fill").expect("try").expect("fill");
    let switch = Arc::new(Switch(AtomicBool::new(true)));
    let (waiter, rx) = spawn_take(base_gate(&dir, Arc::<Switch>::clone(&switch)));
    announced(&rx);
    another_pass(&dir, &waiter);
    assert!(!waiter.is_finished());
    switch.0.store(false, Ordering::SeqCst);
    let (slot, err, events) = waiter.join().expect("join");
    assert_eq!(slot.index, 1);
    assert_eq!(
        err,
        format!(
            "dx: {}\n",
            wait_message("fill; paused under memory pressure")
        )
    );
    assert!(events.contains("\"reason\":\"pressure\""), "{events}");
    drop(fill);
}

#[test]
fn the_pause_ends_after_the_cap_even_under_pressure() {
    let scratch = dx_test_scratch::scratch("dx-slots-base-cap-").unwrap();
    let dir = scratch.path().join("slots");
    let fill = try_take(&dir, 2, "fill").expect("try").expect("fill");
    let (clock, offset) = fake_clock();
    let gate = base_gate(&dir, Arc::new(Fixed(Some(true)))).with_clock(clock);
    let (waiter, rx) = spawn_take(gate);
    announced(&rx);
    another_pass(&dir, &waiter);
    assert!(!waiter.is_finished());
    *offset.lock().expect("clock") = PRESSURE_WAIT;
    let (slot, _, _) = waiter.join().expect("join");
    assert_eq!(slot.index, 1);
    drop(fill);
}

#[test]
fn nothing_pauses_when_no_other_slot_is_held_or_there_is_no_signal() {
    let scratch = dx_test_scratch::scratch("dx-slots-base-free-").unwrap();
    let dir = scratch.path().join("slots");
    let gate = base_gate(&dir, Arc::new(Fixed(Some(true))));
    let (slot, err, _) = take_gate(&gate);
    assert_eq!((slot.index, err.as_str()), (0, ""));
    let blind = base_gate(&dir, Arc::new(Fixed(None)));
    let (other, other_err, _) = take_gate(&blind);
    assert_eq!((other.index, other_err.as_str()), (1, ""));
}

#[test]
fn a_normal_wait_reports_the_held_reason() {
    let scratch = dx_test_scratch::scratch("dx-slots-base-held-").unwrap();
    let dir = scratch.path().join("slots");
    let fill = try_take(&dir, 1, "fill").expect("try").expect("fill");
    let gate =
        Gate::new(dir, 1, "gate".to_owned(), true).with_pressure(Arc::new(Fixed(Some(false))));
    let (waiter, rx) = spawn_take(gate);
    announced(&rx);
    drop(fill);
    let (_, _, events) = waiter.join().expect("join");
    assert!(events.contains("\"reason\":\"held\""), "{events}");
}

#[test]
fn a_rules_dx_gate_counts_a_held_base_slot_but_not_the_reserve() {
    let scratch = dx_test_scratch::scratch("dx-slots-local-counted-").unwrap();
    let dir = scratch.path().join("slots");
    let layout = Gate::new(dir.clone(), 4, "r".to_owned(), false)
        .reserving(6)
        .layout();
    let take = |index: usize| {
        scan(&dir, index..index + 1, "other", &|_| true)
            .0
            .expect("scan")
            .expect("slot")
    };
    let reserve = take(4);
    assert_eq!(held(&dir, layout.counted(), 0), 1);
    let base = take(1);
    assert_eq!(held(&dir, layout.counted(), 0), 2);
    drop((reserve, base));
}

#[test]
fn share_splits_memory_over_held_slots_and_gives_each_every_cpu() {
    let share = |cpus, usable, holds, held| {
        let share = local_share(cpus, usable, holds, held);
        (share.cpus, share.memory_mb)
    };
    assert_eq!(share(12, 19 << 30i32, 0, 1), (12, 19 << 10i32));
    assert_eq!(share(12, 19 << 30i32, 0, 2), (12, 9728));
    assert_eq!(share(12, 19 << 30i32, 0, 4), (12, 4864));
    assert_eq!(share(4, 8 << 30i32, 0, 4), (4, 2048));
    assert_eq!(share(1, 8 << 30i32, 0, 1), (1, 8192));
    assert_eq!(share(12, 19 << 30i32, 6 << 30i32, 2), (12, 6656));
    assert_eq!(share(12, 4 << 30i32, 6 << 30i32, 2), (12, 1024));
    assert_eq!(share(12, 19 << 30i32, 0, 0), (12, 19 << 10i32));
}

#[cfg(unix)]
#[test]
fn a_child_forked_while_a_slot_is_held_keeps_it_until_exec() {
    use std::io::{Read as _, Write as _};
    use std::os::unix::net::UnixStream;
    use std::os::unix::process::CommandExt as _;
    let _spawning = dx_testing::spawning();
    let scratch = dx_test_scratch::scratch("dx-slots-fork-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(&dir).expect("dir");
    let slot = try_take(&dir, 1, "held").expect("try").expect("free");
    let (mut reader, writer) = UnixStream::pair().expect("pair");
    let hook = writer.try_clone().expect("clone");
    let spawner = thread::spawn(move || {
        let mut cmd = Process::new("/bin/sh");
        let cmd = cmd.args(["-c", "exit 0"]);
        // SAFETY: the hook only writes to and reads from a socket, both async-signal-safe.
        unsafe {
            let _unused = cmd.pre_exec(move || {
                (&hook).write_all(&[1])?;
                (&hook).read_exact(&mut [0u8; 1])
            });
        }
        let mut child = cmd.spawn().expect("spawn");
        drop(writer);
        let _unused = child.wait().expect("wait");
    });
    let mut byte = [0u8; 1];
    reader.read_exact(&mut byte).expect("forked");
    drop(slot);
    assert!(
        try_take(&dir, 1, "probe").expect("try").is_none(),
        "the forked child holds the lock until it execs"
    );
    reader.write_all(&[1]).expect("let the child exec");
    assert!(slot_settles_free(&dir, 1));
    spawner.join().expect("spawner");
}

#[test]
fn held_counts_locked_slots_and_the_caller() {
    let scratch = dx_test_scratch::scratch("dx-slots-held-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(&dir).expect("dir");
    assert_eq!(held(&dir, 0..3, 0), 1);
    let mut child = spawn_holder(&dir);
    assert_eq!(held(&dir, 0..3, 1), 2);
    assert_eq!(held(&dir, 0..3, 0), 1);
    drop(child.kill());
    drop(child.wait());
    fs::write(holder_path(&dir, 2), "gone").expect("stale holder");
    assert!(holder_path(&dir, 0).exists());
    assert_eq!(held(&dir, 0..3, 1), 1);
    assert!(slot_settles_free(&dir, 1));
}

#[test]
fn a_taken_slot_sets_the_share_until_it_drops() {
    alone(
        "a_taken_slot_sets_the_share_until_it_drops",
        take_sets_the_share,
    );
}

fn take_sets_the_share() {
    let scratch = dx_test_scratch::scratch("dx-slots-take-share-").unwrap();
    let dir = scratch.path().join("slots");
    let gate = Gate::new(dir.clone(), 2, "me".to_owned(), false).sharing(600, 9 << 30, 1 << 30);
    let other = try_take(&dir, 2, "other").expect("try").expect("other");
    let (slot, _, _) = take_gate(&gate);
    let want = rc::LocalShare::new(600, 3072);
    assert_eq!(slot.share(), Some(want));
    assert_eq!(rc::share(), Some(want));
    drop(slot);
    assert_eq!(rc::share(), None);
    drop(other);
    let plain = Gate::new(dir, 2, "plain".to_owned(), false);
    let (plain_slot, _, _) = take_gate(&plain);
    assert_eq!(plain_slot.share(), None);
    assert_eq!(rc::share(), None);
}

#[test]
fn share_shrinks_when_another_slot_is_taken() {
    alone("share_shrinks_when_another_slot_is_taken", || {
        let scratch = dx_test_scratch::scratch("dx-slots-live-share-").unwrap();
        let dir = scratch.path().join("slots");
        let gate = Gate::new(dir.clone(), 2, "me".to_owned(), false).sharing(12, 12 << 30, 0);
        let (slot, _, _) = take_gate(&gate);
        let share = || rc::share().map(|share| (share.cpus, share.memory_mb));
        assert_eq!(share(), Some((12, 10 << 10i32)));
        let other = try_take(&dir, 2, "other").expect("try").expect("other");
        assert_eq!(share(), Some((12, 5 << 10i32)));
        drop(other);
        assert_eq!(share(), Some((12, 10 << 10i32)));
        drop(slot);
        assert_eq!(share(), None);
    });
}

fn counted_scan(_: u64, _: bool) -> Vec<Hold> {
    SCANS.store(
        SCANS.load(Ordering::SeqCst).saturating_add(1),
        Ordering::SeqCst,
    );
    Vec::new()
}

#[test]
fn a_gate_scans_the_servers_once() {
    use dx_process::Runner as _;
    alone("a_gate_scans_the_servers_once", || {
        let scratch = dx_test_scratch::scratch("dx-slots-one-scan-").unwrap();
        let dir = scratch.path().join("slots");
        let mut gate = Gate::new(dir, 2, "me".to_owned(), false).sharing(12, 12 << 30, 0);
        gate.resources = gate.resources.map(|resources| Resources {
            scan: counted_scan,
            ..resources
        });
        for _ in 0..2u8 {
            let (slot, _, _) = take_gate(&gate);
            let inner = EnvRecorder::default();
            let held = slot.runner(&inner);
            for _ in 0..2u8 {
                let _ran = held
                    .run(&["bazel".to_owned()], scratch.path(), &[])
                    .expect("run");
            }
            assert!(slot.share().is_some());
            assert!(rc::share().is_some());
        }
        assert_eq!(SCANS.load(Ordering::SeqCst), 1);
    });
}

#[test]
fn three_cold_lanes_leave_room_for_their_heaps() {
    let memory = 30u64 << 30i32;
    let usable = usable_memory(memory, 0);
    let heap = lane_heap(memory, BYTES_PER_SLOT);
    let own = Path::new("/w/a");
    let others = [Some(PathBuf::from("/w/b")), None];
    let serving = |bytes: u64, workspace: &str| Hold {
        bytes,
        workspace: Some(PathBuf::from(workspace)),
    };
    for scanned in [Vec::new(), vec![serving(1 << 30i32, "/w/a")]] {
        let holds = lane_holds(&scanned, own, &others, heap);
        let share = local_share(16, usable, holds, 3);
        let actions = share.memory_mb.saturating_mul(3 << 20i32);
        assert!(
            actions.saturating_add(heap.saturating_mul(3)) <= usable,
            "{actions} + 3 x {heap} > {usable}"
        );
    }
    let cold = local_share(16, usable, lane_holds(&[], own, &others, heap), 3);
    let even = usable.saturating_sub(heap.saturating_mul(3)).checked_div(3);
    assert_eq!(Some(cold.memory_mb), even.map(|bytes| bytes >> 20i32));
    let busy = [serving(9 << 30i32, "/w/b"), serving(2 << 30i32, "/w/x")];
    assert_eq!(
        lane_holds(&busy, own, &others, heap),
        heap.saturating_mul(2).saturating_add(11 << 30i32)
    );
}

#[test]
fn slot_runner_exports_the_current_share() {
    use dx_process::Runner as _;
    alone("slot_runner_exports_the_current_share", || {
        let scratch = dx_test_scratch::scratch("dx-slots-live-env-").unwrap();
        let dir = scratch.path().join("slots");
        let gate = Gate::new(dir.clone(), 2, "me".to_owned(), false).sharing(12, 12 << 30, 0);
        let (slot, _, _) = take_gate(&gate);
        let inner = EnvRecorder::default();
        let held = slot.runner(&inner);
        let _unused = held
            .run(&["bazel".to_owned()], scratch.path(), &[])
            .expect("run");
        let other = try_take(&dir, 2, "other").expect("try").expect("other");
        let _unused_second = held
            .run(&["bazel".to_owned()], scratch.path(), &[])
            .expect("run");
        drop(other);
        let shares: Vec<String> = inner
            .seen
            .borrow()
            .iter()
            .flat_map(|entry| entry.1.iter())
            .filter(|pair| pair.0 == SHARE_ENV_VAR)
            .map(|pair| pair.1.clone())
            .collect();
        assert_eq!(shares, vec!["cpu=12,memory=10240", "cpu=12,memory=5120"]);
    });
}

#[test]
fn a_nested_call_reuses_the_parent_share() {
    alone(
        "a_nested_call_reuses_the_parent_share",
        nested_reuses_the_share,
    );
}

fn nested_reuses_the_share() {
    let env = |slot: Option<&'static str>, share: &'static str| {
        move |name: &str| match name {
            SLOT_ENV_VAR => slot.map(str::to_owned),
            SHARE_ENV_VAR => Some(share.to_owned()),
            _ => None,
        }
    };
    rc::set_share(None);
    inherit_share(&env(None, "cpu=5,memory=700"));
    assert_eq!(rc::share(), None);
    inherit_share(&env(Some("1"), "cpu=5,memory=bad"));
    assert_eq!(rc::share(), None);
    inherit_share(&env(Some("1"), "cpu=5,memory=700"));
    let want = rc::LocalShare::new(5, 700);
    assert_eq!(rc::share(), Some(want));
    rc::clear_share(&want);
}

fn rules_dx_layout(prefix: &str) -> tempfile::TempDir {
    let scratch = dx_test_scratch::scratch(prefix).unwrap();
    fs::create_dir_all(scratch.path().join("cli/cli")).expect("dirs");
    fs::write(scratch.path().join("cli/cli/BUILD.bazel"), "").expect("build");
    fs::write(
        scratch.path().join("MODULE.bazel"),
        "module(\n    name = \"rules_dx\",\n    version = \"0.0.0\",\n)\n",
    )
    .expect("module");
    scratch
}

#[test]
fn consumer_workspaces_reserve_nothing() {
    let none = |_: &str| None;
    assert_eq!(nested_reserve(Path::new("/ws"), &none), 0);
    let scratch = dx_test_scratch::scratch("dx-slots-consumer-").unwrap();
    fs::create_dir_all(scratch.path().join("cli/cli")).expect("dirs");
    fs::write(scratch.path().join("cli/cli/BUILD.bazel"), "").expect("build");
    fs::write(
        scratch.path().join("MODULE.bazel"),
        "module(\n    name = \"my_app\",\n)\nbazel_dep(name = \"rules_dx\", version = \"1.0.0\")\n",
    )
    .expect("module");
    assert_eq!(nested_reserve(scratch.path(), &none), 0);
}

#[test]
fn rules_dx_gate_spans_the_whole_pool() {
    let scratch = rules_dx_layout("dx-slots-pool-");
    let cache = scratch.path().to_string_lossy().into_owned();
    let get = move |name: &str| (name == "XDG_CACHE_HOME").then(|| cache.clone());
    let gate = gate_on_host(scratch.path(), &get, false, BuildSlots::Auto).expect("gate");
    let resources = gate.resources.expect("resources");
    assert_eq!(
        (resources.cpus, resources.memory, resources.reserved),
        (HOST.cpus, HOST.memory, 6 << 30i32)
    );
    assert_eq!(gate.count, 2);
    assert_eq!(gate.pool, 3);
    assert_eq!(gate.slot_bytes, (5 << 30i32) + (1_792 << 20i32));
    let consumer = gate_on_host(Path::new("/ws"), &get, false, BuildSlots::Auto).expect("gate");
    assert_eq!((consumer.count, consumer.pool), (3, 3));
    assert_eq!(consumer.slot_bytes, (5 << 30i32) + (1_792 << 20i32));
    let narrow = Gate::new(PathBuf::from("/slots"), 3, "r".to_owned(), false).reserving(1);
    assert_eq!(narrow.pool, 3);
}

#[test]
fn rules_dx_reserves_the_default_nested_servers() {
    let scratch = rules_dx_layout("dx-slots-rules-dx-");
    assert_eq!(nested_reserve(scratch.path(), &|_| None), 3 * (2 << 30i32));
    fs::write(
        scratch.path().join("MODULE.bazel"),
        "module(name = \"rules_dx\", version = \"0.0.0\")\n",
    )
    .expect("module");
    assert_eq!(nested_reserve(scratch.path(), &|_| None), 3 * (2 << 30i32));
}

#[test]
fn rules_dx_reserve_is_zero_when_tag_filters_exclude_nested_bazel() {
    for (filters, reserved) in [
        ("-resources:nested_bazel:1,-manual", false),
        ("-resources:nested_bazel", false),
        ("-manual", true),
        ("smoke", false),
        ("smoke,resources:nested_bazel:1", true),
    ] {
        let scratch = rules_dx_layout("dx-slots-tag-filters-");
        fs::write(
            scratch.path().join(".bazelrc"),
            format!("test --test_tag_filters={filters}\n"),
        )
        .expect("rc");
        let want = if reserved { 3 * (2 << 30i32) } else { 0 };
        assert_eq!(nested_reserve(scratch.path(), &|_| None), want, "{filters}");
    }
}

#[test]
fn rules_dx_reserve_ignores_the_environment() {
    let scratch = rules_dx_layout("dx-slots-rules-dx-env-");
    let set = |name: &str| (name == "DX_NESTED_BAZEL_SLOTS").then(|| "5".to_owned());
    assert_eq!(nested_reserve(scratch.path(), &set), 6 << 30i32);
}

#[test]
fn a_consumer_gate_leaves_the_held_reserve_alone() {
    let scratch = dx_test_scratch::scratch("dx-slots-reserve-held-").unwrap();
    let dir = scratch.path().join("dx").join("slots");
    let reserved = DEFAULT_NESTED_BAZEL_SLOTS * BYTES_PER_NESTED_BAZEL;
    let size = sizing(BuildSlots::Auto, 30 << 30i32, reserved, BYTES_PER_SLOT).expect("sizing");
    let reserve = size.count..size.pool;
    assert!(!reserve.is_empty(), "{reserve:?}");
    let held = slot_pool::hold_reserve(&dir, reserve.clone());
    assert!(held.busy.is_empty(), "{:?}", held.busy);
    let count = reserve.start;
    let slots: Vec<Slot> = (0..count)
        .map(|index| acquire(&dir, count, &format!("tree-{index}"), &mut |_| {}).expect("slot"))
        .collect();
    assert!(slots.iter().all(|slot| slot.index < count));
    for index in reserve {
        assert!(!free(&dir, index), "reserve index {index} is held");
    }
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

#[test]
fn a_30_gib_rules_dx_host_runs_two_lanes_on_every_cpu() {
    let memory = 30u64 << 30i32;
    let reserved = DEFAULT_NESTED_BAZEL_SLOTS * BYTES_PER_NESTED_BAZEL;
    let size = sizing(BuildSlots::Auto, memory, reserved, BYTES_PER_SLOT).expect("auto");
    assert_eq!((size.count, size.pool), (2, 3));
    let next = local_share(16, usable_memory(memory, reserved), 12 << 30i32, 2);
    assert_eq!((next.cpus, next.memory_mb), (16, 4224));
}

#[test]
fn memory_text_parses() {
    assert_eq!(
        parse_meminfo("MemFree: 1 kB\nMemTotal:       2048 kB\n"),
        Some(2048 * 1024)
    );
    assert_eq!(parse_meminfo("MemFree: 1 kB\n"), None);
    assert_eq!(parse_cgroup_limit("8589934592\n"), Some(8 << 30i32));
    assert_eq!(parse_cgroup_limit("max\n"), None);
    assert_eq!(parse_cgroup_limit("9223372036854771712\n"), None);
    assert_eq!(parse_cgroup_limit("9223372036854710272\n"), None);
    assert_eq!(parse_cgroup_limit("-1\n"), None);
    assert_eq!(parse_cgroup_limit("2147483648\n"), Some(2 << 30i32));
}

#[test]
fn cgroup_limit_reads_v1_and_v2() {
    let put = |root: &Path, rel: &str, text: &str| {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).expect("dirs");
        fs::write(path, text).expect("write");
    };
    let scratch = dx_test_scratch::scratch("dx-cgroup-v2-").unwrap();
    let root = scratch.path();
    put(root, "a/memory.max", "1000\n");
    fs::create_dir_all(root.join("a/b")).expect("dirs");
    assert_eq!(cgroup_limit_in("0::/a/b\n", root), Some(1000));
    assert_eq!(cgroup_limit_in("", root), None);

    let v1_scratch = dx_test_scratch::scratch("dx-cgroup-v1-").unwrap();
    let v1_root = v1_scratch.path();
    put(v1_root, "memory/memory.limit_in_bytes", "2000\n");
    assert_eq!(cgroup_limit_in("4:memory:/docker/x\n", v1_root), Some(2000));
    assert_eq!(cgroup_limit_in("5:cpu,memory:/x\n", v1_root), Some(2000));
    assert_eq!(cgroup_limit_in("5:cpu:/x\n", v1_root), None);
    put(v1_root, "a/memory.max", "3000\n");
    let hybrid = "4:memory:/docker/x\n0::/a\n";
    assert_eq!(cgroup_limit_in(hybrid, v1_root), Some(2000));
    put(v1_root, "a/memory.max", "1500\n");
    assert_eq!(cgroup_limit_in(hybrid, v1_root), Some(1500));
    put(v1_root, "memory/p/c/memory.limit_in_bytes", "5000\n");
    put(v1_root, "memory/p/memory.limit_in_bytes", "700\n");
    assert_eq!(cgroup_limit_in("4:memory:/p/c\n", v1_root), Some(700));

    let unlimited_scratch = dx_test_scratch::scratch("dx-cgroup-v1-unlimited-").unwrap();
    let unlimited_root = unlimited_scratch.path();
    put(
        unlimited_root,
        "memory/memory.limit_in_bytes",
        "9223372036854771712\n",
    );
    assert_eq!(cgroup_limit_in("4:memory:/x\n", unlimited_root), None);
}

#[test]
fn slot_runner_forwards_the_pinned_tool_state() {
    use dx_process::Runner as _;
    let scratch = dx_test_scratch::scratch("dx-slots-pinned-").unwrap();
    let dir = scratch.path().join("slots");
    let slot = try_take(&dir, 1, "pinned").expect("try").expect("free");
    let inner = EnvRecorder::default();
    let held = slot.runner(&inner);
    assert_eq!(
        held.pinned_tool("DX_X_BIN"),
        dx_process::PinnedVar::NotAbsolute
    );
}

#[test]
fn slot_runner_marks_children_while_the_slot_is_held() {
    use dx_process::Runner as _;
    let scratch = dx_test_scratch::scratch("dx-slots-env-").unwrap();
    let dir = scratch.path().join("slots");
    let slot = try_take(&dir, 1, "env").expect("try").expect("free");
    let inner = EnvRecorder::default();
    let held = slot.runner(&inner);
    let argv = ["bazel".to_owned()];
    let cwd = scratch.path();
    let env = [("KEEP", "yes")];
    assert_eq!(held.run(&argv, cwd, &env).expect("run").code, Some(0i32));
    assert_eq!(
        held.run_withdrawable(&argv, cwd, &env, &|| true)
            .expect("withdrawable")
            .map(|status| status.code),
        Some(Some(4i32))
    );
    assert_eq!(
        held.run_hermetic(&argv, cwd, &env).expect("hermetic").code,
        Some(3i32)
    );
    assert_eq!(held.free_disk_bytes(cwd), Some(9));
    let marked = vec![
        ("KEEP".to_owned(), "yes".to_owned()),
        (SLOT_ENV_VAR.to_owned(), "1".to_owned()),
    ];
    let plain = vec![("KEEP".to_owned(), "yes".to_owned())];
    assert_eq!(
        *inner.seen.borrow(),
        vec![
            ("run", marked.clone()),
            ("run_withdrawable", marked),
            ("run_hermetic", plain),
        ]
    );
}

#[test]
fn only_bazel_commands_take_slots() {
    for command in [Command::Build, Command::Test, Command::Coverage] {
        assert!(needs_slot(command));
    }
    for command in [Command::Run, Command::Watch, Command::Update] {
        assert!(!needs_slot(command));
    }
    for command in [
        Command::Lint,
        Command::Typecheck,
        Command::Format,
        Command::Deploy,
        Command::Generate,
        Command::Sync,
        Command::Security,
        Command::License,
        Command::Docs,
    ] {
        assert!(needs_slot(command));
    }
    for command in [Command::Status, Command::Worktree, Command::Completion] {
        assert!(!needs_slot(command));
    }
}

#[test]
fn a_plan_only_invocation_holds_no_slot() {
    for (argv, holds) in [
        (&["test", "--affected"][..], true),
        (&["test", "--affected", "--plan-only"], false),
        (&["check", "--affected", "--plan-only"], false),
        (&["build", "--affected", "--plan-only"], false),
        (&["check"], true),
        (&["status"], false),
    ] {
        let invocation = crate::args::parse(argv).expect("parses");
        assert_eq!(holds_slot(&invocation), holds, "{argv:?}");
    }
}

#[test]
fn slot_runner_passes_the_share_to_children() {
    use dx_process::Runner as _;
    let scratch = dx_test_scratch::scratch("dx-slots-share-env-").unwrap();
    let dir = scratch.path().join("slots");
    let mut slot = try_take(&dir, 1, "env").expect("try").expect("free");
    slot.sizing = Some(Arc::new(ShareSizing {
        dir,
        indices: vec![0],
        own: 0,
        resources: Resources {
            cpus: 7,
            lane: 4367 << 20i32,
            memory: 8 << 30,
            reserved: 0,
            scan: |_, _| Vec::new(),
        },
        scanned: Arc::default(),
        workspace: PathBuf::from("env"),
    }));
    let inner = EnvRecorder::default();
    let held = slot.runner(&inner);
    let _unused = held
        .run(&["bazel".to_owned()], scratch.path(), &[])
        .expect("run");
    assert_eq!(
        *inner.seen.borrow(),
        vec![(
            "run",
            vec![
                (SLOT_ENV_VAR.to_owned(), "1".to_owned()),
                (SHARE_ENV_VAR.to_owned(), "cpu=7,memory=1777".to_owned()),
            ]
        )]
    );
}

#[test]
fn a_gate_ignores_slot_env_set_after_it_was_built() {
    let scratch = dx_test_scratch::scratch("dx-slots-gate-env-").unwrap();
    let cache = scratch.path().to_string_lossy().into_owned();
    let nested = Cell::new(false);
    let get = |name: &str| match name {
        "XDG_CACHE_HOME" => Some(cache.clone()),
        SLOT_ENV_VAR => nested.get().then(|| "1".to_owned()),
        _ => None,
    };
    let gate = gate_on_host(Path::new("/ws"), &get, false, BuildSlots::Auto)
        .expect("gate")
        .with_pressure(Arc::new(Fixed(Some(false))));
    nested.set(true);
    assert!(gate_on_host(Path::new("/ws"), &get, false, BuildSlots::Auto).is_none());
    let slot = with_gate(Some(gate), || {
        take(Command::Run, &mut Vec::new(), &mut Vec::new())
    });
    assert!(matches!(
        slot,
        Ok(Some(ref taken)) if taken.sizing.is_some()
    ));
    assert!(
        scratch
            .path()
            .join("dx")
            .join("slots")
            .join("slot-0.lock")
            .exists()
    );
}

fn counting(
    message: Option<&'static str>,
) -> (
    Arc<AtomicUsize>,
    impl Fn() -> Option<String> + Send + Sync + 'static,
) {
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let reclaim = move || {
        let _unused = counter.fetch_add(1, Ordering::SeqCst);
        message.map(str::to_owned)
    };
    (calls, reclaim)
}

#[test]
fn hold_for_a_command_without_a_build_slot_never_reclaims() {
    let scratch = dx_test_scratch::scratch("dx-slots-no-reclaim-").unwrap();
    let (calls, reclaim) = counting(Some(RECLAIMED));
    let gate =
        Gate::new(scratch.path().join("slots"), 1, "me".to_owned(), true).reclaiming(reclaim);
    for command in [
        Command::Worktree,
        Command::Status,
        Command::Clean,
        Command::Watch,
    ] {
        let mut err = Vec::new();
        let mut events = Vec::new();
        let slot = gate.hold(command, &mut err, &mut events).expect("hold");
        assert!(slot.is_none(), "{command:?}");
        assert!(err.is_empty() && events.is_empty(), "{command:?}");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let mut err = Vec::new();
    let slot = gate
        .hold(Command::Build, &mut err, &mut Vec::new())
        .expect("hold");
    assert!(slot.is_some());
    assert_eq!(calls.load(Ordering::SeqCst), 1, "a build reclaims");
}

#[test]
fn a_quiet_reclaim_prints_nothing() {
    let scratch = dx_test_scratch::scratch("dx-slots-quiet-reclaim-").unwrap();
    let (calls, reclaim) = counting(None);
    let gate =
        Gate::new(scratch.path().join("slots"), 1, "me".to_owned(), true).reclaiming(reclaim);
    let (_slot, err, events) = take_gate(&gate);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(err.is_empty(), "{err}");
    assert!(events.is_empty(), "{events}");
}

#[test]
fn take_reclaims_when_slots_are_disabled() {
    let scratch = dx_test_scratch::scratch("dx-slots-disabled-reclaim-").unwrap();
    let blocker = scratch.path().join("slots");
    fs::write(&blocker, b"").expect("blocker");
    let (calls, reclaim) = counting(Some(RECLAIMED));
    let gate = Gate::new(blocker, 1, "me".to_owned(), false).reclaiming(reclaim);
    let mut err = Vec::new();
    let slot = gate
        .take(Command::Test, &mut err, &mut Vec::new())
        .expect("take");
    assert!(slot.is_none());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let text = String::from_utf8(err).expect("utf8");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "{text}");
    assert!(lines[0].starts_with("dx: build slots disabled: "), "{text}");
    assert_eq!(lines[1], format!("dx: {RECLAIMED}"));
}

#[test]
fn a_nested_take_without_a_gate_never_reclaims() {
    let scratch = dx_test_scratch::scratch("dx-slots-nested-reclaim-").unwrap();
    let (calls, reclaim) = counting(Some(RECLAIMED));
    let gate =
        Gate::new(scratch.path().join("slots"), 1, "me".to_owned(), false).reclaiming(reclaim);
    let _unused = with_gate(Some(gate), || {
        with_gate(None, || {
            take(Command::Build, &mut Vec::new(), &mut Vec::new()).expect("take")
        })
    });
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn take_without_a_gate_takes_nothing() {
    let scratch = dx_test_scratch::scratch("dx-slots-no-gate-").unwrap();
    let dir = scratch.path().join("slots");
    let gate = Gate::new(dir.clone(), 1, "me".to_owned(), false);
    with_gate(Some(gate), || {
        let slot = take(Command::Run, &mut Vec::new(), &mut Vec::new()).expect("take");
        assert!(slot.is_some());
        assert!(
            with_gate(None, || take(
                Command::Run,
                &mut Vec::new(),
                &mut Vec::new()
            ))
            .expect("none")
            .is_none()
        );
    });
    assert!(
        take(Command::Run, &mut Vec::new(), &mut Vec::new())
            .expect("none")
            .is_none()
    );
    assert!(slot_settles_free(&dir, 1));
}

#[test]
fn a_phase_takes_nothing_until_needed() {
    let scratch = dx_test_scratch::scratch("dx-slots-phase-lazy-").unwrap();
    let dir = scratch.path().join("slots");
    let gate = Gate::new(dir.clone(), 1, "me".to_owned(), false);
    with_gate(Some(gate), || {
        let mut phase = Phase::new(Command::Run);
        let (mut err, mut events) = (Vec::new(), Vec::new());
        assert!(phase.need(false, &mut err, &mut events).unwrap().is_none());
        assert!(phase.slot().is_none());
        assert!(slot_settles_free(&dir, 1));
    });
}

#[test]
fn a_phase_takes_once() {
    let scratch = dx_test_scratch::scratch("dx-slots-phase-once-").unwrap();
    let dir = scratch.path().join("slots");
    let gate = Gate::new(dir, 1, "me".to_owned(), false);
    with_gate(Some(gate), || {
        let mut phase = Phase::new(Command::Run);
        let (mut err, mut events) = (Vec::new(), Vec::new());
        assert!(phase.need(true, &mut err, &mut events).unwrap().is_some());
        assert!(phase.need(true, &mut err, &mut events).unwrap().is_some());
        assert!(err.is_empty(), "{err:?}");
    });
}

#[test]
fn a_phase_without_a_gate_holds_nothing() {
    let mut phase = Phase::new(Command::Run);
    let (mut err, mut events) = (Vec::new(), Vec::new());
    assert!(phase.need(true, &mut err, &mut events).unwrap().is_none());
    assert!(phase.need(true, &mut err, &mut events).unwrap().is_none());
    assert!(phase.slot().is_none());
}

#[test]
fn a_released_phase_frees_its_slot() {
    let scratch = dx_test_scratch::scratch("dx-slots-phase-release-").unwrap();
    let dir = scratch.path().join("slots");
    let gate = Gate::new(dir.clone(), 1, "me".to_owned(), false);
    with_gate(Some(gate), || {
        let mut phase = Phase::new(Command::Run);
        let (mut err, mut events) = (Vec::new(), Vec::new());
        assert!(phase.need(true, &mut err, &mut events).unwrap().is_some());
        phase.release();
        assert!(phase.slot().is_none());
        assert!(slot_settles_free(&dir, 1));
    });
}

#[test]
fn share_report_counts_held_slots_read_only() {
    let scratch = dx_test_scratch::scratch("dx-slots-report-").unwrap();
    let cache = scratch.path().display().to_string();
    let get = move |name: &str| (name == "XDG_CACHE_HOME").then(|| cache.clone());
    let dir = slots_dir(&get).expect("dir");
    fs::create_dir_all(&dir).expect("dir");
    let report = |lookup: &dyn Fn(&str) -> Option<String>| {
        share_report(
            scratch.path(),
            lookup,
            BuildSlots::Count(2.try_into().expect("two")),
        )
    };
    let idle = report(&get).expect("report");
    assert_eq!((idle.held, idle.count), (0, 2));
    let _held = try_take(&dir, 2, "me").expect("try").expect("slot");
    fs::write(holder_path(&dir, 0), "me").expect("holder");
    let busy = report(&get).expect("report");
    assert_eq!(busy.held, 1);
    assert_eq!(busy.next.cpus, idle.next.cpus);
    assert!(busy.next.memory_mb <= idle.next.memory_mb);
    assert!(!slot_path(&dir, 1).exists(), "the probe creates no slot");
}

#[test]
fn cache_dir_follows_the_environment() {
    let get = |name: &str| match name {
        "XDG_CACHE_HOME" => Some("/x".to_owned()),
        _ => None,
    };
    assert_eq!(slots_dir(&get), Some(PathBuf::from("/x/dx/slots")));
    let home = |name: &str| (name == "HOME").then(|| "/h".to_owned());
    assert_eq!(slots_dir(&home), Some(PathBuf::from("/h/.cache/dx/slots")));
    let local = |name: &str| (name == "LOCALAPPDATA").then(|| "/l".to_owned());
    assert_eq!(slots_dir(&local), Some(PathBuf::from("/l/dx/slots")));
    let empty_home = |name: &str| match name {
        "HOME" => Some(String::new()),
        "LOCALAPPDATA" => Some("/l".to_owned()),
        _ => None,
    };
    assert_eq!(slots_dir(&empty_home), Some(PathBuf::from("/l/dx/slots")));
    assert_eq!(slots_dir(&|_| None), None);
}

#[test]
fn a_second_taker_waits_until_the_first_drops() {
    let scratch = dx_test_scratch::scratch("dx-slots-wait-").unwrap();
    let dir = scratch.path().join("slots");
    let first = acquire(&dir, 1, "tree-a", &mut |_| {}).expect("first");
    assert_eq!(first.index, 0);
    let mut seen = Vec::new();
    let second_dir = dir;
    let (sender, receiver) = mpsc::channel();
    let waiter = thread::spawn(move || {
        let mut holders = Vec::new();
        let slot = acquire(&second_dir, 1, "tree-b", &mut |holder| {
            holders.push(holder.to_owned());
            sender.send(()).expect("the test thread is waiting");
        })
        .expect("second");
        (slot.index, holders)
    });
    announced(&receiver);
    drop(first);
    let (index, holders) = waiter.join().expect("join");
    seen.extend(holders);
    assert_eq!(index, 0);
    assert_eq!(seen, vec!["tree-a".to_owned()]);
    assert_eq!(
        wait_message("tree-a"),
        "waiting for a build slot (held by tree-a); see dx status, or set --build-slots or DX_BUILD_SLOTS"
    );
}

#[test]
fn waiters_get_slots_in_arrival_order() {
    let scratch = dx_test_scratch::scratch("dx-slots-order-").unwrap();
    let dir = scratch.path().join("slots");
    let held = try_take(&dir, 1, "first").expect("try").expect("free");
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut notices = Vec::new();
    let mut waiters = Vec::new();
    for id in 0i32..3i32 {
        let (sender, receiver) = mpsc::channel();
        let dir = dir.clone();
        let order = Arc::clone(&order);
        waiters.push(thread::spawn(move || {
            let slot = acquire(&dir, 1, &format!("w{id}"), &mut |holder| {
                sender.send(holder.to_owned()).expect("send");
            })
            .expect("slot");
            order.lock().expect("order").push(id);
            drop(slot);
        }));
        notices.push(
            receiver
                .recv_timeout(Duration::from_secs(30))
                .expect("notice"),
        );
    }
    drop(held);
    for waiter in waiters {
        waiter.join().expect("join");
    }
    assert_eq!(*order.lock().expect("order"), vec![0i32, 1i32, 2i32]);
    assert_eq!(
        notices,
        vec![
            "first".to_owned(),
            "first, 1 ahead in line".to_owned(),
            "first, 2 ahead in line".to_owned(),
        ]
    );
    assert_eq!(tickets(&dir), Vec::<(u64, PathBuf)>::new());
}

#[test]
fn a_newcomer_queues_behind_a_waiter() {
    let scratch = dx_test_scratch::scratch("dx-slots-newcomer-").unwrap();
    let dir = scratch.path().join("slots");
    let queued = enqueue(&dir, "").expect("queued");
    let (sender, receiver) = mpsc::channel();
    let newcomer_dir = dir.clone();
    let newcomer = thread::spawn(move || {
        acquire(&newcomer_dir, 1, "newcomer", &mut |holder| {
            sender.send(holder.to_owned()).expect("send");
        })
        .expect("slot")
        .index
    });
    let notice = receiver
        .recv_timeout(Duration::from_secs(30))
        .expect("notice");
    assert_eq!(notice, "another build, 1 ahead in line");
    let first = try_take(&dir, 1, "queued").expect("try").expect("free");
    drop(queued);
    drop(first);
    assert_eq!(newcomer.join().expect("join"), 0);
}

#[test]
fn an_unlocked_ticket_does_not_block_and_is_swept() {
    let scratch = dx_test_scratch::scratch("dx-slots-swept-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(queue_dir(&dir)).expect("queue");
    let dead = queue_dir(&dir).join(format!("ticket-{:020}.lock", 7i32));
    fs::write(&dead, b"").expect("dead ticket");
    fs::write(queue_dir(&dir).join("ticket-x.lock"), b"").expect("odd name");
    let slot = acquire(&dir, 1, "a", &mut |_| panic!("must not wait")).expect("slot");
    assert_eq!(slot.index, 0);
    assert!(!dead.exists());
    assert_eq!(tickets(&dir), Vec::<(u64, PathBuf)>::new());
}

#[test]
fn a_leaving_ticket_never_deletes_the_next_waiters_want() {
    let scratch = dx_test_scratch::scratch("dx-slots-leave-").unwrap();
    let dir = scratch.path().join("slots");
    let mut first = enqueue(&dir, "").expect("first");
    let first_number = first.number;
    let mut next = None;
    first.leave(|| next = Some(enqueue(&dir, "").expect("next")));
    let next = next.expect("next ticket");
    assert_ne!(next.number, first_number);
    drop(first);
    assert!(next.path.exists());
    assert!(want_path(&next.path).exists());
    let listed = tickets(&dir);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].1, next.path);
}

#[test]
fn a_dropped_ticket_leaves_no_file() {
    let scratch = dx_test_scratch::scratch("dx-slots-drop-").unwrap();
    let dir = scratch.path().join("slots");
    drop(enqueue(&dir, "").expect("ticket"));
    assert_eq!(tickets(&dir), Vec::<(u64, PathBuf)>::new());
}

#[test]
fn a_stale_ticket_does_not_block() {
    let scratch = dx_test_scratch::scratch("dx-slots-stale-").unwrap();
    let dir = scratch.path().join("slots");
    let stale = enqueue(&dir, "").expect("stale");
    let earlier = SystemTime::now() - Duration::from_secs(60);
    stale
        .file
        .as_ref()
        .expect("file")
        .set_modified(earlier)
        .expect("mtime");
    let slot = acquire(&dir, 1, "a", &mut |_| panic!("must not wait")).expect("slot");
    assert_eq!(slot.index, 0);
    assert!(stale.path.exists());
}

#[test]
fn a_broken_queue_still_gates() {
    let scratch = dx_test_scratch::scratch("dx-slots-no-queue-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(&dir).expect("slots");
    fs::write(queue_dir(&dir), b"").expect("blocker");
    assert!(enqueue(&dir, "").err().is_some());
    let held = acquire(&dir, 1, "a", &mut |_| panic!("must not wait")).expect("held");
    let (sender, receiver) = mpsc::channel();
    let waiter_dir = dir;
    let waiter = thread::spawn(move || {
        acquire(&waiter_dir, 1, "b", &mut |holder| {
            sender.send(holder.to_owned()).expect("send");
        })
        .expect("slot")
        .index
    });
    let notice = receiver
        .recv_timeout(Duration::from_secs(30))
        .expect("notice");
    assert_eq!(notice, "a");
    drop(held);
    assert_eq!(waiter.join().expect("join"), 0);
}

#[test]
fn a_stale_holder_file_on_a_free_slot_is_not_named() {
    let scratch = dx_test_scratch::scratch("dx-slots-stale-holder-").unwrap();
    let dir = scratch.path().join("slots");
    let live = try_take(&dir, 3, "live").expect("try").expect("live");
    fs::write(slot_path(&dir, 1), "").expect("lock file");
    fs::write(holder_path(&dir, 1), "killed").expect("stale holder");
    fs::write(holder_path(&dir, 2), "no lock file").expect("orphan holder");
    assert_eq!(holder(&dir, 0..3, 0), "live");
    assert!(!slot_path(&dir, 2).exists());
    drop(live);
}

#[test]
fn a_freed_slot_clears_its_holder() {
    let scratch = dx_test_scratch::scratch("dx-slots-holder-").unwrap();
    let dir = scratch.path().join("slots");
    let first = try_take(&dir, 3, "a").expect("try").expect("a");
    let second = try_take(&dir, 3, "b").expect("try").expect("b");
    let ch = try_take(&dir, 3, "c").expect("try").expect("c");
    assert_eq!(holder(&dir, 0..3, 2), "a and 2 more, 2 ahead in line");
    drop(first);
    assert!(!holder_path(&dir, 0).exists());
    assert_eq!(holder(&dir, 0..3, 0), "b and 1 more");
    drop((second, ch));
    assert_eq!(holder(&dir, 0..3, 0), "another build");
}

#[test]
fn a_free_slot_is_taken_without_waiting() {
    let scratch = dx_test_scratch::scratch("dx-slots-free-").unwrap();
    let dir = scratch.path().join("slots");
    let first = acquire(&dir, 2, "a", &mut |_| {}).expect("first");
    let second = acquire(&dir, 2, "b", &mut |_| panic!("must not wait")).expect("second");
    assert_eq!((first.index, second.index), (0, 1));
}

fn announced(rx: &mpsc::Receiver<()>) {
    rx.recv_timeout(ANNOUNCE_TIMEOUT)
        .expect("waiter never announced a wait");
}

fn released_after_wait<T>(rx: &mpsc::Receiver<()>, held: T) -> bool {
    let seen = rx.recv_timeout(ANNOUNCE_TIMEOUT).is_ok();
    drop(held);
    seen
}

fn spawn_take(
    gate: Gate,
) -> (
    thread::JoinHandle<(Slot, String, String)>,
    mpsc::Receiver<()>,
) {
    let (mut err, rx) = Announce::new();
    let waiter = thread::spawn(move || {
        let mut events = Vec::new();
        let slot = gate
            .take(Command::Test, &mut err, &mut events)
            .expect("take")
            .expect("slot");
        (slot, err.text(), String::from_utf8(events).expect("utf8"))
    });
    (waiter, rx)
}

fn take_gate(gate: &Gate) -> (Slot, String, String) {
    let mut err = Vec::new();
    let mut events = Vec::new();
    let slot = gate
        .take(Command::Test, &mut err, &mut events)
        .expect("take")
        .expect("slot");
    (
        slot,
        String::from_utf8(err).expect("utf8"),
        String::from_utf8(events).expect("utf8"),
    )
}

#[test]
fn a_rules_dx_run_keeps_consumers_off_the_reserve() {
    let scratch = dx_test_scratch::scratch("dx-slots-reserve-").unwrap();
    let dir = scratch.path().join("slots");
    let gate = Gate::new(dir.clone(), 1, "r".to_owned(), false).reserving(2);
    let (slot, err, _) = take_gate(&gate);
    assert_eq!(slot.index, 0);
    assert_eq!(err, "");
    assert!(try_take(&dir, 2, "c").expect("try").is_none());
    drop(slot);
    assert!(slot_settles_free(&dir, 2));
}

fn count(n: usize) -> BuildSlots {
    BuildSlots::Count(NonZeroUsize::new(n).expect("n"))
}

#[test]
fn auto_sizing_matches_memory_sizing() {
    for (memory, reserved) in [
        (64u64 << 30i32, 0u64),
        (64 << 30i32, 6 << 30i32),
        (2 << 30i32, 0),
        (19 << 30i32, 6 << 30i32),
    ] {
        let count = slot_count(memory, reserved, BYTES_PER_SLOT);
        assert_eq!(
            sizing(BuildSlots::Auto, memory, reserved, BYTES_PER_SLOT),
            Some(Sizing {
                count,
                pool: slot_count(memory, 0, BYTES_PER_SLOT),
            }),
            "{memory} {reserved}"
        );
    }
}

#[test]
fn count_sizing_keeps_the_reserve_width_above_n() {
    let memory = 30u64 << 30i32;
    let size = |setting, reserved| sizing(setting, memory, reserved, BYTES_PER_SLOT);
    assert_eq!(size(count(2), 0), Some(Sizing { count: 2, pool: 2 }));
    let width =
        slot_count(memory, 0, BYTES_PER_SLOT) - slot_count(memory, 6 << 30i32, BYTES_PER_SLOT);
    assert_eq!(width, 1);
    assert_eq!(
        size(count(2), 6 << 30i32),
        Some(Sizing {
            count: 2,
            pool: 2 + width,
        })
    );
    assert_eq!(
        size(count(40), 0),
        Some(Sizing {
            count: 40,
            pool: 40,
        }),
        "an explicit count is not clamped to {MAX_SLOTS}"
    );
    assert_eq!(size(BuildSlots::Off, 0), None);
}

#[test]
fn the_default_setting_is_auto_only_inside_a_worktree_slot() {
    let plain = dx_test_scratch::scratch("dx-slots-setting-").unwrap();
    assert_eq!(effective_setting(None, plain.path()), BuildSlots::Off);
    assert_eq!(effective_setting(Some(count(2)), plain.path()), count(2));
    let pool = dx_test_scratch::scratch("dx-slots-setting-pool-").unwrap();
    let slot = pool.path().join("pool/1");
    fs::create_dir_all(&slot).expect("slot");
    fs::create_dir_all(pool.path().join("pool/.dx")).expect("meta");
    let record = serde_json::json!({
        "slot": 1u32,
        "held": false,
        "branch": null,
        "last_branch": null,
        "session": null,
        "agent": null,
        "pid": null,
        "pid_start": null,
        "boot_id": null,
        "gone": false,
        "stopped_at": null,
        "unclaimed": false,
        "broken": false,
        "leased_at": 0u64,
        "last_used": 0u64,
        "lock_digest": null,
    });
    fs::write(
        pool.path().join("pool/.dx/1.json"),
        serde_json::to_vec(&record).expect("json"),
    )
    .expect("record");
    assert_eq!(effective_setting(None, &slot), BuildSlots::Auto);
    assert_eq!(
        effective_setting(Some(BuildSlots::Off), &slot),
        BuildSlots::Off
    );
}

#[test]
fn off_and_nested_runs_build_no_gate() {
    let scratch = dx_test_scratch::scratch("dx-slots-off-").unwrap();
    let cache = scratch.path().to_string_lossy().into_owned();
    let get = |name: &str| (name == "XDG_CACHE_HOME").then(|| cache.clone());
    assert!(Gate::from_env(Path::new("/ws"), &get, false, BuildSlots::Off).is_none());
    let gate = Gate::from_env(Path::new("/ws"), &get, false, count(3)).expect("gate");
    assert_eq!((gate.count, gate.pool), (3, 3));
    let nested = |name: &str| match name {
        "XDG_CACHE_HOME" => Some(cache.clone()),
        SLOT_ENV_VAR => Some("1".to_owned()),
        _ => None,
    };
    for setting in [BuildSlots::Auto, BuildSlots::Off, count(1), count(40)] {
        assert!(
            Gate::from_env(Path::new("/ws"), &nested, false, setting).is_none(),
            "a child under a held slot ignores {setting}"
        );
    }
}

#[test]
fn a_count_gate_waits_on_the_take_past_n() {
    let scratch = dx_test_scratch::scratch("dx-slots-count-wait-").unwrap();
    let dir = scratch.path().join("slots");
    let size = sizing(count(2), 64 << 30, 0, BYTES_PER_SLOT).expect("sizing");
    let gate = Gate::new(dir, size.count, "fill".to_owned(), false).reserving(size.pool);
    let (first, _, _) = take_gate(&gate);
    let (second, _, _) = take_gate(&gate);
    assert_eq!((first.index, second.index), (0, 1));
    let (waiter, rx) = spawn_take(gate);
    announced(&rx);
    drop(first);
    let (third, err, _) = waiter.join().expect("join");
    assert_eq!(third.index, 0);
    assert!(
        err.starts_with("dx: waiting for a build slot (held by fill"),
        "{err}"
    );
    drop(second);
}

#[test]
fn rules_dx_runs_share_the_reserve() {
    let scratch = dx_test_scratch::scratch("dx-slots-share-").unwrap();
    let dir = scratch.path().join("slots");
    let gate = Gate::new(dir.clone(), 2, "r".to_owned(), false).reserving(3);
    let (first, first_err, _) = take_gate(&gate);
    let (second, second_err, _) = take_gate(&gate);
    assert_eq!((first.index, second.index), (0, 1));
    assert_eq!((first_err.as_str(), second_err.as_str()), ("", ""));
    assert!(try_take(&dir, 3, "c").expect("try").is_none());
}

#[test]
fn a_rules_dx_run_waits_for_a_consumer_on_the_reserve() {
    let scratch = dx_test_scratch::scratch("dx-slots-reserve-wait-").unwrap();
    let dir = scratch.path().join("slots");
    let fill = try_take(&dir, 2, "fill").expect("try").expect("fill");
    let consumer = try_take(&dir, 2, "consumer")
        .expect("try")
        .expect("consumer");
    assert_eq!(consumer.index, 1);
    drop(fill);
    let gate = Gate::new(dir, 1, "r".to_owned(), true).reserving(2);
    let (waiter, rx) = spawn_take(gate);
    announced(&rx);
    drop(consumer);
    let (slot, err, events) = waiter.join().expect("join");
    assert_eq!(slot.index, 0);
    assert_eq!(err, format!("dx: {}\n", wait_message("consumer")));
    assert_eq!(
        events.matches("waiting_for_build_slot").count(),
        1,
        "{events}"
    );
}

#[test]
fn a_want_round_trips_and_garbage_wants_everything() {
    let want = Want {
        base: 0..3,
        reserve: 3..5,
    };
    assert_eq!(Want::parse(&want.render()), Some(want));
    for garbage in ["", "base=0..1", "base=x", "base=0..1 reserve=1..1 bogus=1"] {
        assert_eq!(Want::parse(garbage), None, "{garbage}");
    }
    let scratch = dx_test_scratch::scratch("dx-slots-want-garbage-").unwrap();
    assert_eq!(
        Want::read(&scratch.path().join("missing.want")),
        Want::everything()
    );
}

#[test]
fn a_dropped_ticket_removes_its_want_and_the_sweep_removes_orphans() {
    let scratch = dx_test_scratch::scratch("dx-slots-want-drop-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(queue_dir(&dir)).expect("queue");
    let want = Want::of(&Layout {
        count: 1,
        reserve: 1..2,
    });
    let ticket = enqueue_wanting(&dir, "", &want).expect("ticket");
    let path = want_path(&ticket.path);
    assert_eq!(Want::read(&path), want);
    drop(ticket);
    assert!(!path.exists());
    let orphan = queue_dir(&dir).join("ticket-00000000000000000099.want");
    fs::write(&orphan, "x").expect("orphan");
    drop(enqueue(&dir, "").expect("ticket"));
    assert!(!orphan.exists());
}

#[test]
fn a_waiters_label_is_kept_from_its_sidecar_and_swept_with_the_ticket() {
    let scratch = dx_test_scratch::scratch("dx-slots-label-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(queue_dir(&dir)).expect("queue");
    let ticket = enqueue(&dir, "/ws/waiter").expect("ticket");
    let label = label_path(&ticket.path);
    fs::write(&label, "/ws/sidecar").expect("sidecar");
    let kept = kept_workspaces(&dir, 0..0, "/ws/own");
    assert!(kept.contains(&PathBuf::from("/ws/sidecar")));
    assert!(label.exists());
    drop(ticket);
    assert!(!label.exists());
    let orphan = queue_dir(&dir).join("ticket-00000000000000000099.label");
    fs::write(&orphan, "x").expect("orphan");
    drop(enqueue(&dir, "").expect("ticket"));
    assert!(!orphan.exists());
}

#[test]
fn a_future_mtime_is_not_recent_and_not_a_live_waiter() {
    let scratch = dx_test_scratch::scratch("dx-slots-future-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(&dir).expect("dir");
    let future = SystemTime::now() + Duration::from_secs(3600);
    let set = |path: &Path| {
        let file = File::options().write(true).open(path).expect("open");
        file.set_modified(future).expect("set mtime");
    };
    let ticket = dir.join("ticket");
    fs::write(&ticket, "").expect("ticket");
    assert!(!waiting(&ticket));
    set(&ticket);
    assert!(!waiting(&ticket));
}

#[test]
fn an_unwritable_queue_dir_warns_and_the_run_still_gets_a_slot() {
    let scratch = dx_test_scratch::scratch("dx-slots-queue-warn-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(&dir).expect("dir");
    fs::write(queue_dir(&dir), "not a directory").expect("block queue");
    let layout = Layout {
        count: 1,
        reserve: 1..1,
    };
    let mut skipped = Vec::new();
    let slot = acquire_reserving(
        &dir,
        &layout,
        Admission::none(),
        "r",
        &mut |_, _| {},
        &mut || {},
        &mut |path, _| skipped.push(path.to_path_buf()),
    )
    .expect("slot");
    assert_eq!(slot.index, 0);
    assert_eq!(skipped, vec![queue_dir(&dir)]);
}

#[test]
fn an_unwritable_queue_warns_once_through_the_gate() {
    let scratch = dx_test_scratch::scratch("dx-slots-queue-gate-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(&dir).expect("dir");
    fs::write(queue_dir(&dir), "").expect("blocker");
    let gate = Gate::new(dir.clone(), 2, "a".to_owned(), false);
    let mut err = Vec::new();
    let mut events = Vec::new();
    let slot = gate.take(Command::Test, &mut err, &mut events);
    assert!(matches!(slot, Ok(Some(_))));
    let text = String::from_utf8(err).expect("utf8");
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(
        text.contains(&queue_dir(&dir).display().to_string()),
        "{text}"
    );
}

#[test]
fn a_consumer_passes_a_rules_dx_head_blocked_on_its_reserve() {
    let scratch = dx_test_scratch::scratch("dx-slots-pass-head-").unwrap();
    let dir = scratch.path().join("slots");
    let fill = try_take(&dir, 2, "fill").expect("try").expect("fill");
    let consumer = try_take(&dir, 2, "consumer")
        .expect("try")
        .expect("consumer");
    assert_eq!(consumer.index, 1);
    drop(fill);
    let (sender, receiver) = mpsc::channel();
    let head_dir = dir.clone();
    let head = thread::spawn(move || {
        let layout = Layout {
            count: 1,
            reserve: 1..2,
        };
        acquire_reserving(
            &head_dir,
            &layout,
            Admission::none(),
            "r",
            &mut |holder, _| {
                sender.send(holder.to_owned()).expect("send");
            },
            &mut || {},
            &mut |_, _| {},
        )
        .map(|slot| slot.index)
    });
    let _unused = receiver
        .recv_timeout(Duration::from_secs(30))
        .expect("head waits");
    let behind = acquire(&dir, 2, "behind", &mut |_| {}).expect("behind passes");
    assert_eq!(behind.index, 0);
    drop(behind);
    drop(consumer);
    assert_eq!(head.join().expect("join").expect("head"), 0);
}

#[test]
fn a_queued_consumer_does_not_take_the_reserve_behind_a_rules_dx_run() {
    let scratch = dx_test_scratch::scratch("dx-slots-reserve-line-").unwrap();
    let dir = scratch.path().join("slots");
    let fill = try_take(&dir, 2, "fill").expect("try").expect("fill");
    let consumer = try_take(&dir, 2, "consumer")
        .expect("try")
        .expect("consumer");
    drop(fill);
    let (sender, receiver) = mpsc::channel();
    let rules_dx_dir = dir.clone();
    let rules_dx = thread::spawn(move || {
        let layout = Layout {
            count: 1,
            reserve: 1..2,
        };
        acquire_reserving(
            &rules_dx_dir,
            &layout,
            Admission::none(),
            "r",
            &mut |holder, _| {
                sender.send(holder.to_owned()).expect("send");
            },
            &mut || {},
            &mut |_, _| {},
        )
        .expect("slot")
    });
    let notice = receiver
        .recv_timeout(Duration::from_secs(30))
        .expect("notice");
    assert_eq!(notice, "consumer");
    drop(consumer);
    let held = rules_dx.join().expect("join");
    assert_eq!(held.index, 0);
    let (late_sender, late_receiver) = mpsc::channel();
    let late_dir = dir.clone();
    let late = thread::spawn(move || {
        acquire(&late_dir, 2, "late", &mut |holder| {
            late_sender.send(holder.to_owned()).expect("send");
        })
        .expect("slot")
        .index
    });
    let late_notice = late_receiver
        .recv_timeout(Duration::from_secs(30))
        .expect("notice");
    assert_eq!(late_notice, "r");
    another_pass(&dir, &late);
    assert!(
        !late.is_finished(),
        "a consumer must not take a reserve slot"
    );
    drop(held);
    assert!(late.join().expect("join") < 2);
}

#[test]
fn an_unopenable_slot_file_is_skipped() {
    let scratch = dx_test_scratch::scratch("dx-slots-skip-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(slot_path(&dir, 0)).expect("blocker");
    let slot = acquire(&dir, 2, "a", &mut |_| panic!("must not wait")).expect("slot");
    assert_eq!(slot.index, 1);
}

#[cfg(unix)]
#[test]
fn read_only_slot_file_still_counts() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = dx_test_scratch::scratch("dx-slots-readonly-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(&dir).expect("dir");
    let path = slot_path(&dir, 0);
    fs::write(&path, b"").expect("slot file");
    fs::set_permissions(&path, Permissions::from_mode(0o444)).expect("chmod");
    let slot = acquire(&dir, 1, "a", &mut |_| panic!("must not wait")).expect("slot");
    assert_eq!(slot.index, 0);
    assert!(try_take(&dir, 1, "b").expect("try").is_none());
    drop(slot);
    fs::set_permissions(&path, Permissions::from_mode(0o644)).expect("chmod");
}

#[cfg(unix)]
#[test]
fn a_read_only_reserve_slot_still_reserves() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = dx_test_scratch::scratch("dx-slots-readonly-reserve-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(&dir).expect("dir");
    let path = slot_path(&dir, 1);
    fs::write(&path, b"").expect("slot file");
    fs::set_permissions(&path, Permissions::from_mode(0o444)).expect("chmod");
    let gate = Gate::new(dir.clone(), 1, "r".to_owned(), false).reserving(2);
    let (slot, err, _) = take_gate(&gate);
    assert_eq!((slot.index, err.as_str()), (0, ""));
    assert!(try_take(&dir, 2, "c").expect("try").is_none());
    drop(slot);
    fs::set_permissions(&path, Permissions::from_mode(0o644)).expect("chmod");
}

#[test]
fn a_skipped_slot_warns_once() {
    for json in [true, false] {
        let scratch = dx_test_scratch::scratch("dx-slots-warn-").unwrap();
        let dir = scratch.path().join("slots");
        fs::create_dir_all(slot_path(&dir, 0)).expect("blocker");
        let gate = Gate::new(dir, 2, "a".to_owned(), json);
        let mut err = Vec::new();
        let mut events = Vec::new();
        for _ in 0i32..2i32 {
            let slot = gate.clone().take(Command::Test, &mut err, &mut events);
            assert!(matches!(slot, Ok(Some(ref slot)) if slot.index == 1));
        }
        let text = String::from_utf8(err).expect("utf8");
        let lines: Vec<&str> = text
            .lines()
            .filter(|line| !line.starts_with("dx: waiting for a build slot"))
            .collect();
        assert_eq!(lines.len(), 1, "{text}");
        assert!(lines[0].starts_with("dx: skipped build slot "), "{text}");
        assert!(lines[0].contains("slot-0.lock"), "{text}");
        let emitted = String::from_utf8(events).expect("utf8");
        let notices = emitted
            .lines()
            .filter(|line| !line.contains(WAITING_FOR_BUILD_SLOT_CODE))
            .collect::<Vec<&str>>()
            .join("\n");
        if json {
            assert_eq!(notices.lines().count(), 1, "{notices}");
            assert!(notices.contains("\"event\":\"notice\""));
            assert!(notices.contains("build_slot_skipped"));
            assert!(notices.contains("\"severity\":\"warning\""));
        } else {
            assert!(notices.is_empty(), "{notices}");
        }
    }
}

#[test]
fn no_openable_slot_file_is_an_error() {
    let scratch = dx_test_scratch::scratch("dx-slots-none-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(slot_path(&dir, 0)).expect("blocker");
    assert!(try_take(&dir, 1, "a").err().is_some());
}

#[test]
fn a_bad_slot_and_busy_slots_still_wait() {
    let scratch = dx_test_scratch::scratch("dx-slots-partial-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(slot_path(&dir, 0)).expect("blocker");
    let _held = acquire(&dir, 2, "a", &mut |_| {}).expect("held");
    assert!(try_take(&dir, 2, "b").expect("try").is_none());
}

#[test]
fn a_crashed_holder_frees_its_slot() {
    let scratch = dx_test_scratch::scratch("dx-slots-crash-").unwrap();
    let dir = scratch.path().join("slots");
    let mut child = spawn_holder(&dir);
    assert!(try_take(&dir, 1, "me").expect("try").is_none());
    child.kill().expect("kill");
    let _unused = child.wait().expect("wait");
    let slot = acquire(&dir, 1, "me", &mut |_| {}).expect("slot after crash");
    assert_eq!(slot.index, 0);
}

#[test]
fn a_nested_call_takes_no_slot() {
    let scratch = dx_test_scratch::scratch("dx-slots-nested-").unwrap();
    let cache = scratch.path().to_string_lossy().into_owned();
    let nested = |name: &str| match name {
        "XDG_CACHE_HOME" => Some(cache.clone()),
        SLOT_ENV_VAR => Some("1".to_owned()),
        _ => None,
    };
    let mut err = Vec::new();
    let mut events = Vec::new();
    let slot = hold(
        Command::Build,
        Path::new("/ws"),
        &nested,
        &mut err,
        false,
        &mut events,
    );
    assert!(matches!(slot, Ok(None)));
    assert!(!scratch.path().join("dx").exists());
}

#[test]
fn a_dx_call_inside_a_bazel_test_takes_no_slot_when_all_are_full() {
    let scratch = dx_test_scratch::scratch("dx-slots-bazel-test-").unwrap();
    let cache = scratch.path().to_string_lossy().into_owned();
    let dir = scratch.path().join("dx").join("slots");
    let count = slot_count(HOST.memory, 0, BYTES_PER_SLOT);
    let _held: Vec<Slot> = (0..count)
        .map(|index| acquire(&dir, count, &format!("tree-{index}"), &mut |_| {}).expect("fill"))
        .collect();
    let inside_test = |name: &str| match name {
        "XDG_CACHE_HOME" => Some(cache.clone()),
        BAZEL_TEST_ENV_VAR => Some("1".to_owned()),
        _ => None,
    };
    let mut err = Vec::new();
    let mut events = Vec::new();
    let slot = hold(
        Command::Test,
        Path::new("/ws"),
        &inside_test,
        &mut err,
        true,
        &mut events,
    );
    assert!(matches!(slot, Ok(None)));
    assert!(err.is_empty() && events.is_empty());
}

fn busy(count: usize) -> String {
    let more = (1..count)
        .last()
        .map_or(String::new(), |n| format!(" and {n} more"));
    format!("tree-0{more}")
}

#[test]
fn waiting_prints_one_line_and_one_json_notice() {
    let scratch = dx_test_scratch::scratch("dx-slots-notice-").unwrap();
    let cache = scratch.path().to_string_lossy().into_owned();
    let dir = scratch.path().join("dx").join("slots");
    let count = slot_count(HOST.memory, 0, BYTES_PER_SLOT);
    let held: Vec<Slot> = (0..count)
        .map(|index| acquire(&dir, count, &format!("tree-{index}"), &mut |_| {}).expect("fill"))
        .collect();
    let get = move |name: &str| (name == "XDG_CACHE_HOME").then(|| cache.clone());
    let (mut err, rx) = Announce::new();
    let releaser = thread::spawn(move || released_after_wait(&rx, held));
    let mut events = Vec::new();
    let slot = hold(
        Command::Test,
        Path::new("/ws"),
        &get,
        &mut err,
        true,
        &mut events,
    );
    assert!(
        releaser.join().expect("join"),
        "waiter never announced a wait"
    );
    assert!(matches!(slot, Ok(Some(_))));
    let text = err.text();
    assert_eq!(text.lines().count(), 1);
    assert!(text.contains(&wait_message(&busy(count))), "{text}");
    let json = String::from_utf8(events).expect("utf8");
    assert_eq!(json.lines().count(), 1);
    assert!(json.contains("\"event\":\"notice\""));
    assert!(json.contains("waiting_for_build_slot"));
}

#[test]
fn unopenable_slots_print_one_disabled_line_and_one_json_notice() {
    let scratch = dx_test_scratch::scratch("dx-slots-disabled-").unwrap();
    let cache = scratch.path().to_string_lossy().into_owned();
    fs::create_dir_all(scratch.path().join("dx")).expect("dx dir");
    fs::write(scratch.path().join("dx").join("slots"), b"").expect("blocker");
    let get = move |name: &str| (name == "XDG_CACHE_HOME").then(|| cache.clone());
    for json in [true, false] {
        let mut err = Vec::new();
        let mut events = Vec::new();
        let slot = hold(
            Command::Test,
            Path::new("/ws"),
            &get,
            &mut err,
            json,
            &mut events,
        );
        assert!(matches!(slot, Ok(None)));
        let text = String::from_utf8(err).expect("utf8");
        assert_eq!(text.lines().count(), 1);
        assert!(text.starts_with("dx: build slots disabled: "), "{text}");
        let lines = String::from_utf8(events).expect("utf8");
        if json {
            assert_eq!(lines.lines().count(), 1);
            assert!(lines.contains("\"event\":\"notice\""));
            assert!(lines.contains("build_slots_disabled"));
            assert!(lines.contains("\"severity\":\"warning\""));
        } else {
            assert_eq!(lines, "");
        }
    }
}

#[test]
fn update_holds_no_process_slot() {
    let scratch = dx_test_scratch::scratch("dx-slots-update-").unwrap();
    let cache = scratch.path().to_string_lossy().into_owned();
    let dir = scratch.path().join("dx").join("slots");
    let count = slot_count(HOST.memory, 0, BYTES_PER_SLOT);
    let held: Vec<Slot> = (0..count)
        .map(|index| acquire(&dir, count, &format!("tree-{index}"), &mut |_| {}).expect("fill"))
        .collect();
    let get = move |name: &str| (name == "XDG_CACHE_HOME").then(|| cache.clone());
    let mut err = Vec::new();
    let mut events = Vec::new();
    let slot = hold(
        Command::Update,
        Path::new("/ws"),
        &get,
        &mut err,
        true,
        &mut events,
    );
    assert!(matches!(slot, Ok(None)));
    assert!(err.is_empty(), "{}", String::from_utf8_lossy(&err));
    assert!(events.is_empty(), "{}", String::from_utf8_lossy(&events));
    drop(held);
}

#[test]
fn a_waiter_polls_while_it_waits() {
    let scratch = dx_test_scratch::scratch("dx-slots-poll-").unwrap();
    let dir = scratch.path().join("slots");
    let first = acquire(&dir, 1, "tree-a", &mut |_| {}).expect("first");
    let polls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&polls);
    let (polled, poll_seen) = mpsc::channel();
    let waiter_dir = dir;
    let waiter = thread::spawn(move || {
        acquire_with(
            &waiter_dir,
            1,
            "tree-b",
            &mut |_, _| {},
            &mut || {
                let _unused = seen.fetch_add(1, Ordering::SeqCst);
                polled.send(()).unwrap_or_default();
            },
            &mut |_, _| {},
        )
        .expect("second")
    });
    for _ in 0i32..2i32 {
        poll_seen
            .recv_timeout(Duration::from_secs(30))
            .expect("waiter never polled");
    }
    drop(first);
    let slot = waiter.join().expect("join");
    let after = polls.load(Ordering::SeqCst);
    assert!(after >= 2);
    drop(slot);
}

fn recording(gate: Gate, stopped: usize) -> (Gate, Reaps) {
    let calls: Reaps = Arc::default();
    let seen = Arc::clone(&calls);
    let gate = gate.reaping(move |keep, target| {
        seen.lock().expect("reaps").push((keep.to_vec(), target));
        stopped
    });
    (gate, calls)
}

fn wait_behind_holder(dir: &Path, gate: Gate) -> (String, String) {
    let holder = take_gate(&Gate::new(
        dir.to_path_buf(),
        1,
        "/w/holder".to_owned(),
        false,
    ))
    .0;
    let (waiter, rx) = spawn_take(gate);
    announced(&rx);
    drop(holder);
    let (_slot, err, events) = waiter.join().expect("join");
    (err, events)
}

fn wait_notice(events: &str) -> serde_json::Value {
    let notices: Vec<serde_json::Value> = events
        .lines()
        .map(|line| serde_json::from_str(line).expect("json"))
        .collect();
    assert_eq!(notices.len(), 1, "{events}");
    assert_eq!(notices[0]["code"], "waiting_for_build_slot");
    notices[0].clone()
}

fn busy_gate(dir: &Path, wait: Duration) -> (Gate, Slot) {
    let holder = take_gate(&Gate::new(
        dir.to_path_buf(),
        1,
        "/w/holder".to_owned(),
        false,
    ))
    .0;
    let start = Instant::now();
    let ticks = AtomicU64::new(0);
    let gate = Gate::new(dir.to_path_buf(), 1, "/w/me".to_owned(), true)
        .with_clock(move || start + Duration::from_secs(ticks.fetch_add(1, Ordering::SeqCst)))
        .waiting_at_most(Some(wait));
    (gate, holder)
}

#[test]
fn a_zero_wait_fails_at_once_naming_the_holder() {
    let scratch = dx_test_scratch::scratch("dx-slots-busy-").unwrap();
    let dir = scratch.path().join("slots");
    let (gate, _holder) = busy_gate(&dir, Duration::ZERO);
    let (mut err, mut events) = (Vec::new(), Vec::new());
    let stop = gate
        .take(Command::Test, &mut err, &mut events)
        .expect_err("busy");
    assert_eq!(stop, Stop::Busy("/w/holder".to_owned()));
    assert!(err.is_empty() && events.is_empty());
}

#[test]
fn a_wait_gives_up_once_the_clock_passes_the_limit() {
    let scratch = dx_test_scratch::scratch("dx-slots-deadline-").unwrap();
    let dir = scratch.path().join("slots");
    let (gate, _holder) = busy_gate(&dir, Duration::from_secs(3));
    let (mut err, mut events) = (Vec::new(), Vec::new());
    let stop = gate
        .take(Command::Test, &mut err, &mut events)
        .expect_err("busy");
    assert_eq!(stop, Stop::Busy("/w/holder".to_owned()));
    assert!(
        String::from_utf8(err)
            .expect("utf8")
            .contains("waiting for a build slot")
    );
}

#[test]
fn a_free_slot_is_taken_even_with_a_zero_wait() {
    let scratch = dx_test_scratch::scratch("dx-slots-free-").unwrap();
    let dir = scratch.path().join("slots");
    let gate = Gate::new(dir, 1, "/w/me".to_owned(), false).waiting_at_most(Some(Duration::ZERO));
    assert_eq!(take_gate(&gate).0.index, 0);
}

#[test]
fn a_wait_reaps_once_keeping_holders_waiters_and_itself() {
    let scratch = dx_test_scratch::scratch("dx-slots-reap-").unwrap();
    let dir = scratch.path().join("slots");
    let holder = take_gate(&Gate::new(dir.clone(), 1, "/w/holder".to_owned(), false)).0;
    let queued = enqueue(&dir, "/w/waiter").expect("queued");
    let (gate, calls) = recording(Gate::new(dir, 1, "/w/me".to_owned(), true), 2);
    let (waiter, rx) = spawn_take(gate);
    announced(&rx);
    drop(queued);
    drop(holder);
    let (_slot, err, events) = waiter.join().expect("join");
    let calls = calls.lock().expect("reaps").clone();
    assert_eq!(calls.len(), 1);
    let (ref keep, ref target) = calls[0];
    for workspace in ["/w/me", "/w/holder", "/w/waiter"] {
        assert!(keep.contains(&PathBuf::from(workspace)), "{keep:?}");
    }
    assert_eq!(*target, BYTES_PER_SLOT);
    assert_eq!(
        err.trim(),
        format!(
            "dx: {}; stopped 2 idle Bazel servers",
            wait_message("/w/holder, 1 ahead in line")
        )
    );
    let notice = wait_notice(&events);
    assert_eq!(notice["reaped_servers"], 2i32);
    assert!(
        notice["message"]
            .as_str()
            .is_some_and(|text| text.ends_with("; stopped 2 idle Bazel servers"))
    );
}

#[test]
fn a_wait_that_stops_nothing_keeps_the_plain_line_and_reports_zero() {
    let scratch = dx_test_scratch::scratch("dx-slots-reap-none-").unwrap();
    let dir = scratch.path().join("slots");
    let (gate, calls) = recording(Gate::new(dir.clone(), 1, "/w/me".to_owned(), true), 0);
    let (err, events) = wait_behind_holder(&dir, gate);
    assert_eq!(calls.lock().expect("reaps").len(), 1);
    assert_eq!(err.trim(), format!("dx: {}", wait_message("/w/holder")));
    assert_eq!(wait_notice(&events)["reaped_servers"], 0i32);
}

#[test]
fn a_gate_without_a_reaper_reports_no_reaped_servers() {
    let scratch = dx_test_scratch::scratch("dx-slots-no-reaper-").unwrap();
    let dir = scratch.path().join("slots");
    let gate = Gate::new(dir.clone(), 1, "/w/me".to_owned(), true);
    let (err, events) = wait_behind_holder(&dir, gate);
    assert_eq!(err.trim(), format!("dx: {}", wait_message("/w/holder")));
    assert!(wait_notice(&events).get("reaped_servers").is_none());
}

#[test]
fn another_reaping_waiter_skips_the_reap() {
    let scratch = dx_test_scratch::scratch("dx-slots-reap-busy-").unwrap();
    let dir = scratch.path().join("slots");
    fs::create_dir_all(&dir).expect("dir");
    let busy = lease::try_lock_file(&dir.join("reap.lock"), true)
        .expect("lock")
        .expect("free");
    let (gate, calls) = recording(Gate::new(dir.clone(), 1, "/w/me".to_owned(), true), 3);
    let (err, events) = wait_behind_holder(&dir, gate);
    drop(busy);
    assert_eq!(calls.lock().expect("reaps").len(), 0);
    assert_eq!(err.trim(), format!("dx: {}", wait_message("/w/holder")));
    assert_eq!(wait_notice(&events)["reaped_servers"], 0i32);
}

#[test]
fn a_free_slot_never_reaps() {
    let scratch = dx_test_scratch::scratch("dx-slots-reap-free-").unwrap();
    let (gate, calls) = recording(
        Gate::new(scratch.path().join("slots"), 1, "/w/me".to_owned(), true),
        1,
    );
    let (_slot, err, events) = take_gate(&gate);
    assert_eq!(calls.lock().expect("reaps").len(), 0);
    assert!(err.is_empty() && events.is_empty());
}

#[test]
fn reaped_suffix_counts_servers() {
    assert_eq!(reaped_suffix(0), "");
    assert_eq!(reaped_suffix(1), "; stopped 1 idle Bazel server");
    assert_eq!(reaped_suffix(3), "; stopped 3 idle Bazel servers");
}

#[test]
fn a_free_slot_never_polls() {
    let scratch = dx_test_scratch::scratch("dx-slots-nopoll-").unwrap();
    let dir = scratch.path().join("slots");
    let mut polls = 0i32;
    let slot = acquire_with(
        &dir,
        1,
        "tree",
        &mut |_, _| {},
        &mut || polls += 1i32,
        &mut |_, _| {},
    )
    .expect("slot");
    assert_eq!(slot.index, 0);
    assert_eq!(polls, 0i32);
}

#[test]
fn ping_interval_is_a_third_of_the_idle_limit_within_bounds() {
    assert_eq!(ping_interval(Some(90)), Some(Duration::from_secs(30)));
    assert_eq!(ping_interval(Some(300)), Some(Duration::from_secs(60)));
    assert_eq!(ping_interval(Some(900)), Some(Duration::from_secs(60)));
    assert_eq!(ping_interval(None), Some(Duration::from_secs(60)));
    assert_eq!(ping_interval(Some(2)), Some(Duration::from_secs(1)));
    assert_eq!(ping_interval(Some(0)), None);
}

#[test]
fn idle_limit_is_read_from_the_server_cmdline() {
    let cmdline = "bazel(ws)\0-jar\0/i/A-server.jar\0--max_idle_secs=90\0--output_base=/o\0";
    assert_eq!(idle_limit(cmdline), Some(90));
    assert_eq!(idle_limit("bazel(ws)\0--output_base=/o\0"), None);
    assert_eq!(idle_limit("--max_idle_secs=x\0"), None);
}

#[test]
fn startup_options_come_from_the_dx_command_line() {
    let words = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
    assert_eq!(
        own_startup_options(&words(&["test", "//..."])),
        Some(Vec::new())
    );
    assert_eq!(
        own_startup_options(&words(&[
            "test",
            "--bazel-startup-option=--output_base=/o",
            "//..."
        ])),
        Some(vec!["--output_base=/o".to_owned()])
    );
    assert_eq!(own_startup_options(&words(&["slots::"])), None);
}

fn server(pid: u32, workspace: &str, root: &str, base: &str) -> Server {
    Server::new(
        pid,
        0,
        Some(PathBuf::from(workspace)),
        Some(PathBuf::from(base)),
        Some(PathBuf::from(root)),
    )
}

#[test]
fn own_server_is_the_one_this_workspace_reaches() {
    let roots = vec![PathBuf::from("/c/_bazel_u")];
    let base = format!("/c/_bazel_u/{BASE}");
    let servers = vec![
        server(
            1,
            "/other",
            "/c/_bazel_u",
            "/c/_bazel_u/ffffffffffffffffffffffffffffffff",
        ),
        server(2, "/ws", "/c/_bazel_u", &base),
    ];
    let pid = |root: Option<&str>, found_base: Option<&str>| {
        own_server(
            &servers,
            Path::new("/ws"),
            root.map(Path::new),
            found_base.map(Path::new),
            &roots,
        )
        .map(|found| found.pid)
    };
    assert_eq!(pid(None, None), Some(2));
    assert_eq!(pid(None, Some(&base)), Some(2));
    assert_eq!(pid(None, Some("/elsewhere")), None);
    assert_eq!(pid(Some("/elsewhere"), None), None);
    assert_eq!(
        own_server(&servers, Path::new("/nope"), None, None, &roots).map(|found| found.pid),
        None
    );
}

#[test]
fn own_server_skips_servers_a_plain_call_would_not_reach() {
    let roots = vec![PathBuf::from("/c/_bazel_u")];
    let custom = vec![server(3, "/ws", "/c/_bazel_u", "/c/_bazel_u/custom")];
    assert!(own_server(&custom, Path::new("/ws"), None, None, &roots).is_none());
    let other_root = vec![server(4, "/ws", "/r", &format!("/r/{BASE}"))];
    assert!(own_server(&other_root, Path::new("/ws"), None, None, &roots).is_none());
    assert_eq!(
        own_server(
            &other_root,
            Path::new("/ws"),
            Some(Path::new("/r")),
            None,
            &roots
        )
        .map(|found| found.pid),
        Some(4)
    );
    let two = vec![
        server(5, "/ws", "/c/_bazel_u", &format!("/c/_bazel_u/{BASE}")),
        server(
            6,
            "/ws",
            "/c/_bazel_u",
            "/c/_bazel_u/fedcba9876543210fedcba9876543210",
        ),
    ];
    assert!(own_server(&two, Path::new("/ws"), None, None, &roots).is_none());
}

#[test]
fn own_server_follows_an_rc_root_and_base() {
    let roots = vec![PathBuf::from("/c/_bazel_u")];
    let servers = vec![server(7, "/ws", "/r", "/r/custom")];
    let pid = |root: Option<&str>, base: Option<&str>| {
        own_server(
            &servers,
            Path::new("/ws"),
            root.map(Path::new),
            base.map(Path::new),
            &roots,
        )
        .map(|found| found.pid)
    };
    assert_eq!(pid(Some("/r"), Some("/r/custom")), Some(7));
    assert_eq!(pid(None, Some("/r/custom")), None);
    assert_eq!(pid(Some("/r"), None), None);
}

#[test]
fn reap_roots_add_the_rc_root_to_the_defaults() {
    let defaults = vec![PathBuf::from("/c/_bazel_u")];
    let none = StartupPaths::default();
    assert_eq!(reap_roots(&defaults, &none), defaults);
    let paths = StartupPaths::new(None, Some(PathBuf::from("/r")));
    assert_eq!(
        reap_roots(&defaults, &paths),
        vec![PathBuf::from("/c/_bazel_u"), PathBuf::from("/r")]
    );
}

fn keeper(server: Option<(u32, Option<u64>)>) -> (KeepWarm<FakeWarm>, Rc<RefCell<FakeLog>>) {
    let log = Rc::new(RefCell::new(FakeLog::default()));
    let warm = FakeWarm {
        server,
        log: Rc::clone(&log),
    };
    (KeepWarm::new(warm), log)
}

#[test]
fn no_running_server_means_no_ping() {
    let (mut keep, log) = keeper(None);
    let start = Instant::now();
    for step in 0..10 {
        keep.tick(start + Duration::from_secs(step * 100));
    }
    drop(keep);
    let log = log.borrow();
    assert_eq!(log.lookups, 1);
    assert_eq!(log.pings, 0);
    assert_eq!(log.stopped, 0);
}

#[test]
fn a_server_that_never_idles_out_is_never_pinged() {
    let (mut keep, log) = keeper(Some((7, Some(0))));
    let start = Instant::now();
    for step in 0..10 {
        keep.tick(start + Duration::from_secs(step * 100));
    }
    drop(keep);
    let log = log.borrow();
    assert_eq!(log.lookups, 1);
    assert_eq!(log.pings, 0);
    assert_eq!(log.stopped, 0);
}

#[test]
fn the_first_tick_pings_and_later_pings_wait_for_the_interval() {
    let (mut keep, log) = keeper(Some((7, Some(90))));
    let start = Instant::now();
    keep.tick(start);
    assert_eq!(log.borrow().pings, 1);
    log.borrow_mut().running = false;
    keep.tick(start + Duration::from_secs(29));
    assert_eq!(log.borrow().pings, 1);
    keep.tick(start + Duration::from_secs(30));
    assert_eq!(log.borrow().pings, 2);
    assert_eq!(log.borrow().lookups, 1);
}

#[test]
fn a_running_ping_is_never_doubled() {
    let (mut keep, log) = keeper(Some((7, Some(3))));
    let start = Instant::now();
    keep.tick(start);
    keep.tick(start + Duration::from_secs(5));
    keep.tick(start + Duration::from_secs(10));
    assert_eq!(log.borrow().pings, 1);
    log.borrow_mut().running = false;
    keep.tick(start + Duration::from_secs(11));
    assert_eq!(log.borrow().pings, 2);
}

#[test]
fn a_dead_server_stops_the_pings() {
    let (mut keep, log) = keeper(Some((7, Some(3))));
    let start = Instant::now();
    keep.tick(start);
    {
        let mut log = log.borrow_mut();
        log.running = false;
        log.dead = true;
    }
    keep.tick(start + Duration::from_secs(1));
    log.borrow_mut().dead = false;
    keep.tick(start + Duration::from_secs(100));
    assert_eq!(log.borrow().pings, 1);
}

#[test]
fn dropping_stops_a_running_ping() {
    let (mut keep, log) = keeper(Some((7, None)));
    keep.tick(Instant::now());
    assert!(log.borrow().running);
    drop(keep);
    assert_eq!(log.borrow().stopped, 1);
    assert!(!log.borrow().running);
    let (mut idle, idle_log) = keeper(Some((8, Some(900))));
    idle.tick(Instant::now());
    idle_log.borrow_mut().running = false;
    idle.tick(Instant::now());
    drop(idle);
    assert_eq!(idle_log.borrow().stopped, 0);
}

#[test]
fn a_waiting_take_keeps_its_server_warm_until_it_gets_a_slot() {
    let scratch = dx_test_scratch::scratch("dx-slots-keepwarm-").unwrap();
    let dir = scratch.path().to_path_buf();
    let (holder, _, _) = take_gate(&Gate::new(dir.clone(), 1, "/w/holder".to_owned(), false));
    let log = Rc::new(RefCell::new(FakeLog::default()));
    let warm = ReleasingWarm {
        inner: FakeWarm {
            server: Some((7, Some(90))),
            log: Rc::clone(&log),
        },
        holder: RefCell::new(Some(holder)),
    };
    let waiter = Gate::new(dir, 1, "/w/waiter".to_owned(), false);
    let mut err = Vec::new();
    let mut events = Vec::new();
    let got = waiter.take_warming(Command::Test, &mut err, &mut events, Some(warm));
    assert!(matches!(got, Ok(Some(_))));
    let log = log.borrow();
    assert_eq!((log.lookups, log.pings, log.stopped), (1, 1, 1));
    let err = String::from_utf8(err).expect("utf8");
    assert!(err.contains(&wait_message("/w/holder")), "{err}");
}

#[test]
fn a_free_slot_never_looks_for_a_server() {
    let scratch = dx_test_scratch::scratch("dx-slots-nowarm-").unwrap();
    let gate = Gate::new(scratch.path().to_path_buf(), 1, "/w/a".to_owned(), false);
    let log = Rc::new(RefCell::new(FakeLog::default()));
    let warm = FakeWarm {
        server: Some((7, Some(90))),
        log: Rc::clone(&log),
    };
    let got = gate.take_warming(Command::Test, &mut Vec::new(), &mut Vec::new(), Some(warm));
    assert!(matches!(got, Ok(Some(_))));
    let log = log.borrow();
    assert_eq!((log.lookups, log.pings), (0, 0));
}

#[test]
fn from_args_builds_warmth_from_argv_and_rc_roots() {
    let scratch = dx_test_scratch::scratch("dx-slots-warmth-").unwrap();
    let root = scratch.path().to_path_buf();
    let workspace = root.join("ws");
    fs::create_dir_all(&workspace).expect("workspace");
    let rc_root = root.join("r");
    fs::write(
        workspace.join(".bazelrc"),
        format!("startup --output_user_root={}\n", rc_root.display()),
    )
    .expect("rc");
    let cache = root.join("cache").to_string_lossy().into_owned();
    let get = move |name: &str| (name == "XDG_CACHE_HOME").then(|| cache.clone());
    let base = root.join("ob");
    let option = format!("--output_base={}", base.display());
    let args: Vec<OsString> = vec![
        "test".into(),
        format!("--bazel-startup-option={option}").into(),
        "//...".into(),
    ];
    let gate = Gate::from_args(&workspace, &get, false, count(1), HOST, &args).expect("gate");
    let warm = gate.warm.expect("warmth from argv");
    assert_eq!(warm.startup_options, vec![option]);
    assert_eq!(warm.output_user_root, Some(rc_root));
    assert_eq!(warm.output_base, Some(base));
    assert_eq!(warm.workspace, workspace);

    let foreign_args: Vec<OsString> = vec!["slots::".into()];
    let foreign_gate =
        Gate::from_args(&workspace, &get, false, count(1), HOST, &foreign_args).expect("gate");
    assert!(
        foreign_gate.warm.is_none(),
        "an argv that is not a dx command warms nothing"
    );
}

#[test]
fn ping_argv_carries_startup_options_before_the_info_verb() {
    let warmth = Warmth {
        workspace: PathBuf::from("/ws"),
        startup_options: vec!["--output_base=/ob".to_owned()],
        output_user_root: None,
        output_base: None,
        default_roots: Vec::new(),
    };
    let argv = warmth.ping_argv();
    let base = argv.iter().position(|arg| arg == "--output_base=/ob");
    let info = argv.iter().position(|arg| arg == "info");
    assert!(base.is_some() && base < info, "{argv:?}");
    let noblock = argv.iter().position(|arg| arg == "--noblock_for_lock");
    assert!(noblock.is_some() && noblock < info, "{argv:?}");
    assert!(argv.iter().any(|arg| arg == "server_pid"), "{argv:?}");
}

#[cfg(unix)]
#[test]
fn a_real_ping_child_is_reaped_on_stop() {
    let scratch = dx_test_scratch::scratch("dx-plan-ping-").unwrap();
    let warmth = Warmth {
        workspace: scratch.path().to_path_buf(),
        startup_options: Vec::new(),
        output_user_root: None,
        output_base: None,
        default_roots: Vec::new(),
    };
    let mut child = Process::new("cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("spawn");
    assert!(!warmth.finished(&mut child));
    let pid = i32::try_from(child.id()).expect("pid");
    warmth.stop(child);
    assert_ne!(process::probe(pid), Presence::Reachable);
}

#[test]
fn without_psi_memory_pressure_is_under_three_gib_available() {
    let available = |bytes: u64| format!("MemAvailable: {} kB\n", bytes / 1024);
    let three_gib: u64 = 3 << 30;
    assert_eq!(
        pressure::judge(None, Some(&available(three_gib - 1024)), LOW_AVAILABLE),
        Some(true)
    );
    assert_eq!(
        pressure::judge(None, Some(&available(three_gib)), LOW_AVAILABLE),
        Some(false)
    );
}
