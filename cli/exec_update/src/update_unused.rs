use alloc::collections::BTreeMap;
use core::cell::OnceCell;
use core::fmt::{self, Display, Formatter};
use dx_adopt::dependency_sets::{Ecosystem, ResolvedTarget, Selection};
use dx_depcheck::{DeclaredDep, Origin};
use dx_ecosystems::Language;
use dx_error::notice::NoticeCode;
use dx_error::{DxError, Location};
use dx_exec_core::common::{check_stdout_write, emit_built};
use dx_lockfiles::pnpm::Doubt;
use dx_output::{NoticeEvent, notice_event};
use std::io::Write;
use std::path::Path;

use crate::guard::package_manifests;
use crate::update_graph::{Graph, Links, link_target, main_package, package_link};
use crate::update_hub::{Hub, HubState, Hubs, Inherited};
use crate::update_peers::{Needs, Peers};

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Unused {
    pub label: Option<String>,
    pub language: Language,
    pub line: usize,
    pub manifest: String,
    pub name: String,
    pub set: String,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Findings {
    pub unchecked: Vec<Unchecked>,
    pub unused: Vec<Unused>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Unchecked {
    pub manifest: String,
    pub reason: Lacking,
    pub set: String,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum Lacking {
    Features {
        line: usize,
        name: String,
    },
    Hub,
    Label {
        line: usize,
        name: String,
    },
    Lock(Option<String>),
    LockEntry {
        doubt: Doubt,
        line: usize,
        name: String,
    },
    Named {
        file: String,
        line: usize,
        name: String,
    },
    Peer {
        doubt: Doubt,
        line: usize,
        name: String,
        user: String,
        user_manifest: String,
    },
    Roles,
    Script {
        line: usize,
        name: String,
    },
    Targets,
    Unknown {
        label: String,
        line: usize,
        name: String,
    },
}

const fn cause(doubt: Doubt) -> &'static str {
    match doubt {
        Doubt::Hook => "maybe because a pnpmfile hook removes it",
        Doubt::PatternOrder => {
            "and it matches both a pattern and a `!` pattern in ignoredOptionalDependencies"
        }
        Doubt::WorkspaceLink => {
            "maybe because pnpm links it to a workspace package and excludeLinksFromLockfile is on"
        }
    }
}

impl Display for Unchecked {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let Self {
            ref manifest,
            ref reason,
            ref set,
        } = *self;
        match *reason {
            Lacking::Features { ref line, ref name } => write!(
                f,
                "{set}: {name} (declared in {manifest}:{line}): it may only turn on features for a crate that depends on it"
            ),
            Lacking::Hub => write!(f, "{set}: {manifest}: its packages have no Bazel labels"),
            Lacking::Label { ref line, ref name } => write!(
                f,
                "{set}: {name} (declared in {manifest}:{line}): it has no label in the hub"
            ),
            Lacking::Lock(None) => write!(f, "{set}: {manifest}: it has no lock"),
            Lacking::Lock(Some(ref lock)) => {
                write!(f, "{set}: {manifest}: there is no {lock}")
            }
            Lacking::LockEntry {
                ref doubt,
                ref line,
                ref name,
            } => write!(
                f,
                "{set}: {name} (declared in {manifest}:{line}): the lock has no entry for it, {}",
                cause(*doubt)
            ),
            Lacking::Peer {
                ref doubt,
                ref line,
                ref name,
                ref user,
                ref user_manifest,
            } => write!(
                f,
                "{set}: {name} (declared in {manifest}:{line}): {user} (declared in {user_manifest}) may need it, but the lock has no entry for {user}, {}",
                cause(*doubt)
            ),
            Lacking::Named {
                ref file,
                ref line,
                ref name,
            } => write!(
                f,
                "{set}: {name} (declared in {manifest}:{line}): {file} names it"
            ),
            Lacking::Roles => write!(f, "{set}: roles in {manifest}: dx does not lock roles"),
            Lacking::Script { ref line, ref name } => write!(
                f,
                "{set}: {name} (declared in {manifest}:{line}): a script in {manifest} may run it"
            ),
            Lacking::Unknown {
                ref label,
                ref line,
                ref name,
            } => write!(
                f,
                "{set}: {name} (declared in {manifest}:{line}): {label} matches no locked package"
            ),
            Lacking::Targets => match manifest_dir(manifest) {
                "" => write!(f, "{set}: {manifest}: no targets in the workspace"),
                dir => write!(f, "{set}: {manifest}: no targets under {dir}"),
            },
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Missing {
    pub name: String,
    pub package: String,
    pub set: String,
    pub user: String,
}

pub(super) fn manifest_dir(manifest: &str) -> &str {
    dx_ecosystems::set_folder(manifest)
}

fn wanted(target: &ResolvedTarget, name: &str) -> bool {
    match target.request {
        Selection::Full => true,
        Selection::Packages(ref names) => names.iter().any(|wanted| wanted == name),
    }
}

struct Place<'set> {
    eco: Language,
    manifest: &'set str,
    target: &'set ResolvedTarget,
}

impl Place<'_> {
    fn unchecked(&self, reason: Lacking) -> Unchecked {
        Unchecked {
            manifest: self.manifest.to_owned(),
            reason,
            set: self.target.set.name.clone(),
        }
    }

    fn unused(&self, dep: DeclaredDep, label: Option<String>) -> Unused {
        Unused {
            label,
            language: self.eco,
            line: dep.line,
            manifest: self.manifest.to_owned(),
            name: dep.name,
            set: self.target.set.name.clone(),
        }
    }
}

enum Use {
    Idle(Option<String>),
    Unclear(Lacking),
    Used,
}

trait Evidence {
    fn usage(&self, dep: &DeclaredDep) -> Result<Use, DxError>;
    fn named_in(&self, dep: &DeclaredDep) -> Result<Option<String>, DxError>;
    fn doubt(&self, dep: &DeclaredDep) -> Result<Option<Lacking>, DxError>;
    fn may_run(&self, dep: &DeclaredDep) -> Result<bool, DxError>;
}

// Why: `--prune` removes what this calls idle, so every ecosystem has to pass the same questions.
fn judge(evidence: &dyn Evidence, dep: &DeclaredDep) -> Result<Use, DxError> {
    let label = match evidence.usage(dep)? {
        Use::Idle(label) => label,
        settled @ (Use::Unclear(_) | Use::Used) => return Ok(settled),
    };
    let line = dep.line;
    let name = || dep.name.clone();
    if let Some(file) = evidence.named_in(dep)? {
        return Ok(Use::Unclear(Lacking::Named {
            file,
            line,
            name: name(),
        }));
    }
    if let Some(doubt) = evidence.doubt(dep)? {
        return Ok(Use::Unclear(doubt));
    }
    if evidence.may_run(dep)? {
        return Ok(Use::Unclear(Lacking::Script { line, name: name() }));
    }
    Ok(Use::Idle(label))
}

struct InHub<'found> {
    ecosystem: Ecosystem,
    hub: &'found Hub,
    manifest: &'found str,
    workspace: &'found Path,
}

impl Evidence for InHub<'_> {
    fn usage(&self, dep: &DeclaredDep) -> Result<Use, DxError> {
        let Some(package) = self.hub.locked(dep) else {
            return Ok(Use::Unclear(Lacking::Label {
                line: dep.line,
                name: dep.name.clone(),
            }));
        };
        if self.ecosystem.bundles(package) || self.hub.is_local(package) || self.hub.uses(package) {
            return Ok(Use::Used);
        }
        Ok(Use::Idle(self.hub.label_of(package)))
    }

    fn named_in(&self, dep: &DeclaredDep) -> Result<Option<String>, DxError> {
        let package = self.hub.locked(dep);
        Ok(package
            .and_then(|name| self.hub.named_in(name))
            .map(str::to_owned))
    }

    fn doubt(&self, dep: &DeclaredDep) -> Result<Option<Lacking>, DxError> {
        if self.hub.may_be_for_features(dep) {
            return Ok(Some(Lacking::Features {
                line: dep.line,
                name: dep.name.clone(),
            }));
        }
        Ok(self.hub.unknown().map(|label| Lacking::Unknown {
            label: label.to_owned(),
            line: dep.line,
            name: dep.name.clone(),
        }))
    }

    fn may_run(&self, _dep: &DeclaredDep) -> Result<bool, DxError> {
        dx_depcheck::may_run_commands(self.ecosystem, &self.workspace.join(self.manifest))
            .map_err(|error| depcheck_failed(self.manifest, None, error))
    }
}

