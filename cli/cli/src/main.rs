use std::io::{self, Write};
use std::path::{Path, PathBuf};

use api_spec_codegen::oapi_codegen;
use api_spec_codegen::preflight;
use collect_native::apple_post;
use core::iter;
use core::iter::Peekable;
use core::mem;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
use dx_bep::ParsedOptions;
use dx_cli::after_first_line::AfterFirstLine;
use dx_cli::exec;
use dx_cli::exec::AUDIT_TODAY_ENV;
use dx_cli::exec::first_run;
use dx_cli::exec::preset_sync;
use dx_cli::exec::remote_cache;
use dx_cli::portable_git;
use dx_cli::startup;
use dx_cli::state_loss_output::StateLossOutput;
use dx_cli::{ActionTally, Env, execute, print_actions};
use dx_docs_dart_extract::doc;
use dx_exec_core::common;
use dx_exec_core::common::flush_out;
use dx_exec_update::COMMIT_JSON_ENV;
use dx_http::Client;
use dx_http::Settings;
use dx_merge::lock;
#[cfg(unix)]
use dx_os_sys::errno::Guard;
#[cfg(unix)]
use dx_os_sys::signals;
use dx_output::NoticeEvent;
use dx_output::{OutputMode, write_stderr};
use dx_path::state;
use dx_plan::args;
use dx_plan::args::ArgsError;
use dx_plan::args::Command;
use dx_plan::args::Invocation;
use dx_plan::args::help;
use dx_plan::args::{is_discovery_exempt, json_output_intent, parse_with_ci};
use dx_plan::plan;
use dx_plan::plan::run_temp::RunTempDir;
use dx_plan::plan::{create_run_temp_dir, remove_on_stop};
use dx_plan::platform;
use dx_plan::resolve;
use dx_plan::resolve::wrapper_probe::{LaunchEnv, OptionsProbe, added_digest};
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::runner::BinaryLauncher;
use dx_process::slot_pool::worktree_lane;
use dx_process::{discover_real, operational_code, pre_exec_code, stdout_io_code};
use dx_process_core::bazel_prints;
use dx_process_core::groups;
use dx_process_core::groups::CODE_ORPHAN_PROCESS_GROUP_STOPPED;
use dx_process_core::groups::Reaped;
use dx_process_core::heartbeat;
use dx_process_core::lifecycle::{self, EnvPolicy, StreamOutput, StreamSpec, StreamStdin};
use dx_process_core::state_loss;
use dx_tool_resolve::cli;
use dx_worktree::pool::lease_for_dir;
use env_shard::writer;
use quality_preflight::terraform_preflight;
use quality_xml_check as xml_check;
use std::env;
use std::env::ArgsOs;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::process;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::UNIX_EPOCH;

const STOP_AT_ENV: &str = "DX_STOP_AT";

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    fn take(&self) -> Vec<u8> {
        mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Write for Captured {
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }
}

struct BinaryQueryRunner {
    bazel_runs: AtomicUsize,
    quiet: bool,
    run_dir: PathBuf,
    runner: BinaryLauncher,
}

impl QueryRunner for BinaryQueryRunner {
    fn bazel_runs(&self) -> usize {
        self.bazel_runs.load(Ordering::Relaxed)
    }

    fn fetch_registry_file(&self, url: &str) -> Option<Vec<u8>> {
        const LIMIT: u64 = 16 * 1024 * 1024;
        Client::new(Settings::default())
            .ok()?
            .bytes(url, &[], LIMIT)
            .ok()
    }

    fn free_disk_bytes(&self, path: &Path) -> Option<u64> {
        dx_process::disk_space(path).map(|space| space.free)
    }

