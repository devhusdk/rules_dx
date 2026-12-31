use super::{command, plan, run_plan, running, stage, step, temp};
use crate::execute;
use crate::schema::{
    Convergence, EXECROOT, Globs, Report, Results, SCRATCH, SCRATCH_JSON, SCRATCH_PARENT, Step,
};
use dx_testing::fake_tool;
use std::fs;
use std::path::MAIN_SEPARATOR;

#[test]
fn check_only_records_the_run_with_scratch_tokens() {
    let root = temp("check_only");
    let plan = plan(
        &root,
        &[("a/x.toml", "low"), ("b.toml", "UP")],
        vec![stage(&["a/x.toml", "b.toml"], None)],
    );
    let capture = run_plan(&root, &plan);
    assert_eq!(capture.convergence, Convergence::Stable);
    assert_eq!(capture.rounds, 1);
    assert!(capture.changed.is_empty());
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    assert_eq!(run.code, Some(1i32));
    assert!(!run.optional);
    let sep = MAIN_SEPARATOR;
    let expected = |rel: &str| format!("{SCRATCH}{sep}{}", rel.replace('/', &sep.to_string()));
    assert_eq!(
        run.args,
        vec!["check".to_owned(), expected("a/x.toml"), expected("b.toml")]
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        format!("{}: lower\n", expected("a/x.toml"))
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stderr).trim_end(),
        format!("cwd={SCRATCH}")
    );
}

#[test]
fn relative_names_start_at_the_working_directory() {
    let root = temp("relative_names");
    let mut only = stage(&["a/[x].toml", "a/y.toml"], None);
    let mut check = command("check");
    check.cwd = "a".to_owned();
    check.globs = Globs::Relative;
    only.checks = vec![step(check)];
    let sources = [("a/[x].toml", "UP"), ("a/y.toml", "UP")];
    let capture = run_plan(&root, &plan(&root, &sources, vec![only]));
    assert_eq!(capture.runs[0].args, ["check", "[x].toml", "y.toml"]);
}

#[test]
fn a_check_that_crashed_fails_the_plan() {
    let results = |codes: &[i32], report| Results {
        codes: codes.to_vec(),
        phrases: Vec::new(),
        report,
    };
    let mut cases = vec![
        (results(&[], Report::None), "check", "UP", Ok(Some(0i32))),
        (
            results(&[0, 70], Report::None),
            "error",
            "UP",
            Ok(Some(70i32)),
        ),
        (
            results(&[0, 1], Report::None),
            "check",
            "low",
            Ok(Some(1i32)),
        ),
        (
            results(&[0, 1], Report::Files),
            "check",
            "low",
            Ok(Some(1i32)),
        ),
        (
            results(&[0, 1], Report::Files),
            "check",
            "UP",
            Ok(Some(0i32)),
        ),
        (
            results(&[0, 70], Report::Json),
            "error",
            "UP",
            Ok(Some(70i32)),
        ),
        (
            results(&[0, 2], Report::Files),
            "quote",
            "UP",
            Ok(Some(2i32)),
        ),
        (
            results(&[0, 1], Report::None),
            "error",
            "UP",
            Err(
                r#"fake: check exited 70, not a result code [0, 1] (config fake.cfg): {"error": "boom"}"#,
            ),
        ),
        (
            results(&[0, 70], Report::Files),
            "error",
            "UP",
            Err(r#"fake: check exited 70 without a report (config fake.cfg): {"error": "boom"}"#),
        ),
        (
            results(&[], Report::None),
            "jvm",
            "UP",
            Err(
                "fake: the JVM did not start (config fake.cfg): Error occurred during initialization of VM\nUnable to load lib/modules",
            ),
        ),
        (
            results(&[], Report::None),
            "launcher",
            "UP",
            Err(
                "fake: the JVM did not start (config fake.cfg): Error: Could not find or load main class org.apache.avro.tool.Main",
            ),
        ),
    ];
    for (mode, want) in [
        (
            "panic",
            "fake: check crashed in the Go runtime (config fake.cfg): panic: boom\n\ngoroutine 1 [running]:\nmain.main()",
        ),
        (
            "fatal",
            "fake: check crashed in the Go runtime (config fake.cfg): fatal error: out of memory\n\nruntime stack:\nruntime.throw()",
        ),
    ] {
        cases.push((results(&[0, 2], Report::None), mode, "UP", Err(want)));
    }
    if cfg!(unix) {
        cases.push((
            results(&[], Report::None),
            "abort",
            "UP",
            Err("fake: check was killed by signal 6 (SIGABRT) (config fake.cfg)"),
        ));
        cases.push((
            results(&[], Report::None),
            "killed",
            "UP",
            Err("fake: check exited 137, signal 9 (SIGKILL), not a result code [] (config fake.cfg)"),
        ));
        cases.push((
            results(&[0, 1], Report::None),
            "killed",
            "UP",
            Err(
                "fake: check exited 137, signal 9 (SIGKILL), not a result code [0, 1] (config fake.cfg)",
            ),
        ));
    }
    for (index, (step_results, mode, text, want)) in cases.into_iter().enumerate() {
        let root = temp(&format!("check_crash_{index}"));
        let mut only = stage(&["a.toml"], None);
        only.config = Some("fake.cfg".to_owned());
        only.checks = vec![Step {
            results: step_results,
            ..step(command(mode))
        }];
        let planned = plan(&root, &[("a.toml", text)], vec![only]);
        let scratch = root.join("scratch");
        fs::create_dir_all(&scratch).expect("scratch parent");
        let got = execute(&planned, &root, &scratch, dx_test_wait::time_left(), None)
            .map(|capture| capture.runs.iter().map(|run| run.code).collect::<Vec<_>>())
            .map_err(|err| err.0.replace(" (core dumped)", ""));
        let wanted = want.map(|code| vec![code]).map_err(str::to_owned);
        assert_eq!(got, wanted, "{mode} on {text}");
        assert_eq!(
            fs::read_dir(&scratch).expect("scratch parent").count(),
            0,
            "{mode} removes its scratch"
        );
    }
}

#[test]
fn env_templates_expand_the_scratch_root() {
    let root = temp("env_template");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(running(vec![
        fake_tool(),
        "env".to_owned(),
        "TMPDIR".to_owned(),
    ]))];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim_end(), SCRATCH);
}