struct InLinks<'found, 'set> {
    dir: &'found str,
    hubs: &'found Hubs<'found>,
    links: Links<'found>,
    manifest: &'found str,
    needs: OnceCell<Result<Needs<'found>, DxError>>,
    peers: &'found Peers<'set>,
}

impl InLinks<'_, '_> {
    fn needs(&self) -> Result<&Needs<'_>, DxError> {
        self.needs
            .get_or_init(|| self.peers.needed(self.dir, &self.links))
            .as_ref()
            .map_err(Clone::clone)
    }
}

impl Evidence for InLinks<'_, '_> {
    fn usage(&self, dep: &DeclaredDep) -> Result<Use, DxError> {
        let label = package_link(self.dir, &dep.hub);
        let is_linked = self.links.knows(&label);
        if is_linked && self.links.uses(&label) {
            return Ok(Use::Used);
        }
        let line = dep.line;
        let name = dep.name.clone();
        let doubts = self.peers.doubts(self.manifest)?;
        if let Some(&doubt) = doubts.and_then(|found| found.get(&dep.hub)) {
            return Ok(Use::Unclear(Lacking::LockEntry { doubt, line, name }));
        }
        if !is_linked {
            return Ok(Use::Unclear(Lacking::Label { line, name }));
        }
        Ok(if self.needs()?.peers.contains(dep.hub.as_str()) {
            Use::Used
        } else {
            Use::Idle(Some(label))
        })
    }

    fn named_in(&self, dep: &DeclaredDep) -> Result<Option<String>, DxError> {
        let file = self.hubs.file_naming(self.dir, &link_target(&dep.hub))?;
        Ok(file.map(str::to_owned))
    }

    fn doubt(&self, dep: &DeclaredDep) -> Result<Option<Lacking>, DxError> {
        Ok(self.needs()?.suspect.map(|suspect| Lacking::Peer {
            doubt: suspect.doubt,
            line: dep.line,
            name: dep.name.clone(),
            user: suspect.name.to_owned(),
            user_manifest: suspect.manifest.to_owned(),
        }))
    }

    fn may_run(&self, dep: &DeclaredDep) -> Result<bool, DxError> {
        self.peers.may_run_in_script(self.manifest, &dep.hub)
    }
}

fn readable(resolved: &[ResolvedTarget]) -> impl Iterator<Item = &ResolvedTarget> {
    resolved.iter().filter(|target| target.set.unread.is_none())
}