    fn run_query(&self, argv: &[String], cwd: &Path) -> io::Result<QueryResult> {
        if argv.first().map(String::as_str) == Some(dx_process_core::launcher_argv0()) {
            let _before = self.bazel_runs.fetch_add(1, Ordering::Relaxed);
        }
        let stdout = Captured::default();
        let stderr = Captured::default();
        let bazel = argv
            .first()
            .is_some_and(|program| state_loss::is_bazel(program.as_ref()));
        let (launched, captured): (Vec<String>, Box<dyn Write + Send>) = if bazel {
            bazel_prints::print_filtered(argv.to_vec(), Box::new(stderr.clone()))
        } else {
            (argv.to_vec(), Box::new(stderr.clone()))
        };
        let mut spec = StreamSpec::new(
            launched.iter().map(Into::into).collect(),
            cwd.to_path_buf(),
            EnvPolicy::Inherited { extra: Vec::new() },
            lifecycle::stream_group(),
        );
        spec.stdin = StreamStdin::Null;
        spec.stdout = StreamOutput::Forward(Box::new(stdout.clone()));
        spec.stderr = StreamOutput::Forward(captured);
        let label = query_label(&launched);
        let status = heartbeat::while_running(
            &label,
            heartbeat::ticks(self.quiet, heartbeat::EVERY),
            &mut io::stderr(),
            || self.runner.stream(spec),
        )
        .map_err(|error| {
            if error.kind() == ErrorKind::InvalidInput {
                io::Error::new(ErrorKind::InvalidInput, "query needs a binary")
            } else {
                error
            }
        })?;
        let stderr = stderr.take();
        if bazel {
            bazel_prints::forward_print_warnings(&stderr);
        }
        Ok(QueryResult {
            code: status.and_then(|status| status.code),
            stdout: stdout.take(),
            stderr,
        })
    }

    fn effective_options(&self, argv: &[String], cwd: &Path) -> Option<ParsedOptions> {
        let probe = OptionsProbe::new(argv, &self.run_dir)?;
        let _before = self.bazel_runs.fetch_add(1, Ordering::Relaxed);
        let mut spec = StreamSpec::new(
            probe.argv().iter().map(Into::into).collect(),
            cwd.to_path_buf(),
            EnvPolicy::Inherited { extra: Vec::new() },
            lifecycle::stream_group(),
        );
        spec.stdin = StreamStdin::Null;
        spec.stdout = StreamOutput::Forward(Box::new(io::sink()));
        spec.stderr = StreamOutput::Forward(Box::new(io::sink()));
        let launched = heartbeat::while_running(
            &query_label(probe.argv()),
            heartbeat::ticks(self.quiet, heartbeat::EVERY),
            &mut io::stderr(),
            || self.runner.stream_unwatched(spec),
        );
        launched.is_ok().then(|| probe.options()).flatten()
    }

    fn run_query_added(
        &self,
        argv: &[String],
        cwd: &Path,
    ) -> io::Result<(QueryResult, Option<String>)> {
        let Some(probe) = OptionsProbe::new(argv, &self.run_dir) else {
            return self.run_query(argv, cwd).map(|result| (result, None));
        };
        let result = self.run_query(probe.argv(), cwd)?;
        let probed = probe.argv().to_vec();
        let added = probe
            .options()
            .map(|options| added_digest(&options, &probed, LaunchEnv::HOST));
        Ok((result, added))
    }
}

fn query_label(argv: &[String]) -> String {
    let program = argv.first().map_or("", |program| {
        Path::new(program)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or(program)
    });
    argv.iter()
        .skip(1)
        .find(|arg| !arg.starts_with('-'))
        .map_or_else(|| program.to_owned(), |verb| format!("{program} {verb}"))
}

#[cfg(unix)]
extern "C" fn forward_to_child(signo: i32) {
    let _errno = Guard::save();
    lifecycle::forward_stop(signo);
}

#[cfg(unix)]
fn install_forwarding() {
    // SAFETY: forward_to_child only saves errno and calls the async-signal-safe forward_stop.
    if let Err(error) = unsafe { signals::handle_stops(forward_to_child) } {
        eprintln!("dx: cannot forward stop signals: {error}");
    }
}

