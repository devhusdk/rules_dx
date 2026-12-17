extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Reverse;
use core::num::NonZeroUsize;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;

const USAGE: &str = "usage: prebuilt_inputs @<params: archive, inputs.json out, layout platforms, then one input file per line>";

fn main() -> ExitCode {
    match params().and_then(|args| run(&args)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            let _ignored: io::Result<()> = writeln!(io::stderr(), "prebuilt_inputs: {message}");
            ExitCode::FAILURE
        }
    }
}

fn params() -> Result<Vec<String>, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [param] = args.as_slice() else {
        return Err(USAGE.to_owned());
    };
    let path = param.strip_prefix('@').ok_or(USAGE)?;
    Ok(fill_pins::read(Path::new(path))?
        .lines()
        .map(str::to_owned)
        .collect())
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(([archive, inputs_out, layout], files)) = args.split_first_chunk::<3>() else {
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
    let mut paths = BTreeSet::new();
    for path in files {
        collect(PathBuf::from(path), &mut paths)?;
    }
    let digests = digest_all(paths)?;
    let fingerprint = fill_pins::fingerprint(&digests);
    let inputs = BTreeMap::from([(archive.as_str(), fingerprint.as_str())]);
    fs::write(
        inputs_out,
        dx_atomic_fs::json::render_json(&inputs).map_err(|err| err.to_string())?,
    )
    .map_err(|error| format!("write {inputs_out}: {error}"))
}

fn read_error(path: &Path, error: &io::Error) -> String {
    format!("read {}: {error}", path.display())
}

fn collect(path: PathBuf, paths: &mut BTreeSet<PathBuf>) -> Result<(), String> {
    if !path.is_dir() {
        let _new = paths.insert(path);
        return Ok(());
    }
    for entry in fs::read_dir(&path).map_err(|error| read_error(&path, &error))? {
        collect(
            entry.map_err(|error| read_error(&path, &error))?.path(),
            paths,
        )?;
    }
    Ok(())
}

fn digest_all(paths: BTreeSet<PathBuf>) -> Result<BTreeMap<String, String>, String> {
    let mut by_target: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    for path in paths {
        let target = fs::canonicalize(&path).map_err(|error| read_error(&path, &error))?;
        by_target
            .entry(target)
            .or_default()
            .push(path.display().to_string());
    }
    let mut queue = Vec::with_capacity(by_target.len());
    for (target, names) in by_target {
        let size = fs::metadata(&target)
            .map_err(|error| read_error(&target, &error))?
            .len();
        queue.push((size, target, names));
    }
    queue.sort_unstable_by_key(|&(size, _, _)| Reverse(size));
    let next = AtomicUsize::new(0);
    let threads = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    thread::scope(|scope| {
        let mut workers = Vec::with_capacity(threads);
        for _worker in 0..threads {
            workers.push(scope.spawn(|| hash_queue(&queue, &next)));
        }
        let mut digests = BTreeMap::new();
        for worker in workers {
            digests.extend(
                worker
                    .join()
                    .map_err(|_panic| "a hashing thread panicked".to_owned())??,
            );
        }
        Ok(digests)
    })
}

fn hash_queue(
    queue: &[(u64, PathBuf, Vec<String>)],
    next: &AtomicUsize,
) -> Result<Vec<(String, String)>, String> {
    let mut digests = Vec::new();
    while let Some((_size, target, names)) = queue.get(next.fetch_add(1, Ordering::Relaxed)) {
        let digest =
            dx_digest::sha256_file_hex(target).map_err(|error| read_error(target, &error))?;
        digests.extend(names.iter().map(|name| (name.clone(), digest.clone())));
    }
    Ok(digests)
}
