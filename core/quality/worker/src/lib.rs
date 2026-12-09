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
        let (finished, busy): (Vec<_>, Vec<_>) = running
            .into_iter()
            .partition(thread::JoinHandle::is_finished);
        running = busy;
        finished.into_iter().try_for_each(joined)?;
    }
    running.into_iter().try_for_each(joined)
}

fn joined(handle: thread::JoinHandle<io::Result<()>>) -> io::Result<()> {
    handle
        .join()
        .map_err(|_panicked| io::Error::other("worker request thread panicked"))?
}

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
