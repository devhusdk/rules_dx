#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: prebuilt_inputs [--drop] <archive> <module> <inputs.json out> <index out> <index> <layout platforms> <MODULE.bazel> -- <file>...";

fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("prebuilt_inputs: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let (drop, args) = match args {
        [flag, rest @ ..] if flag == "--drop" => (true, rest),
        _ => (false, args),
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
        files @ ..,
    ] = args
    else {
        return Err(USAGE.to_owned());
    };
    if separator != "--" {
        return Err(USAGE.to_owned());
    }
    let archives = fill_pins::parse_registry(fill_pins::ARCHIVES)?;
    let platforms: Vec<&str> = archives
        .iter()
        .filter(|entry| &entry.tool == archive)
        .map(|entry| entry.key.as_str())
        .collect();
    let layout = fill_pins::read(Path::new(layout))?;
    let mut want: Vec<&str> = layout.lines().filter(|line| !line.is_empty()).collect();
    want.sort_unstable();
    if platforms != want {
        return Err(format!(
            "{archive} in cli/prebuilt/tools.bzl lists {platforms:?}, the llvm patch builds {want:?}"
        ));
    }
    let files = files
        .iter()
        .map(|path| {
            std::fs::read(path)
                .map(|bytes| fill_pins::Input {
                    path: path.clone(),
                    bytes,
                })
                .map_err(|e| format!("read {path}: {e}"))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let fingerprint = fill_pins::fingerprint(
        &fill_pins::read(Path::new(module_bazel))?,
        module,
        &platforms,
        &files,
    )?;
    let fresh = fill_pins::fresh_index(
        &fill_pins::read(Path::new(index))?,
        &fingerprint,
        &platforms,
        drop,
    )
    .map_err(|e| format!("{e}; pass --//cli/prebuilt:drop_stale_prebuilts to accept"))?;
    let inputs = BTreeMap::from([(archive.as_str(), fingerprint.as_str())]);
    write(inputs_out, &fill_pins::render_json(&inputs)?)?;
    write(index_out, &fill_pins::render_json(&fresh)?)
}

fn write(path: &str, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("write {path}: {e}"))
}
