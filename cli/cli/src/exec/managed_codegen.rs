use super::managed_staging::ensure_generation_dir;
use alloc::collections::BTreeMap;
use core::fmt::Display;
use dx_atomic_fs::lease::SharedLease;
use dx_exec_core::common::{ExecError, collect_targets};
use dx_os_sys_core::fs::symlink_file;
use dx_path::{PathProblem, WorkspaceRelativePath};
use std::fs;
use std::path::Path;

pub(crate) type ManagedCodegenCollection = (Vec<dx_bep::TargetOutput>, dx_codegen::CollectedPlan);

struct LogicalEntry<'a> {
    entry: &'a dx_codegen::ProjectionEntry,
    path: WorkspaceRelativePath,
    replaces: Option<WorkspaceRelativePath>,
}

pub(crate) fn collect_managed_codegen(
    bep: &Path,
    workspace: &Path,
) -> Result<ManagedCodegenCollection, dx_error::DxError> {
    let outputs = collect_targets(bep, dx_codegen::OUTPUT_GROUP, workspace)?;
    let plan = dx_codegen::collect_plan(&outputs)
        .map_err(|err| dx_error::DxError::failure(format!("invalid codegen plan: {err}")))?;
    Ok((outputs, plan))
}

pub(crate) fn empty_generated_id() -> dx_setup::GenerationId {
    dx_setup::GenerationId::from_digest(dx_codegen::plan_digest("[]"))
}

fn logical_path(path: &str) -> Result<WorkspaceRelativePath, ExecError> {
    WorkspaceRelativePath::new(path).map_err(|problem| match problem {
        PathProblem::Empty => ExecError::EmptyLogicalPath,
        PathProblem::Absolute => ExecError::AbsoluteLogicalPath {
            path: path.to_owned(),
        },
        PathProblem::Backslash
        | PathProblem::Dot
        | PathProblem::DotDot
        | PathProblem::ControlCharacter
        | PathProblem::EmptyComponent => ExecError::EscapingLogicalPath {
            path: path.to_owned(),
        },
    })
}

fn invalid_plan(reason: impl Display) -> dx_error::DxError {
    dx_error::DxError::failure(format!("invalid codegen plan: {reason}"))
}

fn resolve_logical_entries(
    projection: &[dx_codegen::ProjectionEntry],
) -> Result<Vec<LogicalEntry<'_>>, dx_error::DxError> {
    let mut entries = Vec::with_capacity(projection.len());
    for entry in projection {
        let path = logical_path(&entry.logical_path).map_err(invalid_plan)?;
        let replaces = if entry.replaces.is_empty() {
            None
        } else {
            Some(logical_path(&entry.replaces).map_err(invalid_plan)?)
        };
        if replaces.as_ref().is_some_and(|declared| *declared != path) {
            return Err(invalid_plan(format!(
                "entry {} carries a replacement contract for {}, want the logical path itself",
                entry.logical_path, entry.replaces,
            )));
        }
        entries.push(LogicalEntry {
            entry,
            path,
            replaces,
        });
    }
    let mut seen: BTreeMap<String, &LogicalEntry<'_>> = BTreeMap::new();
    for resolved in &entries {
        let folded = resolved.path.as_str().to_lowercase();
        if let Some(previous) = seen.insert(folded, resolved) {
            if previous.path.as_str() != resolved.path.as_str() {
                return Err(invalid_plan(format!(
                    "generated logical paths {} and {} differ only by case",
                    previous.entry.logical_path, resolved.entry.logical_path
                )));
            }
            if previous.entry.artifact != resolved.entry.artifact {
                return Err(invalid_plan(format!(
                    "generated logical path {} maps to multiple artifacts",
                    resolved.entry.logical_path
                )));
            }
        }
    }
    Ok(entries)
}

