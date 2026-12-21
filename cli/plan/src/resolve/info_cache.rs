use core::cell::RefCell;
use core::fmt;
use std::io;
use std::path::{Path, PathBuf};

use super::{QueryResult, QueryRunner};
use dx_source_stamp::QueryMemo;

const ROOT_KEYS: [&str; 2] = ["output_base", "execution_root"];

type Roots = (Vec<String>, PathBuf, [String; 2]);

pub struct CachedInfo<'runner> {
    inner: &'runner dyn QueryRunner,
    roots: RefCell<Vec<Roots>>,
}

impl fmt::Debug for CachedInfo<'_> {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CachedInfo").finish_non_exhaustive()
    }
}

impl<'runner> CachedInfo<'runner> {
    #[inline]
    pub fn new(inner: &'runner dyn QueryRunner) -> Self {
        CachedInfo {
            inner,
            roots: RefCell::new(Vec::new()),
        }
    }
}

impl QueryRunner for CachedInfo<'_> {
    #[inline]
    fn bazel_runs(&self) -> usize {
        self.inner.bazel_runs()
    }

    #[inline]
    fn fetch_registry_file(&self, url: &str) -> Option<Vec<u8>> {
        self.inner.fetch_registry_file(url)
    }

    #[inline]
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    #[inline]
    fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        let Some((head, keys)) = root_request(argv) else {
            return self.inner.run_info(argv, cwd);
        };
        let hit = self
            .roots
            .borrow()
            .iter()
            .find(|entry| entry.0 == head && entry.1 == cwd)
            .map(|entry| answer(keys, &entry.2));
        if let Some(result) = hit {
            return Ok(result);
        }
        let mut both = head.to_vec();
        both.push("info".to_owned());
        both.extend(ROOT_KEYS.map(str::to_owned));
        let fetched = self.inner.run_info(&both, cwd)?;
        if fetched.code != Some(0i32) {
            return Ok(fetched);
        }
        let Some(roots) = parse_roots(&fetched.stdout) else {
            return self.inner.run_info(argv, cwd);
        };
        let result = answer(keys, &roots);
        self.roots
            .borrow_mut()
            .push((head.to_vec(), cwd.to_path_buf(), roots));
        Ok(result)
    }
    #[inline]
    fn query_memo(&self) -> Option<&QueryMemo> {
        self.inner.query_memo()
    }

    #[inline]
    fn memo_argv(&self, argv: &[String]) -> Option<Vec<String>> {
        self.inner.memo_argv(argv)
    }

    #[inline]
    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        self.inner.run_query(argv, cwd)
    }
}

fn root_request(argv: &[String]) -> Option<(&[String], &[String])> {
    let verb = argv
        .iter()
        .skip(1)
        .position(|arg| !arg.starts_with('-'))
        .map(|index| index.saturating_add(1))?;
    let (head, rest) = argv.split_at(verb);
    let keys = rest.strip_prefix(&["info".to_owned()])?;
    let wanted = !keys.is_empty() && keys.iter().all(|key| ROOT_KEYS.contains(&key.as_str()));
    wanted.then_some((head, keys))
}

fn parse_roots(stdout: &[u8]) -> Option<[String; 2]> {
    let text = String::from_utf8_lossy(stdout);
    let find = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let [first, second] = ROOT_KEYS;
    Some([find(first)?, find(second)?])
}

fn answer(keys: &[String], roots: &[String; 2]) -> QueryResult {
    let value = |key: &str| {
        let index = ROOT_KEYS.iter().position(|root| *root == key).unwrap_or(0);
        roots.get(index).map_or("", String::as_str)
    };
    let stdout = match *keys {
        [ref key] => format!("{}\n", value(key)),
        _ => keys
            .iter()
            .map(|key| format!("{key}: {}\n", value(key)))
            .collect::<Vec<String>>()
            .concat(),
    };
    QueryResult {
        code: Some(0),
        stdout: stdout.into_bytes(),
        stderr: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_testing::cli::strings;

    struct Counting {
        argv: RefCell<Vec<Vec<String>>>,
        code: Option<i32>,
    }

    impl Counting {
        fn new(code: Option<i32>) -> Self {
            Self {
                argv: RefCell::new(Vec::new()),
                code,
            }
        }
    }

    impl QueryRunner for Counting {
        fn fetch_registry_file(&self, _url: &str) -> Option<Vec<u8>> {
            None
        }
        fn free_disk_bytes(&self, _path: &Path) -> Option<u64> {
            None
        }
        fn run_info(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
            self.run_query(argv, cwd)
        }
        fn run_query(&self, argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            self.argv.borrow_mut().push(argv.to_vec());
            let stdout = if argv.iter().any(|arg| arg == "execution_root") {
                "output_base: /ob\nexecution_root: /ob/execroot/w\n"
            } else {
                "/ob\n"
            };
            Ok(QueryResult {
                code: self.code,
                stdout: stdout.as_bytes().to_vec(),
                stderr: Vec::new(),
            })
        }
    }

    fn info(runner: &CachedInfo<'_>, startup: &[&str], keys: &[&str]) -> QueryResult {
        let mut argv = strings(&["bazel"]);
        argv.extend(strings(startup));
        argv.push("info".to_owned());
        argv.extend(strings(keys));
        runner.run_info(&argv, Path::new("/w")).expect("info")
    }

    #[test]
    fn many_root_requests_start_one_info_process() {
        let inner = Counting::new(Some(0i32));
        let cached = CachedInfo::new(&inner);
        let base = info(&cached, &["--output_base=/x"], &["output_base"]);
        let root = info(&cached, &["--output_base=/x"], &["execution_root"]);
        let both = info(
            &cached,
            &["--output_base=/x"],
            &["output_base", "execution_root"],
        );
        assert_eq!(base.stdout, b"/ob\n");
        assert_eq!(root.stdout, b"/ob/execroot/w\n");
        assert_eq!(
            both.stdout,
            b"output_base: /ob\nexecution_root: /ob/execroot/w\n"
        );
        assert_eq!(
            *inner.argv.borrow(),
            vec![strings(&[
                "bazel",
                "--output_base=/x",
                "info",
                "output_base",
                "execution_root"
            ])]
        );
    }

    #[test]
    fn other_startup_options_and_other_keys_are_not_shared() {
        let inner = Counting::new(Some(0i32));
        let cached = CachedInfo::new(&inner);
        drop(info(&cached, &["--output_base=/x"], &["output_base"]));
        drop(info(&cached, &["--output_base=/y"], &["output_base"]));
        drop(info(&cached, &[], &["bazel-testlogs", "execution_root"]));
        assert_eq!(
            *inner.argv.borrow(),
            vec![
                strings(&[
                    "bazel",
                    "--output_base=/x",
                    "info",
                    "output_base",
                    "execution_root"
                ]),
                strings(&[
                    "bazel",
                    "--output_base=/y",
                    "info",
                    "output_base",
                    "execution_root"
                ]),
                strings(&["bazel", "info", "bazel-testlogs", "execution_root"]),
            ]
        );
    }

    #[test]
    fn a_failed_info_is_not_cached() {
        let inner = Counting::new(Some(1i32));
        let cached = CachedInfo::new(&inner);
        let first = info(&cached, &[], &["output_base"]);
        drop(info(&cached, &[], &["output_base"]));
        assert_eq!(first.code, Some(1i32));
        let both = strings(&["bazel", "info", "output_base", "execution_root"]);
        assert_eq!(*inner.argv.borrow(), vec![both.clone(), both]);
    }
}
