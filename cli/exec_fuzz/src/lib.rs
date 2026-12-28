use std::io::{self, Write};
use std::path::Path;

use dx_adopt::SourceTree;
use dx_atomic_fs::path_io;
use dx_error::code::ErrorCode;
use dx_exec_core::common::{
    AppExit, Env, Failure, emit_event, emit_started, pre_exec, report_failure, resolve_failed,
    run_bazel_app, set_field,
};
use dx_exec_core::failure::error_event_of;
use dx_output::{FinishedCounts, OutputMode, command_finished};
use dx_path::label::Label;
use dx_plan::args::grammar::fuzz_seconds;
use dx_plan::args::{BuildMode, Invocation};
use dx_plan::plan::{plan_run, shell_join};
use dx_plan::resolve::{QueryRunner, exclude, resolve, run_label_query_file};
use dx_process::{Runner, operational_code};
use dx_process_core::lifecycle::STOP_SIGNALS;
use std::fs;

const DEFAULT_SECONDS: u64 = 60;
const CRASH_EXIT: i32 = 77;

fn runner_label(label: &str) -> String {
    format!("{label}_run")
}

fn out_dir(label: &str) -> String {
    let (package, name) =
        Label::parse(label).map_or(("", label), |parsed| (parsed.package, parsed.name));
    if package.is_empty() {
        format!(".cache/dx/fuzz/{name}/")
    } else {
        format!(".cache/dx/fuzz/{package}/{name}/")
    }
}

fn newest_crash(workspace: &Path, dir: &str) -> io::Result<Option<String>> {
    let listed = path_io::read_dir(&workspace.join(dir)).map_err(io::Error::from);
    Ok(path_io::if_exists(listed)?
        .unwrap_or_default()
        .iter()
        .filter_map(|path| Some((path, path.file_name()?.to_string_lossy())))
        .filter(|(_, name)| name.starts_with("crash-"))
        .max_by_key(|(path, _)| path.metadata().and_then(|meta| meta.modified()).ok())
        .map(|(_, name)| format!("{dir}{name}")))
}

#[must_use]
#[inline]
pub fn execute_fuzz(invocation: &Invocation, env: Env<'_>) -> i32 {
    let Env {
        runner,
        query_runner,
        out,
        err,
        tree,
        ..
    } = env;
    let json = invocation.output == OutputMode::Json;
    if json && let Err(exit) = emit_started(invocation, out) {
        return exit;
    }
    let code = match fuzz_targets(invocation, tree, runner, query_runner, out, err) {
        Ok(code) => code,
        Err(exit) => return exit,
    };
    if json && let Err(exit) = emit_event(out, &command_finished(code, &FinishedCounts::default()))
    {
        return exit;
    }
    code
}

fn report_crash(
    invocation: &Invocation,
    workspace: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
    label: &str,
    dir: &str,
) -> Result<i32, i32> {
    let run = runner_label(label);
    let crash = newest_crash(workspace, dir)
        .unwrap_or_else(|error| {
            dx_output::write_stderr(err, format_args!("dx: warning: {error}\n"));
            None
        })
        .unwrap_or_else(|| dir.to_owned());
    let repro = [
        "dx".to_owned(),
        "run".to_owned(),
        run.clone(),
        "--".to_owned(),
        "--repro".to_owned(),
        crash.clone(),
    ];
    let failure = Failure::new(
        ErrorCode::FuzzCrash,
        &format!("{label} crashed"),
        operational_code(),
    )
    .with_next(format!("run `{}` to replay the crash.", shell_join(&repro)));
    if invocation.output != OutputMode::Json {
        return Ok(report_failure(invocation.output, out, err, &failure));
    }
    let mut event = error_event_of(&failure)?;
    set_field(&mut event, "target", label);
    set_field(&mut event, "runner", run);
    set_field(&mut event, "crash_path", crash);
    set_field(&mut event, "repro", repro.as_slice());
    emit_event(out, &event)?;
    Ok(failure.exit)
}

fn report_runner_failure(
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
    run: &str,
    exit: AppExit,
) -> Result<i32, i32> {
    let AppExit { code, signal } = exit;
    let message = match signal {
        Some(signo) => format!("{run} terminated by signal {signo}"),
        None => format!("{run} exited {code}"),
    };
    let failure = Failure::new(ErrorCode::FuzzFailed, &message, code);
    if output != OutputMode::Json {
        return Ok(report_failure(output, out, err, &failure));
    }
    emit_event(out, &error_event_of(&failure)?)?;
    Ok(code)
}

