use super::case_tools::case_tool;
use super::recording::text_of;
use super::{CONFIGS, Case, DIRS, WRAPPERS};
use crate::real::explicit_steps::staged_path;
use crate::real::tool_env;
use dx_path_core::host::Os;
use quality_exec::launcher;
use quality_exec::schema::Command;
use quality_exec::schema::FILES;
use quality_exec::schema::FILES_COMMA_JOINED;
use quality_exec::schema::SCRATCH;
use quality_exec::wrapper;
use std::path::Path;
use std::path::PathBuf;
use std::sync::PoisonError;

pub(super) fn planned_argv(
    command: &Command,
    case: &Case,
    spawned_program: &Path,
    expand: &dyn Fn(&str) -> String,
) -> Vec<String> {
    let mut planned = vec![text_of(spawned_program.as_os_str())];
    for arg in command.argv.iter().skip(1) {
        if arg == FILES || arg == FILES_COMMA_JOINED {
            planned.push(expand(&text_of(
                staged_path(Path::new(SCRATCH), case.file).as_os_str(),
            )));
        } else {
            planned.push(expand(arg));
        }
    }
    planned
}

pub(super) fn assert_wrappers(
    label: &str,
    command: &Command,
    case: &Case,
    root: &Path,
    exec_root: &Path,
    spawned_env: &mut Vec<(String, String)>,
) {
    let spawned_path = spawned_env.iter().position(|pair| pair.0 == "PATH");
    if case.path_tools.is_empty() || case.tool_id == "pkl_lsp" {
        let mut host = Vec::new();
        let _made = tool_env::plan(
            case.tool_id,
            &case_tool(case, root).0,
            None,
            &mut host,
            Os::host(),
        )
        .expect("tool env plan");
        let expected = host
            .iter()
            .find(|pair| pair.0 == "PATH")
            .map(|pair| text_of(&pair.1));
        assert_eq!(
            spawned_path.map(|at| spawned_env[at].1.clone()),
            expected,
            "{label} sets only the PATH its tool env pins"
        );
        return;
    }
    let at = spawned_path.unwrap_or_else(|| panic!("{label} sets PATH"));
    assert!(
        Path::new(&spawned_env.remove(at).1).ends_with(wrapper::PATH_TOOLS_DIR),
        "{label} PATH is the wrapper dir"
    );
    let planned_wrappers =
        root.join("planned")
            .join(format!("{}-{}", case.tool_id, case.path_tools.join("-")));
    std::fs::create_dir_all(&planned_wrappers).expect("planned wrappers");
    assert_eq!(
        command.path_tools.len(),
        case.path_tools.len(),
        "{label} path tools"
    );
    for helper in &command.path_tools {
        let binary = exec_root.join(&helper.binary);
        let vars: Vec<(String, String)> = launcher::runfiles_env(helper.runfiles, &binary)
            .iter()
            .map(|pair| (text_of(&pair.0), text_of(&pair.1)))
            .collect();
        wrapper::write_path_wrapper(
            &planned_wrappers,
            &helper.name,
            &text_of(binary.as_os_str()),
            &helper.args,
            &vars,
        )
        .expect("planned wrapper");
    }
    let mut planned_files: Vec<(String, String)> = std::fs::read_dir(&planned_wrappers)
        .expect("planned dir")
        .map(|entry| {
            let path = entry.expect("entry").path();
            (
                text_of(path.file_name().expect("name")),
                std::fs::read_to_string(&path).expect("wrapper"),
            )
        })
        .collect();
    planned_files.sort();
    let spawned_files = WRAPPERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    assert_eq!(spawned_files, planned_files, "{label} path tool wrappers");
}

pub(super) fn assert_made(
    label: &str,
    case: &Case,
    command: &Command,
    expand: &dyn Fn(&str) -> String,
) {
    let made_dirs = DIRS.lock().unwrap_or_else(PoisonError::into_inner).clone();
    for dir in &command.make_dirs {
        assert!(
            made_dirs.contains(&PathBuf::from(expand(dir))),
            "{label} makes {dir} before the spawn: {made_dirs:?}"
        );
    }
    for tree in command.make_copies.iter().chain(&command.make_archives) {
        let target = PathBuf::from(expand(&tree.1));
        assert!(
            made_dirs.contains(&target)
                || target
                    .parent()
                    .is_some_and(|parent| made_dirs.contains(&parent.to_path_buf())),
            "{label} copies to {} before the spawn: {made_dirs:?}",
            tree.1
        );
        if tree.0.starts_with(SCRATCH) {
            let bound = case.config.map(|rel| Path::new(SCRATCH).join(rel));
            assert_eq!(
                Some(Path::new(&tree.0)),
                bound.as_deref(),
                "{label} copies only the config exec stages"
            );
        } else {
            assert!(
                Path::new(&expand(&tree.0)).exists(),
                "{label} copies a path that exists: {}",
                tree.0
            );
        }
    }
    let configs = CONFIGS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    for row in &command.make_files {
        let path = &row.0;
        let content = &row.1;
        let at = PathBuf::from(expand(path));
        let seen = configs.iter().find(|pair| pair.0 == at);
        assert_eq!(
            seen.map(|pair| pair.1.as_str()),
            Some(expand(content).as_str()),
            "{label} {path}"
        );
    }
}

pub(super) fn drop_short_tmp(
    tool_id: &str,
    label: &str,
    command: &Command,
    spawned_env: &mut Vec<(String, String)>,
    planned_env: &mut Vec<(String, String)>,
) {
    if !cfg!(unix) {
        return;
    }
    assert_eq!(
        command.short_tmp,
        tool_env::short_tmp(tool_id),
        "{label} short tmp"
    );
    if !command.short_tmp {
        return;
    }
    let temp_keys = ["TMPDIR", "TEMP", "TMP"];
    for key in temp_keys {
        let value = spawned_env
            .iter()
            .find(|pair| pair.0 == key)
            .unwrap_or_else(|| panic!("{label} sets {key}"));
        assert!(
            Path::new(&value.1)
                .file_name()
                .is_some_and(|name| text_of(name).starts_with(quality_exec::scratch::SHORT_PREFIX)),
            "{label} {key} is a short private dir: {}",
            value.1
        );
    }
    spawned_env.retain(|pair| !temp_keys.contains(&pair.0.as_str()));
    planned_env.retain(|pair| !temp_keys.contains(&pair.0.as_str()));
}