pub(super) fn find(graph: &Graph<'_>, resolved: &[ResolvedTarget]) -> Result<Findings, DxError> {
    let workspace = graph.workspace();
    let hubs = Hubs::new(graph);
    let mut out = Findings::default();
    for target in readable(resolved) {
        let set = &target.set;
        let Some(eco) = Language::of_ecosystem(set.ecosystem) else {
            continue;
        };
        let manifests = package_manifests(workspace, set.ecosystem, &set.manifests)?;
        let inherited = Inherited::read(workspace, set.ecosystem, &manifests)?;
        let peers = Peers::new(workspace, set, eco);
        let mut state_of_hub = None;
        for manifest in &manifests {
            let place = Place {
                eco,
                manifest,
                target,
            };
            if set.ecosystem == Ecosystem::Ansible
                && matches!(target.request, Selection::Full)
                && dx_depcheck::declares_roles(&workspace.join(manifest))
                    .map_err(|error| depcheck_failed(manifest, None, error))?
            {
                out.unchecked.push(place.unchecked(Lacking::Roles));
            }
            let mut declared = inherited.declared(workspace, eco, manifest)?;
            declared.retain(|dep| dep.origin == Origin::Registry && wanted(target, &dep.name));
            if declared.is_empty() {
                continue;
            }
            let is_npm = set.ecosystem == Ecosystem::Npm;
            let state = match state_of_hub {
                _ if is_npm => None,
                Some(ref state) => Some(state),
                None => Some(&*state_of_hub.insert(hubs.of(set)?)),
            };
            let ready = match state {
                Some(&HubState::Absent) => {
                    out.unchecked.push(place.unchecked(Lacking::Hub));
                    continue;
                }
                Some(HubState::Unlocked(lock)) => {
                    out.unchecked
                        .push(place.unchecked(Lacking::Lock(lock.clone())));
                    continue;
                }
                Some(HubState::Ready(ready)) => Some(ready),
                None => None,
            };
            let dir = manifest_dir(manifest);
            if !graph.has_targets(dir)? {
                out.unchecked.push(place.unchecked(Lacking::Targets));
                continue;
            }
            let evidence: Box<dyn Evidence> = if let Some(hub) = ready {
                Box::new(InHub {
                    ecosystem: set.ecosystem,
                    hub,
                    manifest,
                    workspace,
                })
            } else {
                let links = graph.links()?;
                if !links.any_in(dir) {
                    out.unchecked.push(place.unchecked(Lacking::Hub));
                    continue;
                }
                Box::new(InLinks {
                    dir,
                    hubs: &hubs,
                    links,
                    manifest,
                    needs: OnceCell::new(),
                    peers: &peers,
                })
            };
            for dep in declared {
                match judge(evidence.as_ref(), &dep)? {
                    Use::Idle(label) => out.unused.push(place.unused(dep, label)),
                    Use::Unclear(reason) => out.unchecked.push(place.unchecked(reason)),
                    Use::Used => {}
                }
            }
        }
    }
    out.unused.sort_by(|left_value, second| {
        (&left_value.set, &left_value.name).cmp(&(&second.set, &second.name))
    });
    out.unused.dedup();
    Ok(out)
}

pub(super) fn depcheck_failed(
    manifest: &str,
    lock: Option<&str>,
    error: dx_depcheck::DepcheckError,
) -> DxError {
    let path = lock.filter(|_| error.is_in_lock()).unwrap_or(manifest);
    let detail = error.to_string();
    let line = error.line();
    DxError::new(
        DxError::from(error).kind(),
        format!("read {path}: {detail}"),
    )
    .with_location(Some(Location::new(path).with_line(line)))
}

pub(super) fn find_missing(
    graph: &Graph<'_>,
    resolved: &[ResolvedTarget],
) -> Result<Vec<Missing>, DxError> {
    let workspace = graph.workspace();
    let hubs = Hubs::new(graph);
    let mut out = Vec::new();
    for target in readable(resolved) {
        let set = &target.set;
        let Some(eco) = Language::of_ecosystem(set.ecosystem) else {
            continue;
        };
        let HubState::Ready(hub) = hubs.of(set)? else {
            continue;
        };
        let missing = |name: &str, package: &str, user: &str| Missing {
            name: name.to_owned(),
            package: package.to_owned(),
            set: set.name.clone(),
            user: user.to_owned(),
        };
        if set.ecosystem == Ecosystem::Npm {
            let inherited = Inherited::read(workspace, set.ecosystem, &set.manifests)?;
            let peers = Peers::new(workspace, set, eco);
            for (dir, name, label) in graph.links()?.packages_reached() {
                if !hub.may_add(name) || !wanted(target, name) {
                    continue;
                }
                let has_manifest = set.manifests.iter().any(|path| manifest_dir(path) == dir);
                let mut is_declared = false;
                for manifest in &set.manifests {
                    if has_manifest && manifest_dir(manifest) != dir {
                        continue;
                    }
                    is_declared |= inherited
                        .declared(workspace, eco, manifest)?
                        .iter()
                        .any(|dep| dep.hub == name)
                        || peers.declares_peer(manifest, name)?;
                }
                if !is_declared {
                    let user = graph.first_user(label)?.unwrap_or(label);
                    out.push(missing(name, dir, user));
                }
            }
            continue;
        }
        for (name, label) in hub.undeclared() {
            let user = graph.first_user(label)?.unwrap_or(label);
            let package = main_package(user).unwrap_or_default();
            if wanted(target, name) && hub.is_nearest(name, package) {
                out.push(missing(name, package, user));
            }
        }
    }
    out.sort_by(|left_value, second| {
        (&left_value.set, &left_value.name, &left_value.package).cmp(&(
            &second.set,
            &second.name,
            &second.package,
        ))
    });
    Ok(out)
}

pub(super) fn emit_missing_text(out: &mut dyn Write, missing: &[Missing]) -> Result<(), i32> {
    for item in missing {
        check_stdout_write(writeln!(
            out,
            "missing: {}: {} (used by {}); add it with `dx add` or to the manifest by hand",
            item.set, item.name, item.user
        ))?;
    }
    Ok(())
}

pub(super) fn emit_missing_json(out: &mut dyn Write, missing: &[Missing]) -> Result<(), i32> {
    for item in missing {
        emit_built(
            out,
            notice_event(&NoticeEvent {
                scope: Some(vec![format!("{}:{}", item.set, item.name)]),
                ..NoticeEvent::warning(
                    NoticeCode::UpdateMissing,
                    format!(
                        "{} is used but not declared (used by {}); add it with `dx add` or to the manifest by hand",
                        item.name, item.user
                    ),
                )
            }),
        )?;
    }
    Ok(())
}

impl Unused {
    fn advice(&self) -> String {
        let label = self.label.as_ref();
        let hint = label.map(|label| format!("; if needed, add {label} to deps or data"));
        format!(": no target uses it{}", hint.unwrap_or_default())
    }

    pub(super) fn pruned_advice(&self) -> String {
        let label = self.label.as_ref();
        let hint = label
            .map(|label| format!("; if needed, declare it again and add {label} to deps or data"));
        format!(": no target used it{}", hint.unwrap_or_default())
    }
}

pub(super) fn emit_text(out: &mut dyn Write, found: &Findings) -> Result<(), i32> {
    for item in &found.unused {
        check_stdout_write(writeln!(
            out,
            "unused: {}: {} (declared in {}:{}){}",
            item.set,
            item.name,
            item.manifest,
            item.line,
            item.advice()
        ))?;
    }
    for line in unchecked_lines(&found.unchecked) {
        check_stdout_write(writeln!(out, "not checked: {line}"))?;
    }
    Ok(())
}

