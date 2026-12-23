mod docs_index;

use docs_index::{build_index, built_shards, execution_root, group_account};
use dx_bep::OutputEvents;
use dx_error::Location;
use dx_error::code::ErrorCode;
use dx_exec_core::common::{
    Env, Failure, bazel_exit_event, bazel_failure_code, bep_error_code, check_stdout_write,
    emit_built, emit_event, kept_child, operational, pre_exec, read_output_events, report_dx_error,
    report_failure, resolve_failed, run_bazel, temp_path_not_utf8,
};
use dx_output::{FinishedCounts, OutputMode, command_finished, command_started, operation_event};
use dx_path::host::Os;
use dx_plan::args::Invocation;
use dx_plan::plan::{Consumer, DOCS_SITE_OUTPUT_GROUP, bep_path, plan_docs};
use dx_plan::resolve::resolve;
use std::io;
use std::path::{Path, PathBuf};

const DOCS_DEFAULT_PORT: u16 = 8000;

const DOCS_DEFAULT_HOST: &str = "127.0.0.1";

pub trait PreviewServer {
    fn bind(&self, host: &str, port: u16, root: &Path) -> io::Result<Box<dyn RunningPreview>>;
}

pub trait RunningPreview {
    fn run(self: Box<Self>) -> io::Result<()>;
}

struct StdPreview;

struct StdRunning(dx_docs_serve::Site);

impl PreviewServer for StdPreview {
    fn bind(&self, host: &str, port: u16, root: &Path) -> io::Result<Box<dyn RunningPreview>> {
        let site = dx_docs_serve::Site::bind(host, port, root.to_path_buf(), "")?;
        Ok(Box::new(StdRunning(site)))
    }
}

impl RunningPreview for StdRunning {
    fn run(self: Box<Self>) -> io::Result<()> {
        self.0
            .serve_until(&|| dx_process_core::interrupted().is_some())
    }
}

struct DocsPlan {
    argv: Vec<String>,
    bep: PathBuf,
    labels: Vec<String>,
    scope_text: String,
}

type BuiltSites = Result<Vec<PathBuf>, dx_error::DxError>;

fn preview_url(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("http://[{host}]:{port}/")
    } else {
        format!("http://{host}:{port}/")
    }
}

fn opener_argv_for(os: &str, url: &str) -> Vec<String> {
    let words: &[&str] = match Os::parse(os) {
        Some(Os::Macos) => &["open"],
        Some(Os::Windows) => &["cmd", "/c", "start", ""],
        _ => &["xdg-open"],
    };
    let mut argv: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
    argv.push(url.to_owned());
    argv
}

fn opener_argv(url: &str) -> Vec<String> {
    opener_argv_for(Os::host().as_str(), url)
}

fn built_sites(events: &OutputEvents, workspace: &Path) -> BuiltSites {
    let account = group_account(events, DOCS_SITE_OUTPUT_GROUP, workspace)?;
    let mut sites: Vec<PathBuf> = account
        .targets
        .into_iter()
        .flat_map(|target| target.artifacts)
        .map(|manifest| workspace.join(String::from_utf8_lossy(&manifest.bytes).trim()))
        .collect();
    sites.sort();
    sites.dedup();
    Ok(sites)
}

fn serve_tree(
    sites: &[PathBuf],
    index: Option<PathBuf>,
    scope_text: &str,
) -> Result<PathBuf, dx_error::DxError> {
    if let (true, Some(index)) = (sites.is_empty(), index) {
        return Ok(index);
    }
    let [dir] = sites else {
        return Err(dx_error::DxError::failure(format!(
            "{scope_text} built {} docs sites; serve needs exactly one (pass a single site target)",
            sites.len()
        )));
    };
    if !dir.join("index.html").is_file() {
        return Err(dx_error::DxError::failure(format!(
            "the built site for {scope_text} has no index.html entry page at {}",
            dir.display()
        )));
    }
    Ok(dir.clone())
}

#[inline]
#[must_use]
pub fn execute_docs(invocation: &Invocation, env: Env<'_>) -> i32 {
    execute_docs_with(invocation, env, &StdPreview)
}