#[cfg(windows)]
fn install_forwarding() {
    if let Err(err) = lifecycle::install_console_stop() {
        eprintln!("dx: warning: cannot install the Ctrl-C handler: {err}");
    }
}

fn install_deadline() {
    let Some(text) = env::var_os(STOP_AT_ENV) else {
        return;
    };
    match text
        .to_str()
        .and_then(|text| text.trim().parse::<u64>().ok())
    {
        Some(seconds) => {
            lifecycle::stop_at(UNIX_EPOCH + Duration::from_secs(seconds), announce_deadline);
        }
        None => eprintln!(
            "dx: warning: ignoring {STOP_AT_ENV}={}: want seconds since the Unix epoch",
            text.to_string_lossy()
        ),
    }
}

fn announce_deadline() {
    eprintln!("dx: {STOP_AT_ENV} reached: stopping and writing the results so far");
}

#[cfg(unix)]
fn die_by_signal(signo: i32) {
    if signo > 0 && !lifecycle::deadline_passed() {
        let _cleaned = plan::clean_for_stop();
        if let Err(error) = signals::raise_default(signo) {
            eprintln!("dx: cannot re-raise signal {signo}: {error}");
        }
    }
}

#[cfg(not(unix))]
fn die_by_signal(_signo: i32) {}

fn startup_failure(stderr_text: &str, code: &str, message: &str, exit: i32, json: bool) -> i32 {
    write_stderr(&mut io::stderr(), format_args!("{stderr_text}\n"));
    if !json {
        return exit;
    }
    let stdout = io::stdout();
    let mut out = stdout.lock();
    if let Err(io_exit) = common::emit_startup_outcome(&mut out, code, message, exit) {
        return io_exit;
    }
    exit
}

fn usage_error(code: &str, message: &str, json: bool, command: Option<Command>) -> i32 {
    let usage = command.map_or_else(help::usage_banner, |cand| cand.usage().to_owned());
    startup_failure(
        &format!("dx: {message}\n{usage}"),
        code,
        message,
        pre_exec_code(),
        json,
    )
}

fn main() {
    if let Some(code) = run_as_tool() {
        process::exit(code);
    }
    install_forwarding();
    install_deadline();
    exec::install_panic_hint();
    let code = run();
    process::exit(code);
}

