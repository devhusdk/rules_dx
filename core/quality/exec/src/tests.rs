use crate::engine::{ExecError, file_units, without_verbatim};
use crate::schema::{
    Capture, Command, Convergence, EXECROOT, FILE_DIRS, FILES, FILES_JOINED, Fix, FixGroup,
    PathTool, Plan, Rendered, Run, Runfiles, SCHEMA_VERSION, SCRATCH, SCRATCH_JSON, SCRATCH_PARENT,
    SCRATCH_URL, Stage, Step,
};
use crate::scratch::Scratch;
#[cfg(unix)]
use crate::scratch::{SHORT_PREFIX, ShortTmp};
use crate::{
    Root, detokenized, execute, expanded, file_url, launcher, quoted_parent_dirs, run_cli,
    scrubbed, spawn, tokenized,
};
use alloc::collections::BTreeMap;
use core::iter;
use core::time::Duration;
use std::env::{self, consts::EXE_SUFFIX};
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

const DIRTY_NOTEBOOK: &str = "{\n \"cells\": [\n  {\n   \"cell_type\": \"code\",\n   \"execution_count\": 3,\n   \"metadata\": {},\n   \"outputs\": [{\"name\": \"stdout\", \"output_type\": \"stream\", \"text\": [\"hi\"]}],\n   \"source\": [\"x=1\"]\n  }\n ],\n \"metadata\": {},\n \"nbformat\": 4,\n \"nbformat_minor\": 5\n}\n";
#[cfg(unix)]
const SOCKET_PATH_LIMIT: usize = 104;
#[cfg(unix)]
const SOCKET_NAME: &str = "/plugin1234567890123";

type TokenCase<'case> = (
    &'case [Root<'case>],
    &'case [Root<'case>],
    &'case str,
    &'case str,
    &'case str,
);

fn joined(base: &Path, parts: &[&str]) -> PathBuf {
    parts
        .iter()
        .fold(base.to_owned(), |path, part| path.join(part))
}

fn fake_tool() -> String {
    let rel = env::var("DX_FAKE_TOOL").expect("DX_FAKE_TOOL");
    env::current_dir()
        .expect("cwd")
        .join(rel)
        .to_str()
        .expect("utf8")
        .to_owned()
}

pub(crate) fn temp(name: &str) -> PathBuf {
    let base = env::var_os("TEST_TMPDIR").map_or_else(env::temp_dir, PathBuf::from);
    let dir = base.join(name);
    drop(fs::remove_dir_all(&dir));
    fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn command(mode: &str) -> Command {
    Command {
        argv: vec![fake_tool(), mode.to_owned(), FILES.to_owned()],
        argv_limit: Some(32_000),
        cwd: String::new(),
        env: vec![("TMPDIR".to_owned(), SCRATCH.to_owned())],
        inherit: vec!["SystemRoot".to_owned()],
        make_archives: Vec::new(),
        make_copies: Vec::new(),
        make_dirs: Vec::new(),
        make_extracts: Vec::new(),
        make_files: Vec::new(),
        outputs: Vec::new(),
        path_tools: Vec::new(),
        runfiles: Runfiles::None,
        scrub: Vec::new(),
        short_tmp: false,
        resolve_program: false,
        resolve_args: Vec::new(),
    }
}

fn running(argv: Vec<String>) -> Command {
    Command {
        argv,
        ..command("check")
    }
}

fn step(command: Command) -> Step {
    Step {
        command,
        if_ok: false,
        optional: false,
        rendered: None,
        result_codes: Vec::new(),
        stdout_to: None,
    }
}

fn stage(files: &[&str], fix: Option<Fix>) -> Stage {
    Stage {
        checks: vec![step(command("check"))],
        check_budget: None,
        files: files.iter().map(|&file| file.to_owned()).collect(),
        fix,
        per_file_on_failure: false,
        placeholders: Vec::new(),
        tool: "fake".to_owned(),
        tool_files: Vec::new(),
    }
}

fn fix(mode: &str, batch_budget: u64) -> Fix {
    Fix {
        accept: vec![0],
        batch_budget,
        cell_sources: false,
        command: command(mode),
        crash: Vec::new(),
        groups: Vec::new(),
        match_newlines: false,
        outputs_only: false,
        quiet_stderr: false,
    }
}

fn plan(root: &Path, texts: &[(&str, &str)], stages: Vec<Stage>) -> Plan {
    let mut sources = BTreeMap::new();
    for &(rel, text) in texts {
        let path = root.join("src").join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, text).expect("write source");
        drop(sources.insert(rel.to_owned(), path.to_str().expect("utf8").to_owned()));
    }
    Plan {
        context: BTreeMap::new(),
        max_rounds: 4,
        sources,
        stages,
    }
}

