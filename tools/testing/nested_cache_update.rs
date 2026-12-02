//! Rewrites the URL sets in `tools/testing/nested_cache` as the union of fresh nested test records, never the committed sets:
//! `bazel test --config=nested_record //...`, then `bazel run //tools/testing:nested_cache_update -- bazel-testlogs`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const DIR: &str = "tools/testing/nested_cache";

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

fn union_into(roots: &[PathBuf], out: &Path) -> Result<(), String> {
    let mut dirs = Vec::new();
    for root in roots {
        if !root.is_dir() {
            return Err(format!("{} is not a directory", root.display()));
        }
        record_dirs(root, &mut dirs);
    }
    if let Ok(written) = out.canonicalize() {
        dirs.retain(|dir| dir.canonicalize().ok().as_ref() != Some(&written));
    }
    let mut sets: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for dir in &dirs {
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

fn run() -> Result<(), String> {
    let workspace = std::env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or(
            "run with `bazel run //tools/testing:nested_cache_update -- [--out <dir>] <dir>...`",
        )?;
    let mut out = workspace.join(DIR);
    let mut roots = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = workspace.join(args.next().ok_or("--out needs a directory")?),
            flag if flag.starts_with('-') => return Err(format!("unknown flag {flag}")),
            root => roots.push(workspace.join(root)),
        }
    }
    if roots.is_empty() {
        return Err(
            "pass the directories that hold the records, such as bazel-testlogs".to_owned(),
        );
    }
    union_into(&roots, &out)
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
        union_into(&[root.join("testlogs"), root.join("host2")], &out).unwrap();
        let read_out = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
        assert_eq!(read_out("h.txt"), "https://a x\nhttps://b y\nhttps://c z\n");
        assert_eq!(read_out("apple.txt"), "https://d w\n");
        assert!(!out.join("h.MODULE.bazel.lock").exists());
        assert!(union_into(&[root.join("testlogs/b")], &root.join("none")).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn drops_a_committed_url_no_fresh_record_has() {
        let root = scratch("stale");
        let committed = root.join("tools/testing/nested_cache");
        let fresh = root.join("testlogs/t/test.outputs/nested_cache");
        std::fs::create_dir_all(&committed).unwrap();
        std::fs::create_dir_all(&fresh).unwrap();
        std::fs::write(committed.join("h.txt"), "https://gone x\nhttps://kept y\n").unwrap();
        std::fs::write(fresh.join("h.txt"), "https://kept y\n").unwrap();
        union_into(&[root.join("testlogs"), root.join("tools")], &committed).unwrap();
        assert_eq!(
            std::fs::read_to_string(committed.join("h.txt")).unwrap(),
            "https://kept y\n"
        );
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
