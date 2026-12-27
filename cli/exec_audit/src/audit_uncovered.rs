#[cfg(test)]
mod tests {
    use super::{AuditTree, FoundFiles};
    use dx_adopt::SourceTree;
    use dx_adopt::dependency_sets;
    use dx_audit::AuditFamily;
    use std::collections::BTreeSet;
    use std::fs;

    fn note(found: &FoundFiles) -> String {
        found.unchecked.note().unwrap_or_default()
    }

    #[test]
    fn unowned_locks_fail_when_used_and_are_named_otherwise() {
        let dir = dx_test_scratch::tempdir("dx-audit-uncovered-");
        let dub = dependency_sets::dub_selections().expect("hub");
        let composer = dependency_sets::composer_lock().expect("hub");
        let mix = &dx_ecosystems::Ecosystem::Hex.lockfiles()[0];
        let pub_lock = &dx_ecosystems::Ecosystem::Pub.lockfiles()[0];
        let cargo = dx_ecosystems::Ecosystem::Cargo.lockfile();
        let (pypi_lock, _) = dx_ecosystems::unmanaged_lockfiles()
            .find(|&(_, registry)| registry == "pypi")
            .expect("a pypi lock without a set");
        for rel in [
            format!("pkg/{mix}"),
            format!("py/{pypi_lock}"),
            format!("d/{dub}"),
            format!("app/{pub_lock}"),
            format!("rs/{cargo}"),
            format!("node_modules/x/{composer}"),
            format!("ignored/{mix}"),
            format!("excluded/app/{mix}"),
            "README.md".to_owned(),
        ] {
            let path = dir.path().join(rel);
            fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            fs::write(path, "").expect("write");
        }
        fs::write(
            dir.path().join("MODULE.bazel"),
            format!(
                "tool.locks(files = [\"//d:{dub}\", \"//py:{pypi_lock}\", \"//rs:{cargo}\"])\n"
            ),
        )
        .expect("write");
        let excludes = ["//excluded/...".to_owned()];
        let tree = AuditTree {
            excludes: &excludes,
            ignored: BTreeSet::from(["ignored".to_owned()]),
            tree: &SourceTree::changing(dir.path()),
        };
        let found = tree
            .search(&BTreeSet::from([format!("app/{pub_lock}").as_str()]))
            .expect("hub");
        let messages = |family| -> Vec<String> {
            found
                .uncovered
                .iter()
                .map(|item| item.diagnostic(family).message)
                .collect()
        };
        assert_eq!(
            messages(AuditFamily::Security),
            [
                format!(
                    "no dependency set covers the lock file py/{pypi_lock} (pypi); advisories not checked, use a uv set"
                ),
                format!(
                    "no dependency set covers the lock file rs/{cargo} (cargo); advisories not checked, see https://devhusdk.github.io/rules_dx/docs/support-matrix.html"
                ),
            ]
        );
        assert_eq!(
            messages(AuditFamily::License)[0],
            format!(
                "no dependency set covers the lock file py/{pypi_lock} (pypi); licenses not checked, use a uv set"
            )
        );
        assert_eq!(
            note(&found),
            format!(
                "not checked: no dependency set: d/{dub} (dub); not used by MODULE.bazel: pkg/{mix} (hex)"
            )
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
            tree: &SourceTree::changing(root),
        };
        let search = || tree.search(&BTreeSet::new()).expect("walk");
        assert_eq!(
            note(&search()),
            format!("not checked: not used by MODULE.bazel: {mix} (hex), app/{mix} (hex)")
        );
        fs::write(
            root.join("MODULE.bazel"),
            format!("tool.lock(file = \"//copy:{mix}\")\n"),
        )
        .expect("write");
        let found = search();
        let paths: Vec<Option<String>> = found
            .uncovered
            .iter()
            .map(|item| item.diagnostic(AuditFamily::Security).path)
            .collect();
        assert_eq!(paths, [Some(format!("app/{mix}"))]);
        assert_eq!(
            note(&found),
            format!("not checked: not used by MODULE.bazel: {mix} (hex)")
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_directory_is_an_error_that_names_it() {
        use std::os::unix::fs::PermissionsExt as _;
        dx_test_scratch::obey_permissions();
        let dir = dx_test_scratch::tempdir("dx-audit-denied-");
        let denied = dir.path().join("app/denied");
        fs::create_dir_all(&denied).expect("mkdir");
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o000)).expect("deny");
        let read = |excludes: &[String]| {
            let tree = AuditTree {
                excludes,
                ignored: BTreeSet::new(),
                tree: &SourceTree::changing(dir.path()),
            };
            tree.search(&BTreeSet::new()).map(|found| note(&found))
        };
        let error = read(&[]);
        let excluded = read(&["//app/denied/...".to_owned()]);
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o755)).expect("allow");
        let denial = error.expect_err("denied");
        assert!(denial.is_read(), "{denial}");
        assert!(denial.to_string().contains("app/denied"), "{denial}");
        assert_eq!(excluded, Ok(String::new()));
    }
}
use crate::audit_error::AuditError;
use crate::audit_locks::{beside, count_hub_lock, lock_folder, no_dependency_sets};
use crate::audit_secrets::ignored_paths;
use crate::audit_unchecked::{FileKind, Unchecked};
use crate::npm_advice::{add_a_set, checked_lock};
use dx_adopt::SourceTree;
use dx_adopt::dependency_sets::{self, DependencySetsError, MODULE_BAZEL};
use dx_atomic_fs::path_io::if_exists;
use dx_audit::AuditFamily;
use dx_audit::vuln::VULN_RULE_PREFIX;
use dx_depcheck::DepcheckError;
use dx_ecosystems::Ecosystem;
use dx_error::{DxError, Location, docs_url};
use dx_families::Hub;
use dx_module_bazel::REPO_BAZEL;
use dx_output::{DiagnosticEvent, Severity};
use dx_path::state::is_dx_dir;
use dx_plan::plan::rules_dx_repo;
use dx_plan::resolve::{QueryRunner, exclude};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