#[inline]
pub fn execute_docs_with(
    invocation: &Invocation,
    mut env: Env<'_>,
    preview: &dyn PreviewServer,
) -> i32 {
    let json = invocation.output == OutputMode::Json;
    let DocsPlan {
        argv,
        bep,
        labels,
        scope_text,
    } = match plan_docs_build(invocation, &mut env) {
        Ok(planned) => planned,
        Err(exit) => return exit,
    };
    let summary = format!("Running docs build for {scope_text} (mdBook render)");
    if json {
        if let Err(exit) = emit_built(
            env.out,
            command_started(invocation.command.name(), "default"),
        ) {
            return exit;
        }
        for action in ["summary", "render"] {
            if let Err(exit) = emit_built(
                env.out,
                operation_event(invocation.command.name(), action, Some(&labels)),
            ) {
                return exit;
            }
        }
    }
    if !json
        && invocation.chatty()
        && let Err(exit) = check_stdout_write(writeln!(env.out, "{summary}"))
    {
        return exit;
    }
    let bazel_code = match run_bazel(
        invocation,
        env.out,
        env.err,
        env.workspace,
        env.runner,
        &argv,
        &[],
    ) {
        Ok(code) => code,
        Err(exit) => return exit,
    };
    if bazel_code != 0i32 {
        dx_atomic_fs::discard_file(&bep);
        if json {
            return report_docs_failure(&mut env, bazel_code, &scope_text);
        }
        return bazel_code;
    }
    let (sites, index) = match locate_sites(invocation, &mut env, &bep) {
        Ok(located) => located,
        Err(exit) => return exit,
    };
    if !invocation.serve {
        dx_atomic_fs::discard_file(&bep);
        if json
            && let Err(exit) = emit_event(env.out, &command_finished(0, &FinishedCounts::default()))
        {
            return exit;
        }
        return 0;
    }
    dx_atomic_fs::discard_file(&bep);
    serve_docs(invocation, &mut env, preview, sites, index, &scope_text)
}

fn plan_docs_build(invocation: &Invocation, env: &mut Env<'_>) -> Result<DocsPlan, i32> {
    let workspace = env.workspace;
    let resolved = resolve(
        &invocation.targets,
        workspace,
        env.query_runner,
        &invocation.bazel_startup_options,
    )
    .map_err(|error| resolve_failed(invocation.output, env.out, env.err, &error))?;
    let scope_text = if resolved.targets.is_empty() {
        "//...".to_owned()
    } else {
        resolved.targets.join(" ")
    };
    let labels = resolved.targets.clone();
    let bep = bep_path(env.temp_dir, env.pid, env.nonce);
    let Some(bep_text) = bep.to_str() else {
        return Err(pre_exec(
            invocation.output,
            env.out,
            env.err,
            &temp_path_not_utf8(Os::host()),
        ));
    };
    let extensions = dx_adopt::consumer_file_extensions(env.tree).map_err(|error| {
        report_failure(
            invocation.output,
            env.out,
            env.err,
            &Failure::invalid_arguments(&error.to_string())
                .with_location(Some(Location::within(env.workspace, error.path()))),
        )
    })?;
    let consumer = extensions
        .as_ref()
        .map(|extensions| Consumer { extensions });
    let plan = plan_docs(
        &resolved,
        &invocation.quiet_bazel_options(),
        bep_text,
        &invocation.bazel_startup_options,
        consumer,
    )
    .map_err(|error| pre_exec(invocation.output, env.out, env.err, &format!("{error}")))?;
    Ok(DocsPlan {
        argv: plan.argv,
        bep,
        labels,
        scope_text,
    })
}

fn report_docs_failure(env: &mut Env<'_>, bazel_code: i32, scope_text: &str) -> i32 {
    if let Err(exit) = emit_built(
        env.out,
        bazel_exit_event(
            bazel_failure_code(bazel_code),
            &format!(
                "Bazel docs build failed with exit {bazel_code} for {scope_text} (see stderr diagnostics)"
            ),
            bazel_code,
            "execute",
        ),
    ) {
        return kept_child(env.err, bazel_code, exit);
    }
    if let Err(exit) = emit_event(
        env.out,
        &command_finished(bazel_code, &FinishedCounts::default()),
    ) {
        return kept_child(env.err, bazel_code, exit);
    }
    bazel_code
}

fn locate_sites(
    invocation: &Invocation,
    env: &mut Env<'_>,
    bep: &Path,
) -> Result<(BuiltSites, Option<PathBuf>), i32> {
    let workspace = env.workspace;
    let json = invocation.output == OutputMode::Json;
    let events = match read_output_events(bep) {
        Ok(events) => events,
        Err(error) => return Ok((Err(error), None)),
    };
    let sites = built_sites(&events, workspace);
    let mut index = None;
    if matches!(&sites, Ok(sites) if sites.is_empty()) {
        match built_shards(&events, workspace) {
            Ok(shards) if shards.is_empty() => {}
            Ok(shards) => match build_index(
                &events,
                workspace,
                execution_root(
                    env.query_runner,
                    workspace,
                    &invocation.bazel_startup_options,
                )
                .as_deref(),
                &shards,
            ) {
                Ok(dir) => {
                    if !json && invocation.chatty() {
                        let page = dir.join("index.html");
                        check_stdout_write(writeln!(env.out, "Docs index: {}", page.display()))?;
                    }
                    index = Some(dir);
                }
                Err(error) => {
                    dx_atomic_fs::discard_file(bep);
                    return Err(report_dx_error(
                        invocation.output,
                        env.out,
                        env.err,
                        ErrorCode::DocsIndexFailed,
                        &error,
                    ));
                }
            },
            Err(error) => {
                dx_atomic_fs::discard_file(bep);
                return Err(report_dx_error(
                    invocation.output,
                    env.out,
                    env.err,
                    bep_error_code(&error),
                    &error,
                ));
            }
        }
    }
    Ok((sites, index))
}

