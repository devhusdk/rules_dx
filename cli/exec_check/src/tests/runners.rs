use core::cell::Cell;
use dx_cli_testing::encode_bep;
use dx_process::ChildStatus;
use dx_process::Runner;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

#[derive(Clone, Copy)]
pub(super) enum Rewrite {
    Block,
    Bytes(&'static [u8]),
    Remove,
}

impl Rewrite {
    pub(super) fn apply(self, path: &Path) {
        match self {
            Self::Block => {
                fs::remove_file(path).expect("remove capture");
                fs::create_dir_all(path).expect("capture directory");
            }
            Self::Bytes(payload) => {
                fs::write(path, payload).expect("rewrite capture");
            }
            Self::Remove => {
                fs::remove_file(path).expect("remove capture");
            }
        }
    }
}

pub(super) struct FailFrom<R> {
    pub(super) code: i32,
    pub(super) from: usize,
    pub(super) inner: R,
    pub(super) launches: Cell<usize>,
    pub(super) to: Option<usize>,
}

impl<R: Runner> Runner for FailFrom<R> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let launch = self.launches.get();
        self.launches.set(launch.saturating_add(1));
        let status = self.inner.run(argv, cwd, env)?;
        if launch >= self.from && self.to.is_none_or(|to| launch < to) {
            return Ok(ChildStatus::exited(self.code));
        }
        Ok(status)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

pub(super) struct FailAt<R> {
    pub(super) at: usize,
    pub(super) bep_line: String,
    pub(super) code: i32,
    pub(super) inner: R,
    pub(super) launches: Cell<usize>,
}

impl<R: Runner> Runner for FailAt<R> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let launch = self.launches.get();
        self.launches.set(launch.saturating_add(1));
        let status = self.inner.run(argv, cwd, env)?;
        if launch != self.at {
            return Ok(status);
        }
        if let Some(bep) = argv
            .iter()
            .find_map(|arg| arg.strip_prefix("--build_event_binary_file="))
        {
            let mut bytes = encode_bep(&self.bep_line)?;
            bytes.extend(fs::read(bep).unwrap_or_default());
            fs::write(bep, bytes)?;
        }
        Ok(ChildStatus::exited(self.code))
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

pub(super) struct EditAt<R> {
    pub(super) at: usize,
    pub(super) files: Vec<(PathBuf, Vec<u8>)>,
    pub(super) inner: R,
    pub(super) launches: Cell<usize>,
}

impl<R: Runner> Runner for EditAt<R> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let launch = self.launches.get();
        self.launches.set(launch.saturating_add(1));
        let status = self.inner.run(argv, cwd, env)?;
        if launch == self.at {
            for entry in &self.files {
                let (path, bytes) = (&entry.0, &entry.1);
                fs::write(path, bytes)?;
            }
        }
        Ok(status)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}
