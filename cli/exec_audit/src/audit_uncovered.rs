#[cfg(test)]
mod tests {
    use super::{AuditTree, find_unowned, first_unaudited};
    use dx_adopt::dependency_sets;
    use std::collections::BTreeSet;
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
            format!("ignored/{mix}"),
            format!("excluded/app/{mix}"),
            "README.md".to_owned(),
        ] {
            let path = dir.path().join(rel);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(path, "").expect("write");
        }
        let excludes = ["//excluded/...".to_owned()];
        let tree = AuditTree {
            excludes: &excludes,
            ignored: BTreeSet::from(["ignored".to_owned()]),
            workspace: dir.path(),
        };
        let found = find_unowned(&tree, &[format!("app/{pub_lock}").as_str()]).expect("hub");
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

    #[cfg(unix)]
    #[test]
    fn links_to_files_count_and_links_to_directories_are_not_followed() {
        use std::os::unix::fs::symlink;
        let outside = dx_test_scratch::tempdir("dx-audit-output-");
        let dir = dx_test_scratch::tempdir("dx-audit-links-");
        let root = dir.path();
        let mix = dx_ecosystems::Ecosystem::Hex.lockfile();
        fs::write(outside.path().join(mix), "").expect("write");
        symlink(outside.path(), root.join("bazel-out")).expect("link");
        fs::create_dir_all(root.join("app")).expect("mkdir");
        fs::create_dir_all(root.join("copy")).expect("mkdir");
        fs::write(root.join("app").join(mix), "").expect("write");
        symlink(root.join("app").join(mix), root.join("copy").join(mix)).expect("link");
        symlink(outside.path().join(mix), root.join(mix)).expect("link");
        let tree = AuditTree {
            excludes: &[],
            ignored: BTreeSet::new(),
            workspace: root,
        };
        let paths: Vec<String> = find_unowned(&tree, &[])
            .expect("walk")
            .into_iter()
            .map(|lock| lock.path)
            .collect();
        assert_eq!(paths, [format!("app/{mix}"), mix.to_owned()]);
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_directory_is_an_error_that_names_it() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = dx_test_scratch::tempdir("dx-audit-denied-");
        let denied = dir.path().join("app/denied");
        fs::create_dir_all(&denied).expect("mkdir");
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o000)).expect("deny");
        let read = |excludes: &[String]| {
            let tree = AuditTree {
                excludes,
                ignored: BTreeSet::new(),
                workspace: dir.path(),
            };
            (
                find_unowned(&tree, &[]).map(|found| found.len()),
                first_unaudited(&tree),
            )
        };
        let (unowned, unaudited) = read(&[]);
        let excluded = read(&["//app/denied/...".to_owned()]);
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o755)).expect("allow");
        for error in [unowned.expect_err("denied"), unaudited.expect_err("denied")] {
            assert!(error.is_read(), "{error}");
            assert!(error.to_string().contains("app/denied"), "{error}");
        }
        assert_eq!(excluded, (Ok(0), Ok(None)));
    }
}
use crate::audit_secrets::ignored_paths;
use dx_adopt::dependency_sets::{self, DependencySetsError};
use dx_atomic_fs::path_io::if_exists;
use dx_ecosystems::Ecosystem;
use dx_error::{DxError, Location, docs_url};
use dx_path::state::is_dx_dir;
use dx_plan::resolve::{QueryRunner, exclude};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

const SKIPPED_DIRS: &[&str] = &["node_modules", ".git"];

pub(super) struct AuditTree<'input> {
    excludes: &'input [String],
    ignored: BTreeSet<String>,
    workspace: &'input Path,
}

impl<'input> AuditTree<'input> {
    pub(super) fn new(
        workspace: &'input Path,
        excludes: &'input [String],
        query_runner: &dyn QueryRunner,
    ) -> Self {
        Self {
            excludes,
            ignored: ignored_paths(query_runner, workspace)
                .iter()
                .map(|path| path.trim_end_matches('/').to_owned())
                .collect(),
            workspace,
        }
    }

    fn collect(
        &self,
        rel: &str,
        wanted: &dyn Fn(&str) -> bool,
        found: &mut Vec<String>,
    ) -> Result<(), DependencySetsError> {
        let failed = |error: io::Error| DependencySetsError::Read {
            detail: error.to_string(),
            rel: if rel.is_empty() { "." } else { rel }.to_owned(),
        };
        let Some(entries) = if_exists(fs::read_dir(self.workspace.join(rel))).map_err(failed)?
        else {
            return Ok(());
        };
        for listed in entries {
            let entry = listed.map_err(failed)?;
            let kind = entry.file_type().map_err(failed)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if self.ignored.contains(&path) {
                continue;
            }
            if kind.is_dir() {
                if !SKIPPED_DIRS.contains(&name.as_str())
                    && !is_dx_dir(&entry.path())
                    && !exclude::covered(self.excludes, &format!("//{path}/..."))
                {
                    self.collect(&path, wanted, found)?;
                }
            } else if wanted(&name)
                && !entry.path().is_dir()
                && !exclude::covered(self.excludes, &format!("//{rel}:{name}"))
            {
                found.push(path);
            }
        }
        Ok(())
    }

