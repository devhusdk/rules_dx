use dx_env_vars::STOP_AT;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use api_spec_codegen::oapi_codegen;
use api_spec_codegen::preflight;
use collect_native::apple_post;
use core::iter;
use core::mem;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
use dx_atomic_fs::lease::{self, ExclusiveLease};
use dx_cli::after_first_line::AfterFirstLine;
use dx_cli::exec;
use dx_cli::framed_stream::{FramedStream, StreamHead};
use dx_cli::portable_git;
use dx_cli::shim_flags;
use dx_cli::state_loss_output::StateLossOutput;
use dx_cli::{ActionTally, Env, execute, print_actions};
use dx_docs_dart_extract::doc;
use dx_error::EXIT_INFRA;
use dx_error::code::ErrorCode;
use dx_error::notice::NoticeCode;
use dx_exec_core::common::{Failure, flush_out, report_failure};
use dx_exec_notices::{first_run, remote_cache};
use dx_exec_update::COMMIT_JSON_ENV;
use dx_http::Client;
use dx_http::Settings;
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
use dx_plan::plan::{create_run_temp_dir, remove_on_stop};
use dx_plan::platform;
use dx_plan::resolve;
use dx_plan::resolve::{QueryResult, QueryRunner};
use dx_process::rc::RemoteSetup;
use dx_process::runner::{BinaryLauncher, InheritStdout};
use dx_process::slot_pool::worktree_lane;
use dx_process::{discover_real, operational_code, pre_exec_code, stdout_io_code};
use dx_process_core::bazel_prints;
use dx_process_core::groups;
use dx_process_core::groups::Reaped;
use dx_process_core::heartbeat;
use dx_process_core::lifecycle::{self, EnvPolicy, StreamOutput, StreamSpec, StreamStdin};
use dx_process_core::owned_dir::OwnedDir;
use dx_process_core::state_loss;
use dx_tool_resolve::cli;
use dx_worktree::pool::lease_for_dir;
use env_shard::writer;
use std::env;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::process;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::time::UNIX_EPOCH;
use std::vec;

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
    registries: LazyLock<Option<Client>>,
    runner: BinaryLauncher,
}

impl QueryRunner for BinaryQueryRunner {
    fn bazel_runs(&self) -> usize {
        self.bazel_runs.load(Ordering::Relaxed)
    }

    fn fetch_registry_files(&self, urls: &[String]) -> Vec<Option<Vec<u8>>> {
        const LIMIT: u64 = 16 * 1024 * 1024;
        let Some(client) = self.registries.as_ref() else {
            return vec![None; urls.len()];
        };
        client
            .bytes_of_all(urls, LIMIT)
            .into_iter()
            .map(Result::ok)
            .collect()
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
    let Some(text) = env::var_os(STOP_AT) else {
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
            "dx: warning: ignoring {STOP_AT}={}: want seconds since the Unix epoch",
            text.to_string_lossy()
        ),
    }
}

