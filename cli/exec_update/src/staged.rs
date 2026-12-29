use super::step;
use alloc::collections::BTreeMap;
use dx_error::code::ErrorCode;
use dx_error::{DxError, Location};
use dx_path_resolve::workspace;
use dx_update::backend::{StagedRun, StagedTool};
use std::fs;
#[cfg(unix)]
use std::fs::Permissions;
use std::io;
use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;

pub(super) struct Scratch(pub PathBuf);

impl Scratch {
    pub(super) fn create(label: &str) -> io::Result<Self> {
        let safe: String = label
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
            .collect();
        let prefix = format!("dx-staged-{safe}-");
        let mut builder = tempfile::Builder::new();
        let _unused1 = builder.prefix(&prefix);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _unused2 = builder.permissions(Permissions::from_mode(0o700));
        }
        let scratch = Self(builder.tempdir()?.keep());
        fs::create_dir_all(scratch.0.join("out"))?;
        Ok(scratch)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = dx_tool_sys::fs::remove_tree(&self.0) {
            tracing::info!(%error, "scratch left behind");
        }
    }
}

pub(super) struct ToolRun {
    pub launched: io::Result<dx_process::ChildStatus>,
    pub wrote: Option<String>,
}

pub(super) struct StagedError {
    pub(super) code: Option<ErrorCode>,
    pub(super) error: DxError,
}

pub(super) type LaunchTool<'input> = dyn FnMut(&[String], &[(String, String)]) -> ToolRun + 'input;

pub(super) type Differing = (String, Vec<u8>);

pub(super) fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

pub(super) fn run_staged_core(
    run: &StagedRun,
    workspace: &Path,
    name: &str,
    verb: &str,
    launch: &mut LaunchTool<'_>,
) -> Result<Vec<Differing>, StagedError> {
    let failed = |error: DxError| StagedError {
        code: None,
        error: error.reworded(format!("failed to {verb} {name}: {}", error.message())),
    };
    let scratch = Scratch::create(name).map_err(|error| {
        failed(DxError::from_io(
            format!("cannot create scratch directory: {error}"),
            &error,
        ))
    })?;
    let staged_inputs = stage_inputs(run, workspace, &scratch.0).map_err(failed)?;
    if let Some(module) = run.added.as_deref() {
        let version = added_version(&staged_inputs, module).map_err(failed)?;
        let argv = run.get_argv(&scratch.0, module, &version);
        checked(run, verb, name, launch(&argv, &run.env(&scratch.0)))?;
    }
    let argv = run
        .argv(&scratch.0)
        .map_err(|error| failed(DxError::failure(error.coded())))?;
    checked(run, verb, name, launch(&argv, &run.env(&scratch.0)))?;
    let mut generated = read_generated(&scratch.0).map_err(failed)?;
    let declared: BTreeMap<&str, &String> = run
        .outputs
        .iter()
        .map(|rel| (file_name(rel), rel))
        .collect();
    let raised = rewritten_go_mod(run, &staged_inputs, &mut generated);
    check_generated(run, &declared, &staged_inputs, &mut generated)
        .map_err(|error| failed(DxError::failure(error)))?;
    let mut differing = differing_locks(workspace, &declared, &generated);
    if let Some((rel, bytes)) = raised {
        let current = workspace::resolve_target_in_workspace(workspace, &rel).and_then(fs::read);
        if current.ok().as_ref() != staged_inputs.get(file_name(&rel)) {
            return Err(failed(DxError::failure(format!(
                "{rel} changed while {} ran; run it again",
                run.tool_name()
            ))));
        }
        differing.push((rel, bytes));
    }
    Ok(differing)
}

