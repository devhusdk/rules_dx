use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::ExitCode;

use dx_platforms::SUPPORTED_PLATFORMS;

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

fn title_of(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or_else(String::new, |first| {
        format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
    })
}

fn manifest(name: &str, title: &str) -> String {
    let platforms = SUPPORTED_PLATFORMS
        .iter()
        .map(|platform| format!("\t\t\"{platform}\""))
        .collect::<Vec<_>>()
        .join(",\n");
    format!(
        "{{\n\t\"$schema\": \"../core/modules/lang.schema.json\",\n\t\"name\": \"{name}\",\n\t\"title\": \"{title}\",\n\t\"family\": \"core\",\n\t\"ecosystems\": [],\n\t\"manifests\": [],\n\t\"lockfiles\": [],\n\t\"tools\": [],\n\t\"platforms\": [\n{platforms}\n\t],\n\t\"pins\": [\"pins.json\"]\n}}\n"
    )
}

fn files(name: &str, title: &str) -> Vec<(String, String)> {
    let public = "package(default_visibility = [\"//visibility:public\"])\n";
    vec![
        (
            "defs.bzl".to_owned(),
            format!("\"\"\"Public {title} rules and macros.\"\"\"\n"),
        ),
        (
            "extensions.bzl".to_owned(),
            format!("\"\"\"Public {title} module extensions.\"\"\"\n"),
        ),
        (
            "BUILD.bazel".to_owned(),
            format!(
                "{public}\ntoolchain_type(name = \"toolchain_type\")\n\nexports_files([\n    \"defs.bzl\",\n    \"extensions.bzl\",\n    \"lang.json\",\n    \"pins.json\",\n])\n"
            ),
        ),
        ("lang.json".to_owned(), manifest(name, title)),
        ("pins.json".to_owned(), "{\n  \"tools\": {}\n}\n".to_owned()),
        (
            "private/BUILD.bazel".to_owned(),
            format!("package(default_visibility = [\"//{name}:__subpackages__\"])\n"),
        ),
        (
            "private/defs.bzl".to_owned(),
            format!(
                "\"\"\"{title} rule internals.\"\"\"\n\nvisibility([\"//{name}\"])\n"
            ),
        ),
        (
            "tests/BUILD.bazel".to_owned(),
            format!(
                "{public}\nfilegroup(\n    name = \"fixtures\",\n    srcs = glob([\"fixtures/**\"], allow_empty = True),\n)\n"
            ),
        ),
    ]
}

fn scaffold(root: &Path, name: &str, title: &str) -> Result<Vec<String>, String> {
    if !valid_name(name) {
        return Err(format!("{name}: use lowercase letters, digits and _"));
    }
    if title.is_empty()
        || title
            .chars()
            .any(|ch| ch == '"' || ch == '\\' || ch.is_control())
    {
        return Err(format!(
            "{title:?}: the title must be non-empty, without quotes, backslashes or control characters"
        ));
    }
    let dir = root.join(name);
    if dir.exists() {
        return Err(format!("{name}: already exists"));
    }
    publish(root, name, &files(name, title))
}

fn publish(root: &Path, name: &str, files: &[(String, String)]) -> Result<Vec<String>, String> {
    let staging = root.join(format!(".new_language-{name}"));
    match fs::remove_dir_all(&staging) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(format!("{}: {error}", staging.display()));
        }
        _ => {}
    }
    let dir = root.join(name);
    let staged = write_tree(&staging, files).and_then(|()| {
        fs::rename(&staging, &dir).map_err(|error| format!("{}: {error}", dir.display()))
    });
    if let Err(error) = staged {
        return Err(match fs::remove_dir_all(&staging) {
            Err(left) if left.kind() != io::ErrorKind::NotFound => {
                format!("{error}; delete {}: {left}", staging.display())
            }
            _ => error,
        });
    }
    Ok(files
        .iter()
        .map(|(relative, _)| format!("{name}/{relative}"))
        .collect())
}