fn run_plan(root: &Path, plan: &Plan) -> Capture {
    let scratch = root.join("scratch");
    fs::create_dir_all(&scratch).expect("scratch parent");
    let capture = { execute(plan, root, &scratch, Duration::from_secs(60)).expect("execute") };
    assert_eq!(
        fs::read_dir(&scratch).expect("scratch parent").count(),
        0,
        "every scratch is removed"
    );
    capture
}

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
fn a_check_fails_on_a_code_outside_its_result_codes_or_a_signal() {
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
        let got = execute(&planned, &root, &scratch, Duration::from_secs(60))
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
    printing.stdout_to = Some(format!("{EXECROOT}{MAIN_SEPARATOR}printed.txt"));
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
    let capture = { execute(&planned, &root, &parent, Duration::from_secs(60)).expect("execute") };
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

#[test]
fn a_match_newlines_fix_keeps_a_file_without_carriage_returns_without_them() {
    for (before, kept) in [("a\nb\n", "a\nb\n"), ("a\r\nb\n", "a\r\nb\r\n")] {
        let root = temp("newlines");
        let mut crlf = fix("crlf", 24_000);
        crlf.match_newlines = true;
        let mut only = stage(&["a.toml"], Some(crlf));
        only.checks = Vec::new();
        let capture = run_plan(&root, &plan(&root, &[("a.toml", before)], vec![only]));
        let want = if kept == before {
            BTreeMap::new()
        } else {
            BTreeMap::from([("a.toml".to_owned(), kept.to_owned())])
        };
        assert_eq!(capture.changed, want, "{before:?}");
    }
}

fn noisy_fix_run(mode: &str, quiet: bool, crash: &[&str]) -> Result<Capture, ExecError> {
    let root = temp(&format!("{mode}_{quiet}"));
    let mut noisy = fix(mode, 24_000);
    noisy.quiet_stderr = quiet;
    noisy.crash = crash.iter().map(|&pattern| pattern.to_owned()).collect();
    let mut only = stage(&["a.toml"], Some(noisy));
    only.checks = Vec::new();
    let planned = plan(&root, &[("a.toml", "low")], vec![only]);
    execute(&planned, &root, &root, Duration::from_secs(60))
}

#[test]
fn a_quiet_stderr_fix_keeps_the_file_when_the_fixer_writes_to_stderr() {
    let loud = noisy_fix_run("noisy", false, &[]).expect("loud fix");
    assert_eq!(
        loud.changed,
        BTreeMap::from([("a.toml".to_owned(), "LOW".to_owned())])
    );
    let quiet = noisy_fix_run("noisy", true, &[]).expect("quiet fix");
    assert_eq!(quiet.changed, BTreeMap::new());
    let silent = noisy_fix_run("upper", true, &[]).expect("silent fix");
    assert_eq!(
        silent.changed,
        BTreeMap::from([("a.toml".to_owned(), "LOW".to_owned())])
    );
}

#[test]
fn a_crash_pattern_fails_the_stage_with_the_matching_stderr_line() {
    let err =
        noisy_fix_run("crash", false, &["* never *", "# errors occurred:"]).expect_err("crash");
    assert_eq!(err.0, "fake: fixer crashed: 3 errors occurred:");
    let wildcard =
        noisy_fix_run("crash", false, &["*cop was inspecting *"]).expect_err("wildcard crash");
    assert_eq!(
        wildcard.0,
        "fake: fixer crashed: An error occurred while Style/Foo cop was inspecting a.toml."
    );
    let unmatched = noisy_fix_run("crash", false, &["# error occurred:", "1 errors occurred:"])
        .expect("no pattern matches");
    assert_eq!(unmatched.changed, BTreeMap::new());
}

#[test]
fn path_tools_become_wrappers_on_a_path_that_replaces_any_other() {
    let root = temp("path_tools");
    let mut only = stage(&["a.toml"], None);
    let wrapper = |name: &str| {
        if cfg!(windows) {
            format!("{name}.cmd")
        } else {
            name.to_owned()
        }
    };
    let mut check = running(vec![
        fake_tool(),
        "path-run".to_owned(),
        wrapper("first"),
        wrapper("second"),
    ]);
    check.env.push(("PATH".to_owned(), "/ambient".to_owned()));
    let first = PathTool {
        name: "first".to_owned(),
        binary: fake_tool(),
        args: vec!["env".to_owned()],
        ..PathTool::default()
    };
    let second = PathTool {
        name: "second".to_owned(),
        binary: fake_tool(),
        args: vec!["env".to_owned(), "PATH".to_owned()],
        ..PathTool::default()
    };
    check.path_tools = vec![first, second];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    assert_eq!(run.code, Some(0));
    let out = String::from_utf8_lossy(&run.stdout);
    let (path, rest) = out.split_once('|').expect("path");
    assert!(
        path.ends_with("dx-path-tools") && env::split_paths(path).count() == 1usize,
        "{path}"
    );
    assert_eq!(rest.trim(), "");
}

#[test]
fn a_fix_is_captured_and_checked_again() {
    let root = temp("fix");
    let plan = plan(
        &root,
        &[("a.toml", "low"), ("b.toml", "UP")],
        vec![stage(&["a.toml", "b.toml"], Some(fix("upper", 24_000)))],
    );
    let capture = run_plan(&root, &plan);
    assert_eq!(capture.convergence, Convergence::Stable);
    assert_eq!(capture.rounds, 2);
    assert_eq!(
        capture.changed,
        BTreeMap::from([("a.toml".to_owned(), "LOW".to_owned())])
    );
    let codes: Vec<Option<i32>> = capture.runs.iter().map(|run| run.code).collect();
    assert_eq!(codes, vec![Some(1i32), Some(0i32)]);
}

#[test]
fn a_fix_that_flips_back_is_an_oscillation() {
    let root = temp("flip");
    let plan = plan(
        &root,
        &[("a.toml", "A")],
        vec![stage(&["a.toml"], Some(fix("flip", 24_000)))],
    );
    let capture = run_plan(&root, &plan);
    assert_eq!(capture.convergence, Convergence::Oscillation);
    assert_eq!(capture.rounds, 2);
    assert!(capture.changed.is_empty());
}

#[test]
fn a_rejected_batch_retries_each_file_alone() {
    let root = temp("single");
    let plan = plan(
        &root,
        &[("a.toml", "a"), ("b.toml", "b")],
        vec![stage(&["a.toml", "b.toml"], Some(fix("single", 24_000)))],
    );
    let capture = run_plan(&root, &plan);
    assert_eq!(
        capture.changed,
        BTreeMap::from([
            ("a.toml".to_owned(), "A".to_owned()),
            ("b.toml".to_owned(), "B".to_owned())
        ])
    );
}

#[test]
fn each_fix_group_takes_only_the_batch_files_it_names() {
    let root = temp("groups");
    let mut grouped = fix("upper", 24_000);
    grouped.groups = vec![
        FixGroup {
            command: command("upper"),
            files: vec!["a.toml".to_owned()],
        },
        FixGroup {
            command: command("single"),
            files: vec!["b.toml".to_owned(), "c.toml".to_owned()],
        },
    ];
    let names = ["a.toml", "b.toml", "c.toml", "d.toml"];
    let capture = run_plan(
        &root,
        &plan(
            &root,
            &[
                ("a.toml", "a"),
                ("b.toml", "b"),
                ("c.toml", "c"),
                ("d.toml", "d"),
            ],
            vec![stage(&names, Some(grouped))],
        ),
    );
    assert_eq!(
        capture.changed,
        BTreeMap::from([
            ("a.toml".to_owned(), "A".to_owned()),
            ("b.toml".to_owned(), "B".to_owned()),
            ("c.toml".to_owned(), "C".to_owned()),
        ])
    );
}

#[test]
fn a_zero_budget_spawns_one_file_at_a_time() {
    let root = temp("budget");
    let mut only = stage(&["a.toml", "b.toml"], Some(fix("single", 0)));
    only.fix.as_mut().expect("fix").accept = vec![0i32];
    let capture = run_plan(
        &root,
        &plan(&root, &[("a.toml", "a"), ("b.toml", "b")], vec![only]),
    );
    assert_eq!(capture.changed.len(), 2);
}

#[test]
fn per_file_on_failure_adds_optional_runs() {
    let root = temp("per_file");
    let mut only = stage(&["a.toml", "b.toml"], None);
    only.per_file_on_failure = true;
    let capture = run_plan(
        &root,
        &plan(&root, &[("a.toml", "a"), ("b.toml", "B")], vec![only]),
    );
    let optional: Vec<(bool, Option<i32>)> = capture
        .runs
        .iter()
        .map(|run| (run.optional, run.code))
        .collect();
    assert_eq!(
        optional,
        vec![(false, Some(1i32)), (true, Some(1i32)), (true, Some(0i32))]
    );
}

#[test]
fn a_check_budget_splits_the_check_into_batches_in_path_order() {
    let root = temp("check_batches");
    let mut only = stage(&["c.toml", "a.toml", "b.toml"], None);
    only.check_budget = Some(0);
    only.per_file_on_failure = true;
    let capture = run_plan(
        &root,
        &plan(
            &root,
            &[("a.toml", "a"), ("b.toml", "B"), ("c.toml", "c")],
            vec![only],
        ),
    );
    let sep = MAIN_SEPARATOR;
    let runs: Vec<(Vec<String>, Option<i32>, bool)> = capture
        .runs
        .iter()
        .map(|run| (run.args.clone(), run.code, run.optional))
        .collect();
    let batch = |rel: &str, code: i32| {
        (
            vec!["check".to_owned(), format!("{SCRATCH}{sep}{rel}")],
            Some(code),
            false,
        )
    };
    assert_eq!(
        runs,
        vec![
            batch("a.toml", 1i32),
            batch("b.toml", 0i32),
            batch("c.toml", 1i32)
        ]
    );
}

#[test]
fn file_dirs_expand_to_the_parents_of_each_spawn() {
    let root = temp("file_dirs");
    let mut only = stage(&["a/x.toml", "a/y.toml", "b.toml"], None);
    only.checks = vec![step(running(vec![
        fake_tool(),
        "args".to_owned(),
        format!("src = [{FILE_DIRS}]"),
        FILES.to_owned(),
    ]))];
    let texts = [("a/x.toml", "x"), ("a/y.toml", "y"), ("b.toml", "b")];
    let sep = MAIN_SEPARATOR;
    let scratch = |rel: &str| format!("{SCRATCH}{sep}{}", rel.replace('/', &sep.to_string()));
    let whole = run_plan(&root, &plan(&root, &texts, vec![only]));
    let [ref run] = *whole.runs.as_slice() else {
        panic!("one run: {:?}", whole.runs)
    };
    assert_eq!(
        run.args,
        vec![
            "args".to_owned(),
            format!("src = ['{SCRATCH}', '{}']", scratch("a")),
            scratch("a/x.toml"),
            scratch("a/y.toml"),
            scratch("b.toml"),
        ]
    );
}

#[test]
fn joined_files_expand_inside_one_element_with_their_separator() {
    let root = temp("files_joined");
    let mut only = stage(&["a.toml", "b.toml"], None);
    only.checks = vec![step(running(vec![
        fake_tool(),
        "args".to_owned(),
        format!("--input={FILES_JOINED},}}!"),
    ]))];
    let texts = [("a.toml", "a"), ("b.toml", "b")];
    let capture = run_plan(&root, &plan(&root, &texts, vec![only]));
    let sep = MAIN_SEPARATOR;
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    assert_eq!(
        run.args,
        vec![
            "args".to_owned(),
            format!("--input={SCRATCH}{sep}a.toml,{SCRATCH}{sep}b.toml!"),
        ]
    );
}

#[test]
fn a_file_counts_its_listed_directory_against_the_budget() {
    let file = "/r/a/x.toml";
    let alone = file.len() + 1;
    assert_eq!(file_units(file, false), (alone, alone));
    let listed = alone + "'/r/a', ".len() + 1;
    assert_eq!(file_units(file, true), (listed, listed));
}

#[test]
fn quoted_parent_dirs_are_sorted_unique_and_literal_unless_quoted() {
    let files = [
        Path::new("/s/it's \"q\"/w.py"),
        Path::new("/s/b/x.py"),
        Path::new("top.py"),
        Path::new("/s/b/z.py"),
    ];
    assert_eq!(
        quoted_parent_dirs(files),
        Some(r#"'/s/b', "/s/it's \"q\"""#.to_owned())
    );
    assert_eq!(quoted_parent_dirs([Path::new("top.py")]), None);
}

#[test]
fn a_check_budget_keeps_files_that_fit_in_one_spawn() {
    let root = temp("check_one_batch");
    let mut only = stage(&["a.toml", "b.toml"], None);
    only.check_budget = Some(24_000);
    let capture = run_plan(
        &root,
        &plan(&root, &[("a.toml", "a"), ("b.toml", "B")], vec![only]),
    );
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    assert_eq!(run.args.len(), 3usize);
}

#[test]
fn context_and_tool_files_are_staged() {
    let root = temp("context");
    let config = root.join("taplo.toml");
    fs::write(&config, "cfg").expect("config");
    let schema = root.join("schema.json");
    fs::write(&schema, "s").expect("schema");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(running(vec![
        fake_tool(),
        "check".to_owned(),
        "${scratch}/cfg/taplo.toml".to_owned(),
        "${scratch}/schema.json".to_owned(),
    ]))];
    only.tool_files = vec![(
        "cfg/taplo.toml".to_owned(),
        config.to_str().expect("utf8").to_owned(),
    )];
    let mut planned = plan(&root, &[("a.toml", "A")], vec![only]);
    drop(planned.context.insert(
        "schema.json".to_owned(),
        schema.to_str().expect("utf8").to_owned(),
    ));
    let capture = run_plan(&root, &planned);
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    assert_eq!(
        run.code,
        Some(1i32),
        "both staged files hold lowercase text"
    );
}

#[test]
fn a_missing_source_is_an_error() {
    let root = temp("missing");
    let mut planned = plan(&root, &[("a.toml", "A")], vec![stage(&["a.toml"], None)]);
    drop(planned.sources.insert(
        "gone.toml".to_owned(),
        root.join("gone").to_str().expect("utf8").to_owned(),
    ));
    let err = { execute(&planned, &root, &root, Duration::from_secs(60)).expect_err("missing") };
    assert!(err.0.contains("gone.toml"));
}

#[test]
fn a_hung_tool_times_out() {
    let root = temp("timeout");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(running(vec![fake_tool(), "sleep".to_owned()]))];
    let planned = plan(&root, &[("a.toml", "A")], vec![only]);
    let err = { execute(&planned, &root, &root, Duration::from_millis(50)).expect_err("timeout") };
    assert_eq!(err.0, "fake: spawn: tool timed out after 0s");
}