const MODULE_MARKERS: [&str; 4] = [MODULE_BAZEL, REPO_BAZEL, "WORKSPACE", "WORKSPACE.bazel"];
const SKIPPED_DIRS: &[&str] = &["node_modules", ".git"];

#[derive(Default)]
pub(super) struct FoundFiles {
    pub(super) broken: Vec<DxError>,
    pub(super) unchecked: Unchecked,
    pub(super) uncovered: Vec<Uncovered>,
}

pub(super) struct AuditTree<'input> {
    excludes: &'input [String],
    ignored: BTreeSet<String>,
    tree: &'input SourceTree,
}

impl<'input> AuditTree<'input> {
    pub(super) fn new(
        tree: &'input SourceTree,
        excludes: &'input [String],
        query_runner: &dyn QueryRunner,
    ) -> Self {
        Self {
            excludes,
            ignored: ignored_paths(query_runner, tree.root())
                .iter()
                .map(|path| path.trim_end_matches('/').to_owned())
                .collect(),
            tree,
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
        let Some(entries) = if_exists(fs::read_dir(self.tree.root().join(rel))).map_err(failed)?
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

    fn files(
        &self,
        wanted: &dyn Fn(&str) -> bool,
    ) -> Result<BTreeSet<String>, DependencySetsError> {
        let mut found = Vec::new();
        self.collect("", wanted, &mut found)?;
        Ok(found.into_iter().collect())
    }

    fn judge_used(
        &self,
        path: &str,
        set_files: &BTreeSet<String>,
        found: &mut FoundFiles,
    ) -> Result<(), DependencySetsError> {
        if let Err(error) = fs::metadata(self.tree.root().join(path)) {
            let rel = path.to_owned();
            let problem = if error.kind() == io::ErrorKind::NotFound {
                AuditError::LockMissing { rel }
            } else {
                AuditError::Read { rel, error }
            };
            found.broken.push(DxError::from(&problem));
            return Ok(());
        }
        if let Some(hub) = hub_without_advisories(file_name(path)) {
            match count_hub_lock(self.tree.root(), hub, path) {
                Ok(count) => found.unchecked.add_packages(&hub.ecosystem, count),
                Err(error) => found.broken.push(DxError::from(&error)),
            }
            return Ok(());
        }
        let Some(mut item) = uncovered_file(self.tree.root(), path) else {
            return Ok(());
        };
        if has_advisories(item.owner) {
            if item.owner == Ecosystem::Npm.name() {
                item.advice = match checked_lock(self.tree.root(), path, set_files)? {
                    Some(lock) => {
                        format!("leave it out of MODULE.bazel, dx checks {lock} instead")
                    }
                    None => add_a_set(self.tree, path, set_files)?,
                };
            }
            found.uncovered.push(item);
        } else {
            found.unchecked.add_unowned(path, item.owner);
        }
        Ok(())
    }

    fn link_target(&self, path: &str) -> Option<String> {
        let file = self.tree.root().join(path);
        if !file.is_symlink() {
            return None;
        }
        let root = fs::canonicalize(self.tree.root()).ok()?;
        let target = fs::canonicalize(file).ok()?;
        Some(dx_path::posix(target.strip_prefix(root).ok()?))
    }

    fn nested_module<'path>(&self, path: &'path str) -> Option<&'path str> {
        let dirs = path
            .match_indices('/')
            .filter_map(|(end, _)| path.get(..end));
        dirs.into_iter().find(|dir| {
            MODULE_MARKERS
                .iter()
                .any(|marker| self.tree.root().join(dir).join(marker).is_file())
        })
    }

