use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;

use crate::{
    CURRENT_LINK_NAME, CURRENT_STAGE_NAME, ENVIRONMENT_LINK_NAME, GENERATED_LINK_NAME,
    GenerationId, SETUPS_DIR_NAME, is_layout_target,
};

use crate::prune::Failure;
use crate::prune::apply::Claims;
use crate::prune::planning::{GenerationView, PruneInputs, PrunePlan, plan_prune};
use crate::prune::records::{SetupRecordView, validate_record};
use dx_atomic_fs::lease::GenerationUse;
use dx_atomic_fs::path_io::if_exists;
use dx_path::host::Os;
use dx_path::state;

#[derive(Debug, Default)]
pub struct CollectedInventory {
    pub active_generation_hexes: Vec<String>,
    pub active_setup_hexes: Vec<String>,
    pub claims: Claims,
    pub current_hex: Option<String>,
    pub generations: Vec<GenerationView>,
    pub observation_unknown: bool,
    pub previous_hex: Option<String>,
    pub records: Vec<SetupRecordView>,
    pub unmanaged_names: Vec<String>,
}

impl CollectedInventory {
    #[must_use]
    #[inline]
    pub fn plan(&self) -> PrunePlan {
        plan_prune(self.prune_inputs())
    }

    #[must_use]
    #[inline]
    pub fn prune_inputs(&self) -> PruneInputs<'_> {
        PruneInputs {
            active_generation_hexes: &self.active_generation_hexes,
            active_setup_hexes: &self.active_setup_hexes,
            current_hex: self.current_hex.as_deref(),
            generations: &self.generations,
            observation_unknown: self.observation_unknown,
            previous_hex: self.previous_hex.as_deref(),
            records: &self.records,
            unmanaged_names: &self.unmanaged_names,
        }
    }
}

