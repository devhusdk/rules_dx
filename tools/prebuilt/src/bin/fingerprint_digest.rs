use dx_digest::{sha256_file_hex, sha256_hex, sha256sum_line};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

fn normalized(line: &str) -> String {
    let mut parts = line.split("bazel-out/");
    let mut result = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        result.push_str("bazel-out/cfg/");
        result.push_str(part.split_once('/').map_or(part, |(_, rest)| rest));
    }
    result
}

const BYTECODE_CACHE: &str = "__pycache__";

fn is_bytecode_cache(line: &str) -> bool {
    (line.starts_with("file ") || line.starts_with("input "))
        && line
            .split(['/', ' ', '"'])
            .any(|part| part == BYTECODE_CACHE)
}

fn content(path: &Path) -> Result<String, String> {
    let failed = |err: io::Error| format!("{}: {err}", path.display());
    if !path.is_dir() {
        if !path.exists() && path.is_symlink() {
            let target = fs::read_link(path).map_err(failed)?;
            return Ok(sha256_hex(target.to_string_lossy().as_bytes()));
        }
        return sha256_file_hex(path).map_err(failed);
    }
    let mut entries = fs::read_dir(path)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|entry| entry.file_name()))
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(failed)?;
    if path.extension().is_some_and(|name| name == "runfiles") {
        entries.retain(|entry| entry != "MANIFEST");
    }
    entries.retain(|entry| entry != BYTECODE_CACHE);
    entries.sort();
    let mut listing = String::new();
    for entry in entries {
        let digest = content(&path.join(&entry))?;
        listing.push_str(&sha256sum_line(&digest, &entry.to_string_lossy()));
    }
    Ok(sha256_hex(listing.as_bytes()))
}

fn fingerprint(manifest: &str) -> Result<String, String> {
    let mut actions = Vec::new();
    let mut action = String::new();
    let mut files = Vec::new();
    for line in manifest.lines().filter(|line| !is_bytecode_cache(line)) {
        if let Some(path) = line.strip_prefix("file ") {
            files.push(format!(
                "file {} {}",
                content(Path::new(path))?,
                normalized(path)
            ));
            continue;
        }
        if line.starts_with("action ") && !action.is_empty() {
            actions.push(sha256_hex(action.as_bytes()));
            action.clear();
        }
        action.push_str(&normalized(line));
        action.push('\n');
    }
    if !action.is_empty() {
        actions.push(sha256_hex(action.as_bytes()));
    }
    actions.append(&mut files);
    actions.sort();
    actions.dedup();
    Ok(sha256_hex(actions.join("\n").as_bytes()))
}

fn run(args: &[OsString]) -> Result<(), String> {
    let [manifest, out] = args else {
        return Err("usage: fingerprint_digest <manifest> <out>".to_owned());
    };
    let read = |path: &OsString| {
        fs::read_to_string(path).map_err(|err| format!("{}: {err}", path.display()))
    };
    let digest = fingerprint(&read(manifest)?)?;
    fs::write(out, format!("{digest}\n")).map_err(|err| format!("{}: {err}", out.display()))
}

fn main() -> ExitCode {
    match run(&env::args_os().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            drop(writeln!(io::stderr(), "fingerprint_digest: {error}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fingerprint;
    use dx_test_scratch::{tempdir, write_file};

    #[test]
    fn a_fingerprint_reads_files_and_ignores_the_output_configuration_and_order() {
        let dir = tempdir("fingerprint");
        write_file(dir.path(), "tree/a", "one");
        let tree = format!("file {}", dir.path().join("tree").display());
        let of = |lines: &[&str]| fingerprint(&lines.join("\n")).expect("fingerprint");
        let first = "action A\narg bazel-out/k8-opt/bin/x";
        let second = "action B\narg y";
        let before = of(&[first, second, &tree]);
        assert_eq!(
            before,
            of(&[second, &tree, &first.replace("k8-opt", "other")])
        );
        assert_ne!(before, of(&[first, &tree]));
        assert_ne!(before, of(&[first, "action B\narg z", &tree]));
        write_file(dir.path(), "tree/a", "two");
        assert_ne!(before, of(&[first, second, &tree]));
    }
    #[test]
    fn a_runfiles_manifest_of_absolute_paths_does_not_change_a_fingerprint() {
        let dir = tempdir("fingerprint_runfiles");
        write_file(dir.path(), "tool.runfiles/bin/tool", "one");
        write_file(
            dir.path(),
            "tool.runfiles/MANIFEST",
            "bin/tool /first/bin/tool",
        );
        let tree = format!("file {}", dir.path().join("tool.runfiles").display());
        let of = || fingerprint(&tree).expect("fingerprint");
        let before = of();
        write_file(
            dir.path(),
            "tool.runfiles/MANIFEST",
            "bin/tool /second/bin/tool",
        );
        assert_eq!(before, of());
        write_file(dir.path(), "tool.runfiles/bin/tool", "two");
        assert_ne!(before, of());
    }

    #[test]
    fn python_bytecode_caches_do_not_change_a_fingerprint() {
        let dir = tempdir("fingerprint_bytecode");
        write_file(dir.path(), "tree/lib.py", "one");
        let tree = format!("file {}", dir.path().join("tree").display());
        let cached = "file tree/__pycache__/lib.pyc";
        let input = "input \"tree/__pycache__/lib.pyc\"";
        let of = |lines: &[&str]| fingerprint(&lines.join("\n")).expect("fingerprint");
        let before = of(&["action A", &tree]);
        write_file(dir.path(), "tree/__pycache__/lib.pyc", "stamped");
        assert_eq!(before, of(&["action A", input, &tree, cached]));
        write_file(dir.path(), "tree/lib.py", "two");
        assert_ne!(before, of(&["action A", &tree]));
    }
}
