use super::{plan, running, stage, step, temp};
use crate::engine::execute;
use crate::host::{Host, Piped};
use crate::schema::{Capture, FILES, SCRATCH};
use crate::spawn::Output;
use core::cell::RefCell;
use core::time::Duration;
use dx_testing::fake_tool;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Cursor, Read as _, Write as _};
use std::path::MAIN_SEPARATOR;
use std::process::{Command, Stdio};

fn args(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

#[test]
fn a_ran_answer_is_the_tool_output() {
    let mut sent = Vec::new();
    let out = Piped::new(Cursor::new(b"ran 3 2 1\nabe".to_vec()), &mut sent)
        .call(&args(&["/bin/tool", "a \"b\""]))
        .expect("call")
        .expect("ran");
    assert_eq!(out.code, Some(3i32));
    assert_eq!(out.stdout, b"ab");
    assert_eq!(out.stderr, b"e");
    assert_eq!(
        String::from_utf8(sent).expect("utf8"),
        "{\"argv\":[\"/bin/tool\",\"a \\\"b\\\"\"]}\n"
    );
}

#[test]
fn a_spawn_answer_leaves_the_tool_to_be_spawned() {
    let answer = Piped::new(Cursor::new(b"spawn\n".to_vec()), io::sink())
        .call(&args(&["/bin/tool"]))
        .expect("call");
    assert!(answer.is_none(), "{answer:?}");
}

#[test]
fn a_bad_or_short_answer_is_an_error() {
    for answer in [&b"what\n"[..], b"ran x 0 0\n", b"ran 0 4 0\nab", b""] {
        let err = Piped::new(Cursor::new(answer.to_vec()), io::sink())
            .call(&args(&["/bin/tool"]))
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

struct Answering {
    calls: RefCell<Vec<Vec<OsString>>>,
}

impl Host for Answering {
    fn call(&self, argv: &[OsString]) -> io::Result<Option<Output>> {
        self.calls.borrow_mut().push(argv.to_vec());
        Ok(
            (argv.get(1).map(OsString::as_os_str) == Some("hosted".as_ref())).then(|| Output {
                code: Some(7),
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
    let capture = execute(
        &planned,
        &root,
        &scratch,
        Duration::from_secs(60),
        Some(&host),
    )
    .expect("execute");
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
            (Some(7i32), file.as_bytes(), false),
            (Some(1i32), finding.as_bytes(), true),
        ]
    );
    assert_eq!(host.calls.borrow().len(), 2usize);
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
            .arg("quality_exec")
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
