use dx_error::{DxError, Location};
use dx_path::pattern::pattern_covers;

use crate::error::path_problem;
use crate::source_tree::SourceTree;

const EXCLUDE: &str = "# dx:exclude";

fn exclude_line(text: &str) -> Result<Option<usize>, (usize, String)> {
    let mut found = None;
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        let Some(word) = line.strip_prefix("# dx:") else {
            continue;
        };
        if line == EXCLUDE {
            found = found.or(Some(index + 1));
        } else if word.starts_with(|first: char| !first.is_whitespace()) {
            return Err((
                index + 1,
                format!("dx does not know `{line}`; write `{EXCLUDE}` to exclude the folder"),
            ));
        }
    }
    Ok(found)
}

pub(crate) fn is_excluded(text: &str) -> bool {
    matches!(exclude_line(text), Ok(Some(_)))
}

#[inline]
pub fn excluded_scopes(tree: &SourceTree) -> Result<Vec<String>, DxError> {
    let mut scopes = Vec::new();
    let builds = tree
        .build_files()
        .map_err(|error| path_problem(tree.root(), &error))?;
    for build in builds.iter() {
        let rel = build.rel.as_str();
        let place = Location::new(rel);
        let text = build.text.as_deref().map_err(|error| {
            DxError::infra(format!("cannot read {rel}: {error}")).with_location(Some(place.clone()))
        })?;
        let refuse = |line: usize, message: &str| {
            DxError::failure(format!("{rel}:{line}: {message}"))
                .with_location(Some(place.clone().with_line(Some(line))))
        };
        let Some(line) = exclude_line(text).map_err(|(line, message)| refuse(line, &message))?
        else {
            continue;
        };
        let Some((folder, _)) = rel.rsplit_once('/') else {
            return Err(refuse(
                line,
                &format!(
                    "`{EXCLUDE}` here excludes the whole workspace; write it in the BUILD.bazel of a folder"
                ),
            ));
        };
        let scope = format!("//{folder}/...");
        if !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }
    Ok(scopes)
}

#[inline]
pub fn packages_in(tree: &SourceTree, scopes: &[String]) -> Result<Vec<String>, DxError> {
    let builds = tree
        .build_files()
        .map_err(|error| path_problem(tree.root(), &error))?;
    let mut packages: Vec<String> = builds
        .iter()
        .map(|build| build.rel.rsplit_once('/').map_or("", |(folder, _)| folder))
        .filter(|package| {
            let label = format!("//{package}:BUILD");
            scopes.iter().any(|scope| pattern_covers(scope, &label))
        })
        .map(str::to_owned)
        .collect();
    packages.sort();
    packages.dedup();
    Ok(packages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::{tempdir, write};

    fn scopes(files: &[(&str, &str)]) -> Result<Vec<String>, DxError> {
        let root = tempdir("dx-exclude-");
        for &(rel, text) in files {
            write(root.path(), rel, text).unwrap();
        }
        excluded_scopes(&SourceTree::settled(root.path()))
    }

    #[test]
    fn a_marked_build_file_excludes_its_folder() {
        for (files, want) in [
            (&[("BUILD.bazel", "# dx: written once\n")][..], &[][..]),
            (
                &[
                    ("app/BUILD.bazel", "\"# dx:exclude\"\n"),
                    ("third_party/BUILD.bazel", "\n  # dx:exclude\r\nx()\n"),
                    ("vendor/a/BUILD", "# dx:exclude\n# dx:exclude\n"),
                    ("vendor/a/BUILD.bazel", "# dx:exclude\n"),
                    ("vendor/note.txt", "# dx:exclude\n"),
                ],
                &["//third_party/...", "//vendor/a/..."],
            ),
            (
                &[(".bazelignore", "out\n"), ("out/BUILD", "# dx:exclude\n")],
                &[],
            ),
        ] {
            assert_eq!(scopes(files).unwrap(), want, "{files:?}");
        }
    }

    #[test]
    fn the_packages_in_a_scope_include_its_subfolders() {
        let root = tempdir("dx-exclude-packages-");
        for rel in [
            "BUILD.bazel",
            "old/BUILD",
            "old/BUILD.bazel",
            "old/sub/BUILD.bazel",
            "old/src/a.py",
            "older/BUILD.bazel",
        ] {
            write(root.path(), rel, "").unwrap();
        }
        let packages = |scope: &str| {
            packages_in(&SourceTree::settled(root.path()), &[scope.to_owned()]).unwrap()
        };
        assert_eq!(packages("//old/..."), ["old", "old/sub"]);
        assert_eq!(packages("//gone/..."), [""; 0]);
    }

    #[test]
    fn a_line_dx_cannot_use_is_an_error_with_its_place() {
        for (rel, line, message) in [
            (
                "BUILD.bazel",
                "# dx:exclude",
                "`# dx:exclude` here excludes the whole workspace; write it in the BUILD.bazel of a folder",
            ),
            (
                "app/BUILD.bazel",
                "# dx:excludes",
                "dx does not know `# dx:excludes`; write `# dx:exclude` to exclude the folder",
            ),
            (
                "app/BUILD.bazel",
                "# dx:exclude sub",
                "dx does not know `# dx:exclude sub`; write `# dx:exclude` to exclude the folder",
            ),
        ] {
            let error = scopes(&[(rel, &format!("\n{line}\n"))]).expect_err(line);
            assert_eq!(error.message(), format!("{rel}:2: {message}"));
            assert_eq!(
                error.location(),
                Some(&Location::new(rel).with_line(Some(2)))
            );
        }
    }

    #[test]
    fn a_build_file_in_latin_1_is_read_as_bazel_reads_it() {
        let root = tempdir("dx-exclude-latin1-");
        write(root.path(), "app/BUILD.bazel", "").unwrap();
        std::fs::write(
            root.path().join("app/BUILD.bazel"),
            b"# caf\xe9\n# dx:exclude\n",
        )
        .unwrap();
        assert_eq!(
            excluded_scopes(&SourceTree::settled(root.path())).unwrap(),
            ["//app/..."]
        );
    }
}