// LCOV_EXCL_START - reason: thin multicall shim, issue: 6517
fn run_as_tool() -> Option<i32> {
    use dx_cli::multicall::{Tool, subcommand_for, tool_for};
    use dx_path::host::Os;
    let mut args = env::args_os().peekable();
    let argv0 = args.next()?;
    let tool = if let Some(tool) = tool_for(Os::host(), &argv0) {
        tool
    } else {
        let tool = subcommand_for(Os::host(), args.peek()?)?;
        let _subcommand = args.next();
        tool
    };
    let lossy = |remaining: Peekable<ArgsOs>| -> Vec<String> {
        remaining
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    };
    let named = |name: &str, remaining: Peekable<ArgsOs>| -> Vec<String> {
        iter::once(name.to_owned())
            .chain(lossy(remaining))
            .collect()
    };
    Some(match tool {
        Tool::Runner => quality_runner_live::run_cli(&lossy(args)),
        Tool::QualityExec => quality_exec::run_cli(&lossy(args)),
        Tool::QualityParse => quality_worker::main_with(
            "quality_parse",
            quality_runner::split::parse_args,
            &lossy(args),
        ),
        Tool::QualityPlan => quality_worker::main_with(
            "quality_plan",
            quality_runner::split::plan_args,
            &lossy(args),
        ),
        Tool::Markdown => quality_markdown::entry::run_process(&lossy(args)),
        Tool::Notebook => quality_notebook::entry::run_process(&lossy(args)),
        Tool::Xml => xml_check::run_process(&lossy(args)),
        Tool::LspCheck => lsp_check::entry::run_process(&lossy(args)),
        Tool::CollectNative => collect_native::run_process(lossy(args)),
        Tool::EnvShardWriter => writer::run_process(&lossy(args)),
        Tool::CodegenShardWriter => codegen_shard::writer::run_process(&lossy(args)),
        Tool::DeployTool => dx_deploy_tools::deploy_tool_main(&named("deploy_tool", args)),
        Tool::ReleaseTree => release_tree::run_process(&lossy(args)),
        Tool::Capture => capture::run_process(args),
        Tool::CompileCheck => dx_compile_check::run_process(&lossy(args)),
        Tool::ApiSpecPreflight => preflight::run_process(&lossy(args)),
        Tool::OapiCodegen => oapi_codegen::run_process(&lossy(args)),
        Tool::CapnpcRustDx => capnpc_rust_dx::run_process(&lossy(args)),
        Tool::AvroExtract => dx_docs_avro_extract::run_process(&lossy(args)),
        Tool::DExtract => dx_docs_d_extract::run_process(&lossy(args)),
        Tool::FortranExtract => dx_docs_fortran_extract::run_process(&lossy(args)),
        Tool::LuaExtract => dx_docs_lua_extract::run_process(&lossy(args)),
        Tool::PerlExtract => dx_docs_perl_extract::run_process(&lossy(args)),
        Tool::ZigExtract => dx_docs_zig_extract::run_process(&lossy(args)),
        Tool::AndroidOps => i32::from(dx_android_ops::run(&lossy(args))),
        #[cfg(not(windows))]
        Tool::AppleOps => i32::from(dx_apple_ops::run(&lossy(args))),
        #[cfg(not(windows))]
        Tool::AppimagePacker => i32::from(appimage_packer::run(&lossy(args))),
        #[cfg(not(windows))]
        Tool::AppimageFile => i32::from(appimage_packer::refuse_file()),
        #[cfg(windows)]
        Tool::AppleOps | Tool::AppimagePacker | Tool::AppimageFile => return None,
        Tool::QtRustBridge => qt_rust_bridge::run_process(&lossy(args)),
        Tool::BeamExtract => dx_docs_beam_extract::run_process(&lossy(args)),
        Tool::CcExtract => dx_docs_cc_extract::run_process(&lossy(args)),
        Tool::ComponentExtract => dx_docs_component_extract::run_process(&lossy(args)),
        Tool::DartDoc => doc::run_process(&lossy(args)),
        Tool::DartExtract => dx_docs_dart_extract::run_process(&lossy(args)),
        Tool::DotnetExtract => dx_docs_dotnet_extract::run_process(&lossy(args)),
        Tool::GoExtract => dx_docs_go_extract::run_process(&lossy(args)),
        Tool::HaskellExtract => dx_docs_haskell_extract::run_process(&lossy(args)),
        Tool::JuliaExtract => dx_docs_julia_extract::run_process(&lossy(args)),
        Tool::OcamlExtract => dx_docs_ocaml_extract::run_process(&lossy(args)),
        Tool::PhpExtract => dx_docs_php_extract::run_process(&lossy(args)),
        Tool::PowershellExtract => dx_docs_powershell_extract::run_process(&lossy(args)),
        Tool::ProtobufExtract => dx_docs_protobuf_extract::run_process(&lossy(args)),
        Tool::PythonExtract => dx_docs_python_extract::run_process(&lossy(args)),
        Tool::RubyExtract => dx_docs_ruby_extract::run_process(&lossy(args)),
        Tool::RustExtract => dx_docs_rust_extract::run_process(&lossy(args)),
        Tool::SwiftExtract => dx_docs_swift_extract::run_process(&lossy(args)),
        Tool::TypescriptExtract => dx_docs_typescript_extract::run_process(&lossy(args)),
        Tool::JvmConvert => dx_docs_jvm_convert::run_process(&lossy(args)),
        Tool::SiteAggregate => dx_site_aggregate::run_process(&lossy(args)),
        Tool::SiteBuild => dx_site_build::run_process(&lossy(args)),
        Tool::SiteCheck => dx_site_check::run_process(&lossy(args)),
        Tool::LockCheck => dx_lock::check::run_check_process(&lossy(args)),
        Tool::LockMerge => lock::run_process(&lossy(args)),
        Tool::BufDiff => unified_diff::run_process(&args.collect::<Vec<_>>()),
        Tool::LuaLock => lua_lock::run_process(&lossy(args)),
        Tool::DLock => dub_lock::run_process(&lossy(args)),
        Tool::ZigLock => zig_lock::run_process(&lossy(args)),
        Tool::BicepLock => bicep_lock::run_process(&lossy(args)),
        Tool::TerraformLock => terraform_lock::run_process(&lossy(args)),
        Tool::TerraformPreflight => terraform_preflight::run_process(&lossy(args)),
        Tool::ToolResolve => cli::run_process(&lossy(args)),
        Tool::AnsibleLock => ansible_lock::run_process(&lossy(args)),
        Tool::ElixirLock => hex_lock::run_process(&lossy(args)),
        Tool::FortranLock => fpm_lock::run_process(&lossy(args)),
        Tool::OcamlLock => opam_lock::run_process(&lossy(args)),
        Tool::PerlLock => perl_lock::run_process(&lossy(args)),
        Tool::PhpLock => php_lock::run_process(&lossy(args)),
        Tool::PowershellLock => powershell_lock::run_process(&lossy(args)),
        Tool::RubyLock => ruby_lock::run_process(&lossy(args)),
        Tool::JavaLock => maven_lock::run_process(&lossy(args)),
        Tool::CsharpLock => nuget_lock::run_process(&lossy(args)),
        Tool::DartLock => pub_lock::run_process(&lossy(args)),
        Tool::HaskellLock => cabal_lock::run_process(&lossy(args)),
        Tool::SwiftLock => swift_lock::run_process(&lossy(args)),
        Tool::Archiver => dx_deploy_tools::entry::archiver(&named("archiver", args)),
        Tool::Hasher => dx_deploy_tools::entry::hasher(&named("hasher", args)),
        Tool::SizeChecker => dx_deploy_tools::entry::size_checker(&named("size_checker", args)),
        Tool::CloudflareVerify => {
            dx_deploy_tools::cloudflare_pages_verify_main(&named("cloudflare_verify", args))
        }
        Tool::NpmPacker => dx_deploy_tools::npm_pack_main(&named("npm_packer", args)),
        Tool::ReleaseTool => dx_release_tools::release_tool_run(&named("release_tool", args)),
        Tool::SymbolsSplit => dx_symbols::entry::split(&named("symbols_split", args)),
        Tool::SymbolsDsym => dx_symbols::entry::dsym(&named("symbols_dsym", args)),
        Tool::SymbolsPdb => dx_symbols::entry::pdb(&named("symbols_pdb", args)),
        Tool::OcamlCcDriver => ocaml_cc_driver::run_tool(&argv0, args.collect()),
        Tool::OcamlDune => ocaml_cc_driver::run_dune(&lossy(args)),
        Tool::MsvcLib => msvc_paths::run_lib(lossy(args)),
        Tool::GhcMusl => ghc_musl::run_tool(&argv0, args.collect()),
        Tool::ApplePostAction => apple_post::run_process(&lossy(args)),
    })
}
// LCOV_EXCL_STOP - reason: end thin multicall shim, issue: 6517

