use core::cell::Cell;
use core::sync::atomic::{AtomicI32, Ordering};
use dx_adopt::SourceTree;
use dx_cli_testing::{
    CheckRunner, Cli, FakeRunner, Harness, builds_checks, umbrella_invocation, write_bep_artifact,
};
use dx_exec_core::common::Env;
use dx_plan::args::Invocation;
use dx_process::runner::{BinaryLauncher, InheritStdout};
use dx_process::{ChildStatus, Runner};
use dx_process_core::record_interrupt;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::{fs, io};

const SOURCE: &str = "src/a.py";

static STOPPED: AtomicI32 = AtomicI32::new(0);

enum Check {}

impl Cli for Check {
    fn execute(invocation: &Invocation, env: Env<'_>) -> i32 {
        dx_exec_check::execute_umbrella(invocation, env)
    }

    fn source_tree(_invocation: &Invocation, workspace: &Path) -> SourceTree {
        SourceTree::settled(workspace)
    }
}

struct StoppedRerun {
    inner: CheckRunner<FakeRunner>,
    seen: Cell<Option<bool>>,
    source: PathBuf,
}

impl Runner for StoppedRerun {
    fn run(&self, argv: &[String], cwd: &Path, env: &[(&str, &str)]) -> io::Result<ChildStatus> {
        let status = self.inner.run(argv, cwd, env)?;
        if builds_checks(argv) && self.inner.builds.borrow().len() == 2 {
            let text = fs::read_to_string(&self.source)?;
            self.seen.set(Some(text.contains("# noqa: F401")));
            record_interrupt(2);
            let stopped_by = |signo| STOPPED.store(signo, Ordering::SeqCst);
            let probe = dx_testing::process_probe().to_string_lossy().into_owned();
            return BinaryLauncher::new(InheritStdout::Never, stopped_by).run(
                &[probe, "--exit-code=0".to_owned()],
                cwd,
                &[],
            );
        }
        Ok(status)
    }

    fn vars(&self) -> Vec<(OsString, OsString)> {
        self.inner.vars()
    }
}

struct Printed {
    stopped: bool,
    text: Vec<u8>,
}

impl Write for Printed {
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stopped |= STOPPED.load(Ordering::SeqCst) != 0i32;
        self.text.write(buf)
    }
}

#[test]
fn an_interrupted_rerun_restores_every_file_and_reports_before_dx_stops() {
    let _fork = dx_testing::forking();
    let (harness, events) = dx_cli_testing::mixed_findings::<Check>("accept-stop", true);
    let source = harness.workspace.join(SOURCE);
    let original = fs::read(&source).expect("source");
    let mut finding = Harness::<Check>::diagnostic_with(2, "ruff", SOURCE, "unused", false);
    "F401".clone_into(&mut finding.rule_id);
    (finding.start_byte, finding.end_byte) = (Some(0), Some(1));
    let result = harness.valid_result(vec![finding], vec![]);
    let _uri = write_bep_artifact(&harness, "lint.pb", &result);
    harness.query.script_checkout_git(0, "");
    harness.query.script_checkout_git(0, "");
    harness.query.script_checkout_git(0, "src/a.py\0");
    let runner = StoppedRerun {
        inner: CheckRunner {
            builds: Vec::new().into(),
            events,
            inner: harness.runner(),
        },
        seen: Cell::new(None),
        source: source.clone(),
    };
    let invocation =
        umbrella_invocation(&harness, &["check", "//test:corpus", "--accept-existing"]);
    let printed = || Printed {
        stopped: false,
        text: Vec::new(),
    };
    let (mut out, mut err) = (printed(), printed());
    let code = Check::execute(&invocation, harness.env_with(&runner, &mut out, &mut err));
    let shown = String::from_utf8([out.text, err.text].concat()).expect("UTF-8");
    assert_eq!(code, 130i32, "{shown}");
    assert_eq!(runner.seen.get(), Some(true), "the comment was written");
    assert_eq!(fs::read(&source).expect("source"), original);
    assert!(
        shown.contains("ruff: accepted 0, left 1 (1: the check did not finish)"),
        "{shown}"
    );
    assert!(!shown.contains("could not put back"), "{shown}");
    assert!(shown.contains("stopped by signal 2"), "{shown}");
    assert!(
        !out.stopped && !err.stopped,
        "dx stopped before it reported"
    );
    assert_eq!(STOPPED.load(Ordering::SeqCst), 2i32);
}
