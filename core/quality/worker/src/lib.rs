//! A JSON persistent multiplex worker loop for the quality plan and parse tools.
//!
//! Without `--persistent_worker` the tool runs once, with `@file` arguments read one per line.

#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

use alloc::sync::Arc;
use serde_json::{Map, Value};
use std::fs;
use std::io::{self, BufRead, Write};
use std::sync::Mutex;
use std::thread;

#[cfg(test)]
mod tests;

const PERSISTENT: &str = "--persistent_worker";

/// Runs one request's arguments and returns the error text when it fails.
pub type Handler = fn(&[String]) -> Result<(), String>;

fn expanded(args: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::with_capacity(args.len());
    for arg in args {
        match arg.strip_prefix('@') {
            Some(path) => {
                let text = fs::read_to_string(path)
                    .map_err(|err| format!("cannot read params file {path}: {err}"))?;
                out.extend(
                    text.lines()
                        .filter(|line| !line.is_empty())
                        .map(str::to_owned),
                );
            }
            None => out.push(arg.clone()),
        }
    }
    Ok(out)
}

fn respond(handler: Handler, request: &Value) -> Value {
    let id = request
        .get("requestId")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let arguments: Vec<String> = request
        .get("arguments")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let (code, output) = match expanded(&arguments).and_then(|args| handler(&args)) {
        Ok(()) => (0i32, String::new()),
        Err(message) => (1i32, format!("{message}\n")),
    };
    let mut response = Map::new();
    let _code = response.insert("exitCode".to_owned(), Value::from(code));
    let _output = response.insert("output".to_owned(), Value::from(output));
    let _id = response.insert("requestId".to_owned(), Value::from(id));
    Value::Object(response)
}

fn write_response<W>(out: &Mutex<W>, response: &Value) -> io::Result<()>
where
    W: Write,
{
    let mut sink = out
        .lock()
        .map_err(|_poisoned| io::Error::other("worker output lock poisoned"))?;
    writeln!(sink, "{response}")?;
    sink.flush()
}

/// Serves work requests from `input` until it closes, one thread per request.
///
/// # Errors
///
/// Returns an error when a request is not JSON or a response cannot be written.
#[inline]
pub fn serve<R, W>(handler: Handler, input: R, output: W) -> io::Result<()>
where
    R: BufRead,
    W: Write + Send + 'static,
{
    let out = Arc::new(Mutex::new(output));
    let mut running = Vec::new();
    for read in input.lines() {
        let line = read?;
        if line.trim().is_empty() {
            continue;
        }
        let request: Value = serde_json::from_str(&line)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        let sink = Arc::clone(&out);
        running.push(thread::spawn(move || {
            write_response(&sink, &respond(handler, &request))
        }));
        running.retain(|handle| !handle.is_finished());
    }
    for handle in running {
        handle
            .join()
            .map_err(|_panicked| io::Error::other("worker request thread panicked"))??;
    }
    Ok(())
}

/// Runs a tool's command line, as a persistent worker when Bazel asks for one, and returns the exit code.
#[inline]
#[must_use]
pub fn main_with(name: &str, handler: Handler, args: &[String]) -> i32 {
    let result = if args.iter().any(|arg| arg == PERSISTENT) {
        serve(handler, io::stdin().lock(), io::stdout()).map_err(|err| err.to_string())
    } else {
        expanded(args).and_then(|expanded_args| handler(&expanded_args))
    };
    match result {
        Ok(()) => 0,
        Err(message) => {
            drop(writeln!(io::stderr(), "{name}: {message}"));
            1
        }
    }
}
