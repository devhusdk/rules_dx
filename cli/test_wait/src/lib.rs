use std::fs::File;
use std::path::Path;
use std::process::{Child, ExitStatus};
use std::sync::LazyLock;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

const RECHECK_EVERY: Duration = Duration::from_millis(50);

const REPORT_MARGIN: Duration = Duration::from_secs(5);

const LIMIT_OUTSIDE_BAZEL: Duration = Duration::from_secs(300);

static FIRST_WAIT: LazyLock<Instant> = LazyLock::new(Instant::now);

#[derive(Debug, Clone, Copy)]
pub enum Exit {
    Exited(ExitStatus),
    Killed(ExitStatus),
}

// Why: a wait with its own shorter limit turns a slow machine into a red test. Waiting until just before Bazel ends the test still names what hung.
#[inline]
#[must_use]
pub fn time_left() -> Duration {
    let elapsed = FIRST_WAIT.elapsed();
    wait_limit(std::env::var("TEST_TIMEOUT").ok().as_deref()).saturating_sub(elapsed)
}

fn wait_limit(test_timeout: Option<&str>) -> Duration {
    test_timeout
        .and_then(|secs| secs.trim().parse().ok())
        .map_or(LIMIT_OUTSIDE_BAZEL, |secs| {
            Duration::from_secs(secs).saturating_sub(REPORT_MARGIN)
        })
}

#[inline]
pub fn within<T>(
    what: &str,
    limit: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String>
where
    T: Send + 'static,
{
    use std::thread;
    let (sender, receiver) = mpsc::sync_channel(1);
    let _unused = thread::spawn(move || drop(sender.send(work())));
    receiver.recv_timeout(limit).map_err(|error| match error {
        RecvTimeoutError::Timeout => format!("{what} did not happen within {limit:?}"),
        RecvTimeoutError::Disconnected => format!("{what}: the waiting thread panicked"),
    })
}

#[inline]
pub fn path_appears(path: &Path, limit: Duration) -> Result<(), String> {
    let what = format!("{} appearing", path.display());
    watch_until(path, &what, limit, || path.exists())
}

#[inline]
pub fn watch_until(
    path: &Path,
    what: &str,
    limit: Duration,
    mut done: impl FnMut() -> bool,
) -> Result<(), String> {
    let deadline = Instant::now() + limit;
    let (sender, events) = mpsc::channel();
    let _watcher = watcher(path, sender);
    while !done() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(format!("{what} did not happen within {limit:?}"));
        }
        let pause = left.min(RECHECK_EVERY);
        if matches!(
            events.recv_timeout(pause),
            Err(RecvTimeoutError::Disconnected)
        ) {
            std::thread::sleep(pause);
        }
    }
    Ok(())
}

// Why: events only make a wait end sooner. A busy host can be out of watches, or remove a directory while it is added, and neither may fail the wait.
fn watcher(
    path: &Path,
    events: mpsc::Sender<notify::Result<notify::Event>>,
) -> Option<notify::RecommendedWatcher> {
    use notify::{RecursiveMode, Watcher as _};
    let parent = path.parent()?;
    let nearest = parent.ancestors().find(|dir| dir.is_dir())?;
    let mode = if nearest == parent {
        RecursiveMode::NonRecursive
    } else {
        RecursiveMode::Recursive
    };
    let mut watcher = notify::recommended_watcher(events).ok()?;
    watcher.watch(nearest, mode).ok()?;
    Some(watcher)
}

#[derive(Debug)]
pub enum Stopped {
    Exited(ExitStatus),
    Limit(String),
}

#[inline]
pub fn until_or_exited<C>(
    ctx: &mut C,
    child: impl Fn(&mut C) -> &mut Child,
    path: &Path,
    what: &str,
    limit: Duration,
    done: impl Fn(&C) -> bool,
) -> Result<(), Stopped> {
    let mut exited = None;
    let waited = watch_until(path, what, limit, || {
        if done(ctx) {
            return true;
        }
        exited = child(ctx).try_wait().ok().flatten();
        exited.is_some()
    });
    if let Some(status) = exited.filter(|_| !done(ctx)) {
        return Err(Stopped::Exited(status));
    }
    waited.map_err(Stopped::Limit)
}

#[inline]
pub fn locked(path: &Path, limit: Duration) -> Result<File, String> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| format!("open {}: {error}", path.display()))?;
    let what = format!("the lock on {} coming free", path.display());
    within(&what, limit, move || file.lock().map(|()| file))?
        .map_err(|error| format!("lock {}: {error}", path.display()))
}

#[inline]
pub fn lock_free(path: &Path, limit: Duration) -> Result<(), String> {
    locked(path, limit)?
        .unlock()
        .map_err(|error| format!("unlock {}: {error}", path.display()))
}

#[inline]
pub fn pid_gone(pid: u32, limit: Duration) -> Result<(), String> {
    use dx_os_sys::exit;
    match exit::wait_gone(pid, limit) {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("process {pid} still runs after {limit:?}")),
        Err(error) => Err(format!("wait for process {pid}: {error}")),
    }
}

#[inline]
pub fn child_exits(child: &mut Child, limit: Duration) -> Result<ExitStatus, String> {
    pid_gone(child.id(), limit)?;
    child
        .wait()
        .map_err(|error| format!("reap process {}: {error}", child.id()))
}