#[test]
fn a_failed_run_leaves_no_scratch_behind() {
    let root = temp("leak");
    let parent = root.join("parent");
    fs::create_dir_all(&parent).expect("parent");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(running(vec![fake_tool(), "sleep".to_owned()]))];
    let planned = plan(&root, &[("a.toml", "A")], vec![only]);
    let _err = execute(&planned, &root, &parent, Duration::from_millis(50)).expect_err("timeout");
    let left: Vec<_> = fs::read_dir(&parent).expect("read").collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_timeout_kills_the_grandchild_that_holds_stdout_open() {
    let root = temp("tree");
    let argv = [OsString::from(fake_tool()), OsString::from("spawn")];
    let env: Vec<(OsString, OsString)> = env::var_os("SystemRoot")
        .map(|value| (OsString::from("SystemRoot"), value))
        .into_iter()
        .collect();
    let err = { spawn::run(&argv, &root, &env, Duration::from_millis(200)).expect_err("timeout") };
    assert_eq!(err.kind(), ErrorKind::TimedOut);
}

#[test]
fn scratch_resolve_rejects_escapes_and_normalizes_dots() {
    let root = temp("resolve");
    let scratch = Scratch::create(&root).expect("scratch");
    for bad in [
        "",
        "../x",
        "a\\b",
        "/abs",
        "a\0b",
        "..",
        "a/../../x",
        "a/b/../../../x",
    ] {
        assert!(scratch.resolve(Path::new(bad)).is_err(), "{bad:?}");
    }
    for (rel, want) in [
        ("a/b.toml", "a/b.toml"),
        ("a/b/../c.rs", "a/c.rs"),
        ("./a.rs", "a.rs"),
        ("a/b/", "a/b"),
        ("a/..", ""),
    ] {
        assert_eq!(
            scratch.resolve(Path::new(rel)).expect(rel),
            scratch.root().join(want),
            "{rel}"
        );
    }
    scratch.close().expect("close");
}

#[test]
fn scratch_names_are_distinct_prefixed_and_under_the_parent() {
    let root = temp("names");
    let canonical = root.canonicalize().expect("canonical parent");
    let scratches: Vec<Scratch> = iter::repeat_with(|| Scratch::create(&root).expect("scratch"))
        .take(64)
        .collect();
    let mut roots: Vec<PathBuf> = scratches
        .iter()
        .map(|scratch| scratch.root().to_owned())
        .collect();
    for scratch_root in &roots {
        let resolved = scratch_root.canonicalize().expect("canonical scratch");
        assert!(
            resolved.starts_with(&canonical),
            "{resolved:?} under {canonical:?}"
        );
        let name = scratch_root.file_name().expect("name").to_string_lossy();
        assert!(name.starts_with("dx-scratch-"), "{name}");
    }
    roots.sort();
    roots.dedup();
    assert_eq!(roots.len(), 64, "every scratch claims a distinct tree");
}

#[test]
fn scratch_create_reports_an_unusable_parent() {
    let root = temp("missing_parent");
    let err = Scratch::create(&root.join("absent").join("child")).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);
}

#[test]
fn scratch_close_removes_the_tree_and_surfaces_errors() {
    let root = temp("close");
    let scratch = Scratch::create(&root).expect("scratch");
    let tree = scratch.root().to_owned();
    scratch.close().expect("close removes the tree");
    assert!(!tree.exists());
    let missing = Scratch::create(&root).expect("scratch");
    fs::remove_dir_all(missing.root()).expect("pre-remove");
    let err = missing.close().unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);
}

#[cfg(unix)]
#[test]
fn scratch_close_removes_a_read_only_tree() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = temp("read_only");
    let scratch = Scratch::create(&root).expect("scratch");
    let tree = scratch.root().to_owned();
    let locked = tree.join("locked");
    fs::create_dir_all(&locked).expect("locked dir");
    fs::write(locked.join("file"), b"x").expect("file");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).expect("chmod");
    scratch.close().expect("close clears read-only entries");
    assert!(!tree.exists());
}

#[test]
fn scratch_root_resolves_a_symlinked_parent() {
    let base = temp("linked");
    let real = base.join("real");
    fs::create_dir_all(&real).expect("real parent");
    let link = base.join("link");
    dx_testing::link_dir(&real, &link).expect("parent link");
    let scratch = Scratch::create(&link).expect("scratch");
    assert!(scratch.root().starts_with(without_verbatim(
        real.canonicalize().expect("canonical real")
    )));
    scratch.close().expect("close");
}

#[cfg(windows)]
#[test]
fn scratch_root_is_a_drive_path_with_backslashes() {
    let base = temp("drive");
    let forward = PathBuf::from(base.to_string_lossy().replace('\\', "/"));
    let scratch = Scratch::create(&forward).expect("scratch");
    let text = scratch.root().to_string_lossy().into_owned();
    assert!(!text.contains('/') && !text.starts_with(r"\\"), "{text}");
    scratch.close().expect("close");
}

