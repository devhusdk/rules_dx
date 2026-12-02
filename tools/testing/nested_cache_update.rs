//! Replaces one host's record under `tools/testing/nested_cache/records` and rewrites each set as the union of all host records:
//! `bazel test --config=nested_record //...`, then `bazel run //tools/testing:nested_cache_update -- --host linux_x86_64 bazel-testlogs`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const DIR: &str = "tools/testing/nested_cache";
const RECORDS: &str = "records";

/// Unions `<url> <digest>` lists keyed by URL with lowercase digests, dropping `file://` entries and
/// `id-` entries whose digest is left without an https URL; one URL with two digests is an error.
fn union_lists(lists: &[(String, String)]) -> Result<String, String> {
    let mut merged: BTreeMap<&str, String> = BTreeMap::new();
    for (origin, text) in lists {
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let (url, sha) = line
                .split_once(' ')
                .ok_or_else(|| format!("{origin}: malformed line `{line}`"))?;
            let (url, sha) = (url.trim(), sha.trim().to_ascii_lowercase());
            if url.starts_with("file://") {
                continue;
            }
            if let Some(previous) = merged.insert(url, sha.clone())
                && previous != sha
            {
                return Err(format!("{origin}: {url} has digest {sha} and {previous}"));
            }
        }
    }
    let fetchable: std::collections::BTreeSet<String> = merged
        .iter()
        .filter(|(url, _)| url.starts_with("https://"))
        .map(|(_, sha)| sha.clone())
        .collect();
    merged.retain(|url, sha| !url.starts_with("id-") || fetchable.contains(sha));
    let mut text = String::new();
    for (url, sha) in &merged {
        text.push_str(url);
        text.push(' ');
        text.push_str(sha);
        text.push('\n');
    }
    Ok(text)
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn record_dirs(root: &Path, found: &mut Vec<PathBuf>) {
    if root.file_name().is_some_and(|name| name == "nested_cache") {
        found.push(root.to_path_buf());
        return;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    children.sort();
    for child in children {
        record_dirs(&child, found);
    }
}

fn find_records(roots: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut dirs = Vec::new();
    for root in roots {
        if !root.is_dir() {
            return Err(format!("{} is not a directory", root.display()));
        }
        record_dirs(root, &mut dirs);
    }
    Ok(dirs)
}

fn union_into(dirs: &[PathBuf], out: &Path) -> Result<(), String> {
    let mut sets: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for dir in dirs {
        let entries = std::fs::read_dir(dir)
            .map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(set) = name.strip_suffix(".txt") {
                let path = entry.path();
                sets.entry(set.to_owned())
                    .or_default()
                    .push((path.display().to_string(), read(&path)?));
            }
        }
    }
    if sets.is_empty() {
        return Err("no nested_cache/<set>.txt under the given directories".to_owned());
    }
    std::fs::create_dir_all(out)
        .map_err(|error| format!("cannot create {}: {error}", out.display()))?;
    for (set, lists) in sets {
        let dst = out.join(format!("{set}.txt"));
        std::fs::write(&dst, union_lists(&lists)?)
            .map_err(|error| format!("cannot write {}: {error}", dst.display()))?;
        println!("wrote {}", dst.display());
    }
    Ok(())
}

