use dx_atomic_fs::path_io::{PathIoError, read_if_exists};
use serde_json::Value;

use crate::{SourceTree, old_formats};

const NPM_MANIFEST: &str = "package.json";

const SCRIPT_NAMES: [&str; 16] = [
    ".justfile",
    "CMakeLists.txt",
    "GNUmakefile",
    "Justfile",
    "Makefile",
    "Taskfile.yaml",
    "Taskfile.yml",
    "build.gradle",
    "build.gradle.kts",
    "build.sbt",
    "justfile",
    "makefile",
    NPM_MANIFEST,
    "pom.xml",
    "taskfile.yaml",
    "taskfile.yml",
];

fn lacks_scripts(text: &str) -> bool {
    serde_json::from_str::<Value>(text).is_ok_and(|json| {
        json.get("scripts")
            .and_then(Value::as_object)
            .is_none_or(serde_json::Map::is_empty)
    })
}

fn is_build_script(tree: &SourceTree, path: &str) -> Result<bool, PathIoError> {
    if !path.ends_with(NPM_MANIFEST) {
        return Ok(true);
    }
    Ok(read_if_exists(&tree.root().join(path))?
        .is_some_and(|bytes| !lacks_scripts(&String::from_utf8_lossy(&bytes))))
}

#[inline]
pub fn build_scripts(tree: &SourceTree) -> Result<Vec<String>, PathIoError> {
    let mut nearest = Vec::new();
    for name in SCRIPT_NAMES {
        let mut found = old_formats(tree, &[name.to_owned()], false)?;
        found.sort_by_key(|path| path.matches('/').count());
        for path in found {
            if is_build_script(tree, &path)? {
                nearest.push(path);
                break;
            }
        }
    }
    nearest.sort();
    Ok(nearest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::{tempdir, write};

    #[test]
    fn names_the_nearest_build_script_of_each_kind() {
        let root = tempdir("dx-build-scripts-");
        for (path, text) in [
            ("CMakeLists.txt", ""),
            ("a/Makefile", ""),
            ("a/b/Makefile", ""),
            ("a/b/CMakeLists.txt", ""),
            ("java/build.gradle.kts", ""),
            ("main.c", ""),
            ("package.json", r#"{"scripts": {}}"#),
            ("testdata/pom.xml", ""),
            (
                "web/package.json",
                r#"{"scripts": {"build": "vite build"}}"#,
            ),
        ] {
            write(root.path(), path, text).unwrap();
        }
        assert_eq!(
            build_scripts(&SourceTree::settled(root.path())).unwrap(),
            [
                "CMakeLists.txt",
                "a/Makefile",
                "java/build.gradle.kts",
                "web/package.json"
            ]
        );
    }

    #[test]
    fn a_package_json_counts_unless_it_is_known_to_have_no_scripts() {
        for (text, expected) in [
            (r#"{"name": "app"}"#, false),
            (r#"{"scripts": {}}"#, false),
            (r#"{"scripts": {"test": "vitest"}}"#, true),
            ("{", true),
        ] {
            let root = tempdir("dx-build-scripts-npm-");
            write(root.path(), "package.json", text).unwrap();
            let found = build_scripts(&SourceTree::settled(root.path())).unwrap();
            assert_eq!(!found.is_empty(), expected, "{text}");
        }
    }
}