#[inline]
pub fn exit_within(mut child: Child, limit: Duration) -> std::io::Result<Exit> {
    use dx_os_sys::exit;
    if exit::wait_gone(child.id(), limit)? {
        return child.wait().map(Exit::Exited);
    }
    child.kill()?;
    child.wait().map(Exit::Killed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOLD: &str = "DX_TEST_WAIT_HOLD";

    fn scratch(prefix: &str) -> dx_test_scratch::TempDir {
        dx_test_scratch::tempdir(prefix)
    }

    #[test]
    fn holds_until_stdin_closes() {
        if std::env::var_os(HOLD).is_some() {
            drop(std::io::Read::read_to_end(
                &mut std::io::stdin(),
                &mut Vec::new(),
            ));
        }
    }

    fn holder() -> Child {
        std::process::Command::new(std::env::current_exe().expect("exe"))
            .args(["--exact", "tests::holds_until_stdin_closes"])
            .env(HOLD, "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .expect("spawn")
    }

    #[test]
    fn a_wait_ends_shortly_before_bazel_ends_the_test() {
        for secs in [60u64, 300, 900, 3600] {
            let timeout = Duration::from_secs(secs);
            let limit = wait_limit(Some(&secs.to_string()));
            assert!(limit < timeout, "{limit:?} of {timeout:?}");
            assert!(limit > timeout / 2, "{limit:?} of {timeout:?}");
        }
        for unusable in [None, Some(""), Some("soon")] {
            assert!(!wait_limit(unusable).is_zero(), "{unusable:?}");
        }
    }

    #[test]
    fn within_returns_the_work_or_names_what_never_finished() {
        assert_eq!(within("one", time_left(), || 1u32), Ok(1));
        let (_keep, never) = mpsc::channel::<()>();
        let error =
            within("the never", Duration::ZERO, move || never.recv()).expect_err("never finishes");
        assert!(error.contains("the never did not happen"), "{error}");
    }

    #[test]
    fn path_appears_sees_a_file_created_below_a_missing_directory() {
        let dir = scratch("dx-wait-path-");
        let path = dir.path().join("later/deeper/file");
        let error = path_appears(&path, Duration::ZERO).expect_err("absent");
        assert!(error.contains("appearing did not happen"), "{error}");
        let created = path.clone();
        let writer = std::thread::spawn(move || {
            std::fs::create_dir_all(created.parent().expect("parent"))?;
            std::fs::write(&created, "x")
        });
        path_appears(&path, time_left()).unwrap();
        writer.join().expect("writer").unwrap();
    }

    #[test]
    fn watch_until_rechecks_a_condition_no_file_event_announces() {
        let dir = scratch("dx-wait-recheck-");
        for path in [dir.path().join("quiet"), "/".into()] {
            let mut checks: usize = 0;
            watch_until(&path, "the third check", time_left(), || {
                checks += 1;
                checks >= 3
            })
            .unwrap();
            assert_eq!(checks, 3, "{}", path.display());
        }
    }

    #[test]
    fn until_or_exited_reports_a_child_that_exits_before_the_condition() {
        let dir = scratch("dx-wait-exited-");
        let path = dir.path().join("never");
        let mut child = holder();
        drop(child.stdin.take());
        let stopped = until_or_exited(&mut child, |c| c, &path, "never", time_left(), |_| false);
        assert!(matches!(stopped, Err(Stopped::Exited(status)) if status.success()));
    }

    #[test]
    fn until_or_exited_prefers_the_condition_and_names_the_limit() {
        let dir = scratch("dx-wait-cond-");
        let path = dir.path().join("never");
        let mut child = holder();
        let _stdin = child.stdin.take();
        until_or_exited(&mut child, |c| c, &path, "now", time_left(), |_| true).unwrap();
        let stopped = until_or_exited(&mut child, |c| c, &path, "late", Duration::ZERO, |_| false);
        assert!(matches!(stopped, Err(Stopped::Limit(ref m)) if m.contains("late did not happen")));
        child.kill().unwrap();
        assert!(!child.wait().unwrap().success());
    }

    #[test]
    fn lock_free_waits_for_the_holder_to_let_go() {
        let dir = scratch("dx-wait-lock-");
        let path = dir.path().join("alive.lock");
        let held = File::create(&path).unwrap();
        held.lock().unwrap();
        let error = lock_free(&path, Duration::ZERO).expect_err("held");
        assert!(error.contains("coming free did not happen"), "{error}");
        drop(held);
        lock_free(&path, time_left()).unwrap();
    }

    #[test]
    fn pid_gone_and_exit_within_follow_a_child_to_its_end() {
        let mut child = holder();
        let pid = child.id();
        assert!(pid_gone(pid, Duration::ZERO).is_err());
        drop(child.stdin.take());
        pid_gone(pid, time_left()).unwrap();
        assert!(matches!(
            exit_within(child, time_left()).unwrap(),
            Exit::Exited(status) if status.success()
        ));
    }

    #[test]
    fn exit_within_kills_a_child_that_outlives_the_limit() {
        let mut child = holder();
        let _stdin = child.stdin.take();
        assert!(matches!(
            exit_within(child, Duration::ZERO).unwrap(),
            Exit::Killed(status) if !status.success()
        ));
    }
}