fn serve_docs(
    invocation: &Invocation,
    env: &mut Env<'_>,
    preview: &dyn PreviewServer,
    sites: BuiltSites,
    index: Option<PathBuf>,
    scope_text: &str,
) -> i32 {
    let json = invocation.output == OutputMode::Json;
    let port = invocation.port.unwrap_or(DOCS_DEFAULT_PORT);
    let host = invocation.host.as_deref().unwrap_or(DOCS_DEFAULT_HOST);
    let url = preview_url(host, port);
    let site = sites.and_then(|sites| serve_tree(&sites, index, scope_text));
    let serve_dir = match site {
        Ok(dir) => dir,
        Err(error) => {
            return report_dx_error(
                invocation.output,
                env.out,
                env.err,
                ErrorCode::ServeFailed,
                &error,
            );
        }
    };
    let serve_dir_text = serve_dir.display().to_string();
    let running = match preview.bind(host, port, &serve_dir) {
        Ok(running) => running,
        Err(error) => {
            return operational(
                invocation,
                env.out,
                env.err,
                ErrorCode::ServeFailed,
                &format!(
                    "failed to bind docs preview at {url}: {error} (port in use? retry another --port)"
                ),
            );
        }
    };
    if !json && invocation.chatty() {
        if let Err(exit) = check_stdout_write(writeln!(
            env.out,
            "Serving docs at {url} ({serve_dir_text})"
        )) {
            return exit;
        }
        if invocation.open
            && let Err(exit) = check_stdout_write(writeln!(env.out, "Opening {url}"))
        {
            return exit;
        }
    }
    if invocation.open {
        open_browser(env, &url);
    }
    if let Err(error) = running.run() {
        return operational(
            invocation,
            env.out,
            env.err,
            ErrorCode::ServeFailed,
            &format!("docs preview at {url} stopped: {error}"),
        );
    }
    let code = dx_process_core::interrupted().map_or(0i32, dx_process::interrupted_code);
    if json
        && let Err(exit) = emit_event(env.out, &command_finished(code, &FinishedCounts::default()))
    {
        return exit;
    }
    code
}

fn open_browser(env: &mut Env<'_>, url: &str) {
    let open_argv = opener_argv(url);
    match env.runner.run(&open_argv, env.workspace, &[]) {
        Ok(status) if status.code == Some(0i32) => {}
        Ok(status) => match status.code {
            Some(code) => dx_output::write_stderr(
                env.err,
                format_args!(
                    "dx: warning: browser open exited with code {code} for {url} (continuing preview)\n"
                ),
            ),
            None => dx_output::write_stderr(
                env.err,
                format_args!(
                    "dx: warning: browser open was terminated by a signal for {url} (continuing preview)\n"
                ),
            ),
        },
        Err(error) => {
            dx_output::write_stderr(
                env.err,
                format_args!(
                    "dx: warning: failed to open browser for {url}: {error} (continuing preview)\n"
                ),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{opener_argv, opener_argv_for, preview_url};
    use dx_testing::cli::strings;

    #[test]
    fn opener_argv_names_the_os_opener() {
        let url = "http://127.0.0.1:8000/";
        assert_eq!(opener_argv_for("macos", url), strings(&["open", url]));
        assert_eq!(
            opener_argv_for("windows", url),
            strings(&["cmd", "/c", "start", "", url])
        );
        for os in ["linux", "freebsd"] {
            assert_eq!(opener_argv_for(os, url), strings(&["xdg-open", url]));
        }
        assert!(!opener_argv(url).contains(&"python3".to_owned()));
    }

    #[test]
    fn preview_url_brackets_ipv6_hosts() {
        assert_eq!(preview_url("127.0.0.1", 8000), "http://127.0.0.1:8000/");
        assert_eq!(preview_url("localhost", 80), "http://localhost:80/");
        assert_eq!(preview_url("::1", 8000), "http://[::1]:8000/");
        assert_eq!(preview_url("::", 9), "http://[::]:9/");
    }
}
