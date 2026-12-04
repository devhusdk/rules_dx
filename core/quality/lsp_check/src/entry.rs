//! The command line of `lsp_check`.

use crate::{Options, check, exception_headers};
use alloc::sync::Arc;
use core::time::Duration;
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::path::{self, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::thread;

const USAGE: &str = "usage: lsp_check [--language-id ID] [--quiet-ms N] [--timeout-ms N] \
-- SERVER_COMMAND... -- FILE...";

fn parse(args: &[String]) -> Result<(Options, Vec<String>, Vec<PathBuf>), String> {
    let mut options = Options {
        quiet: Duration::from_millis(1500_u64),
        timeout: Duration::from_secs(45_u64),
        language_id: String::new(),
    };
    let mut remaining = args.iter();
    while let Some(arg) = remaining.next() {
        let mut value = |name: &str| {
            remaining
                .next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match arg.as_str() {
            "--language-id" => options.language_id = value("--language-id")?,
            "--quiet-ms" => {
                options.quiet = Duration::from_millis(
                    value("--quiet-ms")?
                        .parse()
                        .map_err(|error| format!("bad --quiet-ms: {error}"))?,
                );
            }
            "--timeout-ms" => {
                options.timeout = Duration::from_millis(
                    value("--timeout-ms")?
                        .parse()
                        .map_err(|error| format!("bad --timeout-ms: {error}"))?,
                );
            }
            "--" => break,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    let rest: Vec<String> = remaining.cloned().collect();
    let Some(split) = rest.iter().position(|arg| arg == "--") else {
        return Err("missing second --".to_owned());
    };
    let (head, tail) = rest.split_at(split);
    let server = head.to_vec();
    let files = tail.iter().skip(1).map(PathBuf::from).collect();
    if server.is_empty() {
        return Err("missing server command".to_owned());
    }
    Ok((options, server, files))
}

fn run(args: &[String]) -> Result<bool, String> {
    let (options, server, files) = parse(args)?;
    let absolute: Vec<PathBuf> = files
        .iter()
        .map(|file| path::absolute(file).map_err(|error| error.to_string()))
        .collect::<Result<_, _>>()?;
    let Some((program, program_args)) = server.split_first() else {
        return Err("missing server command".to_owned());
    };
    let mut child = Command::new(program)
        .args(program_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("start {program}: {error}"))?;
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err("server pipes unavailable".to_owned());
    };
    let server_stderr = Arc::new(Mutex::new(String::new()));
    let collected = Arc::clone(&server_stderr);
    let drain = thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut line = Vec::new();
        while reader.read_until(b'\n', &mut line).unwrap_or(0_usize) > 0 {
            drop(io::stderr().write_all(&line));
            if let Ok(mut text) = collected.lock() {
                text.push_str(&String::from_utf8_lossy(&line));
            }
            line.clear();
        }
    });
    let result = check(stdout, stdin, &absolute, &options);
    let exit = result.is_err().then(|| wait_briefly(&mut child));
    drop(child.kill());
    drop(child.wait());
    drop(drain.join());
    let headers = server_stderr
        .lock()
        .map(|text| exception_headers(&text, 8_usize))
        .unwrap_or_default();
    let found = result.map_err(|error| {
        let mut message = exit.flatten().map_or_else(
            || format!("{error} (server still running)"),
            |status| format!("{error} (server exit: {status})"),
        );
        for header in headers {
            message.push_str("\nserver exception: ");
            message.push_str(&header);
        }
        message
    })?;
    for diagnostic in &found {
        let original = absolute
            .iter()
            .position(|file| *file == diagnostic.file)
            .and_then(|index| files.get(index).cloned())
            .unwrap_or_else(|| diagnostic.file.clone());
        let mut shown = diagnostic.clone();
        shown.file = original;
        drop(writeln!(io::stdout(), "{}", shown.to_json()));
    }
    Ok(found.is_empty())
}

// LCOV_EXCL_START - reason: thin shim, issue: 6553
/// Runs `lsp_check` with `args` and returns its exit code: 0 clean, 1 diagnostics, 2 failure.
#[inline]
#[must_use]
pub fn run_process(args: &[String]) -> i32 {
    match run(args) {
        Ok(true) => 0_i32,
        Ok(false) => 1_i32,
        Err(error) => {
            drop(writeln!(io::stderr(), "lsp_check: {error}\n{USAGE}"));
            2_i32
        }
    }
}
// LCOV_EXCL_STOP - reason: end thin shim, issue: 6553

fn wait_briefly(child: &mut Child) -> Option<ExitStatus> {
    for _ in 0_i32..40_i32 {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        thread::sleep(Duration::from_millis(50_u64));
    }
    None
}
