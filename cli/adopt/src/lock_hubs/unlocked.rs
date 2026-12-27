use super::folders::folders_with;
use super::lookup::{hub_of, lock_of, manifest_of, state_of};
use super::paths::{in_dir, root_match, root_matches};
use super::resolvers::sets_refused;
use super::{MODULE_FILE, RESOLVER_LOCKS};
use crate::AdoptError;
use crate::dependency_sets::{PNPM_WORKSPACE, below_uv_workspace, shares_pnpm_lock};
use crate::includes::included_modules;
use crate::module_pin::{parse_error, read_if_exists, read_listed};
use crate::source_tree::SourceTree;
use dx_depcheck::declares_any;
use dx_ecosystems::Ecosystem;
use dx_error::line_at;
use serde_json::Value;
use std::fs;
use std::path::Path;

type Wants = fn(&Path, &str) -> Result<bool, AdoptError>;

const FOLDER_LOCKS: [(&str, Wants); 2] = [("uv", wants_uv_folder), ("npm", wants_pnpm_folder)];

pub(super) fn package_json(rel: &str, text: &str) -> Result<Value, AdoptError> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| parse_error(rel, Some(error.line()))(error))
}

pub(super) fn declares_dependency(root: &Path, rel: &str) -> Result<bool, AdoptError> {
    read_listed(root, rel)?.map_or(Ok(false), |text| {
        package_json(rel, &text).map(|json| lists_dependency(&json))
    })
}

fn lists_dependency(json: &Value) -> bool {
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
    for (ecosystem, wants) in FOLDER_LOCKS {
        let manifest = manifest_of(ecosystem)?;
        for dir in folders_with(root, &listing, manifest, manifest)? {
            if dir.is_empty() {
                continue;
            }
            match wants(root, &dir) {
                Ok(true) => found.manifests.push(UnlockedManifest { dir, manifest }),
                Ok(false) => {}
                Err(error) => found.notes.push(format!(
                    "{error}; {} not created",
                    in_dir(&dir, lock_of(ecosystem)?)
                )),
            }
        }
    }
    Ok(found)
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
    let cargo_lock = fs::metadata(root.join(lock_of("cargo")?));
    if root.join(manifest_of("cargo")?).is_file() && cargo_lock.map_or(true, |meta| meta.len() == 0)
    {
        out.push(manifest_of("cargo")?);
    }
    if wants_uv_lock(root, "")? {
        out.push(manifest_of("uv")?);
    }
    if wants_pnpm_lock(root, "")? {
        out.push(manifest_of("npm")?);
    }
    for ecosystem in RESOLVER_LOCKS {
        let needs_lock = match root_matches(root, manifest_of(ecosystem)?) {
            Ok(manifests) if manifests.is_empty() => false,
            Ok(manifests) => match ecosystem {
                "cabal" => !binds_extension(root, ecosystem)?,
                "hex" => wants_hex_lock(root)?,
                "fpm" | "opam" | "powershell" | "zig" => {
                    manifests
                        .iter()
                        .any(|manifest| may_declare_dependency(ecosystem, &root.join(manifest)))
                        && !binds_extension(root, ecosystem)?
                }
                "pub" => manifests
                    .iter()
                    .any(|manifest| pubspec_declares_dependency(&root.join(manifest))),
                _ => true,
            },
            Err(_) => true,
        };
        if needs_lock && matches!(root_match(root, lock_of(ecosystem)?), Ok(None)) {
            out.push(manifest_of(ecosystem)?);
        }
    }
    Ok(out)
}

fn wants_hex_lock(root: &Path) -> Result<bool, AdoptError> {
    if matches!(root_match(root, state_of("hex")?), Ok(None))
        || unsupported_mix_lock(root)?.is_some()
    {
        return Ok(false);
    }
    Ok(!binds_extension(root, "hex")?)
}

fn binds_extension(root: &Path, ecosystem: &str) -> Result<bool, AdoptError> {
    let Some(text) = read_if_exists(root, MODULE_FILE)? else {
        return Ok(false);
    };
    let hub = hub_of(ecosystem)?;
    Ok(included_modules(root, &text)?
        .iter()
        .any(|file| !file.hub_bindings(&hub.extension, &hub.ecosystem).is_empty()))
}

pub(super) fn unsupported_mix_lock(root: &Path) -> Result<Option<String>, AdoptError> {
    let state = state_of("hex")?;
    Ok(fs::read_to_string(root.join(state))
        .ok()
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
    let locked = dx_ecosystems::unmanaged_lockfiles()
        .filter_map(|(lock, registry)| (registry == "npm").then_some(lock))
        .chain([lock_of("npm")?])
        .any(|lock| root.join(in_dir(dir, lock)).exists());
    if locked {
        return Ok(false);
    }
    let manifest = in_dir(dir, manifest_of("npm")?);
    let Some(text) = read_listed(root, &manifest)? else {
        return Ok(false);
    };
    if root.join(in_dir(dir, PNPM_WORKSPACE)).is_file() {
        return Ok(true);
    }
    if !text.contains("pnpm@") {
        return Ok(false);
    }
    let json = package_json(&manifest, &text)?;
    let declared = json
        .get("packageManager")
        .and_then(Value::as_str)
        .is_some_and(|manager| manager.starts_with("pnpm@"));
    Ok(declared && lists_dependency(&json))
}