#[test]
fn plan_and_capture_round_trip() {
    let root = temp("round_trip");
    let planned = plan(
        &root,
        &[("a.toml", "A")],
        vec![stage(&["a.toml"], Some(fix("upper", 9)))],
    );
    assert_eq!(
        Plan::from_json(planned.to_json().as_bytes()).expect("plan"),
        planned
    );
    let capture = Capture {
        changed: BTreeMap::from([("a".to_owned(), "b".to_owned())]),
        convergence: Convergence::IterationLimit,
        rounds: 3,
        runs: vec![Run {
            args: vec!["x".to_owned()],
            code: None,
            files: BTreeMap::from([(format!("{SCRATCH}/r.json"), vec![0xff, b'{'])]),
            optional: true,
            stderr: vec![0xff, 0],
            stdout: b"ok".to_vec(),
        }],
    };
    assert_eq!(
        Capture::from_json(capture.to_json().as_bytes()).expect("capture"),
        capture
    );
    let mut budgeted = planned;
    budgeted.stages[0].check_budget = Some(24_000);
    budgeted.stages[0].checks.push(Step {
        command: command("stat"),
        if_ok: true,
        optional: false,
        rendered: None,
        result_codes: vec![0, 1],
        stdout_to: Some(format!("{SCRATCH}/out.txt")),
    });
    assert_eq!(
        Plan::from_json(budgeted.to_json().as_bytes()).expect("budgeted plan"),
        budgeted
    );
    let mut delegated = budgeted;
    delegated.stages[0].checks = Vec::new();
    delegated.stages[0].placeholders = vec!["b.toml".to_owned()];
    if let Some(ref mut planned_fix) = delegated.stages[0].fix {
        planned_fix.cell_sources = true;
        planned_fix.outputs_only = true;
        planned_fix.match_newlines = true;
        planned_fix.quiet_stderr = true;
        planned_fix.crash = vec!["# errors occurred:".to_owned()];
        planned_fix.command.make_dirs = vec![format!("{SCRATCH}/d")];
        planned_fix.command.make_files = vec![(format!("{SCRATCH}/f"), "t".to_owned())];
        planned_fix.command.outputs = vec![format!("{SCRATCH}/o")];
        planned_fix.command.runfiles = Runfiles::Own;
    }
    assert_eq!(
        Plan::from_json(delegated.to_json().as_bytes()).expect("delegated plan"),
        delegated
    );
    if let Some(ref mut planned_fix) = delegated.stages[0].fix {
        planned_fix.command.runfiles = Runfiles::OwnIfPresent;
    }
    assert_eq!(
        Plan::from_json(delegated.to_json().as_bytes()).expect("own-if-present plan"),
        delegated
    );
    let unknown = Plan::from_json(
        delegated
            .to_json()
            .replace("\"own_if_present\"", "\"shared\"")
            .as_bytes(),
    )
    .expect_err("unknown runfiles mode");
    assert_eq!(unknown.0, "unknown runfiles mode \"shared\"");
    let older = Plan::from_json(br#"{"schema_version":6}"#).expect_err("older schema");
    assert_eq!(older.0, format!("schema_version 6 is not {SCHEMA_VERSION}"));
}

#[test]
fn a_stage_without_a_check_spawns_nothing() {
    let root = temp("no_check");
    let mut only = stage(&["a.toml"], None);
    only.checks = Vec::new();
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "low")], vec![only]));
    assert_eq!(capture.runs, Vec::<Run>::new());
    assert_eq!(capture.convergence, Convergence::Stable);
    assert!(capture.changed.is_empty());
}

#[test]
fn placeholders_hold_the_files_a_fix_spawn_does_not_rewrite() {
    let root = temp("placeholders");
    let mut only = stage(&["a.toml", "b.toml"], Some(fix("list", 0)));
    only.checks = Vec::new();
    only.placeholders = vec![
        "a.toml".to_owned(),
        "b.toml".to_owned(),
        "c.toml".to_owned(),
    ];
    let mut planned = plan(&root, &[("a.toml", "A"), ("b.toml", "BB")], vec![only]);
    planned.max_rounds = 1;
    let capture = run_plan(&root, &planned);
    assert_eq!(
        capture.changed,
        BTreeMap::from([
            ("a.toml".to_owned(), "a.toml:1 b.toml:0 c.toml:0".to_owned()),
            ("b.toml".to_owned(), "a.toml:0 b.toml:2 c.toml:0".to_owned()),
        ])
    );
}

#[test]
fn a_runfiles_command_points_the_program_at_the_tree_beside_it() {
    let root = temp("runfiles");
    let tool = PathBuf::from(fake_tool());
    let name = tool.file_name().expect("tool name").to_owned();
    let copied = root.join("bin").join(&name);
    fs::create_dir_all(root.join("bin")).expect("bin");
    spawn::copy_executable(&tool, &copied).expect("copy tool");
    let mut tree_name = name;
    tree_name.push(".runfiles");
    let tree = root.join("bin").join(tree_name);
    fs::create_dir_all(&tree).expect("tree");
    let mut only = stage(&["a.toml"], None);
    let mut check = command("env");
    check.argv = vec![
        copied.to_str().expect("utf8").to_owned(),
        "env".to_owned(),
        "RUNFILES_DIR".to_owned(),
    ];
    check.runfiles = Runfiles::Own;
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "A")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    let under = tree.strip_prefix(&root).expect("under the exec root");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim_end(),
        Path::new(EXECROOT).join(under).to_str().expect("utf8")
    );
}

#[test]
fn an_own_if_present_command_points_the_program_at_its_manifest() {
    let root = temp("runfiles_spawn_manifest");
    let tool = PathBuf::from(fake_tool());
    let name = tool.file_name().expect("tool name").to_owned();
    let copied = root.join("bin").join(&name);
    fs::create_dir_all(root.join("bin")).expect("bin");
    spawn::copy_executable(&tool, &copied).expect("copy tool");
    let mut manifest_name = name;
    manifest_name.push(".runfiles_manifest");
    let manifest = root.join("bin").join(manifest_name);
    fs::write(&manifest, "").expect("manifest");
    let mut only = stage(&["a.toml"], None);
    let mut check = command("env");
    check.argv = vec![
        copied.to_str().expect("utf8").to_owned(),
        "env".to_owned(),
        "RUNFILES_MANIFEST_FILE".to_owned(),
    ];
    check.runfiles = Runfiles::OwnIfPresent;
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "A")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    let under = manifest.strip_prefix(&root).expect("under the exec root");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim_end(),
        Path::new(EXECROOT).join(under).to_str().expect("utf8")
    );
}

#[test]
fn own_runfiles_prefer_the_manifest_beside_the_program() {
    let root = temp("runfiles_manifest");
    let program = root.join("tool");
    let tree = root.join("tool.runfiles");
    let manifest = root.join("tool.runfiles_manifest");
    let own = || launcher::runfiles_env(Runfiles::Own, &program);
    assert_eq!(
        own(),
        vec![(
            OsString::from("RUNFILES_MANIFEST_FILE"),
            manifest.clone().into_os_string()
        )]
    );
    fs::create_dir_all(&tree).expect("tree");
    assert_eq!(
        own(),
        vec![(OsString::from("RUNFILES_DIR"), tree.into_os_string())]
    );
    fs::write(&manifest, "").expect("manifest");
    assert_eq!(
        own(),
        vec![(
            OsString::from("RUNFILES_MANIFEST_FILE"),
            manifest.into_os_string()
        )]
    );
}

#[test]
fn own_if_present_runfiles_take_only_an_existing_manifest() {
    let root = temp("runfiles_if_present");
    let program = root.join("tool.bat");
    fs::create_dir_all(root.join("tool.bat.runfiles")).expect("tree");
    assert_eq!(
        launcher::runfiles_env(Runfiles::OwnIfPresent, &program),
        Vec::new()
    );
    let manifest = root.join("tool.runfiles_manifest");
    fs::write(&manifest, "").expect("manifest");
    assert_eq!(
        launcher::runfiles_env(Runfiles::OwnIfPresent, &program),
        vec![(
            OsString::from("RUNFILES_MANIFEST_FILE"),
            manifest.into_os_string()
        )]
    );
    assert_eq!(launcher::runfiles_env(Runfiles::None, &program), Vec::new());
}

#[test]
fn a_manifest_only_program_reads_its_manifest_in_every_mode_that_reads_runfiles() {
    let root = temp("runfiles_manifest_only");
    let program = root.join("tool.exe");
    let manifest = root.join("tool.exe.runfiles_manifest");
    fs::write(&manifest, "").expect("manifest");
    for mode in [Runfiles::Own, Runfiles::OwnIfPresent] {
        assert_eq!(
            launcher::runfiles_env(mode, &program),
            vec![(
                OsString::from("RUNFILES_MANIFEST_FILE"),
                manifest.clone().into_os_string()
            )],
            "{mode:?}"
        );
    }
}

#[test]
fn a_cell_source_fix_keeps_the_notebook_and_takes_the_cells() {
    let root = temp("cells");
    let original = "{\n \"cells\": [\n  {\n   \"cell_type\": \"code\",\n   \"execution_count\": null,\n   \"metadata\": {},\n   \"outputs\": [],\n   \"source\": [\"x=1\"]\n  }\n ],\n \"metadata\": {},\n \"nbformat\": 4,\n \"nbformat_minor\": 5\n}\n";
    let raw = original.replace("x=1", "x = 1").replace('\n', "");
    let mut cells = fix("nbfix", 24_000);
    cells.cell_sources = true;
    let mut only = stage(&["n.ipynb"], Some(cells));
    only.checks = Vec::new();
    let capture = run_plan(&root, &plan(&root, &[("n.ipynb", original)], vec![only]));
    let spliced = quality_notebook::splice_sources(original, &raw).expect("splice");
    assert_ne!(spliced, raw);
    assert_eq!(
        capture.changed,
        BTreeMap::from([("n.ipynb".to_owned(), spliced)])
    );
    assert_eq!(capture.convergence, Convergence::Stable);
}

fn outputs_only_run(mode: &str) -> Result<Capture, ExecError> {
    let root = temp(mode);
    let mut strip = fix(mode, 24_000);
    strip.outputs_only = true;
    let mut only = stage(&["n.ipynb"], Some(strip));
    only.checks = Vec::new();
    let planned = plan(&root, &[("n.ipynb", DIRTY_NOTEBOOK)], vec![only]);
    execute(&planned, &root, &root, Duration::from_secs(60))
}