fn checked(run: &StagedRun, verb: &str, name: &str, ran: ToolRun) -> Result<(), StagedError> {
    let failed = |error: DxError| StagedError {
        code: None,
        error: error.reworded(format!("failed to {verb} {name}: {}", error.message())),
    };
    if let Some(wrote) = ran.wrote {
        return Err(StagedError {
            code: Some(ErrorCode::CheckWrote),
            error: DxError::failure(format!(
                "failed to {verb} {name}: {wrote}; {} must only write into its scratch output folder",
                run.tool_name()
            )),
        });
    }
    match step::failure(run.tool_name(), &ran.launched) {
        Some(failure) => Err(failed(DxError::new(failure.kind, failure.text))),
        None => Ok(()),
    }
}

fn added_version(
    staged_inputs: &BTreeMap<String, Vec<u8>>,
    module: &str,
) -> Result<String, DxError> {
    staged_inputs
        .get("go.mod")
        .and_then(|bytes| core::str::from_utf8(bytes).ok())
        .and_then(|text| dx_gomod::parse_mod(text).ok())
        .and_then(|file| file.require.into_iter().find(|need| need.module == module))
        .map(|need| need.version)
        .ok_or_else(|| DxError::failure(format!("go.mod does not require {module}")))
}

fn rewritten_go_mod(
    run: &StagedRun,
    staged_inputs: &BTreeMap<String, Vec<u8>>,
    generated: &mut BTreeMap<String, Vec<u8>>,
) -> Option<Differing> {
    if run.tool != StagedTool::GoModDownload {
        return None;
    }
    let rel = run.inputs.iter().find(|rel| file_name(rel) == "go.mod")?;
    let name = file_name(rel);
    let before = staged_inputs.get(name)?;
    let after = generated.get(name)?;
    let text = if run.added.is_some() {
        (before != after).then(|| after.clone())?
    } else {
        with_go_line_of(before, after)?
    };
    let _generated = generated.remove(name);
    Some((rel.clone(), text))
}

fn with_go_line_of(before: &[u8], after: &[u8]) -> Option<Vec<u8>> {
    let before = core::str::from_utf8(before).ok()?;
    let read = |text: &str| {
        let mut file = dx_gomod::parse_mod(text).ok()?;
        file.require
            .sort_by(|left, right| left.module.cmp(&right.module));
        Some(file)
    };
    let old = read(before)?;
    let mut new = read(core::str::from_utf8(after).ok()?)?;
    let version = new.go.clone().filter(|_| new.go != old.go)?;
    new.go.clone_from(&old.go);
    if new != old {
        return None;
    }
    let previous = old.go?;
    let text: String = before
        .split_inclusive('\n')
        .map(|line| {
            if line.split_whitespace().next() == Some("go") {
                line.replacen(&previous, &version, 1)
            } else {
                line.to_owned()
            }
        })
        .collect();
    Some(text.into_bytes())
}

fn stage_inputs(
    run: &StagedRun,
    workspace: &Path,
    scratch: &Path,
) -> Result<BTreeMap<String, Vec<u8>>, DxError> {
    let inputs_dir = run.inputs_dir(scratch);
    let mut staged_inputs: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for rel in &run.inputs {
        let copied = workspace::resolve_target_in_workspace(workspace, rel)
            .and_then(fs::read)
            .and_then(|bytes| {
                dx_atomic_fs::write_scratch(&inputs_dir.join(file_name(rel)), &bytes)?;
                let _unused3 = staged_inputs.insert(file_name(rel).to_owned(), bytes);
                Ok(())
            });
        if let Err(error) = copied {
            return Err(
                DxError::from_io(format!("cannot stage {rel}: {error}"), &error)
                    .with_location(Some(Location::new(rel.as_str()))),
            );
        }
    }
    Ok(staged_inputs)
}

