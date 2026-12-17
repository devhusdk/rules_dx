use core::cell::Cell;
use dx_plan::resolve::wrapper_probe::{
    LaunchEnv, OptionsProbe, VERIFIED_VERBS, added_digest, verb_of,
};
use dx_process::{ChildStatus, PinnedVar, Runner};
use dx_process_core::state_loss;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::Path;

pub(super) struct Verified<'a> {
    added: &'a BTreeMap<String, String>,
    inner: &'a dyn Runner,
    mismatched: Cell<bool>,
    run_dir: &'a Path,
}

impl<'a> Verified<'a> {
    pub(super) fn new(
        inner: &'a dyn Runner,
        added: &'a BTreeMap<String, String>,
        run_dir: &'a Path,
    ) -> Self {
        Verified {
            added,
            inner,
            mismatched: Cell::new(false),
            run_dir,
        }
    }

    pub(super) fn mismatched(&self) -> bool {
        self.mismatched.get()
    }

    fn launch<T>(
        &self,
        argv: &[String],
        env: LaunchEnv<'_>,
        launch: impl FnOnce(&[String]) -> io::Result<T>,
    ) -> io::Result<T> {
        let verb = argv
            .first()
            .filter(|program| state_loss::is_bazel(OsStr::new(program.as_str())))
            .and_then(|_| verb_of(argv))
            .filter(|verb| VERIFIED_VERBS.contains(verb));
        let Some(verb) = verb else {
            return launch(argv);
        };
        let Some(probe) = OptionsProbe::new(argv, self.run_dir) else {
            self.mismatched.set(true);
            return launch(argv);
        };
        let launched = launch(probe.argv());
        let probed = probe.argv().to_vec();
        let matched = probe.options().is_some_and(|options| {
            self.added.get(verb) == Some(&added_digest(&options, &probed, env))
        });
        if !matched {
            self.mismatched.set(true);
        }
        launched
    }
}

impl Runner for Verified<'_> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn pinned_tool(&self, var: &str) -> PinnedVar {
        self.inner.pinned_tool(var)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        self.launch(argv, LaunchEnv::Inherited(env), |argv| {
            self.inner.run(argv, cwd, env)
        })
    }

    fn run_app(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: Option<&dyn Fn() -> bool>,
        held: &[&File],
    ) -> io::Result<Option<ChildStatus>> {
        self.launch(argv, LaunchEnv::Inherited(env), |argv| {
            self.inner.run_app(argv, cwd, env, withdraw, held)
        })
    }

    fn run_hermetic(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<ChildStatus> {
        self.launch(argv, LaunchEnv::Cleared(env), |argv| {
            self.inner.run_hermetic(argv, cwd, env)
        })
    }

    fn run_watched(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        watch: &dyn Fn(),
    ) -> io::Result<ChildStatus> {
        self.launch(argv, LaunchEnv::Inherited(env), |argv| {
            self.inner.run_watched(argv, cwd, env, watch)
        })
    }

    fn run_withdrawable(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        withdraw: &dyn Fn() -> bool,
    ) -> io::Result<Option<ChildStatus>> {
        self.launch(argv, LaunchEnv::Inherited(env), |argv| {
            self.inner.run_withdrawable(argv, cwd, env, withdraw)
        })
    }

    fn tool_version(&self, path: &Path) -> Option<String> {
        self.inner.tool_version(path)
    }
}
