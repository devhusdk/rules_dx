extern crate alloc;

mod locks;
mod pnpm;
mod settings;
mod workspace;

use alloc::collections::{BTreeMap, BTreeSet};
use dx_atomic_fs::path_io;
use dx_import::{Imported, Request, Unmoved};
use dx_lock::{Error, with_tools};

use locks::Locked;
use pnpm::{PNPM_LOCK, Set};
use settings::{Settings, WORKSPACE_YAML};
use workspace::{PACKAGE_JSON, Workspace};

pub use pnpm::Tools;

const BUN_BINARY: &str = "bun.lockb";

fn refused(name: &str, range: &str) -> Option<String> {
    let (protocol, rest) = range.split_once(':')?;
    match protocol {
        "patch" => Some(format!(
            "write its version there, and after the import add the patch to patchedDependencies in {WORKSPACE_YAML}"
        )),
        "portal" => Some(format!("write link:{rest}")),
        "exec" => Some("publish it, or commit it as a folder and use link:".to_owned()),
        "npm" if !settings::is_alias(rest) => Some(format!("write {rest} or npm:{name}@{rest}")),
        _ => None,
    }
}

fn check_ranges(workspace: &Workspace) -> Result<(), Error> {
    let problems: Vec<String> = workspace
        .members
        .values()
        .flat_map(|manifest| {
            manifest.dependencies().filter_map(|(name, range)| {
                let next = refused(name, range)?;
                Some(format!(
                    "{}: pnpm can't read {name} {range}; {next}",
                    manifest.path()
                ))
            })
        })
        .collect();
    if problems.is_empty() {
        Ok(())
    } else {
        Err(Error::new(problems.join("\n")))
    }
}

fn keep_ambiguous<'locked>(
    peers: &mut BTreeMap<String, BTreeMap<String, String>>,
    workspace: &Workspace,
    locked: impl Iterator<Item = &'locked Locked>,
) {
    let mut versions: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for package in locked {
        let _new = versions
            .entry(&package.name)
            .or_default()
            .insert(&package.version);
    }
    for (dir, wanted) in peers.iter_mut() {
        let declared: BTreeSet<&str> = workspace
            .members
            .get(dir)
            .into_iter()
            .flat_map(|manifest| manifest.dependencies().map(|(name, _)| name))
            .collect();
        wanted.retain(|name, _| {
            !declared.contains(name.as_str())
                && versions.get(name.as_str()).is_some_and(|all| all.len() > 1)
        });
    }
    peers.retain(|_, wanted| !wanted.is_empty());
}

fn differences(
    file: &str,
    old: &BTreeSet<Locked>,
    workspace: &Workspace,
    lock: &str,
) -> Result<Vec<Unmoved>, Error> {
    let read = dx_lockfiles::pnpm::lock(lock)
        .map_err(|error| Error::new(format!("{PNPM_LOCK}: {error}")))?
        .unwrap_or_default();
    let mut now: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for package in &read.packages {
        let versions = now.entry(&package.name).or_default();
        versions.extend(package.version.as_deref());
        if package.is_from_registry() {
            let _new = versions.insert(&package.reference);
        }
    }
    let own: BTreeSet<&str> = workspace
        .members
        .values()
        .filter_map(|manifest| manifest.value.get("name")?.as_str())
        .collect();
    let listed = |wanted: &dyn Fn(&Locked) -> bool| {
        let names: BTreeSet<String> = old
            .iter()
            .filter(|package| wanted(package))
            .map(|package| format!("{}@{}", package.name, package.version))
            .collect();
        Vec::from_iter(names).join(", ")
    };
    let changed = listed(
        &|package| match (&package.commit, now.get(package.name.as_str())) {
            (Some(commit), _) => !lock.contains(commit.as_str()),
            (None, Some(versions)) => !versions.contains(package.version.as_str()),
            (None, None) => false,
        },
    );
    let local = listed(&|package| own.contains(package.name.as_str()) && package.commit.is_none());
    let scripts = listed(&|package| {
        package.has_install_script
            && now
                .get(package.name.as_str())
                .is_some_and(|versions| versions.contains(package.version.as_str()))
    });
    Ok([
        (
            changed,
            "locked",
            format!("{PNPM_LOCK} has other versions, so test your project with them"),
        ),
        (
            local,
            "locked",
            "the packages of the repository with these names are used now".to_owned(),
        ),
        (
            scripts,
            "install scripts of",
            format!("list the ones you need under allowBuilds in {WORKSPACE_YAML}"),
        ),
    ]
    .into_iter()
    .filter(|(names, _, _)| !names.is_empty())
    .map(|(names, what, next)| Unmoved {
        file: file.to_owned(),
        line: None,
        next,
        what: format!("{what} {names}"),
    })
    .collect())
}

#[inline]
pub fn import(tools: &Tools, request: &Request) -> Result<Imported, Error> {
    let root = request.root.as_path();
    let mut projects = BTreeMap::new();
    let mut locked = BTreeMap::new();
    let mut peers = BTreeMap::new();
    for file in &request.files {
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
        let _same = projects.insert(dir.to_owned(), file.clone());
        if name == PACKAGE_JSON {
            continue;
        }
        if name == BUN_BINARY {
            let place = if dir.is_empty() { "the root" } else { dir };
            return Err(Error::new(format!(
                "{file} is a binary lock; run `bun install --save-text-lockfile --frozen-lockfile --lockfile-only` in {place}, which writes bun.lock, then delete {file}"
            )));
        }
        let text = workspace::read_optional(root, file)?
            .ok_or_else(|| Error::new(format!("{file} does not exist")))?;
        let _new = locked.insert(file, locks::read(file, &text)?);
        let _replaced = peers.insert(dir.to_owned(), locks::hoisted_peers(file, &text)?);
    }
    let workspace = Workspace::read(root, &projects.keys().cloned().collect())?;
    check_ranges(&workspace)?;
    keep_ambiguous(&mut peers, &workspace, locked.values().flatten());
    let user_npmrc = tools
        .user_npmrc()
        .map(|path| path_io::read_to_string(&path))
        .transpose()
        .map_err(|error| Error::new(error.to_string()))?;
    let settings = Settings::read(root, &workspace, &projects, user_npmrc.as_deref())?;
    let yaml = settings.yaml(&workspace.packages)?;
    let manifest = workspace
        .members
        .get("")
        .map_or_else(|| Ok(String::new()), workspace::for_pnpm)?;
    let set = Set {
        credentials: &settings.credentials,
        manifest: &manifest,
        patches: &settings.patches(),
        peers: &peers,
        settings: &yaml,
        yarn_lock: &locks::yarn_lock(&locked.values().flatten().cloned().collect()),
    };
    let lock = pnpm::import(tools, root, &workspace, &set)?;
    let mut unmoved = settings.unmoved;
    for (file, old) in locked {
        unmoved.extend(differences(file, &old, &workspace, &lock)?);
    }
    Ok(Imported {
        extra: [
            (PNPM_LOCK.to_owned(), lock),
            (WORKSPACE_YAML.to_owned(), yaml),
        ]
        .into(),
        manifest,
        unmoved,
        ..Imported::default()
    })
}

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    const NAME: &str = "javascript_import";
    with_tools(NAME, ["--node", "--pnpm"], args, |[node, pnpm], rest| {
        let tools = Tools::new(node, pnpm);
        dx_import::run_process(NAME, rest, |request| import(&tools, request))
    })
}

#[cfg(test)]
use dx_test_scratch as _;