fn read_generated(scratch: &Path) -> Result<BTreeMap<String, Vec<u8>>, DxError> {
    let mut generated: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let entries = fs::read_dir(scratch.join("out")).map_err(|error| {
        DxError::from_io(format!("cannot read generated files: {error}"), &error)
    })?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        match fs::read(entry.path()) {
            Ok(bytes) => {
                let _unused4 = generated.insert(name, bytes);
            }
            Err(error) => {
                return Err(DxError::from_io(
                    format!("cannot read generated {name}: {error}"),
                    &error,
                ));
            }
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
        .filter(|name_row| {
            let (name, _) = *name_row;
            !generated.contains_key(*name)
        })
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
    workspace: &Path,
    declared: &BTreeMap<&str, &String>,
    generated: &BTreeMap<String, Vec<u8>>,
) -> Vec<Differing> {
    let mut differing: Vec<Differing> = Vec::new();
    for (name, rel) in declared {
        let Some(bytes) = generated.get(*name) else {
            continue;
        };
        let current = workspace::resolve_target_in_workspace(workspace, rel)
            .and_then(fs::read)
            .ok();
        if current.as_ref() != Some(bytes) {
            differing.push(((*rel).clone(), bytes.clone()));
        }
    }
    differing
}

fn unwritten(rel: &str, error: &io::Error) -> DxError {
    DxError::from_io(format!("cannot write {rel}: {error}"), error)
        .with_location(Some(Location::new(rel)))
}

pub(super) fn write_outputs(workspace: &Path, differing: Vec<Differing>) -> Result<(), DxError> {
    let mut targets = Vec::with_capacity(differing.len());
    for (rel, bytes) in differing {
        let path = match workspace::resolve_target_in_workspace(workspace, &rel) {
            Ok(path) => path,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let (parent, name) = rel.rsplit_once('/').unwrap_or((".", &rel));
                match workspace::resolve_target_in_workspace(workspace, parent) {
                    Ok(parent_path) => parent_path.join(name),
                    Err(error_next) => {
                        return Err(unwritten(&rel, &error_next));
                    }
                }
            }
            Err(error) => {
                return Err(unwritten(&rel, &error));
            }
        };
        targets.push((path, bytes, rel));
    }
    let batch: Vec<(&Path, &[u8])> = targets
        .iter()
        .map(|(path, bytes, _)| (path.as_path(), bytes.as_slice()))
        .collect();
    dx_atomic_fs::write_user_files(&batch).map_err(|(failed, error)| {
        let rel = targets
            .iter()
            .find(|(path, _, _)| *path == failed)
            .map_or_else(|| failed.display().to_string(), |(_, _, rel)| rel.clone());
        unwritten(&rel, &error)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_process::ChildStatus;

    const LOCK: &str = "app/go.sum";

    fn repository() -> dx_test_scratch::TempDir {
        let dir = dx_test_scratch::tempdir("dx-exec-update-staged-");
        for (rel, text) in [("app/go.mod", "module app\n"), (LOCK, "old\n")] {
            dx_testing::write(&dir.path().join(rel), text);
        }
        dir
    }

    fn go_run() -> StagedRun {
        StagedRun {
            added: None,
            argv_head: vec!["/pinned/go".to_owned()],
            env: Vec::new(),
            inputs: vec!["app/go.mod".to_owned(), LOCK.to_owned()],
            outputs: vec![LOCK.to_owned()],
            refresh: Vec::new(),
            tool: StagedTool::GoModDownload,
        }
    }

    fn message(error: &StagedError) -> &str {
        error.error.message()
    }

    fn files(root: &Path) -> Vec<Option<String>> {
        ["app/go.mod", LOCK]
            .iter()
            .map(|rel| fs::read_to_string(root.join(rel)).ok())
            .collect()
    }

    #[cfg(unix)]
    #[test]
    fn scratch_dir_is_private_with_a_random_name() {
        use std::os::unix::fs::PermissionsExt as _;
        let first = Scratch::create("go").expect("scratch");
        let second = Scratch::create("go").expect("scratch");
        let mode = fs::metadata(&first.0)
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

    #[test]
    fn only_the_go_line_that_go_raises_is_written_into_go_mod() {
        const BEFORE: &str = "module m\r\n\r\ngo 1.24 // floor\r\n\r\nexclude x.example/x v1.0.0\r\nrequire (\r\n\ta.example/a v1.0.0\r\n)\r\n";
        let cases = [
            (
                "module m\n\ngo 1.26.0\n\nrequire a.example/a v1.0.0\n",
                false,
                Some(BEFORE.replace("go 1.24", "go 1.26.0")),
            ),
            (
                "module m\n\ngo 1.26.0\n\nrequire a.example/a v1.1.0\n",
                false,
                None,
            ),
            (
                "module m\n\ngo 1.26.0\n\nrequire a.example/a v1.0.0\n",
                true,
                None,
            ),
        ];
        for (after, edited_meanwhile, written) in cases {
            let dir = repository();
            let manifest = dir.path().join("app/go.mod");
            fs::write(&manifest, BEFORE).expect("manifest");
            let got = run_staged_core(&go_run(), dir.path(), "go", "refresh", &mut |argv, _| {
                let out = Path::new(&argv[2]);
                fs::write(out.join("go.mod"), after).expect("generated manifest");
                fs::write(out.join("go.sum"), "new\n").expect("generated sums");
                if edited_meanwhile {
                    fs::write(&manifest, "module mine\n").expect("edit");
                }
                ToolRun {
                    launched: Ok(ChildStatus::exited(0)),
                    wrote: None,
                }
            });
            let found = got.map(|differing| {
                write_outputs(dir.path(), differing).expect("written");
                files(dir.path())
            });
            match (found, written) {
                (Ok(found), Some(written)) => {
                    assert_eq!(found, [Some(written), Some("new\n".to_owned())]);
                }
                (Err(_), None) => {}
                (found, _) => panic!("{after}: {}", found.is_ok()),
            }
        }
    }

    #[test]
    fn an_added_go_module_is_fetched_with_what_it_requires() {
        const BEFORE: &str = "module m\n\ngo 1.24\n\nrequire a.example/a v1.2.0\n";
        const AFTER: &str = "module m\n\ngo 1.24\n\nrequire a.example/a v1.2.0\n\nrequire b.example/b v1.0.0 // indirect\n";
        let dir = repository();
        fs::write(dir.path().join("app/go.mod"), BEFORE).expect("manifest");
        let run = StagedRun {
            added: Some("a.example/a".to_owned()),
            ..go_run()
        };
        let mut ran = Vec::new();
        let got = run_staged_core(&run, dir.path(), "go", "refresh", &mut |argv, _| {
            assert!(argv.len() > 3, "{argv:?}");
            let out = Path::new(&argv[2]);
            if argv[3] == "get" {
                fs::write(out.join("go.mod"), AFTER).expect("generated manifest");
            }
            fs::write(out.join("go.sum"), "new\n").expect("generated sums");
            ran.push(argv[3..].join(" "));
            ToolRun {
                launched: Ok(ChildStatus::exited(0)),
                wrote: None,
            }
        });
        let Ok(differing) = got else {
            panic!("the run succeeds");
        };
        write_outputs(dir.path(), differing).expect("written");
        assert_eq!(ran, ["get a.example/a/...@v1.2.0", "mod download all"]);
        assert_eq!(
            files(dir.path()),
            [Some(AFTER.to_owned()), Some("new\n".to_owned())]
        );
    }

    #[test]
    fn a_staged_run_accepts_only_its_declared_locks_and_leaves_the_workspace_alone() {
        type Tool = fn(&Path) -> (io::Result<ChildStatus>, Option<String>);
        const DONE: (io::Result<ChildStatus>, Option<String>) = (Ok(ChildStatus::exited(0)), None);
        let cases: [(Tool, Result<&[&str], &str>); 8] = [
            (|_| DONE, Ok(&[])),
            (
                |out| {
                    fs::write(out.join("go.sum"), "new\n").expect("lock");
                    DONE
                },
                Ok(&[LOCK]),
            ),
            (
                |out| {
                    fs::write(out.join("go.mod"), "module other\n").expect("manifest");
                    DONE
                },
                Err("go changed go.mod; dx writes only declared locks"),
            ),
            (
                |out| {
                    fs::write(out.join("go.work"), "extra\n").expect("extra");
                    DONE
                },
                Err(
                    "go generated files not declared in locks: go.work; list them in the set's locks",
                ),
            ),
            (
                |out| {
                    fs::remove_file(out.join("go.sum")).expect("remove");
                    DONE
                },
                Err("go did not generate declared locks: app/go.sum"),
            ),
            (
                |out| {
                    fs::write(out.join("go.sum"), "half\n").expect("lock");
                    (Ok(ChildStatus::exited(3)), None)
                },
                Err("go exited 3"),
            ),
            (
                |_| (Err(io::Error::other("boom")), None),
                Err("failed to launch go: boom"),
            ),
            (
                |_| {
                    (
                        Ok(ChildStatus::exited(0)),
                        Some("app/go.sum (restored)".to_owned()),
                    )
                },
                Err("app/go.sum (restored); go must only write into its scratch output folder"),
            ),
        ];
        for (tool, want) in cases {
            let dir = repository();
            let before = files(dir.path());
            let mut scratch = PathBuf::new();
            let mut wrote_outside = false;
            let got = run_staged_core(&go_run(), dir.path(), "go", "refresh", &mut |argv, _| {
                let at = argv.iter().position(|arg| arg == "-C").expect("-C");
                scratch = PathBuf::from(&argv[at + 1]);
                let (launched, wrote) = tool(&scratch);
                wrote_outside = wrote.is_some();
                ToolRun { launched, wrote }
            });
            match (got, want) {
                (Ok(differing), Ok(rels)) => {
                    let found: Vec<&str> = differing.iter().map(|(rel, _)| rel.as_str()).collect();
                    assert_eq!(found, rels);
                    assert!(differing.iter().all(|(_, bytes)| bytes == b"new\n"));
                }
                (Err(error), Err(text)) => {
                    assert_eq!(message(&error), format!("failed to refresh go: {text}"));
                    assert_eq!(
                        error.code,
                        wrote_outside.then_some(ErrorCode::CheckWrote),
                        "{text}"
                    );
                }
                (Ok(differing), Err(text)) => panic!("{text}: accepted {differing:?}"),
                (Err(error), Ok(_)) => panic!("{}", message(&error)),
            }
            assert_eq!(files(dir.path()), before, "{want:?}");
            assert!(!scratch.exists(), "{want:?}: {} is left", scratch.display());
        }
    }

    #[test]
    fn a_missing_input_stops_a_staged_run_before_the_tool_starts() {
        let dir = repository();
        fs::remove_file(dir.path().join("app/go.mod")).expect("remove");
        let error = run_staged_core(&go_run(), dir.path(), "go", "refresh", &mut |_, _| {
            panic!("the tool started")
        })
        .expect_err("no manifest");
        assert!(
            message(&error).starts_with("failed to refresh go: cannot stage app/go.mod: "),
            "{}",
            message(&error)
        );
        assert_eq!(error.error.location(), Some(&Location::new("app/go.mod")));
    }

    #[test]
    fn outputs_are_written_together_and_never_outside_the_workspace() {
        let output = |rel: &str| (rel.to_owned(), b"new\n".to_vec());
        let dir = repository();
        write_outputs(dir.path(), vec![output(LOCK), output("app/go.work.sum")]).expect("written");
        for rel in [LOCK, "app/go.work.sum"] {
            assert_eq!(
                fs::read_to_string(dir.path().join(rel)).expect(rel),
                "new\n"
            );
        }
        let refused = repository();
        let before = files(refused.path());
        let error = write_outputs(refused.path(), vec![output(LOCK), output("../go.sum")])
            .expect_err("outside the workspace");
        assert!(
            error.message().starts_with("cannot write ../go.sum: "),
            "{error}"
        );
        assert_eq!(error.location(), Some(&Location::new("../go.sum")));
        assert_eq!(files(refused.path()), before);
        assert!(!refused.path().with_file_name("go.sum").exists());
    }
}
