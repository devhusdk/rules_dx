//! Re-records the cache sets and locks of nested tests: `bazel run //tools/testing:nested_cache_update -- <test label>...`.
//! `-- --from <dir>...` merges the records of several hosts instead.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const DIR: &str = "tools/testing/nested_cache";

/// Splits `//pkg:name` into its package and name.
fn split_label(label: &str) -> Option<(&str, &str)> {
    let rest = label.strip_prefix("//")?;
    let (package, name) = rest.split_once(':')?;
    (!name.is_empty() && !name.contains('/')).then_some((package, name))
}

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

fn merge(workspace: &Path, dirs: &[PathBuf]) -> Result<(), String> {
    let mut sets: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let mut locks: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for dir in dirs {
        let entries = std::fs::read_dir(dir)
            .map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(set) = name.strip_suffix(".txt") {
                sets.entry(set.to_string()).or_default().push(dir.clone());
            } else if let Some(stem) = name.strip_suffix(".MODULE.bazel.lock") {
                let path = entry.path();
                let text = read(&path)?;
                locks
                    .entry(stem.to_string())
                    .or_default()
                    .push((path.display().to_string(), text));
            }
        }
    }
    if sets.is_empty() {
        return Err("no <set>.txt in the given directories".to_owned());
    }
    let target = workspace.join(DIR);
    let write = |name: String, text: String| -> Result<(), String> {
        let dst = target.join(&name);
        std::fs::write(&dst, text)
            .map_err(|error| format!("cannot write {}: {error}", dst.display()))?;
        println!("wrote {DIR}/{name}");
        Ok(())
    };
    for (set, set_dirs) in sets {
        let lists = set_dirs
            .iter()
            .map(|dir| {
                let path = dir.join(format!("{set}.txt"));
                Ok((path.display().to_string(), read(&path)?))
            })
            .collect::<Result<Vec<(String, String)>, String>>()?;
        write(format!("{set}.txt"), union_lists(&lists)?)?;
    }
    for (stem, texts) in locks {
        let lock =
            dx_nested_lock::merge(&texts).map_err(|error| format!("{stem} lock: {error}"))?;
        write(format!("{stem}.MODULE.bazel.lock"), lock)?;
    }
    Ok(())
}

fn run() -> Result<(), String> {
    let workspace = std::env::var_os("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .ok_or("run with `bazel run //tools/testing:nested_cache_update -- <test label>...`")?;
    let labels: Vec<String> = std::env::args().skip(1).collect();
    if let Some((first, rest)) = labels.split_first()
        && first == "--from"
    {
        let dirs: Vec<PathBuf> = rest.iter().map(PathBuf::from).collect();
        if dirs.is_empty() {
            return Err("pass the directories after --from".to_owned());
        }
        return merge(&workspace, &dirs);
    }
    if labels.is_empty() {
        return Err("pass the labels of the nested tests to record".to_owned());
    }
    let parts = labels
        .iter()
        .map(|label| {
            split_label(label).ok_or_else(|| format!("{label} is not a //package:name label"))
        })
        .collect::<Result<Vec<(&str, &str)>, String>>()?;
    let test_command = format!(
        "bazel test {} --config=nested_record --nocache_test_results --nozip_undeclared_test_outputs --test_tag_filters= --build_tag_filters=",
        labels.join(" ")
    );
    let mut dirs = Vec::new();
    for (package, name) in parts {
        let testlogs = workspace.join("bazel-testlogs").join(package).join(name);
        let recorded = recorded_dirs(&testlogs);
        if recorded.is_empty() {
            return Err(format!(
                "{} recorded nothing; run `{test_command}` first",
                testlogs.display()
            ));
        }
        dirs.extend(recorded);
    }
    merge(&workspace, &dirs)
}

fn recorded_dirs(testlogs: &Path) -> Vec<PathBuf> {
    let record = |dir: &Path| dir.join("test.outputs").join("nested_cache");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(testlogs)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("shard_"))
        .map(|entry| record(&entry.path()))
        .filter(|dir| dir.is_dir())
        .collect();
    dirs.sort();
    if dirs.is_empty() && record(testlogs).is_dir() {
        dirs.push(record(testlogs));
    }
    dirs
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
    fn recorded_dirs_finds_each_shard() {
        let root = scratch("sharded");
        for dir in [
            "shard_2_of_2",
            "shard_1_of_2",
            "shard_3_of_3/empty",
            "test.outputs/nested_cache",
        ] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        for shard in ["shard_1_of_2", "shard_2_of_2"] {
            std::fs::create_dir_all(root.join(shard).join("test.outputs/nested_cache")).unwrap();
        }
        let dirs = recorded_dirs(&root);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            dirs,
            [
                root.join("shard_1_of_2/test.outputs/nested_cache"),
                root.join("shard_2_of_2/test.outputs/nested_cache"),
            ]
        );
    }

    #[test]
    fn recorded_dirs_finds_an_unsharded_record() {
        let root = scratch("unsharded");
        std::fs::create_dir_all(root.join("test.outputs/nested_cache")).unwrap();
        let dirs = recorded_dirs(&root);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(dirs, [root.join("test.outputs/nested_cache")]);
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