fn apply_bazel_sh(invocation: &Invocation) {
    use dx_process::bazel_sh::{BazelSh, explicit};
    use dx_process_core::EnvChange;
    if !(cfg!(windows) && help::runs_bazel(invocation.command)) {
        return;
    }
    let get = |name: &str| env::var_os(name);
    let read = |path: &Path| fs::read(path).ok();
    match explicit(&get, &read) {
        Some(BazelSh::Unset) => {
            dx_process_core::init_bazel_env(vec![("BAZEL_SH", EnvChange::Remove)]);
        }
        Some(BazelSh::Keep | _) => {}
        None => match portable_git::provision(&get).and_then(|git| {
            let env = git.bazel_env(get("PATH"))?;
            Ok((git, env))
        }) {
            Ok((git, env)) => {
                dx_process_core::capture::init_git_program(git.git());
                dx_process_core::init_bazel_env(env);
            }
            Err(message) => write_stderr(
                &mut io::stderr(),
                format_args!("dx: warning: cannot provide PortableGit ({message})\n"),
            ),
        },
    }
}

fn resolve_workspace(invocation: &Invocation, cwd: &Path) -> Result<PathBuf, i32> {
    let start = dx_process::workspace_start(cwd);
    let override_dir = invocation
        .workspace
        .as_deref()
        .map(|raw| dx_process::resolve_override_display(Path::new(raw), cwd));
    match discover_real(&start, override_dir.as_deref()) {
        Ok(workspace) => Ok(workspace),
        Err(error) => {
            if is_discovery_exempt(invocation.command) {
                Ok(override_dir
                    .map(|dir| dx_process::canonicalize_or_keep(&dir))
                    .unwrap_or(start))
            } else {
                let message = format!("cannot resolve workspace: {error}");
                Err(startup_failure(
                    &format!("dx: {message}"),
                    "unresolved_workspace",
                    &message,
                    pre_exec_code(),
                    invocation.output == OutputMode::Json,
                ))
            }
        }
    }
}