    fn note_unused(
        &self,
        path: &str,
        set_files: &BTreeSet<String>,
        unchecked: &mut Unchecked,
    ) -> Result<Option<FileKind>, DependencySetsError> {
        let Some(item) = uncovered_file(self.tree.root(), path) else {
            return Ok(None);
        };
        let kind = if item.kind == Kind::Lock {
            FileKind::Lock
        } else {
            FileKind::Manifest
        };
        if let Some(dir) = self.nested_module(path) {
            unchecked.add_unused(dir, "its own module, run dx there", kind);
            return Ok(None);
        }
        let is_npm = item.owner == Ecosystem::Npm.name();
        let checked = if is_npm {
            checked_lock(self.tree.root(), path, set_files)?
        } else {
            None
        };
        if let Some(lock) = checked {
            let note = format!("{}, dx checks {lock} instead", item.owner);
            unchecked.add_unused(path, &note, kind);
            return Ok(None);
        }
        unchecked.add_unused(path, item.owner, kind);
        Ok(is_npm.then_some(kind))
    }

    pub(super) fn search(&self, names: &BTreeSet<&str>) -> Result<FoundFiles, DependencySetsError> {
        let owned: BTreeSet<String> = names
            .iter()
            .flat_map(|&name| [Some(name.to_owned()), self.link_target(name)])
            .flatten()
            .collect();
        let mut found = FoundFiles {
            uncovered: unlocked_hubs(self.tree.root())?,
            ..FoundFiles::default()
        };
        let mut used = dependency_sets::named_files(self.tree.root())?;
        used.retain(|path| is_dependency_file(file_name(path)));
        let targets: Vec<String> = used
            .iter()
            .filter_map(|path| self.link_target(path))
            .collect();
        used.extend(targets);
        let mut paths = self.files(&is_dependency_file)?;
        paths.extend(
            used.iter()
                .filter(|path| is_dependency_file(file_name(path)))
                .cloned(),
        );
        let mut npm_files = BTreeSet::new();
        for path in &paths {
            let is_seen = owned.contains(path)
                || self
                    .link_target(path)
                    .is_some_and(|to| owned.contains(&to) || paths.contains(&to));
            if is_seen {
                continue;
            }
            if used.contains(path) {
                self.judge_used(path, &owned, &mut found)?;
            } else if !is_state_of_used_lock(path, &used) {
                let kind = self.note_unused(path, &owned, &mut found.unchecked)?;
                npm_files.extend(kind.map(|kind| (kind, path.split('/').count(), path)));
            }
        }
        if let Some(&(_, _, path)) = npm_files.first() {
            let step = add_a_set(self.tree, path, &owned)?;
            found.unchecked.set_npm_step(path, &step);
        }
        Ok(found)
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

fn has_advisories(owner: &str) -> bool {
    Ecosystem::parse(owner)
        .map_or_else(
            || dx_ecosystems::advisory_family_named(owner),
            Ecosystem::advisory_family,
        )
        .is_some()
}

fn hub_without_advisories(lock: &str) -> Option<&'static Hub> {
    dx_families::hubs()
        .iter()
        .find(|hub| hub.lock.as_deref() == Some(lock) && !has_advisories(&hub.ecosystem))
}

fn is_state_of_used_lock(path: &str, used: &BTreeSet<String>) -> bool {
    dx_families::hubs().iter().any(|hub| {
        hub.state.as_deref() == Some(file_name(path))
            && hub
                .lock
                .as_deref()
                .is_some_and(|lock| used.contains(&beside(lock_folder(path), lock)))
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Hub,
    Lock,
    Manifest,
}

pub(super) struct Uncovered {
    advice: String,
    kind: Kind,
    owner: &'static str,
    problem: DxError,
}

impl Uncovered {
    pub(super) fn diagnostic(&self, family: AuditFamily) -> DiagnosticEvent {
        let rule = match self.kind {
            Kind::Hub => "unlocked-hub",
            Kind::Lock => "unowned-lock",
            Kind::Manifest => "unowned-manifest",
        };
        let (severity, tool, data) = match family {
            AuditFamily::License => (Severity::Error, "license", "licenses"),
            AuditFamily::Security => (Severity::Warning, VULN_RULE_PREFIX, "advisories"),
        };
        DiagnosticEvent {
            rule: Some(format!("{tool}/{rule}")),
            path: self
                .problem
                .location()
                .map(|location| location.file().to_owned()),
            ..DiagnosticEvent::new(
                severity,
                tool,
                format!("{}; {data} not checked, {}", self.problem, self.advice),
            )
        }
    }

    pub(super) fn without_sets(&self) -> DxError {
        let message = match self.kind {
            Kind::Hub => self.problem.to_string(),
            Kind::Lock | Kind::Manifest if self.owner == Ecosystem::Npm.name() => {
                format!("{}; to check it, {}", self.problem, self.advice)
            }
            Kind::Lock | Kind::Manifest => {
                format!(
                    "{}\n\n{}",
                    self.problem,
                    no_dependency_sets(rules_dx_repo())
                )
            }
        };
        DxError::failure(message).with_location(self.problem.location().cloned())
    }
}

fn unlocked_hubs(workspace: &Path) -> Result<Vec<Uncovered>, DependencySetsError> {
    let hubs = dependency_sets::unlocked_hubs(workspace)?;
    Ok(hubs
        .into_iter()
        .map(|hub| {
            let message = format!(
                "the {} hub {} in {} does not set {}, so dx cannot audit it",
                hub.ecosystem.name(),
                hub.name,
                hub.location.file(),
                hub.missing
            );
            Uncovered {
                advice: "set it".to_owned(),
                kind: Kind::Hub,
                owner: hub.ecosystem.name(),
                problem: DxError::failure(message).with_location(Some(hub.location)),
            }
        })
        .collect())
}

fn uncovered_file(workspace: &Path, path: &str) -> Option<Uncovered> {
    let name = file_name(path);
    let problem = |message: String, line| {
        DxError::failure(message).with_location(Some(Location::new(path).with_line(line)))
    };
    let (kind, owner, error) = if let Some(owner) = dx_ecosystems::lock_owner(name) {
        let message = format!("no dependency set covers the lock file {path} ({owner})");
        (Kind::Lock, owner, problem(message, None))
    } else {
        let file = workspace.join(path);
        let declares = |owner: &'static str, answer: Result<bool, DepcheckError>| {
            let error = match answer {
                Ok(false) => return None,
                Ok(true) => problem(
                    format!(
                        "no dependency set covers the dependencies that {path} ({owner}) declares"
                    ),
                    None,
                ),
                Err(error) => problem(
                    format!("could not read the dependencies of {path} ({owner}): {error}"),
                    error.line(),
                ),
            };
            Some((Kind::Manifest, owner, error))
        };
        match dx_ecosystems::unmanaged_manifest(name) {
            Some(owner) => declares(owner, dx_depcheck::declares_unmanaged(owner, &file)),
            None => dx_ecosystems::manifest_ecosystems(name).find_map(|ecosystem| {
                declares(
                    ecosystem.name(),
                    dx_depcheck::declares_any(ecosystem, &file),
                )
            }),
        }?
    };
    Some(Uncovered {
        advice: if owner == "pypi" {
            "use a uv set"
        } else {
            concat!("see ", docs_url!("support-matrix"))
        }
        .to_owned(),
        kind,
        owner,
        problem: error,
    })
}
