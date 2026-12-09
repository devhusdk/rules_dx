//! Command-line front end for the shared task board.

use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

use shared_tasks::{Board, CORE_VERSION, asset_report};

fn say(line: &str) {
    drop(writeln!(io::stdout(), "{line}"));
}

fn complain(line: &str) {
    drop(writeln!(io::stderr(), "{line}"));
}

fn read(path: &str) -> Result<Vec<u8>, ExitCode> {
    fs::read(path).map_err(|error| {
        complain(&format!("err:unreadable: {path}: {error}"));
        ExitCode::from(2)
    })
}

fn run(args: &[String]) -> Result<(), ExitCode> {
    let mut assets = Vec::new();
    let mut rest = Vec::new();
    for arg in args {
        match arg.strip_prefix("--asset=") {
            Some(path) => assets.push(path),
            None => rest.push(arg.as_str()),
        }
    }
    let Some((board_path, commands)) = rest.split_first() else {
        complain("usage: tasks [--asset=PATH]... BOARD [COMMAND]...");
        return Err(ExitCode::from(2));
    };
    let board_bytes = read(board_path)?;
    let text = String::from_utf8(board_bytes).map_err(|error| {
        complain(&format!("err:not_utf8: {board_path}: {error}"));
        ExitCode::from(2)
    })?;
    let mut board = Board::load(&text).map_err(|error| {
        complain(&format!("err:{}: {error}", error.kind()));
        ExitCode::from(2)
    })?;
    for command in commands {
        match board.apply(command) {
            Ok(event) => say(&format!("ok:{event}")),
            Err(error) => {
                complain(&format!("err:{}: {error}", error.kind()));
                return Err(ExitCode::from(1));
            }
        }
    }
    for line in board.render() {
        say(&line);
    }
    say(&format!("summary {}", board.summary()));
    for path in assets {
        let bytes = read(path)?;
        let name = Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(path);
        say(&asset_report(name, &bytes));
    }
    let build = if cfg!(debug_assertions) {
        "dev"
    } else {
        "release"
    };
    complain(&format!("core:{CORE_VERSION} build={build}"));
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => code,
    }
}