fn announce_deadline() {
    eprintln!("dx: {STOP_AT} reached: stopping and writing the results so far");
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

fn startup_failure(
    head: Option<StreamHead>,
    output: OutputMode,
    code: ErrorCode,
    message: &str,
    exit: i32,
) -> i32 {
    let mut stdout = io::stdout().lock();
    let mut framed = FramedStream::new(&mut stdout, head);
    report_failure(
        output,
        &mut framed,
        &mut io::stderr(),
        &Failure::new(code, message, exit),
    )
}

const fn output_mode(json: bool) -> OutputMode {
    if json {
        OutputMode::Json
    } else {
        OutputMode::Text { quiet: false }
    }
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

fn run_as_tool() -> Option<i32> {
    use dx_cli::multicall::{Tool, subcommand_for, tool_for};
    use dx_path::host::Os;
    let (argv0, args) = dx_path::program_and_args(env::args_os())?;
    let mut args = args.into_iter();
    let lossy = |remaining: vec::IntoIter<OsString>| -> Vec<String> {
        remaining
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    };
    let tool = if let Some(tool) = tool_for(Os::host(), &argv0) {
        tool
    } else {
        let name = args.next()?;
        if let Some(run) = name.to_str().and_then(dx_lock_tools::lock_tool) {
            return Some(run(&lossy(args)));
        }
        subcommand_for(Os::host(), &name)?
    };
    let named = |name: &str, remaining: vec::IntoIter<OsString>| -> Vec<String> {
        iter::once(name.to_owned())
            .chain(lossy(remaining))
            .collect()
    };
    Some(match tool {
        Tool::QualityParse => quality_parse::action::parse_cli(&lossy(args)),
        Tool::QualityPlan => quality_plan::split::plan_cli(&lossy(args)),
        Tool::LspCheck => lsp_check::entry::run_process(&lossy(args)),
        Tool::CollectNative => collect_native::run_process(&lossy(args)),
        Tool::EnvShardWriter => writer::run_process(&args.collect::<Vec<_>>()),
        Tool::CodegenShardWriter => codegen_shard::writer::run_process(&args.collect::<Vec<_>>()),
        Tool::DeployTool => dx_deploy_tools::deploy_tool_main(&named("deploy_tool", args)),
        Tool::ReleaseTree => release_tree::run_process(&lossy(args)),
        Tool::Capture => capture::run_process(&args.collect::<Vec<_>>()),
        Tool::CargoRun => cargo_run::run_process(&args.collect::<Vec<_>>()),
        Tool::CompileCheck => dx_compile_check::run_process(&lossy(args)),
        Tool::ApiSpecPreflight => preflight::run_process(&lossy(args)),
        Tool::OapiCodegen => oapi_codegen::run_process(&lossy(args)),
        Tool::CapnpcRustDx => capnpc_rust_dx::run_process(&lossy(args)),
        Tool::HaskellCabalPaths => haskell_cabal_paths::run_process(&lossy(args)),
        Tool::AvroExtract => dx_docs_avro_extract::run_process(&lossy(args)),
        Tool::DExtract => dx_docs_d_extract::run_process(&lossy(args)),
        Tool::FortranExtract => dx_docs_fortran_extract::run_process(&lossy(args)),
        Tool::LuaExtract => dx_docs_lua_extract::run_process(&lossy(args)),
        Tool::PerlExtract => dx_docs_perl_extract::run_process(&lossy(args)),
        Tool::ZigExtract => dx_docs_zig_extract::run_process(&lossy(args)),
        Tool::AndroidOps => i32::from(dx_android_ops::run(&lossy(args))),
        #[cfg(not(windows))]
        Tool::AppleOps => i32::from(dx_apple_ops::run(&lossy(args))),
        Tool::AppimagePacker => i32::from(appimage_packer::run(&lossy(args))),
        #[cfg(windows)]
        Tool::AppleOps => return None,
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
        Tool::SchemaExtract => dx_docs_schema_extract::run_process(&lossy(args)),
        Tool::SwiftExtract => dx_docs_swift_extract::run_process(&lossy(args)),
        Tool::TypescriptExtract => dx_docs_typescript_extract::run_process(&lossy(args)),
        Tool::JvmConvert => dx_docs_jvm_convert::run_process(&lossy(args)),
        Tool::SiteAggregate => dx_site_aggregate::run_process(&lossy(args)),
        Tool::SiteBuild => dx_site_build::run_process(&lossy(args)),
        Tool::SiteCheck => dx_site_check::run_process(&lossy(args)),
        Tool::ToolResolve => cli::run_process(&lossy(args)),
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
        Tool::GhcMusl => ghc_musl::run_tool(&argv0, args.collect()),
        Tool::NvccMsvc => nvcc_msvc::run_tool(&argv0, args.collect()),
        Tool::ApplePostAction => apple_post::run_process(&lossy(args)),
    })
}

fn apply_bazel_sh(invocation: &Invocation) -> Option<i32> {
    let get = |name: &str| env::var_os(name);
    if !(cfg!(windows) && help::runs_bazel(invocation.command))
        || get("BAZEL_SH").is_some_and(|value| !value.is_empty())
    {
        return None;
    }
    match portable_git::provision(&get).and_then(|git| {
        let env = git.bazel_env(get("PATH"))?;
        Ok((git, env))
    }) {
        Ok((git, env)) => {
            dx_process_core::capture::init_git_program(git.git());
            dx_process_core::init_bazel_env(env);
        }
        Err(message) => {
            if let Some(signo) = dx_process_core::interrupted() {
                return Some(dx_process::interrupted_code(signo));
            }
            write_stderr(
                &mut io::stderr(),
                format_args!("dx: warning: cannot provide PortableGit ({message})\n"),
            );
        }
    }
    None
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
                Err(startup_failure(
                    StreamHead::of(invocation),
                    invocation.output,
                    error.code(),
                    &format!("cannot resolve workspace: {error}"),
                    pre_exec_code(),
                ))
            }
        }
    }
}