#[test]
fn an_outputs_only_fix_takes_the_stripped_notebook() {
    let capture = outputs_only_run("nbstrip").expect("stripped");
    assert_eq!(
        capture.changed,
        BTreeMap::from([(
            "n.ipynb".to_owned(),
            quality_notebook::strip_outputs(DIRTY_NOTEBOOK).expect("strip")
        )])
    );
}

#[test]
fn an_outputs_only_fix_that_touches_a_source_fails() {
    let err = outputs_only_run("nbfix").expect_err("source rewrite");
    assert_eq!(
        err.0,
        "fake: n.ipynb: rewrite changed more than outputs and execution counts"
    );
}

#[test]
fn an_outputs_only_fix_that_exits_rejected_fails() {
    let err = outputs_only_run("bogus").expect_err("rejected exit");
    assert_eq!(err.0, "fake: fixer exited Some(64): ");
}

#[test]
fn cli_writes_the_capture() {
    let root = temp("cli");
    let planned = plan(&root, &[("a.toml", "A")], vec![stage(&["a.toml"], None)]);
    let plan_path = root.join("plan.json");
    fs::write(&plan_path, planned.to_json()).expect("plan");
    let capture_path = root.join("capture.json");
    let utf8_args = |items: &[&Path]| {
        items
            .iter()
            .map(|item| item.to_str().expect("utf8").to_owned())
            .collect::<Vec<_>>()
    };
    let mut argv = vec!["--plan".to_owned()];
    argv.extend(utf8_args(&[&plan_path]));
    argv.push("--capture".to_owned());
    argv.extend(utf8_args(&[&capture_path]));
    let code = { run_cli(&argv) };
    assert_eq!(code, 0i32);
    let capture = Capture::from_json(&fs::read(&capture_path).expect("capture")).expect("parse");
    assert_eq!(capture.runs.len(), 1usize);
    assert_eq!(run_cli(&["--plan".to_owned()]), 1i32);
    assert_eq!(run_cli(&["--bogus".to_owned(), "x".to_owned()]), 1i32);
}

#[test]
fn an_optional_step_records_an_optional_run() {
    let root = temp("optional_step");
    let mut only = stage(&["a.toml"], None);
    let mut skippable = step(command("check"));
    skippable.optional = true;
    only.checks = vec![skippable, step(command("check"))];
    let plan = plan(&root, &[("a.toml", "low")], vec![only]);
    let capture = run_plan(&root, &plan);
    let optional: Vec<bool> = capture.runs.iter().map(|run| run.optional).collect();
    assert_eq!(optional, vec![true, false]);
}

#[test]
fn a_failed_step_skips_the_later_steps_that_need_it_to_pass() {
    let root = temp("step_order");
    let mut only = stage(&["a.toml", "b.toml"], None);
    only.check_budget = Some(0);
    let needing = |mode: &str| Step {
        command: command(mode),
        result_codes: Vec::new(),
        if_ok: true,
        optional: false,
        rendered: None,
        stdout_to: None,
    };
    only.checks = vec![
        step(command("check")),
        needing("stat"),
        needing("stat"),
        step(command("single")),
    ];
    let plan = plan(&root, &[("a.toml", "low"), ("b.toml", "UP")], vec![only]);
    let capture = run_plan(&root, &plan);
    let sep = MAIN_SEPARATOR;
    let ran: Vec<(String, Option<i32>)> = capture
        .runs
        .iter()
        .map(|run| (run.args.join(" "), run.code))
        .collect();
    let first = format!("{SCRATCH}{sep}a.toml");
    let second = format!("{SCRATCH}{sep}b.toml");
    assert_eq!(
        ran,
        vec![
            (format!("check {first}"), Some(1i32)),
            (format!("single {first}"), Some(0i32)),
            (format!("check {second}"), Some(0i32)),
            (format!("stat {second}"), Some(0i32)),
            (format!("stat {second}"), Some(0i32)),
            (format!("single {second}"), Some(0i32)),
        ]
    );
    assert_eq!(capture.runs[3].stdout, b"UP\n");
}

#[test]
fn a_gated_step_follows_the_step_just_before_it_not_an_earlier_failure() {
    let sep = MAIN_SEPARATOR;
    let source = format!("{SCRATCH}{sep}a.toml");
    let on_source = |mode: &str| running(vec![fake_tool(), mode.to_owned(), source.clone()]);
    let rendered = Step {
        rendered: Some(Rendered {
            chart_root: "chart".to_owned(),
            docs: format!("{SCRATCH}{sep}docs"),
            from: format!("{SCRATCH}{sep}manifests.yaml"),
        }),
        ..step(running(vec![
            fake_tool(),
            "stat".to_owned(),
            FILES.to_owned(),
        ]))
    };
    let cases = [("plain", step(on_source("stat"))), ("rendered", rendered)];
    for (name, passing) in cases {
        let root = temp(&format!("step_gate_{name}"));
        let mut only = stage(&["a.toml", "manifests.yaml"], None);
        only.checks = vec![
            step(on_source("check")),
            passing,
            Step {
                if_ok: true,
                ..step(on_source("stat"))
            },
        ];
        let plan = plan(
            &root,
            &[
                ("a.toml", "low"),
                (
                    "manifests.yaml",
                    "---\n# Source: c/templates/b.yaml\nkind: B\n",
                ),
            ],
            vec![only],
        );
        let capture = run_plan(&root, &plan);
        let codes: Vec<Option<i32>> = capture.runs.iter().map(|run| run.code).collect();
        assert_eq!(codes, vec![Some(1i32), Some(0i32), Some(0i32)], "{name}");
        assert_eq!(
            capture.runs.last().map(|run| run.stdout.as_slice()),
            Some(&b"low\n"[..]),
            "{name}: the gated step ran"
        );
    }
}

fn staged_stdout(mode: &str, content: &str) -> (Capture, String) {
    let root = temp("step_stdout");
    let sep = MAIN_SEPARATOR;
    let listing = format!("{SCRATCH}{sep}dx-steps{sep}listing.txt");
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![
        Step {
            command: running(vec![
                fake_tool(),
                mode.to_owned(),
                format!("{SCRATCH}{sep}a.toml"),
            ]),
            result_codes: Vec::new(),
            if_ok: false,
            optional: false,
            rendered: None,
            stdout_to: Some(listing.clone()),
        },
        step(running(vec![
            fake_tool(),
            "stat".to_owned(),
            listing.clone(),
        ])),
    ];
    let plan = plan(&root, &[("a.toml", content)], vec![only]);
    (run_plan(&root, &plan), listing)
}

#[test]
fn a_step_reads_the_stdout_an_earlier_step_wrote() {
    let (capture, listing) = staged_stdout("stat", "low");
    let [ref wrote, ref read] = *capture.runs.as_slice() else {
        panic!("two runs: {:?}", capture.runs)
    };
    assert_eq!(wrote.code, Some(0i32));
    assert_eq!(wrote.stdout, b"low\n");
    assert_eq!(read.args, vec!["stat".to_owned(), listing]);
    assert_eq!(read.code, Some(0i32));
    assert_eq!(read.stdout, b"low\n\n");
}

#[test]
fn a_failed_step_leaves_its_stdout_unwritten() {
    let (capture, _listing) = staged_stdout("check", "low");
    let [ref failed, ref read] = *capture.runs.as_slice() else {
        panic!("two runs: {:?}", capture.runs)
    };
    assert_eq!(failed.code, Some(1i32));
    assert!(
        !failed.stdout.is_empty(),
        "the failed step printed its finding"
    );
    assert_eq!(
        read.stdout, b"missing\n",
        "the failed step's stdout was not kept"
    );
}

fn rendered_step(manifests: &str) -> Capture {
    let root = temp("step_rendered");
    let sep = MAIN_SEPARATOR;
    let listing = format!("{SCRATCH}{sep}dx-steps{sep}rendered.yaml");
    let mut only = stage(&["chart/templates/a.yaml", "manifests.yaml"], None);
    only.checks = vec![
        Step {
            command: running(vec![
                fake_tool(),
                "stat".to_owned(),
                format!("{SCRATCH}{sep}manifests.yaml"),
            ]),
            result_codes: Vec::new(),
            if_ok: false,
            optional: false,
            rendered: None,
            stdout_to: Some(listing.clone()),
        },
        Step {
            command: running(vec![fake_tool(), "stat".to_owned(), FILES.to_owned()]),
            result_codes: Vec::new(),
            if_ok: true,
            optional: false,
            rendered: Some(Rendered {
                chart_root: "chart".to_owned(),
                docs: format!("{SCRATCH}{sep}docs"),
                from: listing,
            }),
            stdout_to: None,
        },
    ];
    let plan = plan(
        &root,
        &[
            ("chart/templates/a.yaml", "x"),
            ("manifests.yaml", manifests),
        ],
        vec![only],
    );
    run_plan(&root, &plan)
}

