use super::lookup::{lock_of, manifest_of};
use super::paths::in_dir;
use super::resolvers::sets_refused;
use super::unlocked::{foreign_npm_locks, lists_dependency, names_pnpm, package_json};
use crate::AdoptError;
use crate::dependency_sets::{PNPM_WORKSPACE, PnpmLayout, pnpm_layout, shares_pnpm_lock};
use crate::module_pin::read_listed;
use std::path::Path;

#[derive(Default)]
pub(super) struct UnreadNpm {
    foreign: Vec<String>,
    outside: Vec<String>,
    without_manager: Vec<String>,
}

impl UnreadNpm {
    pub(super) fn add(&mut self, root: &Path, dir: &str) -> Result<(), AdoptError> {
        if root.join(in_dir(dir, lock_of("npm")?)).exists() {
            return Ok(());
        }
        let manifest = in_dir(dir, manifest_of("npm")?);
        let Some(text) = read_listed(root, &manifest)? else {
            return Ok(());
        };
        let json = package_json(&manifest, &text)?;
        let has_members = json.get("workspaces").is_some();
        if !lists_dependency(&json) && !has_members {
            return Ok(());
        }
        let is_outside =
            !dir.is_empty() && shares_pnpm_lock(root, dir).map_err(|error| sets_refused(&error))?;
        if is_outside {
            let layout = pnpm_layout(root, dir).map_err(|error| sets_refused(&error))?;
            if layout == PnpmLayout::Outside {
                self.outside.push(manifest);
            }
            return Ok(());
        }
        let locks = foreign_npm_locks(root, dir);
        if !locks.is_empty() {
            self.foreign.extend(locks);
        } else if has_members {
            self.foreign.push(manifest);
        } else if !has_foreign_root_above(root, dir)? {
            self.without_manager.push(manifest);
        }
        Ok(())
    }

    pub(super) fn notes(self, root: &Path) -> Result<Vec<String>, AdoptError> {
        let lock = lock_of("npm")?;
        let import = if root.join(lock).exists() {
            "Run `pnpm import` in its folder".to_owned()
        } else {
            "Run `dx init --apply` to make that file".to_owned()
        };
        Ok([
            (
                self.foreign,
                format!("not used, because dx installs npm packages from {lock}. {import}"),
            ),
            (
                self.outside,
                format!(
                    "no {lock}, and the {PNPM_WORKSPACE} above does not list the folder. Add it to `packages` there and run `pnpm install --lockfile-only`, or put a {PNPM_WORKSPACE} in the folder and run `dx generate --apply`"
                ),
            ),
            (
                self.without_manager,
                format!(
                    "no {lock}. Set `packageManager` to `pnpm@<version>` there, then run `dx generate --apply`"
                ),
            ),
        ]
        .into_iter()
        .filter(|(paths, _)| !paths.is_empty())
        .map(|(paths, reason)| format!("{}: {reason}", paths.join(", ")))
        .collect())
    }
}

pub(super) fn has_foreign_root_above(root: &Path, dir: &str) -> Result<bool, AdoptError> {
    let mut above = dir;
    while !above.is_empty() {
        above = above.rsplit_once('/').map_or("", |(parent, _)| parent);
        if !foreign_npm_locks(root, above).is_empty() {
            return Ok(true);
        }
        let manifest = in_dir(above, manifest_of("npm")?);
        if let Some(text) = read_listed(root, &manifest)? {
            let json = package_json(&manifest, &text)?;
            let other_manager = json.get("packageManager").is_some() && !names_pnpm(&json);
            if other_manager || json.get("workspaces").is_some() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
