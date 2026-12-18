use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::source_stamp::{Keyed, WorkspaceStamp};
use crate::workspace_walk::Head;
use dx_path::state::{self, QUERY_MEMO};

pub trait Answer: Sized {
    fn complete(&self) -> Option<&[u8]>;

    fn recorded(stdout: Vec<u8>) -> Self;
}

#[derive(Debug)]
pub struct QueryMemo {
    state: Mutex<State>,
    vars: Vec<(OsString, OsString)>,
    workspace: PathBuf,
}

type Settings = (Vec<String>, Vec<String>, Option<Head>);

#[derive(Debug, Default)]
struct State {
    settings: Vec<Settings>,
    stamp: Option<Arc<WorkspaceStamp>>,
}

impl QueryMemo {
    #[inline]
    #[must_use]
    pub fn new(workspace: &Path, vars: Vec<(OsString, OsString)>) -> Self {
        Self {
            state: Mutex::new(State::default()),
            vars,
            workspace: workspace.to_path_buf(),
        }
    }

    #[inline]
    pub fn query<A: Answer, E>(
        &self,
        argv: &[String],
        options: &[String],
        startup: &[String],
        run: impl FnOnce() -> Result<A, E>,
    ) -> Result<A, E> {
        let stamp = self.stamp();
        let Some(settings) = self.settings(&stamp, startup, options) else {
            return run();
        };
        let Some(entry) = stamp.keyed(argv, &settings).map(|keyed| Entry {
            keyed,
            root: state::local_dir(&self.workspace).join(QUERY_MEMO),
        }) else {
            return run();
        };
        if let Some(stdout) = entry.read() {
            return Ok(A::recorded(stdout));
        }
        let answer = run()?;
        if let Some(stdout) = answer.complete() {
            entry.write(stdout);
        }
        Ok(answer)
    }

    #[inline]
    pub fn restamp(&self) {
        *self.lock() = State::default();
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn settings(
        &self,
        stamp: &WorkspaceStamp,
        startup: &[String],
        options: &[String],
    ) -> Option<Head> {
        let mut state = self.lock();
        if let Some(known) = state
            .settings
            .iter()
            .find(|known| known.0 == startup && known.1 == options)
        {
            return known.2.clone();
        }
        let head = stamp.settings(startup, options, self.vars.clone());
        state
            .settings
            .push((startup.to_vec(), options.to_vec(), head.clone()));
        head
    }

    #[inline]
    #[must_use]
    pub fn stamp(&self) -> Arc<WorkspaceStamp> {
        let mut state = self.lock();
        Arc::clone(
            state
                .stamp
                .get_or_insert_with(|| Arc::new(WorkspaceStamp::new(&self.workspace))),
        )
    }

    #[inline]
    #[must_use]
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }
}

struct Entry<'stamp> {
    keyed: Keyed<'stamp>,
    root: PathBuf,
}

impl Entry<'_> {
    fn path(&self) -> PathBuf {
        self.root
            .join(self.keyed.workspace_key())
            .join(self.keyed.request())
    }

    fn read(&self) -> Option<Vec<u8>> {
        fs::read(self.path()).ok()
    }

    fn write(&self, stdout: &[u8]) {
        if !self.keyed.writable() {
            return;
        }
        let path = self.path();
        let written = path
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| dx_atomic_fs::write_atomic(&path, stdout));
        drop(written);
        let Ok(stamps) = fs::read_dir(&self.root) else {
            return;
        };
        for stale in stamps
            .flatten()
            .filter(|found| found.file_name() != self.keyed.workspace_key())
        {
            drop(fs::remove_dir_all(stale.path()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;
    use core::convert::Infallible;
    use core::time::Duration;
    use dx_test_scratch::write_settled;
    use std::time::SystemTime;

    struct Reply(Vec<u8>);

    impl Answer for Reply {
        fn complete(&self) -> Option<&[u8]> {
            Some(&self.0)
        }

        fn recorded(stdout: Vec<u8>) -> Self {
            Self(stdout)
        }
    }

    fn workspace() -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-query-memo-");
        write_settled(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        scratch
    }

    fn ask(root: &Path, asked: &Cell<usize>) -> Vec<u8> {
        let argv = ["bazel".to_owned(), "query".to_owned(), "//...".to_owned()];
        QueryMemo::new(root, Vec::new())
            .query(&argv, &[], &[], || {
                asked.set(asked.get().saturating_add(1));
                Ok::<_, Infallible>(Reply(b"//:a\n".to_vec()))
            })
            .map(|reply| reply.0)
            .unwrap_or_default()
    }

    #[test]
    fn the_workspace_is_stamped_once_until_a_restamp() {
        let scratch = workspace();
        let memo = QueryMemo::new(scratch.path(), Vec::new());
        let first = memo.stamp();
        assert!(Arc::ptr_eq(&first, &memo.stamp()));
        memo.restamp();
        assert!(!Arc::ptr_eq(&first, &memo.stamp()));
    }

    #[test]
    fn a_file_written_just_now_keeps_the_answer_unrecorded() {
        let scratch = workspace();
        let root = scratch.path();
        let asked = Cell::new(0);
        write_settled(root, "pkg/data.txt", "").unwrap();
        fs::File::options()
            .write(true)
            .open(root.join("pkg/data.txt"))
            .unwrap()
            .set_modified(
                SystemTime::now()
                    .checked_add(Duration::from_hours(1))
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(ask(root, &asked), b"//:a\n");
        assert_eq!(ask(root, &asked), b"//:a\n");
        assert_eq!(asked.get(), 2);
        write_settled(root, "pkg/data.txt", "").unwrap();
        drop(ask(root, &asked));
        assert_eq!(ask(root, &asked), b"//:a\n");
        assert_eq!(asked.get(), 3);
    }
}
