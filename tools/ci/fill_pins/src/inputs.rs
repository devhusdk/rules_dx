extern crate alloc;

use alloc::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str =
    "usage: prebuilt_inputs <archive> <inputs.json out> <layout platforms> <file>...";

fn main() -> ExitCode {
    match run(&env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            let _ignored: io::Result<()> = writeln!(io::stderr(), "prebuilt_inputs: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(([archive, inputs_out], files)) = args.split_first_chunk::<2>() else {
        return Err(USAGE.to_owned());
    };
    let Some(layout) = files.first() else {
        return Err(USAGE.to_owned());
    };
    let archives = fill_pins::parse_registry(fill_pins::ARCHIVES)?;
    let platforms: Vec<&str> = archives
        .iter()
        .filter(|entry| &entry.tool == archive)
        .map(|entry| entry.key.as_str())
        .collect();
    let layout_text = fill_pins::read(Path::new(layout))?;
    let mut want: Vec<&str> = layout_text
        .lines()
        .filter(|line| !line.is_empty())
        .collect();
    want.sort_unstable();
    if platforms != want {
        return Err(format!(
            "{archive} in cli/prebuilt/tools.bzl lists {platforms:?}, the llvm patch builds {want:?}"
        ));
    }
    let inputs_files = files
        .iter()
        .map(|path| {
            fs::read(path)
                .map(|bytes| fill_pins::Input {
                    bytes,
                    path: path.clone(),
                })
                .map_err(|error| format!("read {path}: {error}"))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let fingerprint = fill_pins::fingerprint(&inputs_files)?;
    let inputs = BTreeMap::from([(archive.as_str(), fingerprint.as_str())]);
    fs::write(
        inputs_out,
        dx_atomic_fs::json::render_json(&inputs).map_err(|err| err.to_string())?,
    )
    .map_err(|error| format!("write {inputs_out}: {error}"))
}