    fn files(&self, wanted: &dyn Fn(&str) -> bool) -> Result<Vec<String>, DependencySetsError> {
        let mut found = Vec::new();
        self.collect("", wanted, &mut found)?;
        found.sort_unstable();
        Ok(found)
    }

    fn links_inside(&self, path: &str) -> bool {
        let file = self.workspace.join(path);
        file.is_symlink()
            && fs::canonicalize(file).is_ok_and(|target| {
                fs::canonicalize(self.workspace).is_ok_and(|root| target.starts_with(root))
            })
    }
}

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

fn unowned_names() -> Result<Vec<(&'static str, &'static str)>, DependencySetsError> {
    let mut names: Vec<_> = dx_ecosystems::unmanaged_lockfiles().collect();
    names.push((dependency_sets::composer_lock()?, "composer"));
    for ecosystem in [Ecosystem::Hex, Ecosystem::Pub, Ecosystem::Cpan] {
        for lock in ecosystem.lockfiles() {
            names.push((lock.as_str(), ecosystem.name()));
        }
    }
    let opam = Ecosystem::Opam.name();
    names.extend(
        dx_families::hub(opam)
            .and_then(|hub| hub.state.as_deref())
            .map(|state| (state, opam)),
    );
    names.push((Ecosystem::Zig.manifest_name(), "zig"));
    names.push((dependency_sets::dub_selections()?, "dub"));
    Ok(names)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_dependency_file(name: &str) -> bool {
    dx_ecosystems::lock_owner(name).is_some()
        || dx_ecosystems::unmanaged_manifest(name).is_some()
        || dx_ecosystems::manifest_ecosystems(name).next().is_some()
}

fn unaudited(workspace: &Path, path: &str) -> Option<DxError> {
    let name = file_name(path);
    let at = |message: String, line| {
        DxError::failure(message).with_location(Some(Location::new(path).with_line(line)))
    };
    if let Some(owner) = dx_ecosystems::lock_owner(name) {
        return Some(at(
            format!("no dependency set covers the lock file {path} ({owner})"),
            None,
        ));
    }
    let file = workspace.join(path);
    let declares = |owner: &str, answer: Result<bool, (String, Option<usize>)>| match answer {
        Ok(false) => None,
        Ok(true) => Some(at(
            format!("no dependency set covers the dependencies that {path} ({owner}) declares"),
            None,
        )),
        Err((detail, line)) => Some(at(
            format!("could not read the dependencies of {path} ({owner}): {detail}"),
            line,
        )),
    };
    if let Some(owner) = dx_ecosystems::unmanaged_manifest(name) {
        let answer = fs::read_to_string(&file)
            .map(|text| {
                text.lines()
                    .map(str::trim)
                    .any(|line| !line.is_empty() && !line.starts_with('#'))
            })
            .map_err(|error| (error.to_string(), None));
        return declares(owner, answer);
    }
    dx_ecosystems::manifest_ecosystems(name).find_map(|ecosystem| {
        let answer = dx_depcheck::declares_any(ecosystem, &file)
            .map_err(|error| (error.to_string(), error.line()));
        declares(ecosystem.name(), answer)
    })
}

pub(super) fn first_unaudited(tree: &AuditTree<'_>) -> Result<Option<DxError>, DependencySetsError> {
    if let Some(hub) = dependency_sets::unlocked_hubs(tree.workspace)?
        .into_iter()
        .next()
    {
        let message = format!(
            "the {} hub {} in {} has no lock file",
            hub.ecosystem.name(),
            hub.name,
            hub.location.file()
        );
        return Ok(Some(
            DxError::failure(message).with_location(Some(hub.location)),
        ));
    }
    Ok(tree
        .files(&is_dependency_file)?
        .iter()
        .find_map(|path| unaudited(tree.workspace, path)))
}

pub(super) fn find_unowned(
    tree: &AuditTree<'_>,
    owned: &[&str],
) -> Result<Vec<UnownedLock>, DependencySetsError> {
    let names = unowned_names()?;
    let registry_of = |name: &str| {
        names
            .iter()
            .find(|known| dx_ecosystems::name_matches(known.0, name))
            .map(|known| known.1)
    };
    Ok(tree
        .files(&|name| registry_of(name).is_some())?
        .into_iter()
        .filter(|path| !owned.contains(&path.as_str()) && !tree.links_inside(path))
        .filter_map(|path| {
            let ecosystem = registry_of(file_name(&path))?;
            Some(UnownedLock {
                ecosystem,
                path,
                uv_hint: ecosystem == "pypi",
            })
        })
        .collect())
}
