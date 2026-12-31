use super::MODULE_FILE;
use super::folders::folders_with;
use super::lookup::{hub_of, lock_of, manifest_of, state_of};
use super::paths::{in_dir, root_match, root_matches};
use super::resolvers::sets_refused;
use super::unread_npm::{UnreadNpm, has_foreign_root_above};
use crate::AdoptError;
use crate::cargo_paths::{cargo_workspace_above, is_vendored};
use crate::dependency_sets::{
    PNPM_WORKSPACE, below_uv_workspace, flutter_pubspec, shares_pnpm_lock,
};
use crate::includes::included_modules;
use crate::module_pin::{parse_error, read_if_exists, read_listed};
use crate::source_tree::SourceTree;
use dx_depcheck::{declares_any, parse_ansible_manifest};
use dx_ecosystems::Ecosystem;
use dx_error::line_at;
use serde_json::Value;
use std::fs;
use std::path::Path;

type Wants = fn(&Path, &str) -> Result<bool, AdoptError>;

const FOLDER_LOCKS: [(&str, Wants); 4] = [
    ("cargo", wants_cargo_folder),
    ("pub", wants_pub_folder),
    ("uv", wants_uv_folder),
    ("npm", wants_pnpm_folder),
];

pub(super) fn package_json(rel: &str, text: &str) -> Result<Value, AdoptError> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| parse_error(rel, Some(error.line()))(error))
}

pub(super) fn declares_dependency(root: &Path, rel: &str) -> Result<bool, AdoptError> {
    read_listed(root, rel)?.map_or(Ok(false), |text| {
        package_json(rel, &text).map(|json| lists_dependency(&json))
    })
}

pub(super) fn npm_folder_takes_hub(root: &Path, dir: &str) -> Result<bool, AdoptError> {
    if declares_dependency(root, &in_dir(dir, manifest_of("npm")?))? {
        return Ok(true);
    }
    let lock = in_dir(dir, lock_of("npm")?);
    let Some(text) = read_if_exists(root, &lock)? else {
        return Ok(false);
    };
    let parsed =
        dx_lockfiles::pnpm::lock(&text).map_err(|error| parse_error(&lock, error.line())(error))?;
    Ok(parsed.is_some())
}

pub(super) fn foreign_npm_locks(root: &Path, dir: &str) -> Vec<String> {
    dx_ecosystems::unmanaged_lockfiles()
        .filter(|(_, registry)| *registry == "npm")
        .map(|(lock, _)| in_dir(dir, lock))
        .filter(|lock| root.join(lock).exists())
        .collect()
}

pub(super) fn lists_dependency(json: &Value) -> bool {
    [
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
    ]
    .iter()
    .any(|table| {
        json.get(table)
            .and_then(|deps| deps.as_object())
            .is_some_and(|deps| !deps.is_empty())
    })
}

fn pubspec_declares_dependency(path: &Path) -> bool {
    !dx_depcheck::parse_dart_manifest_packages(path).is_ok_and(|deps| deps.is_empty())
}