fn make_run_dir(
    invocation: &Invocation,
    temp_base: &Path,
    pid: u32,
) -> Result<(RunTempDir, u64), i32> {
    match create_run_temp_dir(temp_base, pid) {
        Ok(run) => {
            remove_on_stop(run.0.path());
            Ok(run)
        }
        Err(error) => {
            let message = startup::temp_dir_failure(temp_base, &error);
            Err(startup_failure(
                &format!("dx: {message}"),
                "unwritable_temporary_directory",
                &message,
                pre_exec_code(),
                invocation.output == OutputMode::Json,
            ))
        }
    }
}

fn report_reaped(invocation: &Invocation, reaped: &[Reaped], err: &mut dyn Write) -> Vec<u8> {
    let mut pending = Vec::new();
    for group in reaped {
        let message = groups::reaped_message(group);
        write_stderr(err, format_args!("dx: {message}\n"));
        if invocation.output == OutputMode::Json {
            let event = dx_output::notice_value(&NoticeEvent {
                related_command: Some(invocation.command.name().to_owned()),
                ..NoticeEvent::warning(CODE_ORPHAN_PROCESS_GROUP_STOPPED, message)
            });
            drop(dx_output::lifecycle::write_event(&mut pending, &event));
        }
    }
    pending
}

// LCOV_EXCL_START - reason: thin run shim, issue: 1055
fn parse_invocation(
    env_get: &dyn Fn(&str) -> Option<String>,
    is_ci: bool,
) -> Result<Invocation, i32> {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    if let Some((kind, bazel_args)) = exec::hook_kind(&args) {
        let hook_cwd = dx_process::current_directory().unwrap_or_else(|_| PathBuf::from("."));
        let stdout = io::stdout();
        let mut out = stdout.lock();
        let code =
            exec::run_worktree_hook(kind, &bazel_args, &hook_cwd, &mut out, &mut io::stderr());
        return Err(match flush_out(&mut out) {
            Ok(()) => code,
            Err(exit) => exit,
        });
    }
    let bare_intent = json_output_intent(&args, env_get, is_ci);
    match args::try_complete() {
        Ok(true) => return Err(0),
        Ok(false) => {}
        Err(message) => {
            return Err(startup_failure(
                &format!("dx: {message}\n{}", help::usage_banner()),
                "completion_failed",
                message.message(),
                pre_exec_code(),
                bare_intent,
            ));
        }
    }
    let mut invocation = match parse_with_ci(&args, env_get, is_ci) {
        Ok(invocation) => invocation,
        Err(ArgsError::Help { text }) => {
            let stdout = io::stdout();
            let mut out = stdout.lock();
            if let Err(error) = write!(out, "{text}") {
                return Err(stdout_io_code(&error));
            }
            flush_out(&mut out)?;
            return Err(0);
        }
        Err(error) => {
            let json = json_output_intent(&args, env_get, is_ci);
            let code = "invalid_arguments";
            let command = help::help_command_in(&args);
            return Err(usage_error(code, &error.to_string(), json, command));
        }
    };
    invocation.piped = !dx_output::stdout_is_terminal();
    Ok(invocation)
}
// LCOV_EXCL_STOP - reason: end thin run shim, issue: 1055

