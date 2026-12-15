extern crate alloc;

use alloc::sync::Arc;
use dx_process_core::lifecycle::{StreamOutput, run_command_routed};
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

#[cfg(test)]
mod lib_tests;

const PREFIX: &str = "compile_check: ";
const NEXT: &str = "--dx-next--";
const USAGE: &str = "usage: LOG STATUS [OPTION]... -- STEP [--dx-next-- STEP]...";

#[derive(Debug, Default, PartialEq, Eq)]
struct Replay {
    aliases: Vec<(String, String)>,
    append: Option<Append>,
    log: String,
    scratch: Option<String>,
    status: String,
    steps: Vec<Vec<String>>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Append {
    dest: String,
    idx: usize,
    lines: Vec<String>,
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    let replay = match parse(args) {
        Ok(replay) => replay,
        Err(message) => {
            writeln!(io::stderr().lock(), "{PREFIX}{message}").unwrap_or_default();
            return 2;
        }
    };
    match run(&replay) {
        Ok(()) => 0,
        Err(message) => {
            writeln!(io::stderr().lock(), "{PREFIX}{message}").unwrap_or_default();
            1
        }
    }
}

fn parse(args: &[String]) -> Result<Replay, String> {
    let (log, status, tail_args) = match *args {
        [ref log, ref status, ref tail @ ..] if !tail.is_empty() => (log, status, tail),
        _ => return Err(USAGE.to_owned()),
    };
    let mut rest = tail_args;
    let mut replay = Replay {
        log: log.clone(),
        status: status.clone(),
        ..Replay::default()
    };
    let mut lines = Vec::new();
    let mut append: Option<(usize, String)> = None;
    loop {
        match *rest {
            [ref flag, ref idx, ref dest, ref tail @ ..] if flag == "--append" => {
                let index = idx
                    .parse()
                    .map_err(|err| format!("--append index {idx:?} is not a number: {err}"))?;
                append = Some((index, dest.clone()));
                rest = tail;
            }
            [ref flag, ref line, ref tail @ ..] if flag == "--line" => {
                lines.push(line.clone());
                rest = tail;
            }
            [ref flag, ref dir, ref tail @ ..] if flag == "--scratch" => {
                replay.scratch = Some(dir.clone());
                rest = tail;
            }
            [ref flag, ref from, ref to, ref tail @ ..] if flag == "--alias" => {
                replay.aliases.push((from.clone(), to.clone()));
                rest = tail;
            }
            [ref flag, ref tail @ ..] if flag == "--" => {
                rest = tail;
                break;
            }
            [ref flag, ..] => return Err(format!("unknown option {flag}")),
            [] => return Err(USAGE.to_owned()),
        }
    }
    replay.append = append.map(|(idx, dest)| Append { dest, idx, lines });
    replay.steps = rest
        .split(|arg| arg == NEXT)
        .map(<[String]>::to_vec)
        .collect();
    Ok(replay)
}

fn appended(original: &str, lines: &[String]) -> String {
    let mut text = original.trim_end_matches('\n').to_owned();
    text.push('\n');
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    text
}

fn apply_append(step: &mut [String], append: &Append) -> Result<(), String> {
    let missing = || format!("no file at argv[{}] to append to", append.idx);
    let slot = step.get_mut(append.idx).ok_or_else(missing)?;
    if !Path::new(slot.as_str()).is_file() {
        return Err(missing());
    }
    let original = fs::read_to_string(slot.as_str()).map_err(|error| format!("{slot}: {error}"))?;
    fs::write(&append.dest, appended(&original, &append.lines))
        .map_err(|error| format!("{}: {error}", append.dest))?;
    slot.clone_from(&append.dest);
    Ok(())
}

struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .map_err(|_poisoned| io::Error::other("stderr buffer poisoned"))?
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn run_step(step: &[String], raw: &mut Vec<u8>) -> i32 {
    let Some((program, args)) = step.split_first() else {
        raw.extend_from_slice(format!("{PREFIX}empty step\n").as_bytes());
        return 2;
    };
    let stderr = Arc::new(Mutex::new(Vec::new()));
    let mut command = Command::new(program);
    let _args = command.args(args);
    let outcome = run_command_routed(
        &command,
        StreamOutput::Inherit,
        StreamOutput::Forward(Box::new(Sink(Arc::clone(&stderr)))),
    );
    match outcome {
        Ok(exit) => {
            if let Ok(captured) = stderr.lock() {
                raw.extend_from_slice(&captured);
            }
            exit.shell_code()
        }
        Err(error) => {
            raw.extend_from_slice(format!("{PREFIX}cannot run {program}: {error}\n").as_bytes());
            127
        }
    }
}

fn aliased(raw: &str, aliases: &[(String, String)]) -> String {
    let mut out = String::with_capacity(raw.len());
    for line in raw.lines() {
        let mut replaced = line.to_owned();
        for pair in aliases.iter().filter(|pair| !pair.0.is_empty()) {
            replaced = replaced.replace(pair.0.as_str(), &pair.1);
        }
        out.push_str(&replaced);
        out.push('\n');
    }
    out
}

fn create_scratch(dir: Option<&str>) -> Result<(), String> {
    dir.map_or(Ok(()), |path| {
        fs::create_dir_all(path).map_err(|error| format!("{path}: {error}"))
    })
}

fn run(replay: &Replay) -> Result<(), String> {
    let mut raw = Vec::new();
    let mut code = 0i32;
    let steps: &[Vec<String>] = match create_scratch(replay.scratch.as_deref()) {
        Ok(()) => &replay.steps,
        Err(message) => {
            raw.extend_from_slice(format!("{PREFIX}{message}\n").as_bytes());
            code = 2i32;
            &[]
        }
    };
    for (n, step) in steps.iter().enumerate() {
        let mut current = step.clone();
        let first_append = replay.append.as_ref().filter(|_| n == 0);
        if let Some(Err(message)) = first_append.map(|append| apply_append(&mut current, append)) {
            raw.extend_from_slice(format!("{PREFIX}{message}\n").as_bytes());
            code = 2i32;
            break;
        }
        code = run_step(&current, &mut raw);
        if code != 0i32 {
            break;
        }
    }
    let log = aliased(&String::from_utf8_lossy(&raw), &replay.aliases);
    fs::write(&replay.log, log).map_err(|error| format!("{}: {error}", replay.log))?;
    fs::write(&replay.status, format!("{code}\n"))
        .map_err(|error| format!("{}: {error}", replay.status))
}
