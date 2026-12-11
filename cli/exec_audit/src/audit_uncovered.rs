#[cfg(test)]
mod tests {
    use super::{find_unowned, unowned_names};
    use dx_adopt::dependency_sets;
    use std::fs;

    #[test]
    fn locks_without_a_set_have_a_none_reason_in_the_matrix() {
        let matrix = fs::read_to_string(dx_testing::resolve_runfiles("docs/support-matrix.md"))
            .expect("support-matrix.md");
        for (name, _, _) in unowned_names()
            .expect("hub")
            .into_iter()
            .filter(|&(_, _, has_set)| !has_set)
        {
            let shown = matrix.lines().any(|line| {
                line.contains(&format!("`{name}`"))
                    && (line.contains("none for ") || line.contains("| none:"))
            });
            assert!(
                shown,
                "docs/support-matrix.md has no none reason for {name}"
            );
        }
    }

    #[test]
    fn reports_unowned_locks_and_skips_owned_and_vendored_dirs() {
        let dir = dx_test_scratch::scratch("dx-audit-uncovered-").expect("tempdir");
        let dub = dependency_sets::dub_selections().expect("hub");
        let composer = dependency_sets::composer_lock().expect("hub");
        let mix = &dx_ecosystems::Ecosystem::Hex.lockfiles()[0];
        let pub_lock = &dx_ecosystems::Ecosystem::Pub.lockfiles()[0];
        for rel in [
            format!("pkg/{mix}"),
            "poetry.lock".to_owned(),
            format!("d/{dub}"),
            format!("app/{pub_lock}"),
            format!("node_modules/x/{composer}"),
            format!("bazel-out/{mix}"),
            "README.md".to_owned(),
        ] {
            let path = dir.path().join(rel);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(path, "").expect("write");
        }
        let found = find_unowned(dir.path(), &[format!("app/{pub_lock}").as_str()]).expect("hub");
        let messages: Vec<String> = found.iter().map(super::UnownedLock::message).collect();
        assert_eq!(
            messages,
            [
                format!("dx: no dependency set for d/{dub} (dub); advisories not checked, see docs/support-matrix.md"),
                format!("dx: no dependency set for pkg/{mix} (hex); advisories not checked, see docs/support-matrix.md"),
                "dx: no dependency set for poetry.lock (pypi); advisories not checked, use a uv set".to_owned(),
            ]
        );
    }
}
use dx_adopt::dependency_sets;
use dx_path::state::DX_DIR;
use std::fs;
use std::path::Path;

const FIXED_NAMES: &[(&str, &str, bool)] = &[
    ("stack.yaml.lock", "hackage", false),
    ("opam.locked", "opam", true),
    ("vcpkg.json", "vcpkg", false),
    ("poetry.lock", "pypi", false),
    ("Pipfile.lock", "pypi", false),
];

const SKIPPED_DIRS: &[&str] = &["node_modules", DX_DIR, ".git"];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct UnownedLock {
    pub ecosystem: &'static str,
    pub path: String,
    pub uv_hint: bool,
}

impl UnownedLock {
    pub(super) fn message(&self) -> String {
        let advice = if self.uv_hint {
            "use a uv set"
        } else {
            "see docs/support-matrix.md"
        };
        format!(
            "dx: no dependency set for {} ({}); advisories not checked, {advice}",
            self.path, self.ecosystem
        )
    }
}

fn unowned_names() -> Result<Vec<(&'static str, &'static str, bool)>, dx_adopt::AdoptError> {
    let mut names = FIXED_NAMES.to_vec();
    names.push((dependency_sets::composer_lock()?, "composer", true));
    for (ecosystem, label) in [
        (dx_ecosystems::Ecosystem::Hex, "hex"),
        (dx_ecosystems::Ecosystem::Pub, "pub"),
        (dx_ecosystems::Ecosystem::Cpan, "cpan"),
    ] {
        for lock in ecosystem.lockfiles() {
            names.push((lock.as_str(), label, true));
        }
    }
    names.push((dx_ecosystems::Ecosystem::Zig.manifest_name(), "zig", true));
    names.push((dependency_sets::dub_selections()?, "dub", true));
    Ok(names)
}

pub(super) fn find_unowned(
    workspace: &Path,
    owned: &[&str],
) -> Result<Vec<UnownedLock>, dx_adopt::AdoptError> {
    let names = unowned_names()?;
    let mut found = Vec::new();
    walk(workspace, "", owned, &names, &mut found);
    found.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(found)
}

fn walk(
    dir: &Path,
    rel: &str,
    owned: &[&str],
    names: &[(&'static str, &'static str, bool)],
    found: &mut Vec<UnownedLock>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        if kind.is_dir() {
            if !name.starts_with("bazel-") && !SKIPPED_DIRS.contains(&name.as_str()) {
                walk(&entry.path(), &path, owned, names, found);
            }
            continue;
        }
        if !kind.is_symlink()
            && entry.metadata().is_ok_and(|meta| meta.is_file())
            && !owned.contains(&path.as_str())
            && let Some(&(_, ecosystem, _)) = names.iter().find(|known| known.0 == name)
        {
            found.push(UnownedLock {
                ecosystem,
                path,
                uv_hint: ecosystem == "pypi",
            });
        }
    }
}