#[test]
fn a_rendered_step_runs_once_for_owned_documents_and_once_per_other_file() {
    let capture = rendered_step(
        "---\n# Source: c/templates/a.yaml\nkind: A\n---\n# Source: c/templates/other.yaml\nkind: B\n---\n# Source: c/templates/empty.yaml\n",
    );
    let outputs: Vec<String> = capture
        .runs
        .iter()
        .map(|run| String::from_utf8_lossy(&run.stdout).into_owned())
        .collect();
    assert_eq!(
        capture.runs.len(),
        3,
        "the stat, one owned batch and one other batch: {outputs:?}"
    );
    assert!(
        outputs.get(1).is_some_and(|out| out.contains("kind: A")),
        "owned: {outputs:?}"
    );
    assert!(
        outputs.get(2).is_some_and(|out| out.contains("kind: B")),
        "other: {outputs:?}"
    );
    for run in capture.runs.iter().skip(1) {
        assert_eq!(
            run.args.len(),
            2,
            "one document per batch here: {:?}",
            run.args
        );
        assert!(
            run.args[1].ends_with("0.yaml"),
            "documents are numbered per batch: {:?}",
            run.args
        );
    }
}

#[test]
fn a_rendered_step_is_skipped_without_rendered_output() {
    let root = temp("step_rendered_missing");
    let sep = MAIN_SEPARATOR;
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![Step {
        command: running(vec![fake_tool(), "stat".to_owned(), FILES.to_owned()]),
        result_codes: Vec::new(),
        if_ok: false,
        optional: false,
        rendered: Some(Rendered {
            chart_root: String::new(),
            docs: format!("{SCRATCH}{sep}docs"),
            from: format!("{SCRATCH}{sep}never.yaml"),
        }),
        stdout_to: None,
    }];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    assert!(capture.runs.is_empty(), "no spawn: {:?}", capture.runs);
}

fn copying(root: &Path, outputs: Vec<String>) -> Capture {
    let sep = MAIN_SEPARATOR;
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        fake_tool(),
        "copy".to_owned(),
        format!("{SCRATCH}{sep}in{sep}made.txt"),
        format!("{SCRATCH}{sep}out{sep}report.txt"),
    ]);
    check.make_dirs = vec![format!("{SCRATCH}{sep}out")];
    check.make_files = vec![(
        format!("{SCRATCH}{sep}in{sep}made.txt"),
        format!("raw {SCRATCH} json {SCRATCH_JSON}"),
    )];
    check.outputs = outputs;
    only.checks = vec![step(check)];
    run_plan(root, &plan(root, &[("a.toml", "x")], vec![only]))
}

#[test]
fn a_command_captures_the_files_it_wrote_from_the_files_the_plan_made() {
    let root = temp("outputs");
    let sep = MAIN_SEPARATOR;
    let report = format!("{SCRATCH}{sep}out{sep}report.txt");
    let capture = copying(
        &root,
        vec![report.clone(), format!("{SCRATCH}{sep}out{sep}never.txt")],
    );
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run: {:?}", capture.runs)
    };
    assert_eq!(run.code, Some(0i32));
    let json = if sep == '\\' { SCRATCH_JSON } else { SCRATCH };
    assert_eq!(
        run.files,
        BTreeMap::from([(report, format!("raw {SCRATCH} json {json}").into_bytes())])
    );
}

#[test]
fn a_command_without_outputs_captures_no_files() {
    let root = temp("no_outputs");
    let capture = copying(&root, Vec::new());
    assert!(capture.runs[0].files.is_empty(), "{:?}", capture.runs[0]);
}

#[test]
fn a_command_reads_the_tree_the_plan_copied_into_the_scratch() {
    let root = temp("trees");
    let sep = MAIN_SEPARATOR;
    let source = root.join("layout");
    fs::create_dir_all(source.join("blobs")).expect("source tree");
    fs::write(source.join("blobs").join("layer"), "bytes").expect("source file");
    let report = format!("{SCRATCH}{sep}out{sep}report.txt");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        fake_tool(),
        "copy".to_owned(),
        format!("{SCRATCH}{sep}in{sep}blobs{sep}layer"),
        report.clone(),
    ]);
    check.make_dirs = vec![format!("{SCRATCH}{sep}out")];
    check.make_copies = vec![(source.display().to_string(), format!("{SCRATCH}{sep}in"))];
    check.outputs = vec![report.clone()];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    assert_eq!(
        capture.runs[0].files,
        BTreeMap::from([(report, b"bytes".to_vec())])
    );
}

#[test]
fn a_command_reads_only_the_semanticdb_members_the_plan_extracted_from_a_jar() {
    let root = temp("extracts");
    let sep = MAIN_SEPARATOR;
    let jar = root.join("owned.jar");
    let mut zip = dx_archive_testing::RawZip::new();
    zip.add_file("META-INF/semanticdb/A.scala.semanticdb", b"db")
        .expect("db");
    zip.add_file("A.class", b"class").expect("class");
    fs::write(&jar, zip.finish().expect("finish")).expect("jar");
    let report = format!("{SCRATCH}{sep}out{sep}report");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        fake_tool(),
        "copy".to_owned(),
        format!("{SCRATCH}{sep}db{sep}META-INF{sep}semanticdb{sep}A.scala.semanticdb"),
        report.clone(),
    ]);
    check.make_dirs = vec![format!("{SCRATCH}{sep}out")];
    check.make_extracts = vec![(jar.display().to_string(), format!("{SCRATCH}{sep}db"))];
    check.outputs = vec![report.clone()];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    assert_eq!(
        capture.runs[0].files,
        BTreeMap::from([(report, b"db".to_vec())])
    );
}

#[test]
fn a_command_reads_the_docker_archive_the_plan_made_from_a_layout() {
    let root = temp("archives");
    let sep = MAIN_SEPARATOR;
    let layout = root.join("layout");
    let blobs = layout.join("blobs").join("sha256");
    fs::create_dir_all(&blobs).expect("blobs");
    let config = "aa".repeat(32);
    let layer = "bb".repeat(32);
    let manifest = "cc".repeat(32);
    fs::write(blobs.join(&config), "{}").expect("config");
    fs::write(blobs.join(&layer), "layer bytes").expect("layer");
    fs::write(
        blobs.join(&manifest),
        format!(
            r#"{{"config":{{"digest":"sha256:{config}"}},"layers":[{{"digest":"sha256:{layer}"}}]}}"#
        ),
    )
    .expect("manifest");
    fs::write(
        layout.join("index.json"),
        format!(r#"{{"manifests":[{{"digest":"sha256:{manifest}"}}]}}"#),
    )
    .expect("index");
    let report = format!("{SCRATCH}{sep}out{sep}report.tar");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        fake_tool(),
        "copy".to_owned(),
        format!("{SCRATCH}{sep}in{sep}image.tar"),
        report.clone(),
    ]);
    check.make_dirs = vec![format!("{SCRATCH}{sep}out")];
    check.make_archives = vec![(
        layout.display().to_string(),
        format!("{SCRATCH}{sep}in{sep}image.tar"),
    )];
    check.outputs = vec![report.clone()];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let tar = capture.runs[0]
        .files
        .get(&report)
        .expect("archive captured");
    let name = |at: usize| {
        let field = &tar[at..at + 100];
        String::from_utf8_lossy(field.split(|&byte| byte == 0).next().unwrap_or(&[])).into_owned()
    };
    assert_eq!(name(0), "manifest.json");
    let listing_size = usize::from_str_radix(
        String::from_utf8_lossy(&tar[124..135]).trim_end_matches('\0'),
        8,
    )
    .expect("octal size");
    let listing = String::from_utf8_lossy(&tar[512..512 + listing_size]).into_owned();
    assert_eq!(
        listing,
        format!(
            r#"[{{"Config":"blobs/sha256/{config}","Layers":["blobs/sha256/{layer}"],"RepoTags":[]}}]"#
        )
    );
    let next = 512 + listing_size.div_ceil(512) * 512;
    assert_eq!(name(next), format!("blobs/sha256/{config}"));
    assert!(tar.len().is_multiple_of(512), "whole blocks");
    assert!(
        tar.ends_with(&[0u8; 1024]),
        "two zero blocks end the archive"
    );
}

