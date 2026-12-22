#[cfg(test)]
mod tests {
    use super::find_unowned;
    use dx_adopt::dependency_sets;
    use std::fs;

    #[test]
    fn reports_unowned_locks_and_skips_owned_and_vendored_dirs() {
        let dir = dx_test_scratch::tempdir("dx-audit-uncovered-");
        let dub = dependency_sets::dub_selections().expect("hub");
        let composer = dependency_sets::composer_lock().expect("hub");
        let mix = &dx_ecosystems::Ecosystem::Hex.lockfiles()[0];
        let pub_lock = &dx_ecosystems::Ecosystem::Pub.lockfiles()[0];
        let (pypi_lock, _) = dx_ecosystems::unmanaged_lockfiles()
            .find(|&(_, registry)| registry == "pypi")
            .expect("a pypi lock without a set");
        for rel in [
            format!("pkg/{mix}"),
            format!("py/{pypi_lock}"),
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
                format!(
                    "dx: no dependency set for d/{dub} (dub); advisories not checked, see https://devhusdk.github.io/rules_dx/docs/support-matrix.html"
                ),
                format!(
                    "dx: no dependency set for pkg/{mix} (hex); advisories not checked, see https://devhusdk.github.io/rules_dx/docs/support-matrix.html"
                ),
                format!(
                    "dx: no dependency set for py/{pypi_lock} (pypi); advisories not checked, use a uv set"
                ),
            ]
        );
    }
}
use dx_adopt::dependency_sets;
use dx_error::docs_url;
use dx_path::state::is_dx_dir;
use std::fs;
use std::path::Path;

const SKIPPED_DIRS: &[&str] = &["node_modules", ".git"];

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
            concat!("see ", docs_url!("support-matrix"))
        };
        format!(
            "dx: no dependency set for {} ({}); advisories not checked, {advice}",
            self.path, self.ecosystem
        )
    }
}

fn unowned_names() -> Result<Vec<(&'static str, &'static str)>, dx_adopt::AdoptError> {
    let mut names: Vec<_> = dx_ecosystems::unmanaged_lockfiles().collect();
    names.push(("opam.locked", "opam"));
    names.push((dependency_sets::composer_lock()?, "composer"));
    for (ecosystem, label) in [
        (dx_ecosystems::Ecosystem::Hex, "hex"),
        (dx_ecosystems::Ecosystem::Pub, "pub"),
        (dx_ecosystems::Ecosystem::Cpan, "cpan"),
    ] {
        for lock in ecosystem.lockfiles() {
            names.push((lock.as_str(), label));
        }
    }
    names.push((dx_ecosystems::Ecosystem::Zig.manifest_name(), "zig"));
    names.push((dependency_sets::dub_selections()?, "dub"));
    Ok(names)
}

pub(super) fn has_lock(workspace: &Path) -> Result<bool, dx_adopt::AdoptError> {
    let mut names = unowned_names()?;
    names.extend(
        dx_ecosystems::Ecosystem::ALL
            .into_iter()
            .flat_map(dx_ecosystems::Ecosystem::lockfiles)
            .map(|lock| (lock.as_str(), "")),
    );
    let mut found = Vec::new();
    walk(workspace, "", &[], &names, &mut found);
    Ok(!found.is_empty())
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
    names: &[(&'static str, &'static str)],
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
            if !name.starts_with("bazel-")
                && !SKIPPED_DIRS.contains(&name.as_str())
                && !is_dx_dir(&entry.path())
            {
                walk(&entry.path(), &path, owned, names, found);
            }
            continue;
        }
        if !kind.is_symlink()
            && entry.metadata().is_ok_and(|meta| meta.is_file())
            && !owned.contains(&path.as_str())
            && let Some(&(_, ecosystem)) = names.iter().find(|known| known.0 == name)
        {
            found.push(UnownedLock {
                ecosystem,
                path,
                uv_hint: ecosystem == "pypi",
            });
        }
    }
}
