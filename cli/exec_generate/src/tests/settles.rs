use super::*;
use core::cell::Cell;

type Edit = (&'static str, Option<&'static str>, &'static str);

struct Runs<'run> {
    edits: &'run dyn Fn(usize) -> Vec<Edit>,
    inner: FakeRunner,
    launched: Cell<usize>,
    mode: &'static str,
    writes: bool,
}

impl Runs<'_> {
    fn witness(&self, edits: &[Edit]) -> Vec<u8> {
        let files: Vec<String> = edits
            .iter()
            .map(|&(path, from, to)| match from {
                Some(from) => intended_modify(path, from.as_bytes(), to.as_bytes()),
                None => intended_create(path, to.as_bytes()),
            })
            .collect();
        intended_witness(self.mode, true, &files.join(","), "")
    }
}

impl dx_process::Runner for Runs<'_> {
    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        self.inner.free_disk_bytes(path)
    }

    fn pinned_tool(&self, var: &str) -> dx_process::PinnedVar {
        self.inner.pinned_tool(var)
    }

    fn run(
        &self,
        argv: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
    ) -> io::Result<dx_process::ChildStatus> {
        let status = self.inner.run(argv, cwd, env)?;
        if let Some(path) = env
            .iter()
            .find_map(|&(key, value)| (key == GENERATE_ENV_INTENDED).then_some(value))
        {
            let launch = self.launched.get();
            self.launched.set(launch + 1);
            let edits = (self.edits)(launch);
            if self.writes {
                for &(file, _, to) in &edits {
                    dx_testing::write(&cwd.join(file), to);
                }
            }
            fs::write(path, self.witness(&edits))?;
        }
        Ok(status)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

fn run(
    words: &[&str],
    writes: bool,
    edits: &dyn Fn(usize) -> Vec<Edit>,
) -> (i32, String, String, usize) {
    let harness = Harness::new("generate-settles");
    harness.write_source(A, "one\n");
    let runner = Runs {
        edits,
        inner: harness.runner(),
        launched: Cell::new(0),
        mode: if words.contains(&"--apply") {
            "default"
        } else {
            "check"
        },
        writes,
    };
    let (code, out, err) = harness.execute_with(&invocation(words), &runner);
    (code, out, err, runner.launched.get())
}

const A: &str = "a/BUILD.bazel";

#[test]
fn apply_runs_until_a_run_writes_nothing() {
    let steps = [
        vec![(A, Some("one\n"), "two\n")],
        vec![
            (A, Some("two\n"), "three\n"),
            ("b/BUILD.bazel", None, "new\n"),
        ],
        vec![],
    ];
    let (code, out, err, launched) = run(&["generate", "--apply", "--diff"], true, &|launch| {
        steps[launch].clone()
    });
    assert_eq!(code, 0i32, "{out}{err}");
    assert_eq!(launched, steps.len());
    assert_eq!(
        out,
        "--- a/a/BUILD.bazel\n+++ b/a/BUILD.bazel\n@@ -1,1 +1,1 @@\n-one\n+three\n--- /dev/null\n+++ b/b/BUILD.bazel\n@@ -0,0 +1,1 @@\n+new\n"
    );
}

#[test]
fn a_run_that_writes_nothing_is_the_last() {
    for (name, words, edits) in [
        ("clean", &["generate", "--apply"][..], vec![]),
        (
            "refused",
            &["generate", "--apply"][..],
            vec![(A, Some("one\n"), "two\n")],
        ),
        (
            "check",
            &["generate"][..],
            vec![(A, Some("one\n"), "two\n")],
        ),
    ] {
        let (_, out, err, launched) = run(words, false, &|_| edits.clone());
        assert_eq!(launched, 1, "{name}: {out}{err}");
    }
}

#[test]
fn files_that_never_settle_fail_the_run() {
    let (code, out, err, launched) =
        run(&["generate", "--apply", "--output=text"], true, &|launch| {
            if launch.is_multiple_of(2) {
                vec![(A, Some("one\n"), "two\n")]
            } else {
                vec![(A, Some("two\n"), "one\n")]
            }
        });
    assert_eq!(code, 1i32, "{out}{err}");
    assert_eq!(launched, MAX_RUNS);
    let diagnostics = stderr_diagnostics(&err);
    assert_eq!(diagnostics.len(), 1, "{err}");
    assert_eq!(diagnostics[0].0, ErrorCode::NotConverged.name(), "{err}");
    assert!(diagnostics[0].1.ends_with(A), "{err}");
}
