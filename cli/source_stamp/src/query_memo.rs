use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

use crate::source_stamp::{Keyed, WorkspaceStamp};
use crate::workspace_walk::Head;
use dx_path::state::{self, QUERY_MEMO};

const MAX_BYTES: u64 = 32 << 20;

pub trait Answer: Sized {
    fn kept(&self) -> Option<Vec<u8>>;

    fn recorded(kept: &[u8]) -> Option<Self>;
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
        if let Some(answer) = entry.read() {
            return Ok(answer);
        }
        let answer = run()?;
        if let Some(kept) = answer.kept() {
            entry.write(&kept);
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

    fn read<A: Answer>(&self) -> Option<A> {
        let path = self.path();
        let answer = A::recorded(&fs::read(&path).ok()?)?;
        drop(fs::File::open(&path).and_then(|file| file.set_modified(SystemTime::now())));
        Some(answer)
    }

    fn write(&self, kept: &[u8]) {
        if !self.keyed.writable() || u64::try_from(kept.len()).map_or(true, |len| len > MAX_BYTES) {
            return;
        }
        let path = self.path();
        let Some(dir) = path.parent() else {
            return;
        };
        if fs::create_dir_all(dir)
            .and_then(|()| dx_atomic_fs::write_atomic(&path, kept))
            .is_err()
        {
            return;
        }
        if let Ok(stamps) = fs::read_dir(&self.root) {
            for stale in stamps
                .flatten()
                .filter(|found| found.file_name() != self.keyed.workspace_key())
            {
                drop(fs::remove_dir_all(stale.path()));
            }
        }
        evict(dir, &path);
    }
}

fn evict(dir: &Path, kept: &Path) {
    let Ok(found) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<(SystemTime, u64, PathBuf)> = found
        .flatten()
        .filter(|entry| {
            entry.path() != kept && !entry.file_name().as_encoded_bytes().starts_with(b".")
        })
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), entry.path()))
        })
        .collect();
    entries.sort_by_key(|entry| core::cmp::Reverse(entry.0));
    let mut used = fs::metadata(kept).map_or(0, |meta| meta.len());
    for (_, len, path) in entries {
        used = used.saturating_add(len);
        if used > MAX_BYTES {
            drop(fs::remove_file(path));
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

    struct Reply(Vec<u8>);

    impl Answer for Reply {
        fn kept(&self) -> Option<Vec<u8>> {
            Some(self.0.clone())
        }

        fn recorded(kept: &[u8]) -> Option<Self> {
            Some(Self(kept.to_vec()))
        }
    }

    fn workspace() -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-query-memo-");
        write_settled(scratch.path(), "MODULE.bazel", "module(name = \"w\")\n").unwrap();
        scratch
    }

    fn ask(root: &Path, asked: &Cell<usize>) -> Vec<u8> {
        ask_for(root, "//...", b"//:a\n", asked)
    }

    fn ask_for(root: &Path, expression: &str, reply: &[u8], asked: &Cell<usize>) -> Vec<u8> {
        let argv = [
            "bazel".to_owned(),
            "query".to_owned(),
            expression.to_owned(),
        ];
        QueryMemo::new(root, Vec::new())
            .query(&argv, &[], &[], || {
                asked.set(asked.get().saturating_add(1));
                Ok::<_, Infallible>(Reply(reply.to_vec()))
            })
            .map(|reply| reply.0)
            .unwrap_or_default()
    }

    #[test]
    fn the_least_recently_used_answers_go_past_the_byte_ceiling() {
        let scratch = workspace();
        let root = scratch.path();
        let asked = Cell::new(0);
        let large = vec![b'x'; 12 << 20];
        for expression in ["//a", "//b", "//a", "//c", "//a", "//b"] {
            drop(ask_for(root, expression, &large, &asked));
        }
        assert_eq!(
            asked.get(),
            4,
            "//b was the least recently used when //c came"
        );
        let huge = vec![b'x'; 33 << 20];
        drop(ask_for(root, "//huge", &huge, &asked));
        drop(ask_for(root, "//huge", &huge, &asked));
        assert_eq!(asked.get(), 6, "an answer over the ceiling is never kept");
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
