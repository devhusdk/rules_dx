use alloc::collections::{BTreeMap, BTreeSet};
use dx_atomic_fs::path_io::{if_exists, read_to_string_if_exists};
use serde::Deserialize;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::par_map;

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

pub fn recorded(workspace: &Path, output_base: &Path) -> io::Result<BTreeSet<String>> {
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

#[must_use]
pub fn holds(input: &str) -> bool {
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
    Ok(read_to_string_if_exists(path)?.unwrap_or_default())
}

fn state(kind: &str, path: &Path) -> io::Result<String> {
    let Some(meta) = if_exists(fs::metadata(path))? else {
        return Ok("ENOENT".to_owned());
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

#[cfg(test)]
mod tests {
    use super::{holds, recorded};
    use std::fs;
    use std::io::ErrorKind;
    use std::path::{Path, PathBuf};

    fn file_input(path: &Path, text: &str) -> String {
        input("FILE", path, &dx_digest::sha256_hex(text.as_bytes()))
    }

    fn fetch(output_base: &Path, recorded: &str) {
        let marker = output_base.join("external/@+sdk+sdk.marker");
        fs::write(marker, format!("0123\nENV:SDK \\0\n{recorded}\n")).expect("marker");
    }

    fn input(kind: &str, path: &Path, value: &str) -> String {
        let escaped = path
            .display()
            .to_string()
            .replace('\\', "\\\\")
            .replace(' ', "\\s");
        format!("{kind}:{escaped} {value}")
    }

    fn lock(inputs: &[&str]) -> String {
        serde_json::json!({
            "lockFileVersion": 28,
            "moduleExtensions": {"//:sdk.bzl%sdk": {"general": {
                "bzlTransitiveDigest": "0123",
                "recordedInputs": inputs,
            }}},
        })
        .to_string()
    }

    fn output_base(name: &str) -> (dx_test_scratch::TempDir, PathBuf) {
        let guard = dx_test_scratch::tempdir(name);
        let base = guard.path().join("base");
        fs::create_dir_all(base.join("external")).expect("external");
        (guard, base)
    }

    #[test]
    fn host_inputs_come_from_both_locks_and_every_fetched_repository() {
        let (guard, base) = output_base("dx-host-inputs-records-");
        let workspace = guard.path().join("workspace");
        let kept = guard.path().join("contents/0123/repo");
        fs::create_dir_all(&workspace).expect("workspace");
        fs::create_dir_all(&kept).expect("contents");
        fs::write(
            workspace.join("MODULE.bazel.lock"),
            lock(&["FILE:/etc/a ENOENT", "FILE:@@//:own.txt 0123"]),
        )
        .expect("workspace lock");
        fs::write(
            base.join("MODULE.bazel.lock"),
            lock(&["DIRENTS:/etc/b 0123", "ENV:HOME /root"]),
        )
        .expect("output base lock");
        fetch(&base, "FILE:@@dep+//:x 0123\nDIRTREE:/etc/c 0123");
        dx_os_sys_core::fs::link_dir(&kept, &base.join("external/cached"))
            .expect("cached repository");
        fs::write(
            guard.path().join("contents/0123/repo.recorded_inputs"),
            "0123\nFILE:/etc/d DIR\n",
        )
        .expect("cached record");
        dx_os_sys_core::fs::link_dir(&workspace, &base.join("external/local")).expect("local link");
        let found = recorded(&workspace, &base).expect("records");
        assert_eq!(
            found.iter().map(String::as_str).collect::<Vec<_>>(),
            [
                "DIRENTS:/etc/b 0123",
                "DIRTREE:/etc/c 0123",
                "FILE:/etc/a ENOENT",
                "FILE:/etc/d DIR",
            ]
        );
    }

    #[test]
    fn an_unreadable_record_is_an_error() {
        let (guard, base) = output_base("dx-host-inputs-unreadable-");
        fs::write(base.join("MODULE.bazel.lock"), "{").expect("lock");
        let broken = recorded(guard.path(), &base).expect_err("broken lock");
        assert_eq!(broken.kind(), ErrorKind::UnexpectedEof);
        let missing = guard.path().join("missing");
        let absent = recorded(guard.path(), &missing).expect_err("no output base");
        assert_eq!(absent.kind(), ErrorKind::NotFound);
    }

    #[test]
    fn a_host_input_holds_until_the_host_changes() {
        // Why: the digest Bazel recorded for a directory with this one entry.
        const LISTED: &str = "aa34583436459152ead39e056dabe37d519ca4a80c2a2d7108b8c309a31fa113";
        let guard = dx_test_scratch::tempdir("dx-host-inputs-holds-");
        let file = guard.path().join("sdk one.conf");
        let dir = guard.path().join("gcc");
        let absent = input("FILE", &file, "ENOENT");
        assert!(holds(&absent), "a file that is still absent");
        fs::write(&file, "one").expect("write");
        assert!(!holds(&absent), "an absent file that was created");
        let read = file_input(&file, "one");
        assert!(holds(&read), "an unchanged file");
        fs::write(&file, "two").expect("write");
        assert!(!holds(&read), "an edited file");
        assert!(
            holds(&input("DIRENTS", &file.join("sub"), "ENOENT")),
            "a path below a file is absent"
        );
        fs::create_dir_all(dir.join("x86_64-linux-gnu")).expect("dir");
        let listed = input("DIRENTS", &dir, LISTED);
        assert!(holds(&listed), "an unchanged listing");
        assert!(holds(&input("FILE", &dir, "DIR")), "a directory");
        fs::write(dir.join("new"), "").expect("write");
        assert!(!holds(&listed), "a listing with a new entry");
        assert!(
            !holds(&input("DIRTREE", &dir, LISTED)),
            "a tree is never known to be unchanged"
        );
    }
}
