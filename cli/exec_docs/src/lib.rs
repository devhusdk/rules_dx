mod docs_site;

use docs_site::{build_site, built_shards, find_book, group_account, has_pages};
use dx_bep::OutputEvents;
use dx_error::code::ErrorCode;
use dx_exec_core::common::{
    Env, bazel_exit_event, bazel_failure_code, bep_error_code, check_stdout_write, emit_built,
    emit_event, kept_child, operational, pre_exec, read_output_events, report_dx_error,
    resolve_failed, run_bazel, temp_path_not_utf8,
};
use dx_output::{FinishedCounts, OutputMode, command_finished, command_started, operation_event};
use dx_path::host::Os;
use dx_plan::args::Invocation;
use dx_plan::plan::{DOCS_SITE_OUTPUT_GROUP, bep_path, plan_docs};
use dx_plan::resolve::{languages_in_scope, resolve};
use std::path::{Path, PathBuf};
use std::{io, panic, thread};

const DOCS_DEFAULT_PORT: u16 = 8000;

const DOCS_DEFAULT_HOST: &str = "127.0.0.1";

pub trait PreviewServer {
    fn bind(&self, host: &str, port: u16, root: &Path) -> io::Result<Box<dyn RunningPreview>>;
}

pub trait RunningPreview: Send {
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
    book: Option<PathBuf>,
    labels: Vec<String>,
    scope_text: String,
}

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

fn built_sites(events: &OutputEvents, workspace: &Path) -> Result<Vec<PathBuf>, dx_error::DxError> {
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
    merged: Option<PathBuf>,
    scope_text: &str,
) -> Result<PathBuf, dx_error::DxError> {
    if let Some(merged) = merged {
        return Ok(merged);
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
        book,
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
    if invocation.chatty()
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
    let (sites, merged) = match locate_sites(invocation, &mut env, &bep, book.as_deref()) {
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
    serve_docs(invocation, &mut env, preview, &sites, merged, &scope_text)
}

fn plan_docs_build(invocation: &Invocation, env: &mut Env<'_>) -> Result<DocsPlan, i32> {
    let resolved = resolve(
        &invocation.targets,
        env.tree,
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
    let languages = languages_in_scope(
        &resolved.targets,
        &resolved.excluded,
        env.workspace,
        env.query_runner,
        &invocation.bazel_startup_options,
    )
    .map_err(|error| resolve_failed(invocation.output, env.out, env.err, &error))?;
    let plan = plan_docs(
        &resolved,
        &invocation.quiet_bazel_options(),
        bep_text,
        &invocation.bazel_startup_options,
        &languages,
    )
    .map_err(|error| pre_exec(invocation.output, env.out, env.err, &format!("{error}")))?;
    Ok(DocsPlan {
        argv: plan.argv,
        bep,
        book: find_book(env.workspace, &resolved.targets),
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
    book: Option<&Path>,
) -> Result<(Vec<PathBuf>, Option<PathBuf>), i32> {
    let workspace = env.workspace;
    let mut refuse = |code: ErrorCode, error: &dx_error::DxError| {
        dx_atomic_fs::discard_file(bep);
        report_dx_error(invocation.output, env.out, env.err, code, error)
    };
    let events = read_output_events(bep).map_err(|error| refuse(bep_error_code(&error), &error))?;
    let sites =
        built_sites(&events, workspace).map_err(|error| refuse(bep_error_code(&error), &error))?;
    let shards =
        built_shards(&events, workspace).map_err(|error| refuse(bep_error_code(&error), &error))?;
    let own_book = book.filter(|root| sites.is_empty() || has_pages(root));
    if shards.is_empty() && own_book.is_none() {
        return Ok((sites, None));
    }
    let site = build_site(&events, workspace, own_book, &shards)
        .map_err(|error| refuse(ErrorCode::DocsSiteFailed, &error))?;
    if invocation.chatty() {
        let page = site.join("index.html");
        check_stdout_write(writeln!(env.out, "Docs site: {}", page.display()))?;
    }
    Ok((sites, Some(site)))
}

fn serve_docs(
    invocation: &Invocation,
    env: &mut Env<'_>,
    preview: &dyn PreviewServer,
    sites: &[PathBuf],
    merged: Option<PathBuf>,
    scope_text: &str,
) -> i32 {
    let json = invocation.output == OutputMode::Json;
    let port = invocation.port.unwrap_or(DOCS_DEFAULT_PORT);
    let host = invocation.host.as_deref().unwrap_or(DOCS_DEFAULT_HOST);
    let url = preview_url(host, port);
    let site = serve_tree(sites, merged, scope_text);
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
    if invocation.chatty() {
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
    let served = thread::scope(|scope| {
        let server = scope.spawn(move || running.run());
        if invocation.open {
            open_browser(env, &url);
        }
        server
            .join()
            .unwrap_or_else(|panic| panic::resume_unwind(panic))
    });
    if let Err(error) = served {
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
    use super::{RunningPreview as _, StdRunning, opener_argv, opener_argv_for, preview_url};
    use dx_docs_serve::Site;
    use dx_process_core::record_interrupt;
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::cli::strings;
    use std::io::{Read as _, Write as _};
    use std::net::TcpStream;
    use std::thread;

    #[test]
    fn the_preview_answers_until_the_run_is_interrupted() {
        let dir = tempdir("docs-preview");
        write_file(dir.path(), "index.html", "<h1>home</h1>");
        let site = Site::bind("127.0.0.1", 0, dir.path().to_path_buf(), "").expect("bind");
        let addr = site.local_addr().expect("addr");
        record_interrupt(0);
        thread::scope(|scope| {
            let server = scope.spawn(move || Box::new(StdRunning(site)).run());
            let mut stream = TcpStream::connect(addr).expect("connect");
            stream
                .set_read_timeout(Some(dx_test_wait::time_left()))
                .expect("timeout");
            write!(stream, "GET / HTTP/1.1\r\nHost: x\r\n\r\n").expect("send");
            let mut raw = String::new();
            let read = stream.read_to_string(&mut raw);
            record_interrupt(2);
            server.join().expect("server thread").expect("serve");
            assert!(read.is_ok() && raw.ends_with("<h1>home</h1>"), "{raw}");
        });
        record_interrupt(0);
    }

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
