use core::time::Duration;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const MODULE: &str = "module(name = \"sample\", version = \"0.0.0\")\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";

struct Watch {
    _scratch: dx_test_scratch::TempDir,
    child: Child,
    state: PathBuf,
    workspace: PathBuf,
}

impl Watch {
    fn launch(&self, count: usize) -> String {
        fs::read_to_string(self.state.join(format!("start-{count}"))).unwrap_or_default()
    }

    fn start() -> Self {
        Self::start_with(None)
    }

    fn start_with(tree: Option<&str>) -> Self {
        let scratch = dx_test_scratch::scratch("dx-watch-relaunch-").unwrap();
        let base = scratch.path().to_path_buf();
        let workspace = base.join("ws");
        let bin = base.join("bin");
        let state = base.join("state");
        let tmp = base.join("tmp");
        for dir in [&workspace, &bin, &state, &tmp, &workspace.join(".dx")] {
            fs::create_dir_all(dir).expect("probe dir");
        }
        fs::create_dir_all(workspace.join("src")).expect("src");
        fs::create_dir_all(workspace.join("app")).expect("app");
        fs::write(workspace.join("MODULE.bazel"), MODULE).expect("module");
        fs::write(workspace.join(".dx/pins"), "0.0.0\n").expect("pin");
        fs::write(workspace.join("BUILD.bazel"), "").expect("build file");
        fs::write(workspace.join("app/BUILD.bazel"), "").expect("app build file");
        fs::write(workspace.join("src/main.rs"), "fn main() {}\n").expect("source");
        dx_testing::empty_git_repo(&workspace);
        let _unused = fs::copy(
            dx_testing::process_probe(),
            bin.join(format!("bazel{}", env::consts::EXE_SUFFIX)),
        )
        .expect("fake bazel");
        let mut command = Command::new(dx_binary());
        let _unused_2 = command
            .args(["watch", "run", "//app:bin"])
            .current_dir(&workspace)
            .env_clear()
            .env("PATH", path_with(&bin))
            .env("HOME", &base)
            .env("USERPROFILE", &base)
            .env("LOCALAPPDATA", &base)
            .env("APPDATA", &base)
            .env("TMPDIR", &tmp)
            .env("TEMP", &tmp)
            .env("TMP", &tmp)
            .env("PROCESS_PROBE_BAZEL_DIR", &state)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(base.join("stderr")).expect("stderr file"));
        if let Some(app_args) = tree {
            let _unused_3 = command
                .env("PROCESS_PROBE_APP_ARGS", app_args)
                .env("PROCESS_PROBE_APP_DESCENDANT", "1");
        }
        if let Some(root) = env::var_os("SystemRoot") {
            let _unused_4 = command.env("SystemRoot", root);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let _windowless = command
                .env("BAZEL_SH", bin.join("bash.exe"))
                .creation_flags(CREATE_NO_WINDOW);
        }
        let child = command.spawn().expect("dx starts");
        Self {
            _scratch: scratch,
            child,
            state,
            workspace,
        }
    }

    fn stderr(&self) -> String {
        fs::read_to_string(self.state.with_file_name("stderr")).unwrap_or_default()
    }

    fn until(&mut self, what: &str, done: impl Fn(&Path) -> bool) {
        let state = self.state.clone();
        let child = &mut self.child;
        let mut exited = None;
        let waited =
            dx_test_wait::watch_until(&state.join("event"), what, Duration::from_secs(30), || {
                exited = child.try_wait().ok().flatten();
                done(&state) || exited.is_some()
            });
        if let Some(status) = exited.filter(|_| !done(&self.state)) {
            panic!("dx exited ({status:?}) before {what}");
        }
        assert!(
            waited.is_ok(),
            "{waited:?}\n{}\nstate: {:?}",
            self.stderr(),
            fs::read_dir(&self.state).map(|dir| dir
                .filter_map(Result::ok)
                .map(|entry| entry.file_name())
                .collect::<Vec<_>>())
        );
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Err(error) = fs::write(self.state.join("stop"), "") {
            eprintln!("write stop: {error}");
        }
        if let Err(error) = self.child.kill() {
            eprintln!("kill watch: {error}");
        }
        if let Err(error) = self.child.wait() {
            eprintln!("wait watch: {error}");
        }
    }
}

fn dx_binary() -> PathBuf {
    dx_testing::runfiles_root().join("cli/cli/dx")
}

fn path_with(bin: &Path) -> OsString {
    let mut dirs = vec![bin.to_path_buf()];
    if cfg!(unix) {
        dirs.extend(["/usr/bin", "/bin"].map(PathBuf::from));
    }
    env::join_paths(dirs).expect("path")
}

#[test]
fn watch_run_builds_then_runs_the_app_again_after_each_change() {
    let mut watch = Watch::start();
    watch.until("the first app", |state| state.join("alive-2").exists());
    for round in 1i32..=2i32 {
        let next = 2i32 * round + 2i32;
        fs::write(watch.workspace.join("src/main.rs"), format!("edit {round}")).expect("edit");
        watch.until("the relaunched app", |state| {
            state.join(format!("alive-{next}")).exists()
        });
    }
    for (count, verb) in [
        (1, "build"),
        (2, "run"),
        (3, "build"),
        (4, "run"),
        (5, "build"),
        (6, "run"),
    ] {
        let launch = watch.launch(count);
        let words: Vec<&str> = launch.split_whitespace().collect();
        assert!(
            words.contains(&verb) && words.last() == Some(&"//app:bin"),
            "launch {count} should be {verb}: {launch}"
        );
    }
    for old in [2i32, 4i32] {
        dx_testing::assert_alive_lock_released(&watch.state.join(format!("alive-{old}")));
    }
    assert!(dx_testing::alive_lock_held(&watch.state.join("alive-6")));
}

#[cfg(windows)]
fn ctrl_c_stops_the_watch(app_args: &str) {
    use dx_testing::CommandExt as _;
    let mut watch = Watch::start_with(Some(app_args));
    let child_lock = watch.state.join("child-2");
    watch.until("the first app", |state| {
        state.join("alive-2").exists() && state.join("child-2").exists()
    });
    let sent = Command::new(dx_testing::process_probe())
        .arg(format!("--ctrl-c-console={}", watch.child.id()))
        .run_status()
        .expect("helper runs");
    assert!(sent.success(), "the Ctrl-C helper failed: {sent:?}");
    let stopped = dx_test_wait::child_exits(&mut watch.child, Duration::from_secs(30));
    let Ok(status) = stopped else {
        panic!("dx did not stop: {stopped:?}\n{}", watch.stderr());
    };
    assert_eq!(status.code(), Some(130), "{}", watch.stderr());
    assert!(watch.stderr().contains("stopped"), "{}", watch.stderr());
    dx_testing::assert_alive_lock_released(&watch.state.join("alive-2"));
    dx_testing::assert_alive_lock_released(&child_lock);
    assert!(!watch.state.join("start-3").exists(), "dx relaunched");
}

#[cfg(windows)]
#[test]
fn ctrl_c_stops_the_watch_and_the_app_tree() {
    ctrl_c_stops_the_watch("");
}

#[cfg(windows)]
#[test]
fn ctrl_c_stops_an_app_that_ignores_it() {
    ctrl_c_stops_the_watch("--ignore-console-ctrl");
}
