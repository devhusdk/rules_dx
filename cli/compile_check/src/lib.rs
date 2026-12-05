//! Crate root.
#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs the compiler steps of one replayed action, which exit on their own"
)]

use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};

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
    status: String,
    steps: Vec<Vec<String>>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Append {
    dest: String,
    idx: usize,
    lines: Vec<String>,
}

/// Run process.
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

fn exit_code(status: ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        if let Some(signal) = status.signal() {
            return 128i32.saturating_add(signal);
        }
    }
    status.code().unwrap_or(1)
}

fn run_step(step: &[String], raw: &mut Vec<u8>) -> i32 {
    let Some((program, args)) = step.split_first() else {
        raw.extend_from_slice(format!("{PREFIX}empty step\n").as_bytes());
        return 2;
    };
    match Command::new(program)
        .args(args)
        .stdout(Stdio::inherit())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(output) => {
            raw.extend_from_slice(&output.stderr);
            exit_code(output.status)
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

fn run(replay: &Replay) -> Result<(), String> {
    let mut raw = Vec::new();
    let mut code = 0i32;
    for (n, step) in replay.steps.iter().enumerate() {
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