pub(crate) fn stage_codegen_generation(
    state_root: &Path,
    workspace: &Path,
    id: &dx_setup::GenerationId,
    projection: &[dx_codegen::ProjectionEntry],
) -> Result<SharedLease, dx_error::DxError> {
    let entries = resolve_logical_entries(projection)?;
    let (dir, lease) =
        ensure_generation_dir(state_root, dx_setup::GENERATED_DIR_NAME, id.as_str())?;
    for resolved in &entries {
        let entry = resolved.entry;
        if resolved
            .path
            .join_to_root(workspace)
            .symlink_metadata()
            .is_ok()
            && resolved.replaces.is_none()
        {
            return Err(invalid_plan(format!(
                "generated logical path {} collides with a workspace source",
                entry.logical_path
            )));
        }
        let artifact = Path::new(&entry.artifact);
        if artifact.symlink_metadata().is_err() {
            return Err(invalid_plan(format!(
                "referenced artifact {} is missing; Bazel owns materialization",
                entry.artifact
            )));
        }
        let leaf = resolved.path.join_to_root(&dir);
        if let Some(parent) = leaf.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                dx_error::DxError::failure(format!("cannot create {}: {error}", parent.display()))
            })?;
        }
        let needs_link = match fs::symlink_metadata(&leaf) {
            Ok(meta) => {
                if meta.file_type().is_dir() && !meta.file_type().is_symlink() {
                    return Err(invalid_plan(format!(
                        "generated logical path {} collides within its generation",
                        entry.logical_path
                    )));
                }
                match fs::read_link(&leaf) {
                    Ok(current) if current == *artifact => false,
                    _ => {
                        fs::remove_file(&leaf).map_err(|error| {
                            dx_error::DxError::failure(format!(
                                "cannot replace {}: {error}",
                                leaf.display()
                            ))
                        })?;
                        true
                    }
                }
            }
            Err(_) => true,
        };
        if needs_link {
            symlink_file(artifact, &leaf).map_err(|error| {
                dx_error::DxError::failure(format!("cannot link {}: {error}", leaf.display()))
            })?;
        }
    }
    Ok(lease)
}

