use dx_error::DxError;
use dx_update::backend::StagedRun;
use std::collections::BTreeMap;

pub(super) struct Scratch(pub(super) std::path::PathBuf);

impl Scratch {
    pub(super) fn create(label: &str) -> std::io::Result<Self> {
        let safe: String = label
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let prefix = format!("dx-staged-{safe}-");
        let mut builder = tempfile::Builder::new();
        builder.prefix(&prefix);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let scratch = Self(builder.tempdir()?.keep());
        std::fs::create_dir_all(scratch.0.join("out"))?;
        Ok(scratch)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        remove_tree(&self.0);
    }
}

fn open_up(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            let mut permissions = meta.permissions();
            #[expect(
                clippy::permissions_set_readonly_false,
                reason = "the directory must be writable to be removed"
            )]
            permissions.set_readonly(false);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                permissions.set_mode(0o700);
            }
            if let Err(error) = std::fs::set_permissions(&path, permissions) {
                tracing::info!(%error, path = %path.display(), "cannot make writable");
            }
            open_up(&path);
        }
    }
}

fn remove_tree(dir: &std::path::Path) {
    if std::fs::remove_dir_all(dir).is_ok() {
        return;
    }
    if let Ok(meta) = std::fs::metadata(dir)
        && let Err(error) = std::fs::set_permissions(dir, meta.permissions())
    {
        tracing::info!(%error, path = %dir.display(), "cannot reset permissions");
    }
    open_up(dir);
    dx_atomic_fs::discard_dir(dir);
}

pub(super) fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

pub(super) struct ToolRun {
    pub(super) launched: std::io::Result<dx_process::ChildStatus>,
    pub(super) wrote: Option<Vec<String>>,
}

pub(super) enum StagedError {
    Failed {
        message: String,
        code: Option<&'static str>,
    },
    Exit(i32),
}

pub(super) type LaunchTool<'a> =
    dyn FnMut(&[String], &[(String, String)]) -> Result<ToolRun, i32> + 'a;

pub(super) type Differing = (String, Vec<u8>);

pub(super) fn run_staged_core(
    run: &StagedRun,
    workspace: &std::path::Path,
    name: &str,
    verb: &str,
    launch: &mut LaunchTool<'_>,
) -> Result<Vec<Differing>, StagedError> {
    macro_rules! fail {
        ($($arg:tt)*) => {
            return Err(StagedError::Failed {
                message: format!("failed to {verb} {name}: {}", format!($($arg)*)),
                code: None,
            })
        };
    }

    let scratch = match Scratch::create(name) {
        Ok(scratch) => scratch,
        Err(error) => fail!("cannot create scratch directory: {error}"),
    };
    let staged_inputs = match stage_inputs(run, workspace, &scratch.0) {
        Ok(staged) => staged,
        Err(error) => fail!("{error}"),
    };
    let argv = match run.argv(&scratch.0) {
        Ok(argv) => argv,
        Err(error) => fail!("{error}"),
    };
    let ran = launch(&argv, &run.env(&scratch.0)).map_err(StagedError::Exit)?;
    if let Some(wrote) = ran.wrote {
        return Err(StagedError::Failed {
            message: format!(
                "failed to {verb} {name}: check_wrote: {} (restored); {} must only write into its scratch output folder",
                wrote.join(", "),
                run.tool_name()
            ),
            code: Some("check_wrote"),
        });
    }
    match ran.launched {
        Err(error) => fail!("failed to launch updater: {error}"),
        Ok(status) => match status.code {
            Some(0) => {}
            Some(code) => fail!("updater exited {code}"),
            None => fail!("updater terminated by signal"),
        },
    }
    let mut generated = match read_generated(&scratch.0) {
        Ok(generated) => generated,
        Err(error) => fail!("{error}"),
    };
    let declared: BTreeMap<&str, &String> = run
        .outputs
        .iter()
        .map(|rel| (file_name(rel), rel))
        .collect();
    if let Err(error) = check_generated(run, &declared, &staged_inputs, &mut generated) {
        fail!("{error}");
    }
    Ok(differing_locks(workspace, &declared, &generated))
}