fn entry_names(dir: &Path) -> Result<Vec<String>, Failure> {
    match fs::metadata(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(Failure::Install {
                reason: format!("cannot list {}: {error}", dir.display()),
            });
        }
        Ok(meta) if !meta.is_dir() => {
            return Err(Failure::Install {
                reason: format!("{} is not a directory", dir.display()),
            });
        }
        Ok(_) => {}
    }
    let mut names = Vec::new();
    for item in walkdir::WalkDir::new(dir).max_depth(1).min_depth(1) {
        let entry = item.map_err(|error| Failure::Install {
            reason: format!("cannot list {}: {error}", dir.display()),
        })?;
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

fn generation_hex_from_link_target(target: &Path) -> Option<String> {
    target
        .file_name()
        .and_then(OsStr::to_str)
        .filter(|text| GenerationId::new(text).is_ok())
        .map(str::to_owned)
}

fn linked_generation(link: &Path) -> Result<Option<String>, Failure> {
    let unread = |error: io::Error| Failure::Install {
        reason: format!("cannot read {}: {error}", link.display()),
    };
    let found = if_exists(fs::symlink_metadata(link)).map_err(unread)?;
    if !found.is_some_and(|meta| meta.file_type().is_symlink()) {
        return Ok(None);
    }
    let target = fs::read_link(link).map_err(unread)?;
    Ok(generation_hex_from_link_target(&target))
}

#[inline]
pub fn collect_inventory(
    workspace_root: &Path,
    active_setup_hexes: &[String],
    active_generation_hexes: &[String],
) -> Result<CollectedInventory, Failure> {
    if !workspace_root.is_dir() {
        return Err(Failure::WorkspaceRoot {
            path: workspace_root.to_path_buf(),
        });
    }
    let dx_dir = state::local_dir(workspace_root);
    let setups_dir = dx_dir.join(SETUPS_DIR_NAME);
    let mut inventory = CollectedInventory {
        active_generation_hexes: active_generation_hexes.to_vec(),
        active_setup_hexes: active_setup_hexes.to_vec(),
        ..CollectedInventory::default()
    };

    let current_link = setups_dir.join(CURRENT_LINK_NAME);
    match fs::symlink_metadata(&current_link) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(Failure::CurrentInvalid {
                reason: format!("cannot inspect {}: {err}", current_link.display()),
            });
        }
        Ok(meta) => {
            if !meta.file_type().is_symlink() {
                return Err(Failure::CurrentInvalid {
                    reason: format!(
                        "{} is not a symlink; refusing to adopt foreign state",
                        current_link.display()
                    ),
                });
            }
            let target = fs::read_link(&current_link).map_err(|error| Failure::CurrentInvalid {
                reason: format!("cannot read {}: {error}", current_link.display()),
            })?;
            let hex = target
                .file_name()
                .and_then(OsStr::to_str)
                .unwrap_or_default()
                .to_owned();
            if GenerationId::new(&hex).is_err()
                || !is_layout_target(&target, &setups_dir, &hex, Os::host())
            {
                return Err(Failure::CurrentInvalid {
                    reason: format!(
                        "{} points at \"{}\", want a setup digest beside it; refusing foreign or digest-spoofed state",
                        current_link.display(),
                        target.as_os_str().as_encoded_bytes().escape_ascii()
                    ),
                });
            }
            inventory.current_hex = Some(hex);
        }
    }

    for name in entry_names(&setups_dir)? {
        if name == CURRENT_LINK_NAME || name == CURRENT_STAGE_NAME {
            continue;
        }
        if GenerationId::new(&name).is_err() {
            inventory.unmanaged_names.push(name);
            continue;
        }
        let record = setups_dir.join(&name);
        let environment = linked_generation(&record.join(ENVIRONMENT_LINK_NAME))?;
        let generated = linked_generation(&record.join(GENERATED_LINK_NAME))?;
        match (environment, generated) {
            (Some(environment_hex), Some(generated_hex)) => {
                match validate_record(&name, &environment_hex, &generated_hex) {
                    Ok(view) => inventory.records.push(view),
                    Err(_) => inventory.unmanaged_names.push(name),
                }
            }
            _ => inventory.unmanaged_names.push(name),
        }
    }

    for kind in [GenerationUse::Environment, GenerationUse::Generated] {
        let dir = dx_dir.join(kind.dir_name());
        for name in entry_names(&dir)? {
            if GenerationId::new(&name).is_ok() {
                inventory
                    .generations
                    .push(GenerationView { hex: name, kind });
            } else {
                inventory.unmanaged_names.push(name);
            }
        }
    }

    inventory
        .records
        .sort_by(|left, right| left.hex.cmp(&right.hex));
    inventory.generations.sort_by(|left, right| {
        left.kind
            .dir_name()
            .cmp(right.kind.dir_name())
            .then_with(|| left.hex.cmp(&right.hex))
    });
    inventory.unmanaged_names.sort();
    inventory.unmanaged_names.dedup();
    Ok(inventory)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prune::fixtures::{
        digest, pair_env_gen, setup_pair, two_record_workspace, workspace_of,
    };
    use std::collections::BTreeSet;

    fn link_dir(target: &Path, link: &Path) {
        dx_os_sys_core::fs::link_dir(target, link).expect("stage test link");
    }

    #[test]
    fn inventory_validates_records_and_flags_unmanaged() {
        let scratch = {
            let made = dx_test_scratch::tempdir("dx-prune-test-inventory-");
            fs::create_dir_all(made.path().join("ws")).expect("create workspace");
            made
        };
        let root = scratch.path().to_path_buf();
        let (workspace, stale_hex, current_hex) = two_record_workspace(&root);
        let dx_dir = state::local_dir(&workspace);
        fs::create_dir_all(dx_dir.join("environments").join("latest")).expect("unmanaged gen");
        fs::create_dir_all(dx_dir.join("generated").join("not-hex")).expect("unmanaged gen");
        fs::create_dir_all(dx_dir.join("setups").join("scratch")).expect("unmanaged record");
        link_dir(
            Path::new(&stale_hex),
            &dx_dir.join(SETUPS_DIR_NAME).join(CURRENT_STAGE_NAME),
        );
        let (spoofed_hex, _, _) = pair_env_gen('5', '6');
        let spoofed = dx_dir.join("setups").join(&spoofed_hex);
        fs::create_dir_all(&spoofed).expect("spoof record");
        link_dir(
            Path::new(&format!("../../environments/{}/", digest('1'))),
            &spoofed.join("environment"),
        );
        link_dir(
            Path::new(&format!("../../generated/{}/", digest('2'))),
            &spoofed.join("generated"),
        );

        let inventory = collect_inventory(&workspace, &[], &[]).expect("collect");
        assert_eq!(inventory.current_hex, Some(current_hex.clone()));
        let hexes: Vec<&str> = inventory
            .records
            .iter()
            .map(|record| record.hex.as_str())
            .collect();
        assert!(hexes.contains(&stale_hex.as_str()));
        assert!(hexes.contains(&current_hex.as_str()));
        assert!(!hexes.contains(&spoofed_hex.as_str()));
        assert_eq!(inventory.generations.len(), 4);
        assert_eq!(
            inventory
                .unmanaged_names
                .iter()
                .map(String::as_str)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from(["latest", "not-hex", "scratch", spoofed_hex.as_str()]),
            "the pointer and its leftover stage are managed"
        );
        let plan = inventory.plan();
        assert!(!plan.prune_setup_records.contains(&spoofed_hex));
        assert!(
            !plan
                .prune_generations
                .iter()
                .any(|generation| generation.hex == "latest" || generation.hex == "not-hex")
        );
        dx_atomic_fs::discard_dir(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_record_that_cannot_be_read_is_an_error_naming_it() {
        let scratch = dx_test_scratch::tempdir("dx-prune-test-unreadable-");
        fs::create_dir_all(workspace_of(scratch.path())).expect("workspace");
        let (workspace, stale_hex, _current) = two_record_workspace(scratch.path());
        let record = state::local_dir(&workspace)
            .join(SETUPS_DIR_NAME)
            .join(&stale_hex);
        fs::remove_dir_all(&record).expect("remove record");
        std::os::unix::fs::symlink(&stale_hex, &record).expect("link to itself");
        let error = collect_inventory(&workspace, &[], &[]).expect_err("unreadable record");
        assert!(
            error.to_string().contains(&record.display().to_string()),
            "{error}"
        );
    }

    #[test]
    fn generation_root_that_is_a_file_is_an_error() {
        let scratch = dx_test_scratch::tempdir("dx-prune-test-file-root-");
        let workspace = workspace_of(scratch.path());
        let dx_dir = state::local_dir(&workspace);
        fs::create_dir_all(&dx_dir).expect("dx dir");
        fs::write(dx_dir.join("environments"), "not a directory").expect("file root");
        assert!(matches!(
            collect_inventory(&workspace, &[], &[]),
            Err(Failure::Install { reason: _reason })
        ));
    }

    #[test]
    fn an_absolute_current_pointer_beside_itself_is_the_selection() {
        let scratch = dx_test_scratch::tempdir("dx-prune-test-pointer-absolute-");
        let workspace = workspace_of(scratch.path());
        fs::create_dir_all(&workspace).expect("workspace");
        crate::prune::fixtures::commit(&workspace, &setup_pair('1', '2'), "commit");
        let (hex, _, _) = pair_env_gen('1', '2');
        let setups = state::local_dir(&workspace).join("setups");
        let current = setups.join("current");
        dx_test_scratch::remove_directory_link(&current).expect("remove pointer");
        link_dir(&setups.join(&hex), &current);
        let inventory = collect_inventory(&workspace, &[], &[]).expect("collect");
        assert_eq!(inventory.current_hex, Some(hex));
    }

    #[test]
    fn current_pointer_outside_setups_is_refused() {
        let scratch = dx_test_scratch::tempdir("dx-prune-test-pointer-outside-");
        let workspace = workspace_of(scratch.path());
        fs::create_dir_all(&workspace).expect("workspace");
        crate::prune::fixtures::commit(&workspace, &setup_pair('1', '2'), "commit");
        let (hex, _, _) = pair_env_gen('1', '2');
        let foreign = scratch.path().join("foreign").join(&hex);
        fs::create_dir_all(&foreign).expect("foreign record");
        let current = state::local_dir(&workspace).join("setups").join("current");
        dx_test_scratch::remove_directory_link(&current).expect("remove pointer");
        link_dir(&foreign, &current);
        assert!(matches!(
            collect_inventory(&workspace, &[], &[]),
            Err(Failure::CurrentInvalid { reason: _reason })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn spoofed_current_pointer_escapes_its_target() {
        let scratch = dx_test_scratch::tempdir("dx-prune-test-pointer-escape-");
        let workspace = workspace_of(scratch.path());
        fs::create_dir_all(&workspace).expect("workspace");
        crate::prune::fixtures::commit(&workspace, &setup_pair('1', '2'), "commit");
        let current = state::local_dir(&workspace).join("setups").join("current");
        dx_test_scratch::remove_directory_link(&current).expect("remove pointer");
        std::os::unix::fs::symlink("evil\n\x1b[31m\"", &current).expect("spoof pointer");
        let Err(Failure::CurrentInvalid { reason }) = collect_inventory(&workspace, &[], &[])
        else {
            panic!("a spoofed pointer must be refused");
        };
        assert!(
            reason.contains(r#"points at "evil\n\x1b[31m\"", want"#),
            "{reason}"
        );
    }

    #[test]
    fn distinct_non_utf8_names_stay_distinct() {
        let scratch = dx_test_scratch::tempdir("dx-prune-test-non-utf8-");
        let workspace = workspace_of(scratch.path());
        let environments = state::local_dir(&workspace).join("environments");
        fs::create_dir_all(&environments).expect("environments");
        let made = ["a", "b"].map(|prefix| {
            dx_test_scratch::create_non_utf8(&environments, prefix, "", |path| {
                fs::create_dir_all(path)
            })
            .expect("odd name")
        });
        let inventory = collect_inventory(&workspace, &[], &[]).expect("collect");
        assert_eq!(inventory.unmanaged_names.len(), made.len());
    }
}