#[cfg(unix)]
#[test]
fn a_resolve_program_command_spawns_the_canonical_path() {
    let root = temp("resolve-program");
    let link = root.join("linked-tool");
    symlink(fake_tool(), &link).expect("symlink");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        link.to_str().expect("utf8").to_owned(),
        "argv0".to_owned(),
    ]);
    check.resolve_program = true;
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    let printed = String::from_utf8_lossy(&run.stdout).trim_end().to_owned();
    let real = without_verbatim(fs::canonicalize(fake_tool()).expect("canonical"));
    assert_eq!(printed, real.to_str().expect("utf8"));
}

#[cfg(unix)]
#[test]
fn a_resolve_args_entry_is_spawned_as_its_canonical_path() {
    let root = temp("resolve-args");
    let link = root.join("linked-launcher");
    symlink(fake_tool(), &link).expect("symlink");
    let link_text = link.to_str().expect("utf8").to_owned();
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![fake_tool(), "echo".to_owned(), link_text.clone()]);
    check.resolve_args = vec![link_text];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    let printed = String::from_utf8_lossy(&run.stdout).trim_end().to_owned();
    let real = without_verbatim(fs::canonicalize(fake_tool()).expect("canonical"));
    assert_eq!(printed, real.to_str().expect("utf8"));
    assert_eq!(
        run.args,
        vec![
            "echo".to_owned(),
            format!("{EXECROOT}{MAIN_SEPARATOR}linked-launcher")
        ]
    );
}

#[test]
fn a_spawn_under_the_exec_root_is_recorded_with_the_execroot_token() {
    let root = temp("record-execroot");
    let mut only = stage(&["a.toml"], None);
    let under = format!("{EXECROOT}/data/x");
    only.checks = vec![step(running(vec![
        fake_tool(),
        "echo".to_owned(),
        under.clone(),
    ]))];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    assert_eq!(run.args, vec!["echo".to_owned(), under]);
}

#[cfg(unix)]
#[test]
fn a_scratch_url_spawn_is_recorded_with_the_scratch_url_token() {
    let root = temp("record-scratch-url");
    let mut only = stage(&["a.toml"], None);
    let under = format!("{SCRATCH_URL}/schema.json");
    only.checks = vec![step(running(vec![
        fake_tool(),
        "echo".to_owned(),
        under.clone(),
    ]))];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    assert_eq!(run.args, vec!["echo".to_owned(), under]);
}

#[test]
fn a_scratch_url_spawn_is_recorded_with_the_scratch_url_token() {
    let root = temp("record-scratch-url");
    let mut only = stage(&["a.toml"], None);
    let under = format!("{SCRATCH_URL}/schema.json");
    only.checks = vec![step(running(vec![
        fake_tool(),
        "echo".to_owned(),
        under.clone(),
    ]))];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    assert_eq!(run.args, vec!["echo".to_owned(), under]);
}

#[test]
fn verbatim_prefixes_are_dropped_but_unc_shares_keep_theirs() {
    assert_eq!(
        without_verbatim(PathBuf::from(r"\\?\C:\a\b")),
        PathBuf::from(r"C:\a\b")
    );
    assert_eq!(
        without_verbatim(PathBuf::from(r"\\?\UNC\host\share")),
        PathBuf::from(r"\\?\UNC\host\share")
    );
    assert_eq!(
        without_verbatim(PathBuf::from("/a/b")),
        PathBuf::from("/a/b")
    );
}

#[cfg(unix)]
#[test]
fn a_short_tmp_command_gets_a_private_temp_dir_a_socket_fits_in() {
    let root = temp(&"long".repeat(30));
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![fake_tool(), "env".to_owned(), "TMPDIR".to_owned()]);
    check.short_tmp = true;
    let mut printing = step(check);
    printing.stdout_to = Some(format!("{EXECROOT}/printed.txt"));
    only.checks = vec![printing];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    assert_eq!(capture.runs.len(), 1usize);
    let printed = fs::read_to_string(root.join("printed.txt"))
        .expect("printed")
        .trim_end()
        .to_owned();
    let dir = Path::new(&printed);
    assert!(
        dir.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(SHORT_PREFIX)),
        "{printed}"
    );
    assert!(
        printed.len() + SOCKET_NAME.len() < SOCKET_PATH_LIMIT,
        "a socket under {printed} stays under {SOCKET_PATH_LIMIT} bytes"
    );
    assert!(
        root.to_string_lossy().len() + SOCKET_NAME.len() > SOCKET_PATH_LIMIT,
        "the exec temp dir alone would not fit"
    );
    assert!(!dir.exists(), "the dir is removed after the spawn");
}

#[cfg(unix)]
#[test]
fn a_short_tmp_dir_is_private() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = ShortTmp::create().expect("short tmp");
    let mode = fs::metadata(dir.path())
        .expect("metadata")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn output_tokenizes_each_spelling_of_each_root_and_restores_the_roots_of_the_replay() {
    let windows = [
        Root::scratch(r"C:\s\dx-scratch-1"),
        Root::execroot(r"C:\e\execroot\_main"),
    ];
    let windows_replay = [Root::scratch(r"D:\t\dx-scratch-9"), Root::execroot(r"D:\x")];
    let unix = [
        Root::execroot("/e/execroot/_main"),
        Root::scratch("/e/execroot/_main/tmp/dx-scratch-1"),
        Root::execroot("/b/execroot/_main"),
        Root::short_tmp("/tmp/dxtmp-1"),
    ];
    let unix_replay = [
        Root::scratch("/w/dx-scratch-7"),
        Root::execroot("/x"),
        Root::short_tmp("/t"),
    ];
    let cases: [TokenCase<'_>; 12] = [
        (
            &windows,
            &windows_replay,
            r#"raw C:\s\dx-scratch-1\a.php json "C:\\s\\dx-scratch-1\\a.php""#,
            r#"raw ${scratch}\a.php json "${scratch_json}\\a.php""#,
            r#"raw D:\t\dx-scratch-9\a.php json "D:\\t\\dx-scratch-9\\a.php""#,
        ),
        (
            &windows,
            &windows_replay,
            "flatc C:/s/dx-scratch-1/a.fbs c:/s/dx-scratch-1/b.fbs",
            "flatc ${scratch_fwd}/a.fbs ${scratch_fwd}/b.fbs",
            "flatc D:/t/dx-scratch-9/a.fbs D:/t/dx-scratch-9/b.fbs",
        ),
        (
            &windows,
            &windows_replay,
            r#"{"file":"C:/s/dx-scratch-1/a.json"}"#,
            r#"{"file":"${scratch_fwd}/a.json"}"#,
            r#"{"file":"D:/t/dx-scratch-9/a.json"}"#,
        ),
        (
            &windows,
            &windows_replay,
            r"at \\?\C:\e\execroot\_main\x.cs and \\?\c:\e\execroot\_main\y.cs and c:\e\execroot\_main",
            r"at ${execroot}\x.cs and ${execroot}\y.cs and ${execroot}",
            r"at D:\x\x.cs and D:\x\y.cs and D:\x",
        ),
        (
            &windows,
            &windows_replay,
            r#"{"uri":"C:\/e\/execroot\/_main\/x.cs"}"#,
            r#"{"uri":"${execroot_json_slashes}\/x.cs"}"#,
            r#"{"uri":"D:\\x\/x.cs"}"#,
        ),
        (
            &unix,
            &unix_replay,
            r#"{"files":{"\/e\/execroot\/_main\/tmp\/dx-scratch-1\/a.php":{}},"plain":"/e/execroot/_main/tmp/dx-scratch-1/a.php"}"#,
            r#"{"files":{"${scratch_json_slashes}\/a.php":{}},"plain":"${scratch}/a.php"}"#,
            r#"{"files":{"\/w\/dx-scratch-7\/a.php":{}},"plain":"/w/dx-scratch-7/a.php"}"#,
        ),
        (
            &unix,
            &unix_replay,
            "/e/execroot/_main/a.cc /b/execroot/_main/bazel-out/x.jar",
            "${execroot}/a.cc ${execroot}/bazel-out/x.jar",
            "/x/a.cc /x/bazel-out/x.jar",
        ),
        (
            &unix,
            &unix_replay,
            "socket /tmp/dxtmp-1/plugin1 /tmp/x/a /tmp/x",
            "socket ${short_tmp}/plugin1 /tmp/x/a /tmp/x",
            "socket /t/plugin1 /tmp/x/a /tmp/x",
        ),
        (
            &unix,
            &unix_replay,
            "(/e/execroot/_main) [/tmp/dxtmp-1] </b/execroot/_main> /e/execroot/_main,/tmp/dxtmp-1|x",
            "(${execroot}) [${short_tmp}] <${execroot}> ${execroot},${short_tmp}|x",
            "(/x) [/t] </x> /x,/t|x",
        ),
        (
            &unix,
            &unix_replay,
            "no root here",
            "no root here",
            "no root here",
        ),
        (
            &unix,
            &unix_replay,
            "/e/execroot/_main2/a /b/execroot/_mainline:/tmp/dxtmp-10 /b/execroot/_main:/tmp/dxtmp-1",
            "/e/execroot/_main2/a /b/execroot/_mainline:/tmp/dxtmp-10 ${execroot}:${short_tmp}",
            "/e/execroot/_main2/a /b/execroot/_mainline:/tmp/dxtmp-10 /x:/t",
        ),
        (
            &[],
            &[],
            "/e/execroot/_main",
            "/e/execroot/_main",
            "/e/execroot/_main",
        ),
    ];
    for (roots, replay, output, tokens, restored) in cases {
        let got = tokenized(output.as_bytes(), roots);
        assert_eq!(String::from_utf8_lossy(&got), tokens, "{output}");
        assert_eq!(
            String::from_utf8_lossy(&detokenized(&got, replay)),
            restored,
            "{output}"
        );
    }
}