/// Replaces the record of each `(host, roots)` under `<dir>/records/<host>`, keeping the other hosts'
/// records, then rewrites every `<dir>/<set>.txt` from all host records.
fn record_hosts(hosts: &[(String, Vec<PathBuf>)], dir: &Path) -> Result<(), String> {
    for (host, roots) in hosts {
        let record = dir.join(RECORDS).join(host);
        let found = find_records(roots)?;
        if record.exists() {
            std::fs::remove_dir_all(&record)
                .map_err(|error| format!("cannot remove {}: {error}", record.display()))?;
        }
        union_into(&found, &record).map_err(|error| format!("{host}: {error}"))?;
    }
    let mut records: Vec<PathBuf> = std::fs::read_dir(dir.join(RECORDS))
        .map_err(|error| format!("cannot read {}: {error}", dir.join(RECORDS).display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    records.sort();
    union_into(&records, dir)
}

/// Maps each `record-<host>` artifact directory under `dir` to that host.
fn host_artifacts(dir: &Path) -> Result<Vec<(String, Vec<PathBuf>)>, String> {
    let mut hosts = Vec::new();
    for entry in std::fs::read_dir(dir)
        .map_err(|error| format!("cannot read {}: {error}", dir.display()))?
        .filter_map(Result::ok)
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let host = name.strip_prefix("record-").ok_or_else(|| {
            format!(
                "{name} under {} is not a record-<host> artifact",
                dir.display()
            )
        })?;
        hosts.push((host.to_owned(), vec![entry.path()]));
    }
    hosts.sort();
    Ok(hosts)
}

fn run() -> Result<(), String> {
    let usage = "run with `bazel run //tools/testing:nested_cache_update -- --host <host> <dir>...`, `-- --hosts <dir>` or `-- --out <dir> <dir>...`";
    let workspace = std::env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or(usage)?;
    let (mut out, mut host, mut hosts) = (None, None, None);
    let mut roots = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = Some(workspace.join(args.next().ok_or("--out needs a directory")?)),
            "--host" => host = Some(args.next().ok_or("--host needs a host")?),
            "--hosts" => {
                hosts = Some(workspace.join(args.next().ok_or("--hosts needs a directory")?))
            }
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            root => roots.push(workspace.join(root)),
        }
    }
    let dir = workspace.join(DIR);
    match (out, host, hosts) {
        (Some(out), None, None) if !roots.is_empty() => union_into(&find_records(&roots)?, &out),
        (None, Some(host), None) if !roots.is_empty() => record_hosts(&[(host, roots)], &dir),
        (None, None, Some(hosts)) if roots.is_empty() => {
            record_hosts(&host_artifacts(&hosts)?, &dir)
        }
        _ => Err(usage.to_owned()),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("nested_cache_update: {message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> (String, String) {
        ("host".to_string(), text.to_string())
    }

    fn scratch(name: &str) -> PathBuf {
        std::env::var_os("TEST_TMPDIR")
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join(name)
    }

    #[test]
    fn unions_every_record_under_the_roots_and_ignores_other_files() {
        let root = scratch("roots");
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(
            "testlogs/a/shard_1_of_2/test.outputs/nested_cache/h.txt",
            "https://a x\n",
        );
        write(
            "testlogs/a/shard_2_of_2/test.outputs/nested_cache/h.txt",
            "https://b y\n",
        );
        write(
            "testlogs/a/shard_2_of_2/test.outputs/nested_cache/h.MODULE.bazel.lock",
            "{}",
        );
        write("testlogs/b/test.outputs/other/h.txt", "https://ignored z\n");
        write("host2/nested_cache/h.txt", "https://c z\n");
        write("host2/nested_cache/apple.txt", "https://d w\n");
        let out = root.join("out");
        let found = find_records(&[root.join("testlogs"), root.join("host2")]).unwrap();
        union_into(&found, &out).unwrap();
        let read_out = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
        assert_eq!(read_out("h.txt"), "https://a x\nhttps://b y\nhttps://c z\n");
        assert_eq!(read_out("apple.txt"), "https://d w\n");
        assert!(!out.join("h.MODULE.bazel.lock").exists());
        let none = find_records(&[root.join("testlogs/b")]).unwrap();
        assert!(union_into(&none, &root.join("none")).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_host_refresh_keeps_the_other_hosts_urls_and_drops_its_own_dead_ones() {
        let root = scratch("hosts");
        let dir = root.join("tools/testing/nested_cache");
        let write = |path: PathBuf, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(
            dir.join("records/linux_x86_64/h.txt"),
            "https://gone x\nhttps://kept y\n",
        );
        write(dir.join("records/macos_arm64/h.txt"), "https://mac z\n");
        write(
            dir.join("h.txt"),
            "https://gone x\nhttps://kept y\nhttps://mac z\n",
        );
        write(
            root.join("testlogs/t/test.outputs/nested_cache/h.txt"),
            "https://kept y\n",
        );
        record_hosts(
            &[("linux_x86_64".to_owned(), vec![root.join("testlogs")])],
            &dir,
        )
        .unwrap();
        let read_set = |path: &str| std::fs::read_to_string(dir.join(path)).unwrap();
        assert_eq!(read_set("h.txt"), "https://kept y\nhttps://mac z\n");
        assert_eq!(read_set("records/linux_x86_64/h.txt"), "https://kept y\n");
        assert_eq!(read_set("records/macos_arm64/h.txt"), "https://mac z\n");

        write(
            root.join("hosts/record-macos_arm64/nested_cache/h.txt"),
            "https://kept y\n",
        );
        write(
            root.join("hosts/record-linux_x86_64/nested_cache/h.txt"),
            "https://kept y\n",
        );
        record_hosts(&host_artifacts(&root.join("hosts")).unwrap(), &dir).unwrap();
        assert_eq!(read_set("h.txt"), "https://kept y\n");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn union_keys_by_url_and_sorts() {
        let merged = union_lists(&[
            list("https://b x\nhttps://a y\n"),
            list("https://c z\nhttps://a y\n"),
        ])
        .unwrap();
        assert_eq!(merged, "https://a y\nhttps://b x\nhttps://c z\n");
    }

    #[test]
    fn union_drops_file_urls() {
        let merged = union_lists(&[list("file:///tmp/x/tool a\nhttps://a y\n")]).unwrap();
        assert_eq!(merged, "https://a y\n");
    }

    #[test]
    fn union_drops_ids_of_file_only_digests() {
        let merged = union_lists(&[
            list("file:///tmp/x/tool a\nid-1 a\n"),
            list("https://b y\nid-2 Y\n"),
        ])
        .unwrap();
        assert_eq!(merged, "https://b y\nid-2 y\n");
    }

    #[test]
    fn union_lowercases_sha256() {
        let merged = union_lists(&[list("https://a 0F0B\n")]).unwrap();
        assert_eq!(merged, "https://a 0f0b\n");
    }

    #[test]
    fn union_fails_on_sha256_conflict() {
        let error = union_lists(&[list("https://a one\n"), list("https://a two\n")]).unwrap_err();
        assert!(error.contains("https://a"), "{error}");
    }
}