fn rewrites_files(invocation: &Invocation) -> bool {
    match invocation.command {
        Command::Add | Command::Remove | Command::Update => true,
        Command::Run | Command::Deploy | Command::Watch | Command::Fuzz => false,
        _ => invocation.applies(),
    }
}

fn hold_write_lock(
    invocation: &Invocation,
    workspace: &Path,
) -> Result<Option<ExclusiveLease>, i32> {
    if !rewrites_files(invocation) || !workspace.join("MODULE.bazel").is_file() {
        return Ok(None);
    }
    let path = state::local_dir(workspace).join("write.lock");
    lease::acquire_exclusive_announcing(&path, || {
        write_stderr(
            &mut io::stderr(),
            format_args!("dx: waiting for another dx command in this workspace to finish\n"),
        );
    })
    .map(Some)
    .map_err(|error| {
        startup_failure(
            StreamHead::of(invocation),
            invocation.output,
            ErrorCode::UnwritableWorkspace,
            &format!("cannot lock the workspace: {error}"),
            pre_exec_code(),
        )
    })
}

fn make_run_dir(invocation: &Invocation, temp_base: &Path) -> Result<(OwnedDir, u64), i32> {
    match create_run_temp_dir(temp_base) {
        Ok(run) => {
            remove_on_stop(run.0.path());
            Ok(run)
        }
        Err(error) => Err(startup_failure(
            StreamHead::of(invocation),
            invocation.output,
            ErrorCode::UnwritableTemporaryDirectory,
            &format!(
                "cannot create a temporary directory in {}: {error}",
                temp_base.display()
            ),
            EXIT_INFRA,
        )),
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
                ..NoticeEvent::warning(NoticeCode::OrphanProcessGroupStopped, message)
            });
            drop(dx_output::lifecycle::write_event(&mut pending, &event));
        }
    }
    pending
}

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
                None,
                output_mode(bare_intent),
                ErrorCode::CompletionFailed,
                message.message(),
                pre_exec_code(),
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
            let command = help::help_command_in(&args);
            if let Some(command) = command {
                exec::set_usage_command(command);
            }
            return Err(startup_failure(
                command.map(|command| StreamHead::failed(command.name())),
                output_mode(json),
                ErrorCode::InvalidArguments,
                &error.to_string(),
                pre_exec_code(),
            ));
        }
    };
    invocation.piped = !dx_output::stdout_is_terminal();
    Ok(invocation)
}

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
            StreamHead::of(invocation),
            invocation.output,
            ErrorCode::UnsupportedPlatform,
            &message,
            operational_code(),
        ));
    }
    apply_bazel_sh(invocation)
}

fn current_dir_or_fail(invocation: &Invocation) -> Result<PathBuf, i32> {
    dx_process::current_directory().map_err(|error| {
        startup_failure(
            StreamHead::of(invocation),
            invocation.output,
            ErrorCode::UnreadableWorkingDirectory,
            &format!("cannot read the working directory: {error}"),
            pre_exec_code(),
        )
    })
}

fn apply_here(invocation: &Invocation, workspace: &Path, cwd: &Path) -> Result<Invocation, i32> {
    args::apply_here(invocation, workspace, cwd).map_err(|detail| {
        startup_failure(
            StreamHead::of(invocation),
            invocation.output,
            ErrorCode::InvalidScope,
            detail.message(),
            pre_exec_code(),
        )
    })
}

