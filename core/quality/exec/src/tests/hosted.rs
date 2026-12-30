use super::{plan, running, stage, step, temp};
use crate::engine::execute;
use crate::host::{Call, Host, Piped};
use crate::schema::{Capture, FILES, SCRATCH, SCRATCH_PARENT};
use crate::spawn::Output;
use core::cell::RefCell;
use core::time::Duration;
use dx_test_wait::time_left;
use dx_testing::fake_tool;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufReader, Cursor, Read as _, Write as _};
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;

fn args(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

fn call(argv: &[OsString]) -> Call<'_> {
    Call {
        argv,
        cwd: Path::new("/s"),
        env: &[],
        limit: time_left(),
        serve: false,
    }
}

#[test]
fn a_ran_answer_is_the_tool_output() {
    let mut sent = Vec::new();
    let out = Piped::new(Cursor::new(b"ran 3 2 1\nabe".to_vec()), &mut sent)
        .call(&call(&args(&["/bin/tool", "a \"b\""])))
        .expect("call")
        .expect("ran");
    assert_eq!(out.exit, Ok(3i32));
    assert_eq!(out.stdout, b"ab");
    assert_eq!(out.stderr, b"e");
    assert_eq!(
        String::from_utf8(sent).expect("utf8"),
        "{\"argv\":[\"/bin/tool\",\"a \\\"b\\\"\"],\"cwd\":\"/s\"}\n"
    );
}

#[test]
fn a_spawn_answer_leaves_the_tool_to_be_spawned() {
    let answer = Piped::new(Cursor::new(b"spawn\n".to_vec()), io::sink())
        .call(&call(&args(&["/bin/tool"])))
        .expect("call");
    assert!(answer.is_none(), "{answer:?}");
}

#[test]
fn a_bad_or_short_answer_is_an_error() {
    for answer in [
        &b"what\n"[..],
        b"ran x 0 0\n",
        b"ran 0 0 0 x\n",
        b"ran 0 0 0 1 1\n",
        b"ran 0 4 0\nab",
        b"",
    ] {
        let err = Piped::new(Cursor::new(answer.to_vec()), io::sink())
            .call(&call(&args(&["/bin/tool"])))
            .expect_err("bad answer");
        assert!(
            matches!(
                err.kind(),
                io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof
            ),
            "{answer:?}: {err}"
        );
    }
}

struct Silent(mpsc::Receiver<()>);

impl io::Read for Silent {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        let _ended = self.0.recv();
        Ok(0)
    }
}

#[test]
fn a_host_that_never_answers_fails_the_run_and_names_the_files() {
    for (count, named) in [
        (1usize, "0.toml"),
        (
            12,
            "0.toml, 1.toml, 10.toml, 11.toml, 2.toml, 3.toml, 4.toml, 5.toml, 6.toml, 7.toml and 2 more",
        ),
    ] {
        let root = temp("hosted_hang");
        let names: Vec<String> = (0..count).map(|at| format!("{at}.toml")).collect();
        let mut files: Vec<&str> = names.iter().map(String::as_str).collect();
        files.sort_unstable();
        let sources: Vec<(&str, &str)> = files.iter().map(|name| (*name, "A")).collect();
        let planned = plan(&root, &sources, vec![stage(&files, None)]);
        let (_open, silence) = mpsc::channel();
        let host = Piped::new(BufReader::new(Silent(silence)), io::sink());
        let err =
            execute(&planned, &root, &root, Duration::ZERO, Some(&host)).expect_err("timeout");
        assert_eq!(
            err.0,
            format!("fake: host: tool timed out after 0s on {named}")
        );
    }
}

struct Answering {
    calls: RefCell<Vec<(Vec<OsString>, PathBuf)>>,
}

impl Host for Answering {
    fn call(&self, call: &Call<'_>) -> io::Result<Option<Output>> {
        let (argv, cwd) = (call.argv, call.cwd);
        self.calls
            .borrow_mut()
            .push((argv.to_vec(), cwd.to_owned()));
        Ok(
            (argv.get(1).map(OsString::as_os_str) == Some("hosted".as_ref())).then(|| Output {
                exit: Ok(2),
                stderr: b"from host".to_vec(),
                stdout: argv.get(2).map_or_else(Vec::new, |arg| {
                    arg.to_string_lossy().into_owned().into_bytes()
                }),
            }),
        )
    }
}