#[test]
fn env_templates_expand_the_exec_root() {
    let root = temp("env_execroot");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![fake_tool(), "env".to_owned(), "TEXMFCNF".to_owned()]);
    let web2c = format!("{EXECROOT}{MAIN_SEPARATOR}tex{MAIN_SEPARATOR}web2c");
    check.env.push(("TEXMFCNF".to_owned(), web2c.clone()));
    let mut printing = step(check);
    printing.stdout_to = Some(format!("{EXECROOT}{MAIN_SEPARATOR}printed.txt").into());
    only.checks = vec![printing];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    assert_eq!(
        fs::read_to_string(root.join("printed.txt"))
            .expect("printed")
            .trim_end(),
        root.join("tex").join("web2c").to_str().expect("utf8")
    );
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim_end(), web2c);
}

#[test]
fn argv_templates_expand_the_exec_root() {
    let root = temp("argv_execroot");
    fs::write(root.join("probe.toml"), "low").expect("probe");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(running(vec![
        fake_tool(),
        "check".to_owned(),
        format!("{EXECROOT}{MAIN_SEPARATOR}probe.toml"),
    ]))];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    let probe = format!("{EXECROOT}{MAIN_SEPARATOR}probe.toml");
    assert_eq!(run.args, vec!["check".to_owned(), probe.clone()]);
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        format!("{probe}: lower\n")
    );
}

#[test]
fn a_command_makes_its_dirs_and_files_before_every_spawn() {
    let root = temp("make");
    let sep = MAIN_SEPARATOR;
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        fake_tool(),
        "stat".to_owned(),
        format!("{SCRATCH}{sep}a{sep}b"),
        format!("{SCRATCH}{sep}c{sep}d.txt"),
        format!("{SCRATCH_PARENT}{sep}beside"),
    ]);
    check.make_dirs = vec![
        format!("{SCRATCH}{sep}a{sep}b"),
        format!("{SCRATCH_PARENT}{sep}beside"),
    ];
    check.make_files = vec![(
        format!("{SCRATCH}{sep}c{sep}d.txt"),
        format!("at {SCRATCH} in json {SCRATCH_JSON}"),
    )];
    only.checks = vec![step(check)];
    let parent = root.join("scratch");
    fs::create_dir_all(&parent).expect("scratch parent");
    let planned = plan(&root, &[("a.toml", "x")], vec![only]);
    let capture =
        { execute(&planned, &root, &parent, dx_test_wait::time_left(), None).expect("execute") };
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    let json = if sep == '\\' { SCRATCH_JSON } else { SCRATCH };
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        format!("dir\nat {SCRATCH} in json {json}\ndir\n")
    );
    assert!(parent.join("beside").is_dir());
}
