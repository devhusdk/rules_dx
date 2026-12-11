extern crate alloc;

use alloc::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: prebuilt_inputs [--drop] <archive> <module> <inputs.json out> <index out> <index> <layout platforms> <MODULE.bazel> -- <file>...";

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
    let (drop, positional) = match args.split_first() {
        Some((flag, rest)) if flag == "--drop" => (true, rest),
        Some(_) | None => (false, args),
    };
    let Some((fixed, files)) = positional.split_first_chunk::<8>() else {
        return Err(USAGE.to_owned());
    };
    let [
        archive,
        module,
        inputs_out,
        index_out,
        index,
        layout,
        module_bazel,
        separator,
    ] = fixed.each_ref();
    if separator != "--" {
        return Err(USAGE.to_owned());
    }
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
                    path: path.clone(),
                    bytes,
                })
                .map_err(|error| format!("read {path}: {error}"))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let fingerprint = fill_pins::fingerprint(
        &fill_pins::read(Path::new(module_bazel))?,
        module,
        &platforms,
        &inputs_files,
    )?;
    let fresh = fill_pins::fresh_index(
        &fill_pins::read(Path::new(index))?,
        &fingerprint,
        &platforms,
        drop,
    )
    .map_err(|error| format!("{error}; pass --//cli/prebuilt:drop_stale_prebuilts to accept"))?;
    let inputs = BTreeMap::from([(archive.as_str(), fingerprint.as_str())]);
    write(
        inputs_out,
        &dx_atomic_fs::json::render_json(&inputs).map_err(|err| err.to_string())?,
    )?;
    write(
        index_out,
        &dx_atomic_fs::json::render_json(&fresh).map_err(|err| err.to_string())?,
    )
}

fn write(path: &str, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("write {path}: {error}"))
}