#[test]
fn scrub_patterns_fix_timestamps_durations_and_ids_in_place() {
    let cases: [(&str, &str, &str); 9] = [
        (
            r#""duration":#"#,
            r#"{"duration":1002521,"errors":0}"#,
            r#"{"duration":0,"errors":0}"#,
        ),
        (
            "#/#/# #:#:# ",
            "2026/12/07 06:56:21 Using output mode: json\n2026/12/07 06:56:22 done",
            "0/0/0 0:0:0 Using output mode: json\n0/0/0 0:0:0 done",
        ),
        (
            r#"time="*""#,
            r#"time="2026-12-07T06:56:22Z" level=fatal"#,
            r#"time="" level=fatal"#,
        ),
        (
            "in #.# seconds",
            "Formatted 1 file (1 changed) in 0.01 seconds.",
            "Formatted 1 file (1 changed) in 0.0 seconds.",
        ),
        (
            r#""ReportID": "*""#,
            "  \"ReportID\": \"01a24f49-f182\",\n",
            "  \"ReportID\": \"\",\n",
        ),
        (
            "validated in #ms",
            "a.yaml: validated in 20ms\nb.yaml: validated in ms",
            "a.yaml: validated in 0ms\nb.yaml: validated in ms",
        ),
        ("x*", "xab\nxc", "x\nx"),
        ("", "kept", "kept"),
        ("#", "kept", "kept"),
    ];
    for (pattern, output, fixed) in cases {
        assert_eq!(
            String::from_utf8_lossy(&scrubbed(output.as_bytes(), &[pattern.to_owned()])),
            fixed,
            "{pattern}"
        );
    }
    let root = temp("scrub");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        fake_tool(),
        "echo".to_owned(),
        "a.yaml: validated in 20ms".to_owned(),
    ]);
    check.scrub = vec!["validated in #ms".to_owned()];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    assert_eq!(
        String::from_utf8_lossy(&capture.runs[0].stdout),
        "a.yaml: validated in 0ms\n"
    );
}

#[test]
fn a_capture_names_the_exec_root_and_its_real_copy_only_by_token() {
    let root = temp("capture-roots");
    let exec_root = joined(&root, &["sandbox", "1", "execroot", "_main"]);
    let real = joined(&root, &["out", "execroot", "_main"]);
    let tool_name = dx_path::host::host_filename("tool");
    fs::create_dir_all(&exec_root).expect("exec root");
    fs::create_dir_all(real.join("bin")).expect("bin");
    spawn::copy_executable(Path::new(&fake_tool()), &real.join("bin").join(&tool_name))
        .expect("copy tool");
    dx_testing::link_dir(&real.join("bin"), &exec_root.join("bin")).expect("link bin");
    let parent = root.join("scratch");
    fs::create_dir_all(&parent).expect("scratch parent");
    let tool = format!("{EXECROOT}/bin/{tool_name}");
    let mut argv0 = running(vec![tool.clone(), "argv0".to_owned()]);
    argv0.resolve_program = true;
    let echo = running(vec![
        tool,
        "echo".to_owned(),
        exec_root.join("data").to_str().expect("utf8").to_owned(),
    ]);
    let mut only = stage(&["a.toml"], None);
    only.checks = [argv0, echo]
        .into_iter()
        .enumerate()
        .map(|(at, check)| Step {
            stdout_to: Some(format!("{SCRATCH_PARENT}/printed-{at}.txt")),
            ..step(check)
        })
        .collect();
    let planned = plan(&root, &[("a.toml", "x")], vec![only]);
    let capture = execute(&planned, &exec_root, &parent, Duration::from_secs(60)).expect("execute");
    let printed: Vec<String> = (0..2usize)
        .map(|at| {
            fs::read_to_string(parent.join(format!("printed-{at}.txt")))
                .expect("printed")
                .trim_end()
                .to_owned()
        })
        .collect();
    assert_eq!(
        printed[0],
        real.join("bin").join(&tool_name).to_str().expect("utf8")
    );
    assert_eq!(printed[1], exec_root.join("data").to_str().expect("utf8"));
    let stdout: Vec<String> = capture
        .runs
        .iter()
        .map(|run| String::from_utf8_lossy(&run.stdout).trim_end().to_owned())
        .collect();
    assert_eq!(
        stdout,
        [
            format!("${{execroot}}{MAIN_SEPARATOR}bin{MAIN_SEPARATOR}{tool_name}"),
            format!("${{execroot}}{MAIN_SEPARATOR}data"),
        ]
    );
    let json = capture.to_json();
    assert!(!json.contains(root.to_str().expect("utf8")), "{json}");
}

#[cfg(unix)]
#[test]
fn a_capture_names_the_short_tmp_only_by_token() {
    let root = temp("capture-short-tmp");
    let parent = root.join("scratch");
    fs::create_dir_all(&parent).expect("scratch parent");
    let mut short = running(vec![fake_tool(), "env".to_owned(), "TMPDIR".to_owned()]);
    short.short_tmp = true;
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![Step {
        stdout_to: Some(format!("{SCRATCH_PARENT}/printed.txt")),
        ..step(short)
    }];
    let planned = plan(&root, &[("a.toml", "x")], vec![only]);
    let capture = execute(&planned, &root, &parent, Duration::from_secs(60)).expect("execute");
    let printed = fs::read_to_string(parent.join("printed.txt")).expect("printed");
    assert!(printed.contains(SHORT_PREFIX), "{printed}");
    assert_eq!(
        String::from_utf8_lossy(&capture.runs[0].stdout).trim_end(),
        "${short_tmp}"
    );
    assert!(!capture.to_json().contains(SHORT_PREFIX));
}

#[test]
fn a_tool_in_an_external_repo_does_not_make_the_output_base_an_exec_root() {
    let root = temp("external-tool");
    let exec_root = joined(&root, &["sandbox", "1", "execroot", "_main"]);
    let repo = joined(&root, &["out", "external", "repo"]);
    fs::create_dir_all(exec_root.join("external")).expect("external");
    fs::create_dir_all(repo.join("bin")).expect("bin");
    spawn::copy_executable(
        Path::new(&fake_tool()),
        &repo.join("bin").join(dx_path::host::host_filename("tool")),
    )
    .expect("copy tool");
    dx_testing::link_dir(&repo, &exec_root.join("external").join("repo")).expect("link repo");
    let parent = root.join("scratch");
    fs::create_dir_all(&parent).expect("scratch parent");
    let output = joined(&root, &["out", "execroot", "_main", "bazel-out", "x"]);
    let output_text = output.to_str().expect("utf8").to_owned();
    let mut echo = running(vec![
        format!("{EXECROOT}/external/repo/bin/tool{EXE_SUFFIX}"),
        "echo".to_owned(),
        output_text.clone(),
    ]);
    echo.resolve_program = true;
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(echo)];
    let planned = plan(&root, &[("a.toml", "x")], vec![only]);
    let capture = execute(&planned, &exec_root, &parent, Duration::from_secs(60)).expect("execute");
    assert_eq!(
        String::from_utf8_lossy(&capture.runs[0].stdout).trim_end(),
        output_text
    );
}

#[test]
fn file_url_spells_drive_and_unix_roots_with_forward_slashes() {
    assert_eq!(
        file_url(r"C:\Users\a b\x#1\scratch"),
        "file:///C:/Users/a%20b/x%231/scratch"
    );
    assert_eq!(file_url("/tmp/x/y"), "file:///tmp/x/y");
    assert_eq!(file_url("/t\u{e9}st/100%"), "file:///t%C3%A9st/100%25");
    assert_eq!(file_url("/"), "file:///");
    assert_eq!(
        expanded(&format!("{SCRATCH_URL}/s.json"), r"C:\x\y", ""),
        "file:///C:/x/y/s.json"
    );
}
