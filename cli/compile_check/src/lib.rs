extern crate alloc;

use alloc::sync::Arc;
use dx_process_core::lifecycle::{Exit, StreamOutput, run_command_routed};
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

#[cfg(test)]
mod lib_tests;

const PREFIX: &str = "compile_check: ";
const USAGE: &str = "usage: LOG STATUS [OPTION]... -- STEP";

#[derive(Debug, Default, PartialEq, Eq)]
struct Replay {
    aliases: Vec<(String, String)>,
    append: Option<Append>,
    log: String,
    scratch: Option<String>,
    status: String,
    step: Vec<String>,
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
    replay.step = rest.to_vec();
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

fn write(path: &str, text: &str) -> Result<(), String> {
    dx_atomic_fs::write_scratch(Path::new(path), text.as_bytes())
        .map_err(|error| format!("{path}: {error}"))
}

fn apply_append(step: &mut [String], append: &Append) -> Result<(), String> {
    let missing = || format!("no file at argv[{}] to append to", append.idx);
    let slot = step.get_mut(append.idx).ok_or_else(missing)?;
    if !Path::new(slot.as_str()).is_file() {
        return Err(missing());
    }
    let original = fs::read_to_string(slot.as_str()).map_err(|error| format!("{slot}: {error}"))?;
    write(&append.dest, &appended(&original, &append.lines))?;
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

fn run_step(step: &[String]) -> Result<(i32, Vec<u8>), String> {
    let Some((program, args)) = step.split_first() else {
        return Err("empty step".to_owned());
    };
    let stderr = Arc::new(Mutex::new(Vec::new()));
    let mut command = Command::new(program);
    let _args = command.args(args);
    let exit = run_command_routed(
        &command,
        StreamOutput::Inherit,
        StreamOutput::Forward(Box::new(Sink(Arc::clone(&stderr)))),
    )
    .map_err(|error| format!("cannot run {program}: {error}"))?;
    let raw = stderr
        .lock()
        .map_err(|_poisoned| format!("{program}: stderr buffer poisoned"))?
        .clone();
    match killed_by(exit) {
        Some(signal) => Err(format!(
            "{program} was killed by signal {signal}\n{}",
            String::from_utf8_lossy(&raw)
        )),
        None => Ok((exit.shell_code(), raw)),
    }
}

fn killed_by(exit: Exit) -> Option<i32> {
    Some(exit.shell_code().saturating_sub(128)).filter(|signal| (1..32).contains(signal))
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
    let mut step = replay.step.clone();
    create_scratch(replay.scratch.as_deref())?;
    if let Some(append) = replay.append.as_ref() {
        apply_append(&mut step, append)?;
    }
    let (code, raw) = run_step(&step)?;
    let log = aliased(&String::from_utf8_lossy(&raw), &replay.aliases);
    write(&replay.log, &log)?;
    write(&replay.status, &format!("{code}\n"))
}
