mod auto_sync;
#[cfg(test)]
mod changed_coverage_tests;

#[cfg(test)]
pub(crate) mod test_support;
mod watch;
#[cfg(test)]
mod worktree_tests;
use crate::framed_stream::{FramedStream, StreamHead};
use core::time::Duration;
use dx_adopt::SourceTree;
use dx_error::code::ErrorCode;
use dx_exec_adopt::{AdoptEnv, ImportEnv};
use dx_exec_core::common;
use dx_exec_core::common::LatchedOut;
use dx_exec_core::failure::Failure;
use dx_exec_sync::ide_refresh::{self, Failed, Request};
use dx_output::{FinishedCounts, OutputMode};
use dx_process::runner::Holding;
use dx_shipped_configs::SHIPPED_CONFIGS;
use dx_update::discover::Fetch as _;
use dx_worktree::pool::BusyHold;
use dx_worktree::pool::POOL_LOCK_WAIT;
use dx_worktree::pool::Who;
use dx_worktree::pool::{hold_busy, lease_for_workspace};
use std::env;
use std::io::Write;
use std::path::Path;

use dx_plan::args::{Command, Invocation};

pub use dx_exec_core::common::{ActionTally, Env, print_actions};
pub use dx_exec_core::failure::{
    cancel, install_panic_events, install_panic_hint, set_usage_command,
};
pub use dx_exec_worktree::{hook_kind, run_worktree_hook};

const INIT_ATTRIBUTES_PHASE: &str = "attributes";
const INIT_FILES_PHASE: &str = "files";

const INIT_IMPORT_PHASE: &str = "import";

pub(crate) fn execute_until(
    invocation: &Invocation,
    env: Env<'_>,
    withdraw: &dyn Fn() -> bool,
) -> i32 {
    if invocation.command == Command::Run {
        return dx_exec_workflow::execute_run_until(invocation, env, withdraw);
    }
    execute(invocation, env)
}

fn lease_refusal(invocation: &Invocation, workspace: &Path) -> Option<String> {
    let who = Who::from_env(&|name| env::var(name).ok().filter(|value| !value.is_empty()));
    lease_refusal_for(slot_command(invocation), workspace, &who)
}

const fn slot_exempt(command: Command) -> bool {
    matches!(command, Command::Worktree | Command::Completion)
}

const fn slot_command(invocation: &Invocation) -> Command {
    if invocation.clean_disk {
        Command::Worktree
    } else {
        invocation.command
    }
}

fn hold_slot(
    command: Command,
    workspace: &Path,
    wait: Duration,
) -> Option<Result<BusyHold, dx_error::DxError>> {
    if slot_exempt(command) {
        return None;
    }
    hold_busy(workspace, wait)
}

fn lease_refusal_for(command: Command, workspace: &Path, who: &Who) -> Option<String> {
    if slot_exempt(command) {
        return None;
    }
    let (path, record) = lease_for_workspace(workspace)?;
    if who.bypass || !record.refuses(who) {
        return None;
    }
    Some(format!(
        "{} is leased to {}; run dx worktree add <branch> for your own slot",
        path.display(),
        record.holder(true).unwrap_or_default()
    ))
}

#[must_use]
#[inline]
pub fn execute(invocation: &Invocation, env: Env<'_>) -> i32 {
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
        tree,
        pid,
        nonce,
        out,
        err,
        ci,
        audit_today,
        actions,
        proc_root,
        edit_commit_json,
    } = env;
    let mut framed = FramedStream::new(out, StreamHead::of(invocation));
    let mut latched = LatchedOut::new(&mut framed);
    let code = dispatch(
        invocation,
        Env {
            workspace,
            runner,
            query_runner,
            temp_dir,
            tree,
            pid,
            nonce,
            out: &mut latched,
            err,
            ci,
            audit_today,
            actions,
            proc_root,
            edit_commit_json,
        },
    );
    if code == 0 {
        latched.exit_code(code)
    } else {
        code
    }
}