fn init_run(invocation: &Invocation) -> Option<i32> {
    exec::set_usage_command(invocation.command);
    if invocation.output == OutputMode::Json {
        exec::install_panic_events();
    }
    dx_output::init_diagnostics_with_color(invocation.verbose, invocation.color);
    tracing::info!(
        command = invocation.command.name(),
        verbose = invocation.verbose,
        quiet = invocation.quiet,
        "dx invocation parsed"
    );
    if let Some(message) = platform::host_refusal() {
        return Some(startup_failure(
            &format!("dx: {message}"),
            "unsupported_platform",
            &message,
            operational_code(),
            invocation.output == OutputMode::Json,
        ));
    }
    apply_bazel_sh(invocation);
    None
}

fn current_dir_or_fail(invocation: &Invocation) -> Result<PathBuf, i32> {
    match dx_process::current_directory() {
        Ok(cwd) => Ok(cwd),
        Err(error) => {
            let message = startup::working_dir_failure(&error);
            Err(startup_failure(
                &format!("dx: {message}"),
                "unreadable_working_directory",
                &message,
                pre_exec_code(),
                invocation.output == OutputMode::Json,
            ))
        }
    }
}

fn apply_here(invocation: &Invocation, workspace: &Path, cwd: &Path) -> Result<Invocation, i32> {
    args::apply_here(invocation, workspace, cwd).map_err(|detail| {
        startup_failure(
            &format!("dx: {detail}"),
            "invalid_scope",
            detail.message(),
            pre_exec_code(),
            invocation.output == OutputMode::Json,
        )
    })
}

fn remove_run_dir(temp_dir: RunTempDir) {
    let temp_display = temp_dir.path().display().to_string();
    if let Err(error) = temp_dir.close() {
        write_stderr(
            &mut io::stderr(),
            format_args!(
                "dx: warning: cannot remove temporary directory {temp_display}: {error}\n"
            ),
        );
    }
}

fn locate_workspace(invocation: &mut Invocation) -> Result<PathBuf, i32> {
    let cwd = current_dir_or_fail(invocation)?;
    let workspace = resolve_workspace(invocation, &cwd)?;
    let env_get = |name: &str| env::var(name).ok();
    dx_process::rc::configure_real_in(
        &workspace,
        lease_for_dir(&workspace).map(|_| worktree_lane(&env_get)),
        remote_cache::configured(&workspace),
    );
    if let Err(message) = dx_process::rc::current().ensure_profile_dir() {
        return Err(startup_failure(
            &format!("dx: {message}"),
            "unwritable_profile_dir",
            &message,
            pre_exec_code(),
            invocation.output == OutputMode::Json,
        ));
    }
    plan::set_rules_dx_repo(&workspace);
    if let Some(note) = args::bare_scope_note(invocation, &workspace, &cwd) {
        eprintln!("{note}");
    }
    if invocation.here {
        *invocation = apply_here(invocation, &workspace, &cwd)?;
    }
    Ok(workspace)
}