fn unchecked_lines(unchecked: &[Unchecked]) -> Vec<String> {
    let mut unlabelled: BTreeMap<(&str, &str), Vec<&str>> = BTreeMap::new();
    for item in unchecked {
        if let Lacking::Label { ref name, .. } = item.reason {
            unlabelled
                .entry((&item.set, &item.manifest))
                .or_default()
                .push(name);
        }
    }
    let mut lines = Vec::new();
    for item in unchecked {
        let key = (item.set.as_str(), item.manifest.as_str());
        let grouped = matches!(item.reason, Lacking::Label { .. })
            .then(|| unlabelled.get(&key))
            .flatten()
            .filter(|names| names.len() > 1);
        let line = grouped.map_or_else(
            || item.to_string(),
            |names| {
                format!(
                    "{}: {} (declared in {}): they have no label in the hub",
                    item.set,
                    names.join(", "),
                    item.manifest
                )
            },
        );
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    lines
}

pub(super) fn emit_json(out: &mut dyn Write, found: &Findings) -> Result<(), i32> {
    for item in &found.unused {
        emit_built(
            out,
            notice_event(&NoticeEvent {
                scope: Some(vec![format!("{}:{}", item.set, item.name)]),
                ..NoticeEvent::warning(
                    NoticeCode::UpdateUnused,
                    format!(
                        "{} is unused (declared in {}:{}){}",
                        item.name,
                        item.manifest,
                        item.line,
                        item.advice()
                    ),
                )
            }),
        )?;
    }
    for item in &found.unchecked {
        emit_built(
            out,
            notice_event(&NoticeEvent {
                scope: Some(vec![match item.reason {
                    Lacking::Features { ref name, .. }
                    | Lacking::Label { ref name, .. }
                    | Lacking::LockEntry { ref name, .. }
                    | Lacking::Named { ref name, .. }
                    | Lacking::Peer { ref name, .. }
                    | Lacking::Script { ref name, .. }
                    | Lacking::Unknown { ref name, .. } => {
                        format!("{}:{name}", item.set)
                    }
                    Lacking::Hub | Lacking::Lock(_) | Lacking::Roles | Lacking::Targets => {
                        item.set.clone()
                    }
                }]),
                ..NoticeEvent::info(NoticeCode::UpdateUnchecked, format!("not checked: {item}"))
            }),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_env::{GraphRules, NoBazel, NoQuery};
    use dx_adopt::dependency_sets::{DependencySet, RepoHub, ResolvedSet};
    use dx_error::ErrorKind;
    use dx_plan::resolve::QueryRunner;
    use dx_test_scratch::write_file;
    use std::fs;

    fn check(
        root: &Path,
        resolved: &[ResolvedTarget],
        query: &dyn QueryRunner,
    ) -> Result<Findings, DxError> {
        find(&Graph::new(root, query, &[], resolved), resolved)
    }

    fn undeclared(
        root: &Path,
        resolved: &[ResolvedTarget],
        query: &dyn QueryRunner,
    ) -> Result<Vec<Missing>, DxError> {
        find_missing(&Graph::new(root, query, &[], resolved), resolved)
    }

    fn names(found: &Findings) -> Vec<&str> {
        found.unused.iter().map(|dep| dep.name.as_str()).collect()
    }

    fn manifest_of(ecosystem: Ecosystem) -> &'static str {
        ecosystem.manifest_name()
    }

    fn target(set: &str, ecosystem: Ecosystem, manifest: &str) -> ResolvedTarget {
        ResolvedTarget {
            set: ResolvedSet::of(&DependencySet {
                name: set.to_owned(),
                ecosystem,
                manifests: vec![manifest.to_owned()],
                locks: Vec::new(),
                repository: None,
                unread: None,
                hub: RepoHub::default(),
            }),
            request: Selection::Full,
        }
    }

    fn npm_target(root: &Path, dir: &str, lock: (&str, &str)) -> ResolvedTarget {
        write_file(root, lock.0, lock.1);
        let manifest = format!("{dir}/{}", manifest_of(Ecosystem::Npm));
        let mut found = target(dir, Ecosystem::Npm, &manifest);
        found.set.locks = vec![lock.0.to_owned()];
        found
    }

    fn cargo_set(root: &Path, manifest: &str) -> Vec<ResolvedTarget> {
        let [toml, lock] = [manifest_of(Ecosystem::Cargo), Ecosystem::Cargo.lockfile()]
            .map(|name| format!("rs/{name}"));
        write_file(root, &toml, manifest);
        write_file(
            root,
            "MODULE.bazel",
            "crate = use_extension(\"@rules_rs//rs:extensions.bzl\", \"crate\")\ncrate.from_cargo(name = \"crates\", cargo_lock = \"//rs:Cargo.lock\", cargo_toml = \"//rs:Cargo.toml\")\nuse_repo(crate, \"crates\")\n",
        );
        let mut found = target("crates", Ecosystem::Cargo, &toml);
        found.set.locks = vec![lock];
        vec![found]
    }

    #[test]
    fn an_npm_package_is_used_when_a_target_reaches_its_link_or_its_store() {
        const PAD: &str = "//web:node_modules/left-pad";
        const PAD_STORE: &str = "//:.aspect_rules_js/node_modules/left-pad@1.0.0";
        const TYPES: &str = "//web:node_modules/@types/node";
        const TYPES_STORE: &str = "//:.aspect_rules_js/node_modules/@types+node@1.0.0";
        type Case<'input> = (&'input str, &'input [&'input str], &'input [&'input str]);
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest = format!("web/{}", manifest_of(Ecosystem::Npm));
        write_file(
            root,
            &manifest,
            "{\n  \"dependencies\": {\n    \"@types/node\": \"1.0.0\",\n    \"left-pad\": \"1.0.0\"\n  }\n}\n",
        );
        let resolved = [npm_target(
            root,
            "web",
            (
                "web/pnpm-lock.yaml",
                "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      '@types/node': {specifier: 1.0.0, version: 1.0.0}\n      left-pad: {specifier: 1.0.0, version: 1.0.0}\npackages:\n  '@types/node@1.0.0': {}\n  left-pad@1.0.0: {}\nsnapshots:\n  '@types/node@1.0.0': {}\n  left-pad@1.0.0: {}\n",
            ),
        )];
        let cases: [Case<'_>; 7] = [
            (
                "linked only",
                &["//web:main.js"],
                &["@types/node", "left-pad"],
            ),
            ("a link", &[PAD], &["@types/node"]),
            ("a scoped link", &[TYPES], &["left-pad"]),
            ("a scope", &["//web:node_modules/@types"], &["left-pad"]),
            ("every link", &["//web:node_modules"], &[]),
            ("a store label", &[PAD_STORE], &["@types/node"]),
            ("a scoped store label", &[TYPES_STORE], &["left-pad"]),
        ];
        for (name, inputs, want) in cases {
            let query = GraphRules {
                rules: &[
                    ("//web:bin", inputs),
                    ("//web:node_modules", &[PAD, "//web:node_modules/@types"]),
                    ("//web:node_modules/@types", &[TYPES]),
                    (PAD, &[PAD_STORE]),
                    (TYPES, &[TYPES_STORE]),
                    (PAD_STORE, &[]),
                    (TYPES_STORE, &[]),
                ],
            };
            let found = check(root, &resolved, &query).expect("links");
            assert_eq!(names(&found), want, "{name}");
            assert_eq!(found.unchecked, [], "{name}");
        }
    }

    #[test]
    fn a_workspace_package_uses_the_packages_it_brings_along() {
        const LIB_LINK: &str = "//app:node_modules/@acme/lib";
        const LIB_STORE: &str = "//:.aspect_rules_js/node_modules/@acme+lib@0.0.0";
        const DASH: &str = "//lib:node_modules/lodash";
        const DASH_STORE: &str = "//:.aspect_rules_js/node_modules/lodash@4.0.0";
        const REACT: &str = "//lib:node_modules/react";
        const REACT_STORE: &str = "//:.aspect_rules_js/node_modules/react@18.0.0";
        type Case<'input> = (&'input str, &'input [&'input str], &'input [&'input str]);
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest = format!("lib/{}", manifest_of(Ecosystem::Npm));
        write_file(
            root,
            &manifest,
            "{\n  \"dependencies\": {\n    \"lodash\": \"4.0.0\",\n    \"react\": \"18.0.0\"\n  }\n}\n",
        );
        let resolved = [npm_target(
            root,
            "lib",
            (
                "pnpm-lock.yaml",
                "lockfileVersion: '9.0'\nimporters:\n  app:\n    dependencies:\n      '@acme/lib': {specifier: 'workspace:*', version: 'link:../lib'}\n  lib:\n    dependencies:\n      lodash: {specifier: 4.0.0, version: 4.0.0}\n      react: {specifier: 18.0.0, version: 18.0.0}\npackages:\n  lodash@4.0.0: {}\n  react@18.0.0: {}\nsnapshots:\n  lodash@4.0.0: {}\n  react@18.0.0: {}\n",
            ),
        )];
        let cases: [Case<'_>; 4] = [
            ("its link", &[LIB_LINK], &["react"]),
            ("its scope", &["//app:node_modules/@acme"], &["react"]),
            ("its store", &[LIB_STORE], &["react"]),
            ("nothing", &["//app:main.js"], &["lodash", "react"]),
        ];
        for (name, inputs, want) in cases {
            let query = GraphRules {
                rules: &[
                    ("//app:bin", inputs),
                    ("//app:node_modules/@acme", &[LIB_LINK]),
                    (LIB_LINK, &[LIB_STORE]),
                    (LIB_STORE, &["//lib:pkg", DASH_STORE]),
                    ("//lib:pkg", &["//lib:index.js"]),
                    (DASH, &[DASH_STORE]),
                    (DASH_STORE, &["@@npm//lodash:pkg", REACT_STORE]),
                    (REACT, &[REACT_STORE]),
                    (REACT_STORE, &["@@npm//react:pkg"]),
                ],
            };
            let found = check(root, &resolved, &query).expect("links");
            assert_eq!(names(&found), want, "{name}");
        }
    }

    const PEER_LOCK: &str = "\
lockfileVersion: '9.0'
settings: {autoInstallPeers: false}
importers:
  .:
    dependencies:
      react: {specifier: 18.0.0, version: 18.0.0}
      left-pad: {specifier: 1.0.0, version: 1.0.0}
  web:
    dependencies:
      left-pad: {specifier: 1.0.0, version: 1.0.0}
      react: {specifier: 18.0.0, version: 18.0.0}
      react-dom: {specifier: 18.0.0, version: 18.0.0(react@18.0.0)}
      typescript: {specifier: 5.0.0, version: 5.0.0}
      ui: {specifier: 1.0.0, version: 1.0.0(react-dom@18.0.0(react@18.0.0))(typescript@5.0.0)}
  docs:
    dependencies:
      react-dom: {specifier: 18.0.0, version: 18.0.0(react@18.0.0)}