#[test]
fn the_host_runs_what_it_answers_and_the_rest_is_spawned() {
    let root = temp("hosted");
    let mut hosted = stage(&["a.toml"], None);
    hosted.checks = vec![step(running(vec![
        fake_tool(),
        "hosted".to_owned(),
        FILES.to_owned(),
    ]))];
    let planned = plan(
        &root,
        &[("a.toml", "lower")],
        vec![hosted, stage(&["a.toml"], None)],
    );
    let host = Answering {
        calls: RefCell::new(Vec::new()),
    };
    let scratch = root.join("scratch");
    fs::create_dir_all(&scratch).expect("scratch parent");
    let capture = execute(&planned, &root, &scratch, time_left(), Some(&host)).expect("execute");
    let runs: Vec<_> = capture
        .runs
        .iter()
        .map(|run| {
            (
                run.code,
                run.stdout.as_slice(),
                run.stderr.starts_with(b"cwd="),
            )
        })
        .collect();
    let sep = MAIN_SEPARATOR;
    let file = format!("{SCRATCH}{sep}a.toml");
    let finding = format!("{file}: lower\n");
    assert_eq!(
        runs,
        [
            (Some(2i32), file.as_bytes(), false),
            (Some(1i32), finding.as_bytes(), true),
        ]
    );
    let calls = host.calls.borrow();
    assert_eq!(calls.len(), 2usize);
    let (hosted_argv, hosted_cwd) = &calls[0];
    assert_eq!(
        Path::new(&hosted_argv[2]).parent(),
        Some(hosted_cwd.as_path())
    );
}

struct Probing {
    lock: PathBuf,
    held: RefCell<Vec<bool>>,
}

impl Host for Probing {
    fn call(&self, _call: &Call<'_>) -> io::Result<Option<Output>> {
        let other = fs::File::open(&self.lock)?;
        self.held.borrow_mut().push(other.try_lock().is_err());
        Ok(None)
    }
}

#[test]
fn a_locked_command_holds_its_lock_beside_the_scratch_while_it_runs() {
    let root = temp("locked");
    let mut locked = stage(&["a.toml"], None);
    locked.checks[0].command.lock = format!("{SCRATCH_PARENT}/held.lock");
    let planned = plan(&root, &[("a.toml", "A")], vec![locked]);
    let scratch = root.join("scratch");
    fs::create_dir_all(&scratch).expect("scratch parent");
    let host = Probing {
        lock: scratch.join("held.lock"),
        held: RefCell::new(Vec::new()),
    };
    let _capture = execute(&planned, &root, &scratch, time_left(), Some(&host)).expect("execute");
    assert_eq!(*host.held.borrow(), [true]);
    let after = fs::File::open(&host.lock).expect("lock file");
    after.try_lock().expect("the lock is released");
}

#[test]
fn the_binary_asks_its_host_on_stdin_and_stdout() {
    let root = temp("hosted_cli");
    let planned = plan(&root, &[("a.toml", "A")], vec![stage(&["a.toml"], None)]);
    let plan_path = root.join("plan.json");
    fs::write(&plan_path, planned.to_json()).expect("plan");
    let capture_path = root.join("capture.json");
    let mut child = dx_test_scratch::KillOnDrop::new(
        Command::new(dx_testing::env_file("DX_QUALITY_EXEC"))
            .arg("--hosted")
            .arg("--plan")
            .arg(&plan_path)
            .arg("--capture")
            .arg(&capture_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn quality_exec"),
    );
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"spawn\n")
        .expect("answer");
    let mut asked = String::new();
    let _read = child
        .stdout
        .take()
        .expect("stdout")
        .read_to_string(&mut asked)
        .expect("read");
    assert!(child.wait().expect("wait").success());
    let call: serde_json::Value = serde_json::from_str(&asked).expect("one call");
    assert_eq!(call["argv"][0], fake_tool().as_str());
    let capture = Capture::from_json(&fs::read(&capture_path).expect("capture")).expect("parse");
    assert_eq!(capture.runs.len(), 1usize);
}