fn run() -> i32 {
    let env_get = |name: &str| env::var(name).ok();
    let is_ci = dx_process::is_ci();
    let mut invocation = match parse_invocation(&env_get, is_ci) {
        Ok(invocation) => invocation,
        Err(code) => return code,
    };
    if let Some(code) = init_run(&invocation) {
        return code;
    }
    let workspace = match locate_workspace(&mut invocation) {
        Ok(workspace) => workspace,
        Err(code) => return code,
    };
    dx_exec_quality::quality_set::carry_remembered(&mut invocation, &workspace);
    let pid = process::id();
    let temp_base = env::temp_dir();
    let (temp_dir, nonce) = match make_run_dir(&invocation, &temp_base, pid) {
        Ok(run) => run,
        Err(code) => return code,
    };
    plan::set_pattern_dir(temp_dir.path());
    let inherit_stdout = matches!(invocation.output, OutputMode::Text { .. })
        && !invocation
            .reports
            .iter()
            .any(|report| report.destination == "-");
    if workspace.join("MODULE.bazel").is_file() {
        groups::set_lease_root(&state::local_dir(&workspace));
    }
    plan::remove_stale_run_dirs(&temp_base);
    let reaped = groups::reap_orphans();
    let runner = BinaryLauncher::new(inherit_stdout, die_by_signal);
    let bazel_query_runner = BinaryQueryRunner {
        bazel_runs: AtomicUsize::new(0),
        quiet: invocation.quiet,
        run_dir: temp_dir.path().to_path_buf(),
        runner: BinaryLauncher::new(inherit_stdout, die_by_signal),
    };
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let mut err = io::stderr();
    let mut pending = report_reaped(&invocation, &reaped, &mut err);
    remote_cache::warn_if_off(
        &invocation,
        dx_process::rc::current(),
        &mut pending,
        &mut err,
    );
    if let Some(warning) = first_run::bazel_backed(invocation.command)
        .then(|| dx_process::rc::current().test_only_option_warning())
        .flatten()
    {
        write_stderr(&mut err, format_args!("{warning}\n"));
    }
    preset_sync::sync_preset(&invocation, &workspace, &mut err);
    plan::set_rust_settings(&workspace);
    if let Some(notice) = first_run::first_run_notice(&invocation, &workspace, &env_get) {
        write_stderr(&mut err, format_args!("{notice}\n"));
    }
    state_loss::set_launched_by_shim(state_loss::launched_by_shim(&env_get));
    let mut reported = StateLossOutput::new(
        &mut out,
        invocation.output == OutputMode::Json,
        state_loss::recorded,
    );
    let mut after_first = AfterFirstLine::new(&mut reported, pending);
    let audit_today = env::var(AUDIT_TODAY_ENV).ok();
    let edit_commit_json = env::var(COMMIT_JSON_ENV).ok();
    let actions = ActionTally::default();
    let code = resolve::with_analysis_query(
        &bazel_query_runner,
        invocation.raw_bazel_options(),
        invocation.build_mode(),
        |query_runner| {
            execute(
                &invocation,
                Env {
                    workspace: &workspace,
                    runner: &runner,
                    query_runner,
                    temp_dir: temp_dir.path(),
                    pid,
                    nonce,
                    out: &mut after_first,
                    err: &mut err,
                    ci: dx_process::is_ci(),
                    audit_today: audit_today.as_deref(),
                    actions: &actions,
                    proc_root: Path::new("/proc"),
                    edit_commit_json: edit_commit_json.as_deref(),
                },
            )
        },
    );
    drop(after_first);
    match reported.flush() {
        Ok(()) | Err(_) => {}
    }
    print_actions(invocation.output, &actions, &mut err);
    remote_cache::record_last_run(&workspace, &actions);
    remove_run_dir(temp_dir);
    state_loss::exit_code(code)
}