fn stage_inputs(
    run: &StagedRun,
    workspace: &std::path::Path,
    scratch: &std::path::Path,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let inputs_dir = run.inputs_dir(scratch);
    let mut staged_inputs: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for rel in &run.inputs {
        let copied = dx_path::workspace::resolve_target_in_workspace(workspace, rel)
            .and_then(std::fs::read)
            .and_then(|bytes| {
                dx_atomic_fs::write_scratch(&inputs_dir.join(file_name(rel)), &bytes)?;
                staged_inputs.insert(file_name(rel).to_owned(), bytes);
                Ok(())
            });
        if let Err(error) = copied {
            return Err(format!("cannot stage {rel}: {error}"));
        }
    }
    Ok(staged_inputs)
}

fn read_generated(scratch: &std::path::Path) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut generated: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let entries = std::fs::read_dir(scratch.join("out"))
        .map_err(|error| format!("cannot read generated files: {error}"))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        match std::fs::read(entry.path()) {
            Ok(bytes) => {
                generated.insert(name, bytes);
            }
            Err(error) => return Err(format!("cannot read generated {name}: {error}")),
        }
    }
    Ok(generated)
}

fn check_generated(
    run: &StagedRun,
    declared: &BTreeMap<&str, &String>,
    staged_inputs: &BTreeMap<String, Vec<u8>>,
    generated: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    let mut changed_inputs: Vec<String> = Vec::new();
    generated.retain(|name, bytes| match staged_inputs.get(name) {
        Some(original) if !declared.contains_key(name.as_str()) => {
            if original != bytes {
                changed_inputs.push(name.clone());
            }
            false
        }
        _ => true,
    });
    if !changed_inputs.is_empty() {
        let names = changed_inputs.join(", ");
        return Err(format!(
            "{} changed {names}; dx writes only declared locks",
            run.tool_name()
        ));
    }
    let undeclared: Vec<&str> = generated
        .keys()
        .map(String::as_str)
        .filter(|name| !declared.contains_key(name))
        .collect();
    if !undeclared.is_empty() {
        return Err(format!(
            "{} generated files not declared in locks: {}; list them in the set's locks",
            run.tool_name(),
            undeclared.join(", ")
        ));
    }
    let missing: Vec<&str> = declared
        .iter()
        .filter(|(name, _)| !generated.contains_key(**name))
        .map(|(_, rel)| rel.as_str())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "{} did not generate declared locks: {}",
            run.tool_name(),
            missing.join(", ")
        ));
    }
    Ok(())
}

fn differing_locks(
    workspace: &std::path::Path,
    declared: &BTreeMap<&str, &String>,
    generated: &BTreeMap<String, Vec<u8>>,
) -> Vec<Differing> {
    let mut differing: Vec<Differing> = Vec::new();
    for (name, rel) in declared {
        let Some(bytes) = generated.get(*name) else {
            continue;
        };
        let current = dx_path::workspace::resolve_target_in_workspace(workspace, rel)
            .and_then(std::fs::read)
            .ok();
        if current.as_ref() != Some(bytes) {
            differing.push(((*rel).clone(), bytes.clone()));
        }
    }
    differing
}

pub(super) fn write_outputs(
    workspace: &std::path::Path,
    differing: Vec<Differing>,
) -> Result<(), DxError> {
    for (rel, bytes) in differing {
        let path = match dx_path::workspace::resolve_target_in_workspace(workspace, &rel) {
            Ok(path) => path,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let (parent, name) = rel.rsplit_once('/').unwrap_or((".", &rel));
                match dx_path::workspace::resolve_target_in_workspace(workspace, parent) {
                    Ok(parent) => parent.join(name),
                    Err(error) => {
                        return Err(DxError::from_io(
                            format!("cannot write {rel}: {error}"),
                            &error,
                        ));
                    }
                }
            }
            Err(error) => {
                return Err(DxError::from_io(
                    format!("cannot write {rel}: {error}"),
                    &error,
                ));
            }
        };
        if let Err(error) = dx_atomic_fs::write_atomic(&path, &bytes) {
            return Err(DxError::from_io(
                format!("cannot write {rel}: {error}"),
                &error,
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn scratch_dir_is_private_with_a_random_name() {
        use super::Scratch;
        use std::os::unix::fs::PermissionsExt as _;
        let first = Scratch::create("go").expect("scratch");
        let second = Scratch::create("go").expect("scratch");
        let mode = std::fs::metadata(&first.0)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
        assert_ne!(first.0, second.0);
        let name = first
            .0
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        assert!(name.starts_with("dx-staged-go-"), "{name}");
    }
}
