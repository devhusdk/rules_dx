use alloc::collections::{BTreeMap, BTreeSet};
use dx_source_stamp::par_map;
use serde::Deserialize;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Default, Deserialize)]
struct ModuleLock {
    #[serde(default, rename = "moduleExtensions")]
    extensions: BTreeMap<String, BTreeMap<String, Evaluation>>,
}

#[derive(Deserialize)]
struct Evaluation {
    #[serde(default, rename = "recordedInputs")]
    inputs: Vec<String>,
}

pub(super) fn recorded(workspace: &Path, output_base: &Path) -> io::Result<BTreeSet<String>> {
    let mut found = BTreeSet::new();
    // Why: Bazel records reproducible module extensions only in the lock of the output base.
    for dir in [workspace, output_base] {
        let text = read(&dir.join("MODULE.bazel.lock"))?;
        let lock: ModuleLock = if text.is_empty() {
            ModuleLock::default()
        } else {
            serde_json::from_str(&text)?
        };
        let evaluations = lock
            .extensions
            .into_values()
            .flat_map(BTreeMap::into_values);
        found.extend(
            evaluations
                .flat_map(|evaluation| evaluation.inputs)
                .filter(|input| is_host_input(input)),
        );
    }
    let mut records = Vec::new();
    for listed in fs::read_dir(output_base.join("external"))? {
        let entry = listed?;
        let path = entry.path();
        if entry.file_type()?.is_symlink() {
            // Why: a repository from the repo contents cache is a link, and its record is next to the link's target.
            let mut record = fs::read_link(&path)?.into_os_string();
            record.push(".recorded_inputs");
            records.push(PathBuf::from(record));
        } else if path.extension() == Some(OsStr::new("marker")) {
            records.push(path);
        }
    }
    for text in par_map(&records, |path| read(path)) {
        found.extend(
            text?
                .lines()
                .filter(|line| is_host_input(line))
                .map(str::to_owned),
        );
    }
    Ok(found)
}

pub(super) fn holds(input: &str) -> bool {
    input
        .rsplit_once(' ')
        .and_then(|(key, value)| Some((key.split_once(':')?, value)))
        .is_some_and(|((kind, path), value)| {
            state(kind, Path::new(&unescaped(path))).is_ok_and(|now| now == value)
        })
}

fn is_host_input(input: &str) -> bool {
    input.split_once(':').is_some_and(|(kind, path)| {
        ["DIRENTS", "DIRTREE", "FILE"].contains(&kind) && !path.starts_with("@@")
    })
}

fn read(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        text => text,
    }
}

fn state(kind: &str, path: &Path) -> io::Result<String> {
    let meta = match fs::metadata(path) {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok("ENOENT".to_owned());
        }
        meta => meta?,
    };
    match kind {
        "FILE" if meta.is_dir() => Ok("DIR".to_owned()),
        "FILE" if meta.is_file() => dx_digest::sha256_file_hex(path),
        "DIRENTS" if meta.is_dir() => listing(path),
        _ => Err(io::ErrorKind::Unsupported.into()),
    }
}

// Why: the digest must equal the one Bazel recorded: the count, then each name in order, every length as a varint.
fn listing(dir: &Path) -> io::Result<String> {
    let mut names = fs::read_dir(dir)?
        .map(|entry| Ok(entry?.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort();
    let mut bytes = Vec::new();
    push_length(&mut bytes, names.len());
    for name in names {
        let text = name.as_encoded_bytes();
        push_length(&mut bytes, text.len());
        bytes.extend_from_slice(text);
    }
    Ok(dx_digest::sha256_hex(&bytes))
}

fn push_length(bytes: &mut Vec<u8>, length: usize) {
    let mut rest = length;
    while rest >= 0x80 {
        let [low, ..] = rest.to_le_bytes();
        bytes.push(low | 0x80);
        rest >>= 7i32;
    }
    let [last, ..] = rest.to_le_bytes();
    bytes.push(last);
}

fn unescaped(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(next) = chars.next() {
        plain.push(if next == '\\' {
            match chars.next() {
                Some('n') => '\n',
                Some('s') => ' ',
                _ => '\\',
            }
        } else {
            next
        });
    }
    plain
}
