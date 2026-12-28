use core::fmt::Display;
use core::time::Duration;
use std::env;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_error::tool::{Failure, Outcome, usage};
use dx_process_core::capture::run_captured;
pub use dx_process_core::lifecycle::Exit;
use dx_process_core::lifecycle::{
    self, CleanupBudget, EnvPolicy, StreamOutcome, StreamSpec, StreamStdin,
};

const CAPTURE_TIMEOUT: Duration = Duration::from_hours(1);

pub const BUNDLE_LIMITS: dx_archive::Limits = dx_archive::Limits {
    max_entries: 0x0004_0000,
    max_entry_bytes: 4 << 30,
    max_total_bytes: 16 << 30,
};

pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cmd {
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub program: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub code: Option<i32>,
    pub stderr: String,
    pub stdout: String,
}

impl Output {
    #[must_use]
    #[inline]
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    #[must_use]
    #[inline]
    pub fn explain(&self, what: impl Display) -> String {
        let said = self.stderr.trim();
        match self.code {
            _ if !said.is_empty() => format!("{what}: {said}"),
            None => format!("{what}: the tool ended without an exit code"),
            Some(_) => what.to_string(),
        }
    }
}

pub trait Runner {
    fn capture(&self, cmd: &Cmd) -> Output;
    fn inherit(&self, cmd: &Cmd) -> io::Result<Exit>;
    fn stop_signal(&self) -> Option<i32>;
}

#[derive(Clone, Copy, Debug)]
pub struct System;

impl Runner for System {
    #[inline]
    fn capture(&self, cmd: &Cmd) -> Output {
        match run_captured(&mut command(cmd), CAPTURE_TIMEOUT) {
            Ok(output) => Output {
                code: output.code,
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                stdout: output.stdout_text(),
            },
            Err(error) => Output {
                code: None,
                stderr: error.to_string(),
                stdout: String::new(),
            },
        }
    }

    #[inline]
    fn inherit(&self, cmd: &Cmd) -> io::Result<Exit> {
        let argv = std::iter::once(OsString::from(&cmd.program))
            .chain(cmd.args.iter().map(OsString::from))
            .collect();
        let extra = cmd
            .env
            .iter()
            .map(|pair| (OsString::from(&pair.0), OsString::from(&pair.1)))
            .collect();
        let mut spec = StreamSpec::new(
            argv,
            env::current_dir()?,
            EnvPolicy::Inherited { extra },
            lifecycle::stream_group(),
        );
        spec.stdin = StreamStdin::Null;
        match lifecycle::run_streamed(spec, CleanupBudget::STANDARD, &|| None)? {
            StreamOutcome::Exited(exit) => Ok(exit),
            StreamOutcome::Cancelled { signal } => Ok(Exit::Signal(signal)),
            _ => Err(io::Error::other("it was withdrawn before it ran")),
        }
    }

    #[inline]
    fn stop_signal(&self) -> Option<i32> {
        dx_process_core::interrupted()
    }
}

#[must_use]
#[inline]
pub fn process_env(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

fn command(cmd: &Cmd) -> Command {
    let mut command = Command::new(&cmd.program);
    let _unused = command.args(&cmd.args).envs(cmd.env.iter().cloned());
    command
}

#[inline]
pub fn scratch(env: Env<'_>, name: &str) -> Result<tempfile::TempDir, Failure> {
    let root = env("TMPDIR").ok_or_else(|| usage("TMPDIR names the scratch directory"))?;
    tempfile::Builder::new()
        .prefix(&format!("dx-{name}."))
        .tempdir_in(&root)
        .map_err(|error| {
            usage(format!(
                "cannot create a scratch directory in {root}: {error}"
            ))
        })
}

#[inline]
pub fn unzip(archive: &Path, dest: &Path) -> io::Result<()> {
    dx_archive::extract(archive, dx_archive::Format::Zip, dest, BUNDLE_LIMITS).map(drop)
}

pub(crate) fn in_work_dir(
    args: &[String],
    check: impl FnOnce(&Path) -> Result<(), Failure>,
) -> Outcome {
    let report = args.first().map_or("", String::as_str);
    let work = PathBuf::from(format!("{report}.unpacked"));
    dx_atomic_fs::discard_dir(&work);
    let result = check(&work);
    dx_atomic_fs::discard_dir(&work);
    if result.is_err()
        && let Some(out) = args.get(1)
    {
        dx_atomic_fs::discard_file(out);
    }
    result.map(|()| 0)
}

#[must_use]
#[inline]
pub fn has_extension(name: &str, ext: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(ext))
}