fn dispatch(invocation: &Invocation, env: Env<'_>) -> i32 {
    debug_assert!(
        invocation.output != OutputMode::Diff || invocation.command.supports_diff(),
        "{} rejects --diff",
        invocation.command.name()
    );
    if invocation.here {
        let Env { out, err, .. } = env;
        return common::pre_exec(
            invocation.output,
            out,
            err,
            "option \"--here\" needs cwd resolution",
        );
    }
    let busy = match hold_slot(slot_command(invocation), env.workspace, POOL_LOCK_WAIT) {
        Some(Err(refusal)) => {
            let Env { out, err, .. } = env;
            return common::refusal_dx_error(invocation.output, out, err, &refusal);
        }
        held => held.and_then(Result::ok),
    };
    if let Some(refusal) = lease_refusal(invocation, env.workspace) {
        let Env { out, err, .. } = env;
        return common::refusal(invocation.output, out, err, &refusal);
    }
    let holding = busy
        .as_ref()
        .map(|hold| Holding::new(env.runner, vec![hold.file()]));
    match holding.as_ref() {
        Some(guard) => dispatch_command(
            invocation,
            Env {
                workspace: env.workspace,
                runner: guard,
                query_runner: env.query_runner,
                temp_dir: env.temp_dir,
                tree: env.tree,
                pid: env.pid,
                nonce: env.nonce,
                out: &mut *env.out,
                err: &mut *env.err,
                ci: env.ci,
                audit_today: env.audit_today,
                actions: env.actions,
                proc_root: env.proc_root,
                edit_commit_json: env.edit_commit_json,
            },
        ),
        None => dispatch_command(invocation, env),
    }
}

#[must_use]
#[inline]
pub fn source_tree(invocation: &Invocation, workspace: &Path) -> SourceTree {
    if lists_once(invocation) {
        SourceTree::settled(workspace)
    } else {
        SourceTree::changing(workspace)
    }
}

fn lists_once(invocation: &Invocation) -> bool {
    matches!(
        invocation.command,
        Command::Build
            | Command::Check
            | Command::Coverage
            | Command::Fetch
            | Command::Format
            | Command::Generate
            | Command::Lint
            | Command::Test
            | Command::Typecheck
    )
}

fn dispatch_command(invocation: &Invocation, mut env: Env<'_>) -> i32 {
    let _files =
        (lists_once(invocation) && !invocation.applies()).then(dx_adopt::FileSnapshot::begin);
    let code = dispatch_inner(
        invocation,
        Env {
            out: &mut *env.out,
            err: &mut *env.err,
            ..env
        },
    );
    if code == 0i32 {
        auto_sync::after_success(invocation, &mut env);
    }
    code
}