fn fuzz_targets(
    invocation: &Invocation,
    tree: &SourceTree,
    runner: &dyn Runner,
    query_runner: &dyn QueryRunner,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32, i32> {
    let workspace = tree.root();
    let startup = &invocation.bazel_startup_options;
    let seconds = invocation.budget.as_deref().map_or(DEFAULT_SECONDS, |raw| {
        fuzz_seconds(raw).unwrap_or(DEFAULT_SECONDS)
    });
    let scope = match resolve(&invocation.targets, tree, query_runner, startup) {
        Ok(scope) => scope,
        Err(error) => return Err(resolve_failed(invocation.output, out, err, &error)),
    };
    let expression = exclude::tagged_query(&scope, "dx-fuzz", str::to_owned);
    let labels = match run_label_query_file(
        &expression,
        "dx-fuzz targets",
        workspace,
        query_runner,
        startup,
    ) {
        Ok(labels) => labels,
        Err(error) => return Err(resolve_failed(invocation.output, out, err, &error)),
    };
    if labels.is_empty() {
        dx_output::write_stderr(err, format_args!("dx: no dx-fuzz targets in scope\n"));
        return Ok(0);
    }
    let mut status = 0i32;
    for label in &labels {
        let dir = out_dir(label);
        if let Err(error) = fs::create_dir_all(workspace.join(&dir)) {
            let failure = Failure::new(
                ErrorCode::FuzzFailed,
                &format!("cannot create {dir}: {error}"),
                operational_code(),
            );
            return Err(report_failure(invocation.output, out, err, &failure));
        }
        let mut app_args = vec![
            "--time".to_owned(),
            seconds.to_string(),
            "--out".to_owned(),
            dir.clone(),
        ];
        if let Some(jobs) = invocation.jobs {
            app_args.extend(["--jobs".to_owned(), jobs.to_string()]);
        }
        let run = runner_label(label);
        let plan = match plan_run(
            &run,
            invocation.raw_bazel_options(),
            &app_args,
            BuildMode::Dev,
            startup,
        ) {
            Ok(plan) => plan,
            Err(error) => {
                return Err(pre_exec(invocation.output, out, err, &error.to_string()));
            }
        };
        if !invocation.quiet {
            dx_output::write_stderr(err, format_args!("Fuzzing {label} for {seconds}s\n"));
        }
        let exit = run_bazel_app(invocation, out, err, workspace, runner, &plan.argv, &[])?;
        if exit
            .signal
            .is_some_and(|signal| STOP_SIGNALS.contains(&signal))
        {
            return Ok(exit.code);
        }
        let code = match (exit.signal, exit.code) {
            (None, 0i32) => continue,
            (None, CRASH_EXIT) => report_crash(invocation, workspace, out, err, label, &dir)?,
            _ => report_runner_failure(invocation.output, out, err, &run, exit)?,
        };
        if status == 0i32 {
            status = code;
        }
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::{newest_crash, out_dir};
    use dx_cli_testing::{Cli, invocation};
    use dx_error::code::ErrorCode;
    use dx_exec_core::common::Env;
    use dx_plan::args::Invocation;
    use dx_plan::resolve::QueryResult;
    use dx_testing::cli::{event_kinds, json_events, next_steps, stderr_diagnostics};

    #[derive(Debug)]
    enum Fuzz {}

    impl Cli for Fuzz {
        fn execute(invocation: &Invocation, env: Env<'_>) -> i32 {
            super::execute_fuzz(invocation, env)
        }
    }

    type Harness = dx_cli_testing::Harness<Fuzz>;

    fn labels(output: &str) -> QueryResult {
        QueryResult {
            code: Some(0),
            stdout: output.as_bytes().to_vec(),
            stderr: Vec::new(),
        }
    }

    #[test]
    fn out_dirs_follow_the_package_and_name() {
        assert_eq!(out_dir("//pkg:parser"), ".cache/dx/fuzz/pkg/parser/");
        assert_eq!(out_dir("//a/b:c"), ".cache/dx/fuzz/a/b/c/");
        assert_eq!(out_dir("//:x"), ".cache/dx/fuzz/x/");
        assert_eq!(out_dir("//parser:parser"), ".cache/dx/fuzz/parser/parser/");
        assert_ne!(out_dir("//parser:parser"), out_dir("//:parser"));
    }

    #[test]
    fn a_crash_directory_that_cannot_be_listed_is_an_error() {
        let scratch = dx_test_scratch::tempdir("fuzz-list-");
        assert_eq!(newest_crash(scratch.path(), "absent/").ok(), Some(None));
        let error = newest_crash(scratch.path(), "nul\0/").expect_err("not a path");
        assert!(error.to_string().starts_with("cannot list "), "{error}");
    }

    #[test]
    fn a_crash_prints_the_reproduce_line_and_exits_1() {
        let harness = Harness::new("fuzz-crash");
        harness
            .query
            .outputs
            .borrow_mut()
            .push(labels("//fixture:x\n"));
        harness.write_source(".cache/dx/fuzz/fixture/x/crash-abc", "boom");
        let inv = invocation(&["fuzz", "//fixture:x", "--budget", "1s", "--offline"]);
        let mut err = Vec::new();
        let run = harness.probe_streams(&inv, &[Some(77i32)], &mut Vec::new(), &mut err);
        let err_3 = String::from_utf8(err).expect("stderr");
        assert_eq!(run.code, 1i32, "{err_3}");
        assert_eq!(
            stderr_diagnostics(&err_3),
            [("fuzz_crash", "//fixture:x crashed")],
            "{err_3}"
        );
        assert_eq!(
            next_steps(&err_3),
            [
                "run `dx run //fixture:x_run -- --repro .cache/dx/fuzz/fixture/x/crash-abc` to replay the crash."
            ],
            "{err_3}"
        );
        let argv = &run.argv[0];
        assert!(argv.contains(&"//fixture:x_run".to_owned()), "{argv:?}");
        let separator = argv.iter().position(|arg| arg == "--");
        let offline = argv
            .iter()
            .position(|arg| arg == "--repository_disable_download");
        assert!(offline.is_some() && offline < separator, "{argv:?}");
        for arg in ["--time", "1", "--out", ".cache/dx/fuzz/fixture/x/"] {
            assert!(argv.contains(&arg.to_owned()), "{argv:?}");
        }
    }

    #[test]
    fn json_output_reports_each_crash_without_bazel() {
        let harness = Harness::new("fuzz-json");
        harness
            .query
            .outputs
            .borrow_mut()
            .push(labels("//fixture:x\n"));
        harness.write_source(".cache/dx/fuzz/fixture/x/crash-abc", "boom");
        let inv = invocation(&["fuzz", "//fixture:x", "--output", "json"]);
        let mut out = Vec::new();
        let mut err = Vec::new();
        let run = harness.probe_streams(&inv, &[Some(77i32)], &mut out, &mut err);
        assert_eq!(run.code, 1i32);
        let out_2 = String::from_utf8(out).expect("stdout");
        let events: Vec<serde_json::Value> = out_2
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        let kinds: Vec<&str> = events
            .iter()
            .map(|event| event["event"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            ["command_started", "error", "command_finished"],
            "{out_2}"
        );
        let crash = &events[1];
        assert_eq!(crash["code"], "fuzz_crash");
        assert_eq!(crash["target"], "//fixture:x");
        assert_eq!(crash["runner"], "//fixture:x_run");
        assert_eq!(crash["crash_path"], ".cache/dx/fuzz/fixture/x/crash-abc");
        assert_eq!(
            crash["repro"],
            serde_json::json!([
                "dx",
                "run",
                "//fixture:x_run",
                "--",
                "--repro",
                ".cache/dx/fuzz/fixture/x/crash-abc"
            ])
        );
        assert_eq!(
            crash["next"],
            "run `dx run //fixture:x_run -- --repro .cache/dx/fuzz/fixture/x/crash-abc` to replay the crash."
        );
        assert!(!out_2.contains("bazel"), "{out_2}");
        assert_eq!(events[2]["exit_code"], 1i32);
    }

    #[test]
    fn a_clean_run_exits_0_and_a_tool_error_keeps_its_code() {
        for (name, exit, want) in [("fuzz-clean", 0i32, 0i32), ("fuzz-tool", 3i32, 3i32)] {
            let harness = Harness::new(name);
            harness
                .query
                .outputs
                .borrow_mut()
                .push(labels("//fixture:x\n"));
            let inv = invocation(&["fuzz", "//fixture:x"]);
            let mut err = Vec::new();
            let run = harness.probe_streams(&inv, &[Some(exit)], &mut Vec::new(), &mut err);
            let err_2 = String::from_utf8(err).expect("stderr");
            assert_eq!(run.code, want, "{err_2}");
            assert!(!err_2.contains("crashed"), "{err_2}");
            let argv = &run.argv[0];
            assert!(argv.contains(&"60".to_owned()), "{argv:?}");
        }
    }

    #[test]
    fn a_runner_that_fails_without_a_crash_reports_its_exit_and_the_next_step() {
        let harness = Harness::new("fuzz-failed");
        for json in [false, true] {
            harness
                .query
                .outputs
                .borrow_mut()
                .push(labels("//fixture:x\n"));
            let mut words = vec!["fuzz", "//fixture:x"];
            if json {
                words.push("--output=json");
            }
            let mut out = Vec::new();
            let mut err = Vec::new();
            let run = harness.probe_streams(&invocation(&words), &[Some(3i32)], &mut out, &mut err);
            assert_eq!(run.code, 3i32);
            let message = "//fixture:x_run exited 3";
            let next = ErrorCode::FuzzFailed.step();
            if json {
                let events = json_events(&String::from_utf8(out).expect("stdout"));
                assert_eq!(
                    event_kinds(&events),
                    ["command_started", "error", "command_finished"]
                );
                assert_eq!(events[1]["code"], "fuzz_failed");
                assert_eq!(events[1]["message"], message);
                assert_eq!(events[1]["next"], next);
            } else {
                let text = String::from_utf8(err).expect("stderr");
                assert_eq!(stderr_diagnostics(&text), [("fuzz_failed", message)]);
                assert_eq!(next_steps(&text), [next]);
            }
        }
    }

    #[test]
    fn a_crash_directory_that_cannot_be_made_ends_the_json_stream_once() {
        let harness = Harness::new("fuzz-no-dir");
        harness
            .query
            .outputs
            .borrow_mut()
            .push(labels("//fixture:x\n"));
        harness.write_source(".cache/dx/fuzz/fixture", "a file");
        let inv = invocation(&["fuzz", "//fixture:x", "--output=json"]);
        let mut out = Vec::new();
        let run = harness.probe_streams(&inv, &[], &mut out, &mut Vec::new());
        assert_eq!(run.code, 1i32);
        assert!(run.argv.is_empty(), "{:?}", run.argv);
        let events = json_events(&String::from_utf8(out).expect("stdout"));
        assert_eq!(
            event_kinds(&events),
            ["command_started", "error", "command_finished"]
        );
        assert_eq!(events[1]["code"], "fuzz_failed");
    }

    #[test]
    fn a_pattern_leaves_out_manual_targets_and_a_label_does_not() {
        let fuzz = r#"attr(tags, "[\[ ]dx-fuzz[,\]]", "#;
        let manual = r#"attr(tags, "[\[ ]manual[,\]]", "#;
        let cases = [
            (
                "//...",
                format!(r#"{fuzz}set("//...")) except {manual}set("//..."))"#),
            ),
            ("//fixture:x", format!(r#"{fuzz}set("//fixture:x"))"#)),
        ];
        for (scope, want) in cases {
            let harness = Harness::new("fuzz-manual");
            harness.query.outputs.borrow_mut().push(labels(""));
            let run = harness.probe_with(&invocation(&["fuzz", scope]), &[]);
            assert_eq!(run.code, 0i32, "{run:?}");
            assert_eq!(*harness.query.expressions.borrow(), [want]);
        }
    }

    #[test]
    fn a_stop_signal_ends_the_command_before_the_next_target() {
        let harness = Harness {
            app_signal: Some(2),
            ..Harness::new("fuzz-stopped")
        };
        harness
            .query
            .outputs
            .borrow_mut()
            .push(labels("//fixture:a\n//fixture:b\n"));
        let (code, _, err) = harness.run(&["fuzz", "//..."]);
        assert_eq!(code, 130i32, "{err}");
        assert!(err.contains("Fuzzing //fixture:a"), "{err}");
        assert!(!err.contains("//fixture:b"), "{err}");
        assert!(stderr_diagnostics(&err).is_empty(), "{err}");
    }

    #[test]
    fn no_fuzz_targets_is_not_an_error() {
        let harness = Harness::new("fuzz-none");
        harness.query.outputs.borrow_mut().push(labels(""));
        let inv = invocation(&["fuzz", "//fixture:x"]);
        let run = harness.probe_with(&inv, &[]);
        assert_eq!(run.code, 0i32, "{run:?}");
        assert!(run.argv.is_empty(), "{run:?}");
    }
}