fn write_tree(dir: &Path, files: &[(String, String)]) -> Result<(), String> {
    for (relative, content) in files {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        fs::write(&path, content).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

fn say(line: &str) {
    drop(writeln!(io::stdout(), "{line}"));
}

fn complain(line: &str) {
    drop(writeln!(io::stderr(), "{line}"));
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let Some(name) = args.next() else {
        complain("usage: bazel run //tools/new_language -- <lang> [title]");
        return ExitCode::from(2);
    };
    let Some(root) = env::var_os("BUILD_WORKSPACE_DIRECTORY").filter(|dir| !dir.is_empty()) else {
        complain(
            "new_language: BUILD_WORKSPACE_DIRECTORY is unset; run it with `bazel run //tools/new_language`",
        );
        return ExitCode::from(2);
    };
    let title = args.next().unwrap_or_else(|| title_of(&name));
    match scaffold(Path::new(&root), &name, &title) {
        Ok(written) => {
            for path in written {
                say(&path);
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            complain(&format!("new_language: {error}"));
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn creates_the_layout() {
        let scratch = dx_test_scratch::tempdir("new_language_ok");
        let root = scratch.path();
        let written = scaffold(root, "mylang", "MyLang").expect("scaffold");
        for path in [
            "defs.bzl",
            "extensions.bzl",
            "BUILD.bazel",
            "lang.json",
            "pins.json",
            "private/BUILD.bazel",
            "private/defs.bzl",
            "tests/BUILD.bazel",
        ] {
            assert!(root.join("mylang").join(path).is_file(), "{path}");
        }
        assert!(written.contains(&"mylang/lang.json".to_owned()));
        let lang = fs::read_to_string(root.join("mylang/lang.json")).expect("lang");
        assert!(lang.contains("\"name\": \"mylang\""));
        assert!(lang.contains("\"title\": \"MyLang\""));
    }

    #[test]
    fn writes_the_manifest_as_dx_formats_it() {
        let scratch = dx_test_scratch::tempdir("new_language_format");
        let root = scratch.path();
        drop(scaffold(root, "mylang", "MyLang").expect("scaffold"));
        fs::write(root.join("biome.json"), "{}").expect("biome.json");
        let dir = root.join("mylang");
        let written = fs::read_to_string(dir.join("lang.json")).expect("written");
        let biome = env::current_dir()
            .expect("runfiles")
            .join(env::var_os("DX_TEST_BIOME").expect("biome"));
        let output = Command::new(biome)
            .args(["format", "--write", "lang.json"])
            .current_dir(&dir)
            .output()
            .expect("biome runs");
        assert!(output.status.success(), "{output:?}");
        let formatted = fs::read_to_string(dir.join("lang.json")).expect("formatted");
        assert_eq!(written, formatted);
    }

    #[test]
    fn a_failed_write_leaves_nothing_behind() {
        let scratch = dx_test_scratch::tempdir("new_language_partial");
        let root = scratch.path();
        let clashing = ["a", "a/b"].map(|path| (path.to_owned(), String::new()));
        let _refusal = publish(root, "mylang", &clashing).unwrap_err();
        assert_eq!(fs::read_dir(root).expect("root").count(), 0);
        let _next_run = scaffold(root, "mylang", "MyLang").expect("the next run is not blocked");
    }

    #[test]
    fn rejects_bad_and_existing_names() {
        let scratch = dx_test_scratch::tempdir("new_language_bad");
        let root = scratch.path();
        assert_eq!(
            scaffold(root, "Bad-Name", "x"),
            Err("Bad-Name: use lowercase letters, digits and _".to_owned())
        );
        fs::create_dir_all(root.join("taken")).expect("taken");
        assert_eq!(
            scaffold(root, "taken", "x"),
            Err("taken: already exists".to_owned())
        );
        for title in ["", "My \"Lang\"", "C:\\Lang", "Two\nLines"] {
            let err = scaffold(root, "titled", title).expect_err("bad title");
            assert!(err.contains("without quotes, backslashes"), "{err}");
        }
        assert!(!root.join("titled").exists());
        drop(scaffold(root, "fresh", "Fresh").expect("first"));
        assert_eq!(
            scaffold(root, "fresh", "Fresh"),
            Err("fresh: already exists".to_owned())
        );
    }
}