fn with_adopt_env<T>(
    invocation: &Invocation,
    env: Env<'_>,
    run: impl FnOnce(AdoptEnv<'_>) -> T,
) -> T {
    let Env {
        workspace,
        runner,
        query_runner,
        out,
        err,
        ..
    } = env;
    let release_base = env::var(dx_env_vars::RELEASE_BASE_URL).ok();
    run(AdoptEnv {
        err,
        host: dx_adopt::host_platform(),
        out,
        query_runner,
        refresh_ide: &|bazel: &str| {
            ide_refresh::refresh(
                &Request {
                    failed: Failed::Retry,
                    program: bazel,
                    query_runner,
                    startup: &invocation.bazel_startup_options,
                    tree: &SourceTree::changing(workspace),
                    vars: runner.vars(),
                },
                &|_line| {},
            )
        },
        registry: &|url: &str| {
            dx_exec_update::registry_fetch(workspace, &invocation.bazel_head()).get(url)
        },
        release_base: release_base.as_deref(),
        release_source: &|url: &str| {
            dx_exec_update::release_fetch(workspace, &invocation.bazel_head(), url)
        },
        runner,
        workspace,
    })
}

fn execute_adoption(invocation: &Invocation, env: Env<'_>) -> i32 {
    with_adopt_env(invocation, env, |adopt| {
        dx_exec_adopt::execute_adoption(invocation, adopt)
    })
}

fn init_then_generate(invocation: &Invocation, env: Env<'_>) -> i32 {
    let output = invocation.output;
    let json = output == OutputMode::Json;
    let Env {
        workspace,
        runner,
        query_runner,
        temp_dir,
        tree,
        pid,
        nonce,
        out,
        err,
        ci,
        audit_today,
        actions,
        proc_root,
        edit_commit_json,
    } = env;
    let init = invocation.command.name();
    if json && let Err(exit) = common::emit_started(invocation, out) {
        return exit;
    }
    let finish = |sink: &mut dyn Write, code: i32| {
        if json {
            let finished = dx_output::command_finished(code, &FinishedCounts::default());
            return common::emit_event(sink, &finished).map_or_else(|exit| exit, |()| code);
        }
        code
    };
    let mut held = dx_exec_adopt::NextSteps::default();
    let adopted = dx_exec_check::relay_command(
        (init, INIT_FILES_PHASE),
        output,
        out,
        err,
        &mut |phase_out, phase_err| {
            let (code, steps) = with_adopt_env(
                invocation,
                Env {
                    workspace,
                    runner,
                    query_runner,
                    temp_dir,
                    tree,
                    pid,
                    nonce,
                    out: phase_out,
                    err: phase_err,
                    ci,
                    audit_today,
                    actions,
                    proc_root,
                    edit_commit_json,
                },
                |adopt| dx_exec_adopt::execute_init_holding_steps(invocation, adopt),
            );
            held = steps;
            code
        },
    );
    match adopted {
        Ok(0) => {}
        Ok(code) => return finish(out, code),
        Err(exit) => return exit,
    }
    let dir = invocation.targets.first().map_or("", String::as_str);
    let root = workspace.join(dir);
    let changed_tree = SourceTree::changing(&root);
    let mut attributes = dx_import::Attributes::new();
    let imported = match dx_exec_check::relay_command(
        (init, INIT_IMPORT_PHASE),
        output,
        out,
        err,
        &mut |phase_out, phase_err| {
            dx_exec_adopt::execute_import(
                invocation,
                ImportEnv {
                    attributes: &mut attributes,
                    err: phase_err,
                    out: phase_out,
                    query_runner,
                    root: &root,
                    runner,
                },
            )
        },
    ) {
        Ok(code) => code,
        Err(exit) => return exit,
    };
    let generate = invocation.init_generate_request();
    let run_generate = |sink: &mut dyn Write, errors: &mut dyn Write| {
        dx_exec_check::relay_command(
            (init, Command::Generate.name()),
            output,
            sink,
            errors,
            &mut |phase_out, phase_err| {
                dx_exec_generate::execute_generate_request(
                    &generate,
                    Env {
                        workspace: &root,
                        runner,
                        query_runner,
                        temp_dir,
                        tree: &changed_tree,
                        pid,
                        nonce,
                        out: phase_out,
                        err: phase_err,
                        ci,
                        audit_today,
                        actions,
                        proc_root,
                        edit_commit_json,
                    },
                )
            },
        )
    };
    let generated = match run_generate(out, err) {
        Ok(code) => code,
        Err(exit) => return exit,
    };
    if !attributes.is_empty() {
        let copied = dx_exec_check::relay_command(
            (init, INIT_ATTRIBUTES_PHASE),
            output,
            out,
            err,
            &mut |phase_out, phase_err| {
                dx_exec_adopt::execute_attributes(
                    invocation,
                    &root,
                    &attributes,
                    phase_out,
                    phase_err,
                )
            },
        );
        match copied {
            Ok(0) => {}
            Ok(code) => return finish(out, code),
            Err(exit) => return exit,
        }
        if generated == 0 {
            match run_generate(out, err) {
                Ok(0) => {}
                Ok(code) => return finish(out, code),
                Err(exit) => return exit,
            }
        }
    }
    if generated != 0 {
        return finish(out, generated);
    }
    match dx_generate::sync(&root, SHIPPED_CONFIGS, &mut || {
        dx_adopt::detected(&changed_tree)
    }) {
        Ok(_) => {
            if imported == 0
                && let Err(exit) = held.write(out, err)
            {
                return exit;
            }
            finish(out, imported)
        }
        Err(error) => common::report_failure(
            output,
            out,
            err,
            &Failure::new(
                ErrorCode::InitFailed,
                &format!(".dx not synced after generate: {error}"),
                1,
            ),
        ),
    }
}

fn dispatch_inner(invocation: &Invocation, env: Env<'_>) -> i32 {
    match invocation.command {
        Command::Init if invocation.applies() && !invocation.no_generate => {
            init_then_generate(invocation, env)
        }
        Command::Init
        | Command::Upgrade
        | Command::Status
        | Command::Completion
        | Command::Config => execute_adoption(invocation, env),
        Command::Watch => watch::execute_watch(invocation, env),
        Command::Check => dx_exec_check::execute_umbrella(invocation, env),
        Command::Bench => dx_exec_bench::execute_bench(invocation, env),
        Command::Build
        | Command::Test
        | Command::Coverage
        | Command::Run
        | Command::Deploy
        | Command::Fetch => dx_exec_workflow::execute_workflow(invocation, env),
        Command::Generate => generate_then_sync(invocation, &mut { env }),
        Command::Clean if invocation.clean_disk => {
            dx_exec_worktree::execute_clean_disk(invocation, env)
        }
        Command::Clean => dx_exec_clean::execute_clean(
            invocation,
            env,
            &|name| env::var_os(name),
            dx_atomic_fs::commit::DEFAULT_COMMIT_LOCK_TIMEOUT,
        ),
        Command::Sync => dx_exec_sync::execute_managed(invocation, env),
        Command::Security | Command::License => dx_exec_audit::execute_audit(invocation, env),
        Command::Add | Command::Remove | Command::Update => {
            dx_exec_update::execute_update(invocation, env, &dispatch_inner)
        }
        Command::Docs => dx_exec_docs::execute_docs(invocation, env),
        Command::Lint | Command::Typecheck | Command::Format => {
            dx_exec_quality::execute_quality(invocation, env)
        }
        Command::Worktree => dx_exec_worktree::execute_worktree(invocation, env),
        Command::Fuzz => dx_exec_fuzz::execute_fuzz(invocation, env),
    }
}

fn generate_then_sync(invocation: &Invocation, env: &mut Env<'_>) -> i32 {
    let code = dx_exec_generate::execute_generate(
        invocation,
        Env {
            out: &mut *env.out,
            err: &mut *env.err,
            ..*env
        },
    );
    if invocation.applies() {
        env.tree.forget();
        dx_exec_preset::sync_preset(invocation, env.tree, env.err);
    }
    code
}

#[cfg(test)]
mod tests {
    use super::test_support::{Fault, Sink};
    use super::test_support::{Harness, invocation};
    use super::{Env, execute, hold_slot, lease_refusal_for, source_tree};
    use core::time::Duration;
    use dx_atomic_fs::lease;
    use dx_ecosystems::Ecosystem;
    use dx_plan::args::Command;
    use dx_plan::resolve::QueryResult;
    use dx_worktree::pool::Who;
    use std::fs;
    use std::io::ErrorKind;

    const QUIET_ROWS: [(Command, &[&str]); 14] = [
        (Command::Generate, &["generate"]),
        (Command::Docs, &["docs"]),
        (Command::Sync, &["sync"]),
        (
            Command::Run,
            &[
                "run",
                "--bazel-option=--jobs=4",
                "//app:bin",
                "--",
                "--app-flag",
            ],
        ),
        (Command::Build, &["build"]),
        (Command::Test, &["test"]),
        (Command::Coverage, &["coverage"]),
        (Command::Bench, &["bench"]),
        (Command::Lint, &["lint"]),
        (Command::Typecheck, &["typecheck"]),
        (Command::Format, &["format"]),
        (Command::Check, &["check"]),
        (Command::Fetch, &["fetch"]),
        (Command::Deploy, &["deploy", "//app:bin"]),
    ];

    const NO_BAZEL_BUILD: [Command; 13] = [
        Command::Add,
        Command::Remove,
        Command::Init,
        Command::Security,
        Command::License,
        Command::Clean,
        Command::Update,
        Command::Upgrade,
        Command::Status,
        Command::Watch,
        Command::Worktree,
        Command::Config,
        Command::Fuzz,
    ];

    const RULES_GO_LOAD: &str = "load(\"@rules_go//go:def.bzl\", \"go_library\")\n";

    struct WritesBuildFile<R> {
        inner: R,
        build_file: std::path::PathBuf,
    }

    impl<R: dx_process::Runner> dx_process::Runner for WritesBuildFile<R> {
        fn run(
            &self,
            argv: &[String],
            cwd: &std::path::Path,
            env: &[(&str, &str)],
        ) -> std::io::Result<dx_process::ChildStatus> {
            fs::write(
                &self.build_file,
                "load(\"@rules_dx//javascript:defs.bzl\", \"javascript_library\")\n\
                 javascript_library(name = \"app\")\n",
            )?;
            self.inner.run(argv, cwd, env)
        }
    }

    #[test]
    fn a_generate_apply_leaves_dx_naming_the_families_of_the_build_files_it_wrote() {
        let harness = Harness::new("generate-then-sync");
        harness.write_source(
            "MODULE.bazel",
            "module(name = \"app\")\nbazel_dep(name = \"rules_dx\")\n",
        );
        let inv = invocation(&["generate", "--apply", "--output=text"]);
        let tree = source_tree(&inv, &harness.workspace);
        dx_exec_preset::sync_preset(&inv, &tree, &mut Vec::new());
        let families = || {
            fs::read_to_string(harness.workspace.join(".dx/bazelrc"))
                .expect("rc")
                .lines()
                .find_map(|line| line.strip_prefix("common --repo_env=DX_FAMILIES="))
                .expect("the families line")
                .split(',')
                .any(|family| family == "javascript")
        };
        assert!(!families());
        let runner = WritesBuildFile {
            inner: harness.runner(),
            build_file: harness.workspace.join("BUILD.bazel"),
        };
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let code = execute(
            &inv,
            Env {
                tree: &tree,
                ..harness.env(&runner, &mut stdout, &mut stderr)
            },
        );
        assert!(
            families(),
            "exit {code}: {}{}",
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        );
    }

    #[test]
    fn a_generate_reads_the_build_files_once_whether_or_not_it_applies() {
        for words in [&["generate"][..], &["generate", "--apply"]] {
            let root = dx_test_scratch::tempdir("dx-generate-tree-");
            dx_test_scratch::write(root.path(), "MODULE.bazel", "module(name = \"app\")\n")
                .unwrap();
            let tree = source_tree(&invocation(words), root.path());
            let edits = || {
                dx_adopt::plan_loaded_deps(&tree)
                    .expect("plan")
                    .edit
                    .is_some()
            };
            assert!(!edits(), "{words:?}");
            dx_test_scratch::write(root.path(), "svc/BUILD.bazel", RULES_GO_LOAD).unwrap();
            assert!(!edits(), "{words:?}");
            tree.forget();
            assert!(edits(), "{words:?}");
        }
    }

    #[test]
    fn a_lint_apply_leaves_the_settled_tree_reading_what_it_wrote() {
        let mut harness = Harness::new("lint-apply-settled-tree");
        harness.write_source("MODULE.bazel", "module(name = \"app\")\n");
        harness.write_source("svc/BUILD.bazel", &RULES_GO_LOAD.replacen('l', "#", 1));
        let fix = harness.replacement_in("svc/BUILD.bazel", b"l");
        let result = harness.paths_result(&["svc/BUILD.bazel"], vec![fix]);
        drop(harness.results.insert("//test:corpus".to_owned(), result));
        let inv = invocation(&["lint", "--apply", "--output=text"]);
        let tree = source_tree(&inv, &harness.workspace);
        let edits = || {
            dx_adopt::plan_loaded_deps(&tree)
                .expect("plan")
                .edit
                .is_some()
        };
        assert!(!edits());
        let runner = harness.runner();
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let code = execute(
            &inv,
            Env {
                tree: &tree,
                ..harness.env(&runner, &mut stdout, &mut stderr)
            },
        );
        let said = format!(
            "exit {code}: {}{}",
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        );
        assert_eq!(
            fs::read_to_string(harness.workspace.join("svc/BUILD.bazel")).expect("build file"),
            RULES_GO_LOAD,
            "{said}"
        );
        assert!(edits(), "{said}");
    }

    #[test]
    fn execute_latches_stdout_for_every_command() {
        for words in [&["clean", "--output=json"][..], &["clean"][..]] {
            let harness = Harness::new("latch-every-command");
            let inv = invocation(words);
            let runner = harness.runner();
            let mut sink = Sink::new(Fault::FlushFails(ErrorKind::BrokenPipe), 0);
            let code = harness.run_streams(&inv, &runner, &mut sink, &mut Vec::new());
            assert_eq!(code, 141i32, "{words:?}");
            let mut ok_sink = Sink::new(Fault::None, 0);
            let ok_code = harness.run_streams(&inv, &runner, &mut ok_sink, &mut Vec::new());
            assert_eq!(ok_code, 0i32, "{words:?}");
        }
    }

    #[test]
    fn execute_passes_nonzero_codes_through_a_failed_sink() {
        let harness = Harness::new("latch-nonzero");
        let mut inv = invocation(&["status"]);
        inv.here = true;
        let runner = harness.runner();
        let mut sink = Sink::new(Fault::FlushFails(ErrorKind::BrokenPipe), 0);
        let code = harness.run_streams(&inv, &runner, &mut sink, &mut Vec::new());
        assert_ne!(code, 0i32);
        assert_ne!(code, 141i32);
    }

    fn bazel_build_argvs(base: &[&str], agent: bool, output: &str) -> Vec<Vec<String>> {
        let mut words = base.to_vec();
        let at = words
            .iter()
            .position(|word| *word == "--")
            .unwrap_or(words.len());
        words.insert(at, output);
        let mut inv = invocation(&words);
        inv.agent = agent;
        let harness = Harness::new(&format!("agent-quiet-{}", words[0]));
        if words[0] == "bench" {
            harness.query.script_stdout("//app:bench\n");
        }
        if words[0] == "deploy" {
            harness.query.script_stdout("False|NONE|NONE|True");
        }
        let run = harness.probe_with(&inv, &[Some(0i32)]);
        run.argv
            .into_iter()
            .filter(|argv| {
                argv.iter().take_while(|arg| *arg != "--").any(|arg| {
                    matches!(
                        arg.as_str(),
                        "build" | "run" | "test" | "coverage" | "fetch"
                    )
                })
            })
            .collect()
    }

    #[test]
    fn agent_quiet_flags_reach_every_bazel_backed_json_command() {
        use dx_plan::args::AGENT_QUIET_FLAGS;
        use dx_plan::args::command::COMMANDS;
        for (command, words) in QUIET_ROWS {
            let argvs = bazel_build_argvs(words, true, "--output=json");
            assert!(
                !argvs.is_empty(),
                "{} launches no Bazel build",
                command.name()
            );
            for argv in &argvs {
                let end = argv
                    .iter()
                    .position(|arg| arg == "--")
                    .unwrap_or(argv.len());
                for flag in AGENT_QUIET_FLAGS {
                    assert!(
                        argv[..end].contains(&flag.to_owned()),
                        "{}: {flag}: {argv:?}",
                        command.name()
                    );
                    assert!(
                        !argv[end..].contains(&flag.to_owned()),
                        "{}: {flag} after --: {argv:?}",
                        command.name()
                    );
                }
            }
            if command == Command::Run {
                let app = argvs
                    .iter()
                    .find(|argv| argv.iter().any(|arg| arg == "--"))
                    .expect("app args");
                let end = app.iter().position(|arg| arg == "--").expect("app args");
                assert_eq!(app[end + 1..], ["--app-flag".to_owned()], "{app:?}");
                for argv in &argvs {
                    let position = |word: &str| argv.iter().position(|arg| arg == word);
                    let jobs = position("--jobs=4").expect("user option");
                    assert!(
                        AGENT_QUIET_FLAGS
                            .iter()
                            .all(|flag| position(flag).is_some_and(|at| at < jobs)),
                        "{argv:?}"
                    );
                    assert!(jobs < position("//app:bin").expect("label"), "{argv:?}");
                }
            }
            for (agent, output) in [(true, "--output=text"), (false, "--output=json")] {
                for argv in bazel_build_argvs(words, agent, output) {
                    assert!(
                        !argv.contains(&"--show_progress_rate_limit=60".to_owned()),
                        "{} agent={agent} {output}: {argv:?}",
                        command.name()
                    );
                }
            }
        }
        for meta in COMMANDS.iter().filter(|meta| meta.command.supports_json()) {
            let listed = QUIET_ROWS
                .iter()
                .any(|&(command, _)| command == meta.command)
                || NO_BAZEL_BUILD.contains(&meta.command);
            assert!(listed, "{} supports JSON but is not classified", meta.name);
        }
    }

    #[test]
    fn an_unknown_flag_launches_nothing() {
        for argv in [
            vec!["build", "--no-such-flag", "//a:one"],
            vec!["security", "--no-such-flag"],
            vec!["license", "--no-such-flag=false"],
            vec!["update", "--no-such-flag"],
            vec!["update", "cargo:anyhow", "1.2.3", "--no-such-flag"],
            vec!["upgrade", "--to=2.0.0", "--no-such-flag"],
        ] {
            let name = format!(
                "exec-dispatch-{}-{}",
                argv[0].trim_start_matches('-'),
                argv.len()
            );
            let harness = Harness::new(&name);
            let (code, _out, err) = harness.run(&argv);
            assert_ne!(code, 0i32, "{argv:?}");
            assert!(err.contains("--no-such-flag"), "{argv:?}: {err}");
            assert!(
                harness.seen_env.borrow().is_empty(),
                "{argv:?} launches nothing"
            );
        }
    }

    #[test]
    fn deferred_families_fail_closed_without_launch() {
        {
            let argv = vec!["security"];
            let name = format!("exec-deferred-{}", argv[0]);
            let harness = Harness::new(&name);
            let lock = Ecosystem::Maven.lockfiles()[0].as_str();
            harness.write_source(
                "MODULE.bazel",
                &format!("bazel_dep(name = \"rules_jvm_external\", version = \"7.1\")\nmaven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.from_toml(name = \"maven\", libs_versions_toml = \"//third_party/jvm:gradle/libs.versions.toml\")\nmaven.install(name = \"maven\", lock_file = \"//third_party/jvm:{lock}\")\n"),
            );
            harness.write_source(&format!("third_party/jvm/{lock}"), r#"{"artifacts": {}}"#);
            harness.query.outputs.borrow_mut().push(QueryResult {
                code: Some(1i32),
                stdout: Vec::new(),
                stderr: b"ERROR: no such repository\n".to_vec(),
            });
            let (code, _out, err) = harness.run(&argv);
            assert_eq!(code, 1i32, "{argv:?}");
            assert!(err.contains("audit_failed"), "{argv:?} fails closed: {err}");
        }
    }

    fn leased_slot(session: Option<&str>, held: bool) -> dx_test_scratch::TempDir {
        leased_slot_of(session, held, None, false, false)
    }

    fn leased_slot_of(
        session: Option<&str>,
        held: bool,
        agent: Option<&str>,
        unclaimed: bool,
        gone: bool,
    ) -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("dx-exec-lease-");
        let slot = scratch.path().join("pool").join("1");
        fs::create_dir_all(&slot).expect("slot");
        fs::create_dir_all(scratch.path().join("pool").join(".dx")).expect("meta");
        let record = serde_json::json!({
            "slot": 1u32,
            "held": held,
            "branch": Some("feature/a".to_owned()),
            "last_branch": null,
            "session": session.map(str::to_owned),
            "agent": agent.map(str::to_owned),
            "pid": Some(7u32),
            "pid_start": null,
            "boot_id": null,
            "gone": gone,
            "stopped_at": null,
            "unclaimed": unclaimed,
            "broken": false,
            "leased_at": 0u64,
            "last_used": 0u64,
            "lock_digest": null,
        });
        fs::write(
            scratch.path().join("pool").join(".dx").join("1.json"),
            serde_json::to_vec(&record).expect("json"),
        )
        .expect("record");
        scratch
    }

    fn who(session: Option<&str>) -> Who {
        Who::new(None, 99, session.map(str::to_owned))
    }

    #[test]
    fn commands_in_a_slot_leased_to_another_session_are_refused() {
        let scratch = leased_slot(Some("s1"), true);
        let inside = scratch.path().join("pool").join("1").join("sub");
        fs::create_dir_all(&inside).expect("sub");
        let refusal =
            lease_refusal_for(Command::Build, &inside, &who(Some("s2"))).expect("refused");
        assert!(refusal.contains("session s1"), "{refusal}");
        assert!(refusal.contains("dx worktree add"), "{refusal}");
        assert!(lease_refusal_for(Command::Status, &inside, &who(Some("s2"))).is_some());
    }

    #[test]
    fn bypass_callers_are_not_refused_in_another_sessions_slot() {
        let scratch = leased_slot(Some("s1"), true);
        let slot = scratch.path().join("pool").join("1");
        let mut bypass = who(Some("s2"));
        bypass.bypass = true;
        assert!(lease_refusal_for(Command::Build, &slot, &who(Some("s2"))).is_some());
        assert!(lease_refusal_for(Command::Build, &slot, &bypass).is_none());
    }

    fn agent_who(session: &str, agent: &str) -> Who {
        Who::new(Some(agent.to_owned()), 99, Some(session.to_owned()))
    }

    #[test]
    fn another_agent_of_the_same_session_is_refused() {
        let scratch = leased_slot_of(Some("s1"), true, Some("a1"), false, false);
        let slot = scratch.path().join("pool").join("1");
        let refusal =
            lease_refusal_for(Command::Build, &slot, &agent_who("s1", "a2")).expect("refused");
        assert!(refusal.contains("agent a1"), "{refusal}");
        assert!(refusal.contains("dx worktree add"), "{refusal}");
        assert!(lease_refusal_for(Command::Status, &slot, &agent_who("s1", "a2")).is_some());
    }

    #[test]
    fn the_same_agent_and_agentless_callers_are_not_refused() {
        let scratch = leased_slot_of(Some("s1"), true, Some("a1"), false, false);
        let slot = scratch.path().join("pool").join("1");
        assert!(lease_refusal_for(Command::Build, &slot, &agent_who("s1", "a1")).is_none());
        assert!(lease_refusal_for(Command::Build, &slot, &who(Some("s1"))).is_none());
    }

    #[test]
    fn unclaimed_and_gone_slots_keep_the_session_rule() {
        for (unclaimed, gone) in [(true, false), (false, true)] {
            let scratch = leased_slot_of(Some("s1"), true, Some("a1"), unclaimed, gone);
            let slot = scratch.path().join("pool").join("1");
            assert!(
                lease_refusal_for(Command::Build, &slot, &agent_who("s1", "a2")).is_none(),
                "unclaimed={unclaimed} gone={gone}"
            );
            assert!(lease_refusal_for(Command::Build, &slot, &who(Some("s2"))).is_some());
        }
    }

    #[test]
    fn execute_in_a_foreign_leased_slot_prints_one_line_and_no_usage() {
        let scratch = leased_slot(Some("session-that-is-not-ours"), true);
        let mut harness = Harness::new("exec-lease-refusal");
        harness.workspace = scratch.path().join("pool").join("1");
        harness.cwd = harness.workspace.clone();
        let (code, out, err) = harness.run(&["build", "//a:one"]);
        assert_eq!(code, dx_process::pre_exec_code());
        assert!(out.is_empty(), "{out}");
        assert!(err.starts_with("dx: "), "{err}");
        assert!(err.contains("dx worktree add"), "{err}");
        assert!(!err.contains("usage:"), "{err}");
        assert_eq!(err.lines().count(), 1, "{err}");
        assert!(harness.seen_env.borrow().is_empty());
    }

    #[test]
    fn a_slot_command_holds_the_busy_lock_until_it_returns() {
        let scratch = leased_slot(Some("s1"), true);
        let slot = scratch.path().join("pool").join("1");
        let busy = scratch.path().join("pool").join(".dx").join("1.busy");
        let held = hold_slot(Command::Test, &slot.join("sub"), Duration::from_secs(10))
            .expect("in a slot")
            .expect("free");
        assert!(lease::try_lock_file(&busy, false).expect("probe").is_none());
        let nested = hold_slot(Command::Check, &slot, Duration::from_secs(10))
            .expect("in a slot")
            .expect("shared");
        drop(held);
        drop(nested);
        drop(lease::acquire_exclusive_at(&busy, Duration::from_secs(10)).expect("free"));
        for command in [Command::Worktree, Command::Completion] {
            assert!(hold_slot(command, &slot, Duration::ZERO).is_none());
        }
        assert!(hold_slot(Command::Test, scratch.path(), Duration::ZERO).is_none());
    }

    #[test]
    fn a_slot_being_switched_refuses_after_the_wait() {
        let scratch = leased_slot(Some("s1"), true);
        let slot = scratch.path().join("pool").join("1");
        let busy = scratch.path().join("pool").join(".dx").join("1.busy");
        let switching = lease::acquire_exclusive_at(&busy, Duration::from_secs(10)).expect("free");
        let refusal = hold_slot(Command::Build, &slot, Duration::ZERO)
            .expect("in a slot")
            .expect_err("refused");
        assert_eq!(
            refusal.message(),
            "slot 1 is being switched by dx worktree; run the command again"
        );
        drop(switching);
    }

    #[test]
    fn the_holder_and_exempt_commands_are_not_refused() {
        let scratch = leased_slot(Some("s1"), true);
        let slot = scratch.path().join("pool").join("1");
        assert!(lease_refusal_for(Command::Build, &slot, &who(Some("s1"))).is_none());
        for command in [Command::Worktree, Command::Completion] {
            assert!(lease_refusal_for(command, &slot, &who(Some("s2"))).is_none());
        }
        assert!(lease_refusal_for(Command::Build, scratch.path(), &who(Some("s2"))).is_none());
    }

    #[test]
    fn a_session_set_by_the_guard_owns_its_lease() {
        let scratch = leased_slot(Some("s1"), true);
        let slot = scratch.path().join("pool").join("1");
        let guarded = |session: &'static str| {
            Who::from_env(&move |name: &str| {
                (name == "DX_WORKTREE_SESSION").then(|| session.to_owned())
            })
        };
        assert!(lease_refusal_for(Command::Build, &slot, &guarded("s1")).is_none());
        assert!(lease_refusal_for(Command::Build, &slot, &guarded("s2")).is_some());
        assert!(lease_refusal_for(Command::Build, &slot, &who(None)).is_some());
    }

    #[test]
    fn free_slots_and_leases_without_a_session_are_not_refused() {
        let free = leased_slot(Some("s1"), false);
        assert!(
            lease_refusal_for(
                Command::Build,
                &free.path().join("pool").join("1"),
                &who(Some("s2"))
            )
            .is_none()
        );
        let bare = leased_slot(None, true);
        assert!(
            lease_refusal_for(
                Command::Build,
                &bare.path().join("pool").join("1"),
                &who(Some("s2"))
            )
            .is_none()
        );
    }
}
