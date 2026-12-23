#[cfg(test)]
mod tests {
    use super::{AuditTree, find_unowned};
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
        let cargo = dx_ecosystems::Ecosystem::Cargo.lockfile();
        let zig = dx_ecosystems::Ecosystem::Zig.manifest_name();
        let (pypi_lock, _) = dx_ecosystems::unmanaged_lockfiles()
            .find(|&(_, registry)| registry == "pypi")
            .expect("a pypi lock without a set");
        for rel in [
            format!("pkg/{mix}"),
            format!("py/{pypi_lock}"),
            format!("d/{dub}"),
            format!("app/{pub_lock}"),
            format!("rs/{cargo}"),
            format!("zig/{zig}"),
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
                format!(
                    "dx: no dependency set for rs/{cargo} (cargo); advisories not checked, see https://devhusdk.github.io/rules_dx/docs/support-matrix.html"
                ),
                format!(
                    "dx: no dependency set for zig/{zig} (zig); advisories not checked, see https://devhusdk.github.io/rules_dx/docs/support-matrix.html"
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
        use super::find_unaudited;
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
                find_unaudited(&tree).map(|found| found.len()),
            )
        };
        let (unowned, unaudited) = read(&[]);
        let excluded = read(&["//app/denied/...".to_owned()]);
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o755)).expect("allow");
        for error in [unowned.expect_err("denied"), unaudited.expect_err("denied")] {
            assert!(error.is_read(), "{error}");
            assert!(error.to_string().contains("app/denied"), "{error}");
        }
        assert_eq!(excluded, (Ok(0), Ok(0)));
    }
}
use crate::audit_locks::no_dependency_sets;
use crate::audit_secrets::ignored_paths;
use dx_adopt::dependency_sets::{self, DependencySetsError};
use dx_atomic_fs::path_io::if_exists;
use dx_audit::exception::UncoveredAcceptance;
use dx_depcheck::DepcheckError;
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

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_dependency_file(name: &str) -> bool {
    dx_ecosystems::lock_owner(name).is_some()
        || dx_ecosystems::unmanaged_manifest(name).is_some()
        || dx_ecosystems::manifest_ecosystems(name).next().is_some()
}

fn file_problem(workspace: &Path, path: &str) -> Option<DxError> {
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
    let declares = |owner: &str, answer: Result<bool, DepcheckError>| match answer {
        Ok(false) => None,
        Ok(true) => Some(at(
            format!("no dependency set covers the dependencies that {path} ({owner}) declares"),
            None,
        )),
        Err(error) => Some(at(
            format!("could not read the dependencies of {path} ({owner}): {error}"),
            error.line(),
        )),
    };
    if let Some(owner) = dx_ecosystems::unmanaged_manifest(name) {
        let answer = dx_depcheck::declares_unmanaged(owner, &file);
        return declares(owner, answer);
    }
    dx_ecosystems::manifest_ecosystems(name).find_map(|ecosystem| {
        declares(
            ecosystem.name(),
            dx_depcheck::declares_any(ecosystem, &file),
        )
    })
}

fn advice(name: &str) -> String {
    let can_audit = dx_ecosystems::lock_owner(name)
        .and_then(Ecosystem::parse)
        .into_iter()
        .chain(dx_ecosystems::manifest_ecosystems(name))
        .all(Ecosystem::is_audited);
    if can_audit {
        no_dependency_sets()
    } else {
        "dx has no advisories for it; accept it with an [[uncovered]] entry in security.toml"
            .to_owned()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Uncovered {
    File(String),
    Hub(String),
}

impl Uncovered {
    pub(super) fn is_accepted(&self, acceptance: &UncoveredAcceptance) -> bool {
        match self {
            Self::File(path) => acceptance.covers_file(path),
            Self::Hub(name) => acceptance.set == *name,
        }
    }

    pub(super) const fn name(&self) -> &str {
        match self {
            Self::File(name) | Self::Hub(name) => name.as_str(),
        }
    }
}

pub(super) struct Unaudited {
    pub error: DxError,
    pub item: Uncovered,
}

pub(super) fn find_unaudited(tree: &AuditTree<'_>) -> Result<Vec<Unaudited>, DependencySetsError> {
    let hubs = dependency_sets::unlocked_hubs(tree.workspace)?
        .into_iter()
        .map(|hub| {
            let message = format!(
                "the {} hub {} in {} does not set {}, so dx cannot audit it",
                hub.ecosystem.name(),
                hub.name,
                hub.location.file(),
                hub.missing
            );
            Unaudited {
                error: DxError::failure(message).with_location(Some(hub.location)),
                item: Uncovered::Hub(hub.name),
            }
        });
    let paths = tree.files(&is_dependency_file)?;
    let files = paths.into_iter().filter_map(|path| {
        let problem = file_problem(tree.workspace, &path)?;
        let location = problem.location().cloned();
        let message = format!("{problem}\n\n{}", advice(file_name(&path)));
        Some(Unaudited {
            error: DxError::failure(message).with_location(location),
            item: Uncovered::File(path),
        })
    });
    Ok(hubs.chain(files).collect())
}

pub(super) fn find_unowned(
    tree: &AuditTree<'_>,
    owned: &[&str],
) -> Result<Vec<UnownedLock>, DependencySetsError> {
    Ok(tree
        .files(&|name| dx_ecosystems::pin_owner(name).is_some())?
        .into_iter()
        .filter(|path| !owned.contains(&path.as_str()) && !tree.links_inside(path))
        .filter_map(|path| {
            let ecosystem = dx_ecosystems::pin_owner(file_name(&path))?;
            Some(UnownedLock {
                ecosystem,
                path,
                uv_hint: ecosystem == "pypi",
            })
        })
        .collect())
}