fn may_declare_dependency(ecosystem: &str, path: &Path) -> bool {
    if ecosystem == "ansible" {
        return !fs::read_to_string(path)
            .is_ok_and(|text| parse_ansible_manifest(&text).is_ok_and(|deps| deps.is_empty()));
    }
    Ecosystem::parse(ecosystem).is_none_or(|known| declares_any(known, path).unwrap_or(true))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnlockedManifest {
    pub dir: String,
    pub manifest: &'static str,
}

impl UnlockedManifest {
    #[must_use]
    #[inline]
    pub fn beside(&self, file: &str) -> String {
        in_dir(&self.dir, file)
    }

    #[must_use]
    #[inline]
    pub fn path(&self) -> String {
        self.beside(self.manifest)
    }
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct Unlocked {
    pub manifests: Vec<UnlockedManifest>,
    pub notes: Vec<String>,
}

#[inline]
pub fn unlocked_manifests(tree: &SourceTree) -> Result<Unlocked, AdoptError> {
    let root = tree.root();
    let mut found = Unlocked {
        manifests: unlocked_at_root(root)?
            .into_iter()
            .map(|manifest| UnlockedManifest {
                dir: String::new(),
                manifest,
            })
            .collect(),
        notes: Vec::new(),
    };
    if !root.join(MODULE_FILE).is_file() {
        return Ok(found);
    }
    let listing = tree
        .listing()
        .map_err(|error| AdoptError::path_io(root, &error))?;
    let mut npm = UnreadNpm::default();
    if !wants_pnpm_lock(root, "")?
        && let Err(error) = npm.add(root, "")
    {
        found
            .notes
            .push(format!("{error}; {} not created", lock_of("npm")?));
    }
    for (ecosystem, wants) in FOLDER_LOCKS {
        let manifest = manifest_of(ecosystem)?;
        for dir in folders_with(root, &listing, manifest, manifest)? {
            if dir.is_empty() || (ecosystem == "pub" && has_declared_set(tree, ecosystem, &dir)?) {
                continue;
            }
            let wanted = wants(root, &dir).and_then(|wanted| {
                if !wanted && ecosystem == "npm" {
                    npm.add(root, &dir)?;
                }
                Ok(wanted)
            });
            match wanted {
                Ok(true) => found.manifests.push(UnlockedManifest { dir, manifest }),
                Ok(false) => {}
                Err(error) => found.notes.push(format!(
                    "{error}; {} not created",
                    in_dir(&dir, lock_of(ecosystem)?)
                )),
            }
        }
    }
    found.notes.extend(npm.notes(root)?);
    Ok(found)
}

fn has_declared_set(tree: &SourceTree, ecosystem: &str, dir: &str) -> Result<bool, AdoptError> {
    let registry = tree
        .dependency_sets()
        .map_err(|error| sets_refused(&error))?;
    Ok(registry
        .iter()
        .flat_map(|found| &found.sets)
        .any(|set| set.ecosystem.name() == ecosystem && set.dir() == dir))
}

fn lacks_cargo_lock(root: &Path, dir: &str) -> Result<bool, AdoptError> {
    Ok(
        fs::metadata(root.join(in_dir(dir, lock_of("cargo")?)))
            .map_or(true, |meta| meta.len() == 0),
    )
}

fn wants_cargo_folder(root: &Path, dir: &str) -> Result<bool, AdoptError> {
    if !lacks_cargo_lock(root, dir)? || is_vendored(root, dir) {
        return Ok(false);
    }
    let manifest = in_dir(dir, manifest_of("cargo")?);
    let Some(table) = read_listed(root, &manifest)?.and_then(|text| text.parse().ok()) else {
        return Ok(false);
    };
    let resolves =
        lists_cargo_members(&table) || may_declare_dependency("cargo", &root.join(&manifest));
    Ok(resolves && cargo_workspace_above(root, dir)?.is_none())
}

fn lists_cargo_members(table: &toml::Table) -> bool {
    table
        .get("workspace")
        .and_then(|workspace| workspace.get("members")?.as_array())
        .is_some_and(|members| !members.is_empty())
}

fn wants_pub_folder(root: &Path, dir: &str) -> Result<bool, AdoptError> {
    if root.join(in_dir(dir, lock_of("pub")?)).exists() {
        return Ok(false);
    }
    let manifest = in_dir(dir, manifest_of("pub")?);
    let Some(text) = read_listed(root, &manifest)? else {
        return Ok(false);
    };
    if text
        .lines()
        .any(|line| line.trim_end() == "resolution: workspace")
    {
        return Ok(false);
    }
    let declares = dx_depcheck::parse_dart_manifest_packages(&root.join(&manifest))
        .is_ok_and(|deps| !deps.is_empty());
    Ok(declares || flutter_pubspec(root, &manifest).map_err(|error| sets_refused(&error))?)
}

fn wants_uv_folder(root: &Path, dir: &str) -> Result<bool, AdoptError> {
    Ok(wants_uv_lock(root, dir)?
        && !below_uv_workspace(root, dir).map_err(|error| sets_refused(&error))?)
}

fn wants_pnpm_folder(root: &Path, dir: &str) -> Result<bool, AdoptError> {
    Ok(wants_pnpm_lock(root, dir)?
        && !shares_pnpm_lock(root, dir).map_err(|error| sets_refused(&error))?)
}

fn unlocked_at_root(root: &Path) -> Result<Vec<&'static str>, AdoptError> {
    let mut out = Vec::new();
    if root.join(manifest_of("cargo")?).is_file() && lacks_cargo_lock(root, "")? {
        out.push(manifest_of("cargo")?);
    }
    if wants_uv_lock(root, "")? {
        out.push(manifest_of("uv")?);
    }
    if wants_pnpm_lock(root, "")? {
        out.push(manifest_of("npm")?);
    }
    for hub in dx_families::hubs() {
        if hub.resolver.is_some()
            && matches!(root_match(root, lock_of(&hub.ecosystem)?), Ok(None))
            && wants_resolver_lock(root, &hub.ecosystem)?
        {
            out.push(manifest_of(&hub.ecosystem)?);
        }
    }
    Ok(out)
}

fn wants_resolver_lock(root: &Path, ecosystem: &str) -> Result<bool, AdoptError> {
    let manifests = match root_matches(root, manifest_of(ecosystem)?) {
        Ok(found) if found.is_empty() => return Ok(false),
        Ok(found) => found,
        Err(_) => return Ok(true),
    };
    let declares = |test: fn(&str, &Path) -> bool| {
        manifests
            .iter()
            .any(|manifest| test(ecosystem, &root.join(manifest)))
    };
    Ok(match ecosystem {
        "maven" => true,
        "cabal" => !binds_extension(root, ecosystem)?,
        "pub" => {
            declares(|_, path| pubspec_declares_dependency(path))
                || flutter_pubspec(root, manifest_of(ecosystem)?)
                    .map_err(|error| sets_refused(&error))?
        }
        "hex" => {
            (has_state(root, ecosystem)? || declares(may_declare_dependency))
                && unsupported_mix_lock(root)?.is_none()
                && !binds_extension(root, ecosystem)?
        }
        "terraform" => {
            !terraform_lock::read_requirements(root).is_ok_and(|wanted| wanted.is_empty())
                && !binds_extension(root, ecosystem)?
        }
        "cpan" | "opam" => {
            (has_state(root, ecosystem)? || declares(may_declare_dependency))
                && !binds_extension(root, ecosystem)?
        }
        _ => declares(may_declare_dependency) && !binds_extension(root, ecosystem)?,
    })
}

fn has_state(root: &Path, ecosystem: &str) -> Result<bool, AdoptError> {
    Ok(!matches!(root_match(root, state_of(ecosystem)?), Ok(None)))
}

fn binds_extension(root: &Path, ecosystem: &str) -> Result<bool, AdoptError> {
    let Some(text) = read_if_exists(root, MODULE_FILE)? else {
        return Ok(false);
    };
    let hub = hub_of(ecosystem)?;
    Ok(included_modules(root, &text)?.iter().any(|file| {
        !file
            .hub_bindings(&hub.extension, hub.extension_name())
            .is_empty()
    }))
}

pub(super) fn unsupported_mix_lock(root: &Path) -> Result<Option<String>, AdoptError> {
    let state = state_of("hex")?;
    Ok(read_if_exists(root, state)?
        .and_then(|text| elixir_lock::unsupported_mix_entry(&text))
        .map(|reason| format!("{state}: {reason}")))
}

fn wants_uv_lock(root: &Path, dir: &str) -> Result<bool, AdoptError> {
    if root.join(in_dir(dir, lock_of("uv")?)).exists() {
        return Ok(false);
    }
    let manifest = in_dir(dir, manifest_of("uv")?);
    let Some(text) = read_if_exists(root, &manifest)? else {
        return Ok(false);
    };
    let table = text.parse::<toml::Table>().map_err(|error| {
        let line = error.span().map(|span| line_at(&text, span.start));
        parse_error(&manifest, line)(error)
    })?;
    let other = table
        .get("tool")
        .and_then(|tool| tool.as_table())
        .is_some_and(|tool| tool.contains_key("poetry") || tool.contains_key("pdm"));
    Ok(table.contains_key("project") && !other)
}

fn wants_pnpm_lock(root: &Path, dir: &str) -> Result<bool, AdoptError> {
    if root.join(in_dir(dir, lock_of("npm")?)).exists() || !foreign_npm_locks(root, dir).is_empty()
    {
        return Ok(false);
    }
    let manifest = in_dir(dir, manifest_of("npm")?);
    let Some(text) = read_listed(root, &manifest)? else {
        return Ok(false);
    };
    if root.join(in_dir(dir, PNPM_WORKSPACE)).is_file() {
        return Ok(true);
    }
    let json = match package_json(&manifest, &text) {
        Ok(json) => json,
        Err(error) if text.contains("pnpm@") => return Err(error),
        Err(_) => return Ok(false),
    };
    if !lists_dependency(&json) {
        return Ok(false);
    }
    Ok(match json.get("packageManager").and_then(Value::as_str) {
        Some(manager) => manager.starts_with("pnpm@"),
        None => {
            json.get("workspaces").is_none()
                && !has_foreign_root_above(root, dir)?
                && !has_other_manager_above(root, dir)?
        }
    })
}

fn has_other_manager_above(root: &Path, dir: &str) -> Result<bool, AdoptError> {
    let mut above = dir;
    while !above.is_empty() {
        above = above.rsplit_once('/').map_or("", |(parent, _)| parent);
        let manifest = in_dir(above, manifest_of("npm")?);
        if let Some(text) = read_listed(root, &manifest)?
            && package_json(&manifest, &text)?
                .get("packageManager")
                .and_then(Value::as_str)
                .is_some_and(|manager| !manager.starts_with("pnpm@"))
        {
            return Ok(true);
        }
    }
    Ok(false)
}
