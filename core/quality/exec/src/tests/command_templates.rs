use super::{command, plan, run_plan, running, stage, step, temp};
use crate::execute;
use crate::schema::{Convergence, EXECROOT, SCRATCH, SCRATCH_JSON, SCRATCH_PARENT, Step};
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
fn a_check_fails_on_a_code_outside_its_result_codes_a_signal_or_a_jvm_that_did_not_start() {
    let mut cases = vec![
        (Vec::new(), "check", "low", Ok(Some(1i32))),
        (Vec::new(), "error", "UP", Ok(Some(70i32))),
        (vec![0, 1], "check", "low", Ok(Some(1i32))),
        (vec![0, 1], "check", "UP", Ok(Some(0i32))),
        (
            vec![0, 1],
            "error",
            "UP",
            Err(r#"fake: check exited 70, not a result code [0, 1]: {"error": "boom"}"#),
        ),
        (
            Vec::new(),
            "jvm",
            "UP",
            Err(
                "fake: the JVM did not start: Error occurred during initialization of VM\nUnable to load lib/modules",
            ),
        ),
    ];
    if cfg!(unix) {
        cases.push((
            Vec::new(),
            "abort",
            "UP",
            Err("fake: check was killed by a signal"),
        ));
    }
    for (result_codes, mode, text, want) in cases {
        let root = temp(&format!("tool_error_{mode}_{text}_{}", result_codes.len()));
        let mut only = stage(&["a.toml"], None);
        only.checks = vec![Step {
            result_codes,
            ..step(command(mode))
        }];
        let planned = plan(&root, &[("a.toml", text)], vec![only]);
        let scratch = root.join("scratch");
        fs::create_dir_all(&scratch).expect("scratch parent");
        let got = execute(&planned, &root, &scratch, dx_test_wait::time_left(), None)
            .map(|capture| capture.runs.iter().map(|run| run.code).collect::<Vec<_>>())
            .map_err(|err| err.0);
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