fn remove_run_dir(temp_dir: OwnedDir) {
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
        Some(
            &RemoteSetup::new(
                &invocation.bazel_options,
                &|helper, host| remote_cache::helper_has_key(&workspace, helper, host),
                &|| remote_cache::key_header(&workspace),
            )
            .with_nested_helper(&|helper, host| {
                remote_cache::helper_with_own_key(&workspace, helper, host)
            }),
        ),
    );
    if let Err(message) = dx_process::rc::current().ensure_profile_dir() {
        return Err(startup_failure(
            StreamHead::of(invocation),
            invocation.output,
            ErrorCode::UnwritableProfileDir,
            &message,
            EXIT_INFRA,
        ));
    }
    if let Err(error) = plan::set_rules_dx_repo(&workspace)
        && !is_discovery_exempt(invocation.command)
    {
        let mut stdout = io::stdout().lock();
        let mut framed = FramedStream::new(&mut stdout, StreamHead::of(invocation));
        return Err(report_failure(
            invocation.output,
            &mut framed,
            &mut io::stderr(),
            &Failure::new(
                ErrorCode::UnreadableWorkspace,
                &format!("cannot resolve workspace: {error}"),
                pre_exec_code(),
            )
            .with_location(error.location().cloned()),
        ));
    }
    invocation.build_for_platform();
    if let Some(note) = args::bare_scope_note(invocation, &workspace, &cwd) {
        eprintln!("{note}");
    }
    *invocation = apply_here(invocation, &workspace, &cwd)?;
    Ok(workspace)
}

fn child_stdout(invocation: &Invocation) -> InheritStdout {
    let reports_to_stdout = invocation
        .reports
        .iter()
        .any(|report| report.destination == "-");
    if reports_to_stdout || !matches!(invocation.output, OutputMode::Text { .. }) {
        InheritStdout::Never
    } else if invocation.piped && matches!(invocation.command, Command::Deploy | Command::Run) {
        InheritStdout::AppOnly
    } else {
        InheritStdout::Always
    }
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
    invocation = match dx_exec_adopt::ask_init(
        invocation,
        &workspace,
        is_ci,
        &mut io::stdout().lock(),
        &mut io::stderr(),
    ) {
        Ok(chosen) => chosen,
        Err(code) => return code,
    };
    let _write_lock = match hold_write_lock(&invocation, &workspace) {
        Ok(lock) => lock,
        Err(code) => return code,
    };
    let pid = process::id();
    let (temp_dir, nonce) = match make_run_dir(&invocation, &env::temp_dir()) {
        Ok(run) => run,
        Err(code) => return code,
    };
    plan::set_pattern_dir(temp_dir.path());
    let inherit_stdout = child_stdout(&invocation);
    if workspace.join("MODULE.bazel").is_file() {
        groups::set_lease_root(&state::local_dir(&workspace));
    }
    let reaped = groups::reap_orphans();
    let runner = BinaryLauncher::new(inherit_stdout, die_by_signal);
    let bazel_query_runner = BinaryQueryRunner {
        bazel_runs: AtomicUsize::new(0),
        quiet: invocation.quiet,
        registries: LazyLock::new(|| Client::new(Settings::default()).ok()),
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
    let tree = exec::source_tree(&invocation, &workspace);
    dx_exec_preset::sync_preset(&invocation, &tree, &mut err);
    plan::set_rust_settings(&workspace);
    if let Some(notice) = first_run::first_run_notice(&invocation, &workspace, &env_get) {
        write_stderr(&mut err, format_args!("{notice}\n"));
    }
    state_loss::set_launched_by_shim(state_loss::launched_by_shim(&env_get));
    if !invocation.raw_bazel_options().is_empty() || invocation.build_mode_flag().is_some() {
        state_loss::expect_asked_options();
    }
    let mut reported = StateLossOutput::new(
        &mut out,
        invocation.output == OutputMode::Json,
        state_loss::recorded,
    );
    let mut after_first = AfterFirstLine::new(&mut reported, pending);
    let audit_today = env::var(dx_env_vars::AUDIT_TODAY).ok();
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
                    tree: &tree,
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
    if let Some(warning) = shim_flags::record(&workspace) {
        write_stderr(&mut err, format_args!("dx: warning: {warning}\n"));
    }
    remove_run_dir(temp_dir);
    state_loss::exit_code(code)
}