packages:
  left-pad@1.0.0: {}
  react@18.0.0: {}
  react-dom@18.0.0:
    peerDependencies: {react: ^18.0.0}
  typescript@5.0.0: {}
  ui@1.0.0:
    peerDependencies: {react-dom: '*', typescript: '*'}
    peerDependenciesMeta: {typescript: {optional: true}}
snapshots:
  left-pad@1.0.0: {}
  react@18.0.0: {}
  react-dom@18.0.0(react@18.0.0): {}
  typescript@5.0.0: {}
  ui@1.0.0(react-dom@18.0.0(react@18.0.0))(typescript@5.0.0): {}
";

    #[test]
    fn a_declared_peer_of_a_used_package_is_used() {
        type Case<'input> = (
            &'input str,
            &'input str,
            &'input [&'input str],
            &'input [&'input str],
        );
        let links = [
            "//:node_modules/left-pad",
            "//:node_modules/react",
            "//docs:node_modules/react-dom",
            "//web:node_modules/left-pad",
            "//web:node_modules/react",
            "//web:node_modules/react-dom",
            "//web:node_modules/typescript",
            "//web:node_modules/ui",
        ];
        let web = "{\"dependencies\": {\"left-pad\": \"1.0.0\", \"react\": \"18.0.0\", \"react-dom\": \"18.0.0\", \"typescript\": \"5.0.0\", \"ui\": \"1.0.0\"}}\n";
        let top = "{\"dependencies\": {\"left-pad\": \"1.0.0\", \"react\": \"18.0.0\"}}\n";
        let cases: [Case<'_>; 6] = [
            (
                "a peer",
                "web/package.json",
                &["//web:node_modules/react-dom"],
                &["left-pad", "typescript", "ui"],
            ),
            (
                "a peer, its own peer and an optional peer",
                "web/package.json",
                &["//web:node_modules/ui"],
                &["left-pad"],
            ),
            (
                "a package that names no peer",
                "web/package.json",
                &["//web:node_modules/react"],
                &["left-pad", "react-dom", "typescript", "ui"],
            ),
            (
                "nothing",
                "web/package.json",
                &[],
                &["left-pad", "react", "react-dom", "typescript", "ui"],
            ),
            (
                "a peer only the root declares",
                "package.json",
                &["//docs:node_modules/react-dom"],
                &["left-pad"],
            ),
            (
                "a peer the package declares itself",
                "package.json",
                &["//web:node_modules/react-dom"],
                &["left-pad", "react"],
            ),
        ];
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        write_file(root, "pnpm-lock.yaml", PEER_LOCK);
        write_file(root, "package.json", top);
        write_file(root, "web/package.json", web);
        for (name, manifest, inputs, want) in cases {
            let mut resolved = target("web", Ecosystem::Npm, manifest);
            resolved.set.locks = vec!["pnpm-lock.yaml".to_owned()];
            let mut rules: Vec<(&str, &[&str])> = vec![("//web:bin", inputs)];
            rules.extend(links.iter().map(|&link| (link, &[][..])));
            let query = GraphRules { rules: &rules };
            let found = check(root, core::slice::from_ref(&resolved), &query).expect(name);
            assert_eq!(names(&found), want, "{name}");
            assert_eq!(found.unchecked, [], "{name}");
            resolved.request = Selection::Packages(vec!["react".to_owned()]);
            let selected = check(root, &[resolved], &query).expect(name);
            let react: Vec<&str> = want.iter().copied().filter(|dep| *dep == "react").collect();
            assert_eq!(names(&selected), react, "{name}");
        }
    }

    #[test]
    fn an_npm_lock_dx_cannot_use_is_an_error_and_not_an_unused_package() {
        enum Content {
            Directory,
            Missing,
            Text(&'static str),
        }
        const LOCK: &str = "web/pnpm-lock.yaml";
        const USED: &str = "//web:node_modules/react-dom";
        for (content, kind) in [
            (Content::Missing, ErrorKind::Failure),
            (Content::Directory, ErrorKind::Infra),
            (Content::Text(""), ErrorKind::Failure),
            (Content::Text("importers: [\n"), ErrorKind::Failure),
            (
                Content::Text("lockfileVersion: '9.0'\n"),
                ErrorKind::Failure,
            ),
            (
                Content::Text(
                    "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      react: {specifier: 18.0.0, version: 18.0.0}\n      react-dom: {specifier: 18.0.0, version: 18.0.0}\n",
                ),
                ErrorKind::Failure,
            ),
            (
                Content::Text(
                    "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      react: {specifier: 18.0.0, version: 18.0.0}\n      react-dom: {specifier: 18.0.0, version: 18.0.0}\npackages:\n  react@18.0.0: {}\n  react-dom@18.0.0: {}\n",
                ),
                ErrorKind::Failure,
            ),
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let root = dir.path();
            write_file(
                root,
                "web/package.json",
                "{\"dependencies\": {\"react\": \"18.0.0\", \"react-dom\": \"18.0.0\"}}\n",
            );
            match content {
                Content::Directory => fs::create_dir_all(root.join(LOCK)).unwrap(),
                Content::Missing => {}
                Content::Text(text) => write_file(root, LOCK, text),
            }
            let mut resolved = target("web", Ecosystem::Npm, "web/package.json");
            resolved.set.locks = vec![LOCK.to_owned()];
            let query = GraphRules {
                rules: &[
                    ("//web:bin", &[USED]),
                    (USED, &[]),
                    ("//web:node_modules/react", &[]),
                ],
            };
            assert_unread(check(root, &[resolved], &query), kind, LOCK);
        }
    }

    #[test]
    fn a_declared_package_the_lock_lacks_is_an_error_that_says_how_to_refresh_it() {
        const TOP: &str = "package.json";
        const WEB: &str = "web/package.json";
        const REACT: &str = "{\"dependencies\": {\"react\": \"18.0.0\"}}\n";
        const DOM: &str = "{\"dependencies\": {\"react-dom\": \"18.0.0\"}}\n";
        const BOTH: &str =
            "{\"dependencies\": {\"react\": \"18.0.0\", \"react-dom\": \"18.0.0\"}}\n";
        const NO_ENTRY: &str = "no entry for react-dom, declared in web/package.json";
        const REACT_LOCKED: &str = "{dependencies: {react: {specifier: 18.0.0, version: 18.0.0}}}";
        let react_in = |place: &str| format!("  {place}: {REACT_LOCKED}\n");
        let full = Selection::Full;
        let only_react = Selection::Packages(vec!["react".to_owned()]);
        for (manifests, importers, request, detail) in [
            (&[(WEB, BOTH)][..], react_in("web"), &full, NO_ENTRY),
            (&[(WEB, BOTH)], react_in("web"), &only_react, NO_ENTRY),
            (
                &[(TOP, REACT), (WEB, DOM)],
                format!("{}  web: {{}}\n", react_in(".")),
                &full,
                NO_ENTRY,
            ),
            (
                &[(TOP, REACT), (WEB, DOM)],
                react_in("."),
                &full,
                "no importer for web/package.json",
            ),
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let root = dir.path();
            write_file(
                root,
                "pnpm-lock.yaml",
                &format!(
                    "lockfileVersion: '9.0'\nimporters:\n{importers}packages:\n  react@18.0.0: {{}}\nsnapshots:\n  react@18.0.0: {{}}\n"
                ),
            );
            let mut resolved = target("npm", Ecosystem::Npm, manifests[0].0);
            resolved.set.locks = vec!["pnpm-lock.yaml".to_owned()];
            resolved.set.manifests = manifests
                .iter()
                .map(|&(path, text)| {
                    write_file(root, path, text);
                    path.to_owned()
                })
                .collect();
            resolved.request = request.clone();
            let query = GraphRules {
                rules: &[
                    ("//web:bin", &["//web:node_modules/react-dom"]),
                    ("//:node_modules/react", &[]),
                    ("//web:node_modules/react", &[]),
                ],
            };
            let error = check(root, &[resolved], &query).expect_err(detail);
            assert_eq!(error.kind(), ErrorKind::Failure, "{detail}");
            assert_eq!(
                error.message(),
                format!(
                    "read pnpm-lock.yaml: {detail}; refresh the lock with `dx update --apply npm`"
                )
            );
        }
    }

    const LABELLED: &[(&str, &[&str])] = &[
        ("//web:bin", &[]),
        ("//web:node_modules/left-pad", &[]),
        ("//web:node_modules/react", &[]),
    ];

    fn find_with_lock(
        manifest: &str,
        recorded: &str,
        rules: &[(&str, &[&str])],
    ) -> Result<Findings, DxError> {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        write_file(root, "web/package.json", manifest);
        let lock = format!(
            "lockfileVersion: '9.0'\n{recorded}\nimporters:\n  web:\n    dependencies:\n      react: {{specifier: 18.0.0, version: 18.0.0}}\npackages:\n  react@18.0.0: {{}}\nsnapshots:\n  react@18.0.0: {{}}\n"
        );
        let resolved = npm_target(root, "web", ("pnpm-lock.yaml", &lock));
        check(root, &[resolved], &GraphRules { rules })
    }

    #[test]
    fn a_package_missing_from_the_lock_is_an_error_unless_the_lock_explains_it() {
        const PLAIN: &str = "{\"name\": \"web\", \"dependencies\": {\"react\": \"18.0.0\", \"left-pad\": \"1.0.0\"}, \"optionalDependencies\": {\"fsevents\": \"2.0.0\"}}\n";
        const LINK: &str =
            "{\"dependencies\": {\"react\": \"18.0.0\", \"left-pad\": \"link:../left-pad\"}}\n";
        for (manifest, recorded, lacking) in [
            (
                PLAIN,
                "overrides: {left-pad: '-', 'web>fsevents': '-'}",
                None,
            ),
            (
                PLAIN,
                "overrides: {left-pad: '-'}\nignoredOptionalDependencies: ['fs*']",
                None,
            ),
            (
                PLAIN,
                "overrides: {left-pad: '-', 'lib>fsevents': '-'}",
                Some("fsevents"),
            ),
            (
                PLAIN,
                "ignoredOptionalDependencies: ['fs*', left-pad]",
                Some("left-pad"),
            ),
            (LINK, "settings: {excludeLinksFromLockfile: true}", None),
            (
                LINK,
                "settings: {excludeLinksFromLockfile: false}",
                Some("left-pad"),
            ),
            (PLAIN, "pnpmfileChecksum: sha256-a", None),
            (PLAIN, "", Some("fsevents, left-pad")),
            (
                PLAIN,
                "overrides: {left-pad: '-'}\nignoredOptionalDependencies: ['!fsevents', '*']",
                None,
            ),
            (
                PLAIN,
                "overrides: {left-pad: '-'}\nignoredOptionalDependencies: ['!fsevents', 'left*']",
                Some("fsevents"),
            ),
        ] {
            assert_eq!(
                find_with_lock(manifest, recorded, LABELLED)
                    .err()
                    .map(|error| error.message().to_owned()),
                lacking.map(|name| format!(
                    "read pnpm-lock.yaml: no entry for {name}, declared in web/package.json; refresh the lock with `dx update --apply web`"
                )),
                "{recorded}"
            );
        }
    }

    #[test]
    fn a_package_the_lock_may_lack_on_purpose_is_not_checked_and_says_why() {
        const HOOK: &str = "maybe because a pnpmfile hook removes it";
        const ORDER: &str =
            "and it matches both a pattern and a `!` pattern in ignoredOptionalDependencies";
        const UNLABELLED: &[(&str, &[&str])] = &[
            ("//web:bin", &["//web:node_modules/react"]),
            ("//web:node_modules/react", &[]),
        ];
        for (section, recorded, reason, rules, unused) in [
            (
                "dependencies",
                "pnpmfileChecksum: sha256-a",
                HOOK,
                LABELLED,
                &["react"][..],
            ),
            (
                "dependencies",
                "pnpmfileChecksum: sha256-a",
                HOOK,
                UNLABELLED,
                &[],
            ),
            (
                "optionalDependencies",
                "ignoredOptionalDependencies: ['!left-pad', '*']",
                ORDER,
                LABELLED,
                &["react"],
            ),
        ] {
            let manifest = format!(
                "{{\n  \"devDependencies\": {{\"react\": \"18.0.0\"}},\n  \"{section}\": {{\n    \"left-pad\": \"1.0.0\"\n  }}\n}}\n"
            );
            let found = find_with_lock(&manifest, recorded, rules).expect(recorded);
            let names: Vec<&str> = found.unused.iter().map(|item| item.name.as_str()).collect();
            assert_eq!(names, unused, "{recorded}");
            let line = format!(
                "not checked: web: left-pad (declared in web/package.json:4): the lock has no entry for it, {reason}"
            );
            let mut text = Vec::new();
            emit_text(&mut text, &found).unwrap();
            assert_eq!(
                String::from_utf8_lossy(&text).lines().last(),
                Some(line.as_str())
            );
            let mut json = Vec::new();
            emit_json(&mut json, &found).unwrap();
            let events = String::from_utf8(json).unwrap();
            let event: serde_json::Value =
                serde_json::from_str(events.lines().last().unwrap()).unwrap();
            assert_eq!(event["code"], "update_unchecked", "{events}");
            assert_eq!(event["scope"], serde_json::json!(["web:left-pad"]));
            assert_eq!(event["message"], line);
        }
    }

    #[test]
    fn a_manifest_without_targets_or_labels_is_not_checked() {
        const LINK: &str = "//web:node_modules/left-pad";
        type Case<'input> = (&'input [(&'input str, &'input [&'input str])], Lacking);
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let manifest = format!("web/{}", manifest_of(Ecosystem::Npm));
        write_file(
            root,
            &manifest,
            "{\n  \"dependencies\": {\n    \"react\": \"18.0.0\"\n  }\n}\n",
        );
        let resolved = [target("web", Ecosystem::Npm, &manifest)];
        let cases: [Case<'_>; 3] = [
            (&[(LINK, &[]), ("//website:bin", &[])], Lacking::Targets),
            (&[("//web/app:bin", &[])], Lacking::Hub),
            (
                &[(LINK, &[]), ("//web:bin", &[])],
                Lacking::Label {
                    line: 3,
                    name: "react".to_owned(),
                },
            ),
        ];
        for (rules, reason) in cases {
            let query = GraphRules { rules };
            let found = check(root, &resolved, &query).expect("links");
            let unchecked = vec![Unchecked {
                manifest: manifest.clone(),
                reason,
                set: "web".to_owned(),
            }];
            assert_eq!(
                found,
                Findings {
                    unchecked,
                    unused: Vec::new(),
                }
            );
        }
    }

    #[test]
    fn a_nuget_manifest_it_cannot_read_fails() {
        let manifest = format!("dn/{}", manifest_of(Ecosystem::Nuget));
        for bytes in [
            b"<<<<<<< ours\n".as_slice(),
            b"<Project><ItemGroup></Project>\n",
            b"\xff",
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let root = dir.path();
            write_file(root, &manifest, "");
            fs::write(root.join(&manifest), bytes).expect("manifest");
            let resolved = [target("nuget", Ecosystem::Nuget, &manifest)];
            let found = check(root, &resolved, &NoQuery);
            assert_unread(found, ErrorKind::Failure, &manifest);
        }
    }

    #[test]
    fn text_names_the_label_to_add_and_what_was_not_checked() {
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let cargo = manifest_of(Ecosystem::Cargo);
        let npm = manifest_of(Ecosystem::Npm);
        let mut resolved = cargo_set(
            root,
            "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\nregex = \"1\"\n",
        );
        for package in ["tools", "web"] {
            let manifest = format!("{package}/{npm}");
            write_file(
                root,
                &manifest,
                "{\n  \"dependencies\": {\n    \"left-pad\": \"1.0.0\",\n    \"react\": \"18.0.0\"\n  }\n}\n",
            );
            let mut set = target("npm", Ecosystem::Npm, &manifest);
            set.set.locks = vec!["pnpm-lock.yaml".to_owned()];
            resolved.push(set);
        }
        write_file(
            root,
            "pnpm-lock.yaml",
            "lockfileVersion: '9.0'\nimporters:\n  web:\n    dependencies:\n      left-pad: {specifier: 1.0.0, version: 1.0.0}\n      react: {specifier: 18.0.0, version: 18.0.0}\npackages:\n  left-pad@1.0.0: {}\n  react@18.0.0: {}\nsnapshots:\n  left-pad@1.0.0: {}\n  react@18.0.0: {}\n",
        );
        write_file(
            root,
            &resolved[0].set.locks[0],
            "version = 4\n\n[[package]]\nname = \"regex\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n",
        );
        let query = GraphRules {
            rules: &[
                ("//rs:lib", &["@crates//serde"]),
                ("//web:bin", &["//web:node_modules/react"]),
                ("//web:node_modules/left-pad", &[]),
                ("//web:node_modules/react", &[]),
            ],
        };
        let found = check(root, &resolved, &query).expect("hubs");
        let mut out = Vec::new();
        emit_text(&mut out, &found).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out),
            format!(
                "unused: crates: regex (declared in rs/{cargo}:6): no target uses it; if needed, add @crates//regex to deps or data\nunused: npm: left-pad (declared in web/{npm}:3): no target uses it; if needed, add //web:node_modules/left-pad to deps or data\nnot checked: npm: tools/{npm}: no targets under tools\n"
            )
        );
    }

    fn assert_unread<T>(result: Result<T, DxError>, kind: ErrorKind, path: &str)
    where
        T: fmt::Debug,
    {
        let error = result.expect_err("a file dx cannot use");
        assert_eq!(error.kind(), kind, "{error:?}");
        assert!(
            error.message().starts_with(&format!("read {path}: ")),
            "{error:?}"
        );
    }

    #[test]
    fn a_file_dx_cannot_use_is_named_and_exits_by_cause() {
        enum Content {
            Directory,
            Missing,
            Text(&'static str),
        }
        let manifest = format!("rs/{}", manifest_of(Ecosystem::Cargo));
        let lock = format!("rs/{}", Ecosystem::Cargo.lockfile());
        for (content, kind) in [
            (Content::Text("[[package\n"), ErrorKind::Failure),
            (Content::Missing, ErrorKind::Failure),
            (Content::Directory, ErrorKind::Infra),
        ] {
            let dir = dx_test_scratch::tempdir("dx-exec-update-");
            let root = dir.path();
            let resolved = cargo_set(root, "[package]\nname = \"x\"\n");
            write_file(root, &lock, "version = 3\n");
            let path = root.join(&manifest);
            fs::remove_file(&path).unwrap();
            match content {
                Content::Directory => fs::create_dir_all(&path).unwrap(),
                Content::Missing => {}
                Content::Text(text) => fs::write(&path, text).unwrap(),
            }
            assert_unread(check(root, &resolved, &NoBazel), kind, &manifest);
            assert_unread(undeclared(root, &resolved, &NoBazel), kind, &manifest);
        }
        let dir = dx_test_scratch::tempdir("dx-exec-update-");
        let root = dir.path();
        let resolved = cargo_set(root, "[package]\nname = \"x\"\n");
        write_file(root, &lock, "[[package\n");
        assert_unread(
            undeclared(root, &resolved, &NoQuery),
            ErrorKind::Failure,
            &lock,
        );
    }
}