pub(crate) fn stage_codegen_side(
    state_root: &Path,
    workspace: &Path,
    plan: &dx_codegen::CollectedPlan,
) -> Result<(dx_setup::GenerationId, SharedLease), dx_error::DxError> {
    let id = dx_setup::GenerationId::from_digest(plan.digest);
    let lease = stage_codegen_generation(state_root, workspace, &id, &plan.projection)?;
    Ok((id, lease))
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::super::test_support::set_mode;
    use super::super::test_support::{
        Harness, codegen_entry, codegen_replacement_entry, managed_shard_bep, managed_stage_fixture,
    };
    use super::*;
    use dx_path::state;
    use dx_setup::{GENERATED_DIR_NAME, read_current_pair};

    #[test]
    fn managed_live_invalid_codegen_shard_fails_closed() {
        let mut harness = Harness::new("managed-bad-codegen-shard");
        let shard = harness.temp.join("bad.dxcodegen.pb");
        fs::write(&shard, b"not a codegen shard").expect("shard");
        harness.raw_bep = Some(managed_shard_bep(&shard, dx_codegen::OUTPUT_GROUP));
        let (code, _, err) = harness.run(&["sync"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(
            err.contains("dx: invalid_result: invalid codegen plan"),
            "{err}"
        );
        assert_eq!(
            read_current_pair(&harness.workspace).expect("read current"),
            None,
            "collection failure commits nothing"
        );
    }

    #[test]
    fn managed_logical_paths_validate() {
        let _unused = logical_path("gen/out.rs").unwrap();
        assert_eq!(
            logical_path("a//b").expect("canonical").as_str(),
            "a/b",
            "empty components are canonicalized"
        );
        for bad in [
            "",
            "/absolute",
            "../escape",
            "a/../../escape",
            "a/./b",
            "gen\\out.rs",
            "C:/gen/out.rs",
            "C:gen/out.rs",
            "\\\\?\\C:\\gen\\out.rs",
            "gen\\..\\out.rs",
            "gen/\u{0}/out.rs",
        ] {
            assert!(
                logical_path(bad).is_err(),
                "logical path {bad:?} must fail on every host"
            );
        }
        assert_eq!(
            logical_path("/absolute"),
            Err(ExecError::AbsoluteLogicalPath {
                path: "/absolute".to_owned()
            })
        );
        assert_eq!(
            logical_path("C:/gen/out.rs"),
            Err(ExecError::AbsoluteLogicalPath {
                path: "C:/gen/out.rs".to_owned()
            })
        );
        assert_eq!(logical_path(""), Err(ExecError::EmptyLogicalPath));
        for bad in ["../escape", "a/./b", "gen\\out.rs", "gen/\u{0}/out.rs"] {
            assert_eq!(
                logical_path(bad),
                Err(ExecError::EscapingLogicalPath {
                    path: bad.to_owned()
                }),
                "logical path {bad:?}"
            );
        }
    }

    #[test]
    fn managed_invalid_logical_paths_stage_nothing() {
        let fixture = managed_stage_fixture("managed-codegen-invalid");
        let workspace = fixture.workspace().to_path_buf();
        let first = fixture.first;
        for (index, bad) in [
            "../escape",
            "a/./b",
            "gen\\out.rs",
            "C:/gen/out.rs",
            "gen/\u{0}/out.rs",
        ]
        .into_iter()
        .enumerate()
        {
            let id = dx_setup::GenerationId::new(&format!("{index:064x}")).expect("fixture id");
            let message = stage_codegen_generation(
                &workspace,
                &workspace,
                &id,
                &[codegen_entry(bad, &first)],
            )
            .expect_err("bad logical path")
            .to_string();
            assert!(message.contains("invalid codegen plan"), "{message}");
            assert!(
                !state::local_dir(&workspace)
                    .join(GENERATED_DIR_NAME)
                    .join(id.as_str())
                    .exists(),
                "logical path {bad:?} created a generation directory"
            );
        }
    }

    #[test]
    fn managed_stage_codegen_mirrors_and_reuses_leaves() {
        let fixture = managed_stage_fixture("managed-codegen-mirror");
        let workspace = fixture.workspace().to_path_buf();
        let first = fixture.first.clone();
        let second = fixture.second;
        let id = empty_generated_id();
        let projection = vec![
            codegen_entry("gen/a.txt", &first),
            codegen_entry("nested/b.txt", &second),
        ];
        drop(stage_codegen_generation(&workspace, &workspace, &id, &projection).expect("stage"));
        let dir = state::local_dir(&workspace)
            .join(GENERATED_DIR_NAME)
            .join(id.as_str());
        assert_eq!(fs::read_link(dir.join("gen/a.txt")).expect("leaf"), first);
        assert_eq!(
            fs::read_link(dir.join("nested/b.txt")).expect("leaf"),
            second
        );
        drop(stage_codegen_generation(&workspace, &workspace, &id, &projection).expect("restage"));
        assert_eq!(fs::read_link(dir.join("gen/a.txt")).expect("leaf"), first);
        fs::remove_file(dir.join("gen/a.txt")).expect("remove leaf");
        symlink_file(&second, &dir.join("gen/a.txt")).expect("stale leaf");
        drop(
            stage_codegen_generation(&workspace, &workspace, &id, &projection)
                .expect("repair stale"),
        );
        assert_eq!(fs::read_link(dir.join("gen/a.txt")).expect("leaf"), first);
        fs::remove_file(dir.join("gen/a.txt")).expect("remove leaf");
        fs::write(dir.join("gen/a.txt"), "foreign").expect("foreign leaf");
        drop(
            stage_codegen_generation(&workspace, &workspace, &id, &projection)
                .expect("repair foreign"),
        );
        assert_eq!(fs::read_link(dir.join("gen/a.txt")).expect("leaf"), first);
        let doubled = vec![
            codegen_entry("gen/a.txt", &first),
            codegen_entry("gen/a.txt", &first),
        ];
        drop(
            stage_codegen_generation(&workspace, &workspace, &id, &doubled)
                .expect("identical duplicates"),
        );
    }

    #[test]
    fn managed_stage_codegen_rejects_bad_plans() {
        let fixture = managed_stage_fixture("managed-codegen-reject");
        let workspace = fixture.workspace().to_path_buf();
        let first = fixture.first.clone();
        let second = fixture.second;
        let id = empty_generated_id();
        for projection in [
            vec![codegen_entry("", &first)],
            vec![codegen_entry("/absolute", &first)],
            vec![codegen_entry("../escape", &first)],
        ] {
            let message = stage_codegen_generation(&workspace, &workspace, &id, &projection)
                .expect_err("bad path")
                .to_string();
            assert!(message.contains("invalid codegen plan"), "{message}");
        }
        let message = stage_codegen_generation(
            &workspace,
            &workspace,
            &id,
            &[
                codegen_entry("gen/a.txt", &first),
                codegen_entry("gen/a.txt", &second),
            ],
        )
        .expect_err("conflict")
        .to_string();
        assert!(message.contains("multiple artifacts"), "{message}");
        let message_8 = stage_codegen_generation(
            &workspace,
            &workspace,
            &id,
            &[
                codegen_entry("src/Model.rs", &first),
                codegen_entry("src/model.rs", &second),
            ],
        )
        .expect_err("case conflict")
        .to_string();
        assert!(message_8.contains("differ only by case"), "{message_8}");
        fs::create_dir_all(workspace.join("gen")).expect("source dir");
        fs::write(workspace.join("gen/owned.txt"), "source").expect("source");
        let message_7 = stage_codegen_generation(
            &workspace,
            &workspace,
            &id,
            &[codegen_entry("gen/owned.txt", &first)],
        )
        .expect_err("workspace collision")
        .to_string();
        assert!(
            message_7.contains("collides with a workspace source"),
            "{message_7}"
        );
        let missing = workspace.join("no-such-artifact.txt");
        let message_6 = stage_codegen_generation(
            &workspace,
            &workspace,
            &id,
            &[codegen_entry("gen/missing.txt", &missing)],
        )
        .expect_err("missing artifact")
        .to_string();
        assert!(
            message_6.contains("Bazel owns materialization"),
            "{message_6}"
        );
        let dir_id = dx_setup::GenerationId::new(&"2".repeat(64)).expect("fixture id");
        let (dir, _lease) = ensure_generation_dir(&workspace, GENERATED_DIR_NAME, dir_id.as_str())
            .expect("gen dir");
        fs::create_dir_all(dir.join("gen/blocked")).expect("blocking dir");
        let message_5 = stage_codegen_generation(
            &workspace,
            &workspace,
            &dir_id,
            &[codegen_entry("gen/blocked", &first)],
        )
        .expect_err("generation collision")
        .to_string();
        assert!(
            message_5.contains("collides within its generation"),
            "{message_5}"
        );
        let parent_id = dx_setup::GenerationId::new(&"3".repeat(64)).expect("fixture id");
        let (parent_dir, _held) =
            ensure_generation_dir(&workspace, GENERATED_DIR_NAME, parent_id.as_str())
                .expect("gen dir");
        fs::write(parent_dir.join("sub"), "file").expect("blocking file");
        let message_4 = stage_codegen_generation(
            &workspace,
            &workspace,
            &parent_id,
            &[codegen_entry("sub/leaf.txt", &first)],
        )
        .expect_err("parent creation")
        .to_string();
        assert!(message_4.contains("cannot create"), "{message_4}");
    }

    #[test]
    fn managed_stage_codegen_replacement_contract_allows_declared_collision() {
        let fixture = managed_stage_fixture("managed-codegen-replaces");
        let workspace = fixture.workspace().to_path_buf();
        let first = fixture.first;
        let id = empty_generated_id();
        fs::create_dir_all(workspace.join("gen")).expect("source dir");
        fs::write(workspace.join("gen/owned.txt"), "source").expect("source");
        let message = stage_codegen_generation(
            &workspace,
            &workspace,
            &id,
            &[codegen_entry("gen/owned.txt", &first)],
        )
        .expect_err("workspace collision")
        .to_string();
        assert!(
            message.contains("collides with a workspace source"),
            "{message}"
        );
        drop(
            stage_codegen_generation(
                &workspace,
                &workspace,
                &id,
                &[codegen_replacement_entry("gen/owned.txt", &first)],
            )
            .expect("contracted collision stages"),
        );
        let dir = state::local_dir(&workspace)
            .join(GENERATED_DIR_NAME)
            .join(id.as_str());
        assert_eq!(
            fs::read_link(dir.join("gen/owned.txt")).expect("leaf"),
            first
        );
        assert_eq!(
            fs::read(workspace.join("gen/owned.txt")).expect("source"),
            b"source"
        );
        let bad = dx_codegen::ProjectionEntry {
            logical_path: "gen/owned.txt".to_owned(),
            artifact: first.to_string_lossy().into_owned(),
            import_root: String::new(),
            namespace: String::new(),
            replaces: "gen/other.txt".to_owned(),
        };
        let message_3 = stage_codegen_generation(&workspace, &workspace, &id, &[bad])
            .expect_err("cross-path contract")
            .to_string();
        assert!(message_3.contains("replacement contract"), "{message_3}");
    }

    #[test]
    #[cfg(unix)]
    fn managed_stage_codegen_filesystem_failures_fail_closed() {
        let fixture = managed_stage_fixture("managed-codegen-fs");
        let workspace = fixture.workspace().to_path_buf();
        let first = fixture.first.clone();
        let second = fixture.second;
        let id = empty_generated_id();
        drop(
            stage_codegen_generation(
                &workspace,
                &workspace,
                &id,
                &[codegen_entry("a.txt", &first)],
            )
            .expect("stage"),
        );
        let dir = state::local_dir(&workspace)
            .join(GENERATED_DIR_NAME)
            .join(id.as_str());
        set_mode(&dir, 0o555);
        let replaced = stage_codegen_generation(
            &workspace,
            &workspace,
            &id,
            &[codegen_entry("a.txt", &second)],
        );
        let linked = stage_codegen_generation(
            &workspace,
            &workspace,
            &id,
            &[
                codegen_entry("a.txt", &first),
                codegen_entry("fresh.txt", &second),
            ],
        );
        set_mode(&dir, 0o755);
        if dx_test_scratch::running_as_root() {
            drop(replaced.expect("root replaces"));
            drop(linked.expect("root links"));
            return;
        }
        let message = replaced.expect_err("cannot replace").to_string();
        assert!(message.contains("cannot replace"), "{message}");
        let message_2 = linked.expect_err("cannot link").to_string();
        assert!(message_2.contains("cannot link"), "{message_2}");
    }
}
