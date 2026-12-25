#[cfg(test)]
mod tests {
    use super::{AuditTree, find_uncovered};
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
        let excludes = ["//excluded/...".to_owned()];
        let tree = AuditTree {
            excludes: &excludes,
            ignored: BTreeSet::from(["ignored".to_owned()]),
            workspace: dir.path(),
        };
        let found = find_uncovered(&tree, &BTreeSet::from([format!("app/{pub_lock}").as_str()]))
            .expect("hub");
        let messages: Vec<String> = found.iter().map(|item| item.diagnostic().message).collect();
        assert_eq!(
            messages,
            [
                format!(
                    "no dependency set covers the lock file d/{dub} (dub); advisories not checked, see https://devhusdk.github.io/rules_dx/docs/support-matrix.html"
                ),
                format!(
                    "no dependency set covers the lock file pkg/{mix} (hex); advisories not checked, see https://devhusdk.github.io/rules_dx/docs/support-matrix.html"
                ),
                format!(
                    "no dependency set covers the lock file py/{pypi_lock} (pypi); advisories not checked, use a uv set"
                ),
                format!(
                    "no dependency set covers the lock file rs/{cargo} (cargo); advisories not checked, see https://devhusdk.github.io/rules_dx/docs/support-matrix.html"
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
        let paths: Vec<String> = find_uncovered(&tree, &BTreeSet::new())
            .expect("walk")
            .into_iter()
            .map(|item| item.name)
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
            find_uncovered(&tree, &BTreeSet::new()).map(|found| found.len())
        };
        let error = read(&[]);
        let excluded = read(&["//app/denied/...".to_owned()]);
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o755)).expect("allow");
        let denial = error.expect_err("denied");
        assert!(denial.is_read(), "{denial}");
        assert!(denial.to_string().contains("app/denied"), "{denial}");
        assert_eq!(excluded, Ok(0));
    }
}
use crate::audit_locks::no_dependency_sets;
use crate::audit_secrets::ignored_paths;
use dx_adopt::dependency_sets::{self, DependencySetsError};
use dx_atomic_fs::path_io::if_exists;
use dx_audit::exception::{UncoveredAcceptance, UncoveredTarget};
use dx_audit::vuln::VULN_RULE_PREFIX;
use dx_depcheck::DepcheckError;
use dx_ecosystems::Ecosystem;
use dx_error::{DxError, Location, docs_url};
use dx_output::{DiagnosticEvent, Severity};
use dx_path::state::is_dx_dir;
use dx_plan::resolve::{QueryRunner, exclude};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

const ACCEPT_ADVICE: &str = "accept it with an [[uncovered]] entry in security.toml";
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

    fn link_target(&self, path: &str) -> Option<String> {
        let file = self.workspace.join(path);
        if !file.is_symlink() {
            return None;
        }
        let root = fs::canonicalize(self.workspace).ok()?;
        let target = fs::canonicalize(file).ok()?;
        Some(dx_path::posix(target.strip_prefix(root).ok()?))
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Hub,
    Lock,
    Manifest,
}

pub(super) struct Uncovered {
    kind: Kind,
    name: String,
    owner: &'static str,
    problem: DxError,
}

impl Uncovered {
    fn can_audit(&self) -> bool {
        Ecosystem::parse(self.owner).is_none_or(Ecosystem::is_audited)
    }

    pub(super) fn diagnostic(&self) -> DiagnosticEvent {
        let rule = match self.kind {
            Kind::Hub => "unlocked-hub",
            Kind::Lock => "unowned-lock",
            Kind::Manifest => "unowned-manifest",
        };
        let advice = if self.kind == Kind::Hub || !self.can_audit() {
            ACCEPT_ADVICE
        } else if self.owner == "pypi" {
            "use a uv set"
        } else {
            concat!("see ", docs_url!("support-matrix"))
        };
        DiagnosticEvent {
            rule: Some(format!("{VULN_RULE_PREFIX}/{rule}")),
            path: self
                .problem
                .location()
                .map(|location| location.file().to_owned()),
            ..DiagnosticEvent::new(
                Severity::Warning,
                "vuln",
                format!("{}; advisories not checked, {advice}", self.problem),
            )
        }
    }

    pub(super) fn is_accepted(&self, acceptance: &UncoveredAcceptance) -> bool {
        if self.kind == Kind::Hub {
            acceptance.covers_set(&self.name)
        } else {
            acceptance.covers_file(&self.name)
        }
    }

    pub(super) fn target(&self) -> UncoveredTarget {
        match self.kind {
            Kind::Hub => UncoveredTarget::Set(self.name.clone()),
            Kind::Lock | Kind::Manifest => UncoveredTarget::Path(self.name.clone()),
        }
    }

    pub(super) fn without_sets(&self) -> DxError {
        let message = match self.kind {
            Kind::Hub => self.problem.to_string(),
            Kind::Lock | Kind::Manifest if self.can_audit() => {
                format!("{}\n\n{}", self.problem, no_dependency_sets())
            }
            Kind::Lock | Kind::Manifest => {
                format!(
                    "{}\n\ndx has no advisories for it; {ACCEPT_ADVICE}",
                    self.problem
                )
            }
        };
        DxError::failure(message).with_location(self.problem.location().cloned())
    }
}

fn uncovered_file(workspace: &Path, path: String) -> Option<Uncovered> {
    let name = file_name(&path);
    let problem = |message: String, line| {
        DxError::failure(message).with_location(Some(Location::new(path.as_str()).with_line(line)))
    };
    let (kind, owner, error) = if let Some(owner) = dx_ecosystems::lock_owner(name) {
        let message = format!("no dependency set covers the lock file {path} ({owner})");
        (Kind::Lock, owner, problem(message, None))
    } else {
        let file = workspace.join(&path);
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
        kind,
        name: path,
        owner,
        problem: error,
    })
}

pub(super) fn find_uncovered(
    tree: &AuditTree<'_>,
    owned: &BTreeSet<&str>,
) -> Result<Vec<Uncovered>, DependencySetsError> {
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
            Uncovered {
                kind: Kind::Hub,
                name: hub.name,
                owner: hub.ecosystem.name(),
                problem: DxError::failure(message).with_location(Some(hub.location)),
            }
        });
    let paths = tree.files(&is_dependency_file)?;
    let is_seen =
        |target: &String| owned.contains(target.as_str()) || paths.binary_search(target).is_ok();
    let files = paths
        .iter()
        .filter(|path| {
            !owned.contains(path.as_str()) && !tree.link_target(path).is_some_and(|to| is_seen(&to))
        })
        .filter_map(|path| uncovered_file(tree.workspace, path.clone()));
    Ok(hubs.chain(files).collect())
}
