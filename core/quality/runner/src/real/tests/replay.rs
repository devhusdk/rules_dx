use super::super::split::Replay;
use alloc::collections::BTreeMap;
use quality_exec::schema::{EXECROOT, Run, SCRATCH};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::Path;

#[test]
fn replay_restores_every_root_a_capture_names_by_token() {
    let scratch = dx_test_scratch::tempdir("replay-roots");
    let root = scratch.path().to_str().expect("utf8").to_owned();
    let cwd = env::current_dir().expect("cwd");
    let exec_root = cwd.to_str().expect("utf8");
    let mut run = Run {
        args: vec![format!("{SCRATCH}/a.txt")],
        code: Some(1i32),
        ..Run::default()
    };
    run.stdout =
        format!("{SCRATCH}/a.txt uses {EXECROOT}/bin/tool in ${{short_tmp}}/s\n").into_bytes();
    run.stderr = br#"{"jar":"${execroot_json}/x.jar"}"#.to_vec();
    run.files = BTreeMap::from([(
        format!("{SCRATCH}/out/report.json"),
        format!("{EXECROOT}/lib {SCRATCH}/a.txt").into_bytes(),
    )]);
    let mut replay = Replay::new(vec![run]);
    let argv = [
        OsString::from("tool"),
        OsString::from(format!("{root}/a.txt")),
    ];
    let out = replay
        .next("tool", &argv, scratch.path())
        .expect("replayed");
    assert_eq!(out.code, Some(1i32));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        format!("{root}/a.txt uses {exec_root}/bin/tool in {root}/s\n")
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!("{{\"jar\":\"{}/x.jar\"}}", exec_root.replace('\\', "\\\\"))
    );
    assert_eq!(
        fs::read_to_string(scratch.path().join("out").join("report.json")).expect("restored"),
        format!("{exec_root}/lib {root}/a.txt")
    );
    replay.finish("//pkg:lint").expect("every run parsed");
}

#[test]
fn replay_batches_refuse_a_run_that_checks_none_of_the_next_files() {
    let scratch = dx_test_scratch::tempdir("replay-batches");
    let first = scratch.path().join("a.txt");
    let second = scratch.path().join("b.txt");
    // The run has to name the first file as the host spells its path.
    let checked = Path::new(SCRATCH).join("a.txt");
    let replay = Replay::new(vec![
        Run {
            args: vec![checked.to_str().expect("utf8").to_owned()],
            ..Run::default()
        },
        Run {
            args: vec![format!("{SCRATCH}/c.txt")],
            ..Run::default()
        },
    ]);
    let error = replay
        .batches("tool", scratch.path(), &[first.as_path(), second.as_path()])
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        r#"tool execution failed for tool: capture run ["${scratch}/c.txt"] checks none of the next files"#
    );
}
