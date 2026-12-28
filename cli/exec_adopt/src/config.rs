use alloc::collections::BTreeSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use dx_diff::{FilePatch, PatchKind, render_patch};
use dx_error::code::ErrorCode;
use dx_error::{DxError, Location};
use dx_generate::tools_gen::{TOOL_CONFIGS, ToolConfig};
use dx_output::{
    ConfigFileEvent, FinishedCounts, OutputMode, command_finished, command_started,
    config_file_event,
};
use dx_plan::args::Invocation;

use dx_adopt::ownership;
use dx_atomic_fs::StagedFile;
use dx_atomic_fs::path_io::{read_dir, read_if_exists};
use dx_exec_core::common::{check_stdout_write, emit_built, report_dx_error};
use dx_process_core::capture;
use dx_process_core::capture::DEFAULT_TIMEOUT;
use std::fs;

const DX_BASE: &str = "dx base";

struct Entry {
    base: String,
    edited: bool,
    root: Option<String>,
    tool: &'static str,
}

impl Entry {
    fn relation(&self) -> String {
        match self.root {
            None => DX_BASE.to_owned(),
            Some(_) => format!("override of {}", self.base),
        }
    }

    fn text_line(&self) -> String {
        let root = self.root.as_deref().unwrap_or("-");
        let mut line = format!("{}  {}  {}", self.tool, root, self.relation());
        if self.root.is_none() {
            line.push(' ');
            line.push_str(&self.base);
        }
        if self.edited {
            line.push_str("  edited");
        }
        line
    }
}

pub(super) fn root_names(workspace: &Path) -> Result<BTreeSet<String>, DxError> {
    let paths = read_dir(workspace)
        .map_err(io::Error::from)
        .map_err(|error| DxError::from_io(error.to_string(), &error))?;
    let made = made_by_dx(workspace)?;
    let below = dx_generate::root_config_names()
        .filter(|name| name.contains('/') && workspace.join(name).is_file())
        .map(str::to_owned);
    Ok(paths
        .iter()
        .filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
        .chain(below)
        .filter(|name| !made.contains(name.as_str()))
        .collect())
}

fn made_by_dx(workspace: &Path) -> Result<BTreeSet<&'static str>, DxError> {
    dx_generate::made_by_dx(workspace).map_err(|error| {
        DxError::failure(error.to_string())
            .with_location(Some(Location::within(workspace, error.path())))
    })
}

fn entry(
    workspace: &Path,
    config: &ToolConfig,
    root_files: &BTreeSet<String>,
) -> Result<Option<Entry>, DxError> {
    let Some(base) = dx_generate::base_path(config) else {
        return Ok(None);
    };
    let root = dx_generate::root_file(config, root_files).map(str::to_owned);
    let text = match root {
        Some(ref name) => read_if_exists(&workspace.join(name))
            .map_err(io::Error::from)
            .map_err(|error| {
                DxError::from_io(error.to_string(), &error)
                    .with_location(Some(Location::new(name.as_str())))
            })?,
        None => None,
    };
    Ok(Some(Entry {
        base,
        edited: text.is_some_and(|bytes| {
            ownership::override_base(&String::from_utf8_lossy(&bytes)).is_some()
        }),
        root,
        tool: config.id,
    }))
}

fn selected(workspace: &Path) -> Result<Vec<Entry>, DxError> {
    let settings = dx_settings::load(workspace)?;
    let families = dx_adopt::detected_families(&dx_adopt::SourceTree::changing(workspace))
        .map_err(|error| error.in_workspace(workspace))?;
    let root_files = root_names(workspace)?;
    let tools = dx_generate::selected_configs(&settings, &families);
    let mut entries: Vec<Entry> = tools
        .into_iter()
        .filter_map(|tool| entry(workspace, tool, &root_files).transpose())
        .collect::<Result<_, _>>()?;
    entries.sort_by_key(|entry| entry.tool);
    Ok(entries)
}

fn one(workspace: &Path, tool: &str) -> Result<Entry, DxError> {
    let root_files = root_names(workspace)?;
    TOOL_CONFIGS
        .iter()
        .filter(|config| config.id == tool)
        .find_map(|config| entry(workspace, config, &root_files).transpose())
        .transpose()?
        .ok_or_else(|| {
            DxError::usage(format!(
                "unknown tool {tool:?}: it has no dx-owned base to list"
            ))
        })
}

fn files(entry: &Entry) -> Vec<ConfigFileEvent> {
    let event = |file: &str, role: &str, base: Option<String>, edited| ConfigFileEvent {
        tool: entry.tool.to_owned(),
        file: file.to_owned(),
        role: role.to_owned(),
        base,
        edited: Some(edited),
        patch: None,
    };
    let mut files = Vec::new();
    if let Some(root) = entry.root.as_ref() {
        files.push(event(root, "root", Some(entry.relation()), entry.edited));
    }
    files.push(event(
        &entry.base,
        "base",
        entry.root.is_none().then(|| DX_BASE.to_owned()),
        false,
    ));
    files
}

fn diff(workspace: &Path, entry: &Entry) -> Result<String, DxError> {
    let Some(root) = entry.root.as_ref() else {
        return Err(DxError::usage(format!(
            "{} has no root file, so there is no override to diff",
            entry.tool
        )));
    };
    let read = |name: &str| {
        fs::read_to_string(workspace.join(name)).map_err(|error| {
            DxError::from_io(format!("cannot read {name}: {error}; run dx sync"), &error)
        })
    };
    let base = read(&entry.base)?;
    let current = read(root)?;
    let (_, body) = ownership::split_override_header(&current);
    if body == base {
        return Ok(String::new());
    }
    render_patch(&[FilePatch {
        path: root,
        kind: PatchKind::Modify,
        original: &base,
        candidate: body,
    }])
    .map_err(|error| DxError::failure(error.to_string()))
}

pub(super) fn tool_config(tool: &str) -> Result<&'static ToolConfig, DxError> {
    TOOL_CONFIGS
        .iter()
        .find(|config| config.id == tool && dx_generate::base_path(config).is_some())
        .ok_or_else(|| {
            let flag = if TOOL_CONFIGS.iter().any(|config| config.id == tool) {
                format!(
                    "; set `--@rules_dx//config:config_{tool}` to a `dx_tool_config` target instead"
                )
            } else {
                String::new()
            };
            DxError::usage(format!(
                "unknown tool {tool:?}: it has no dx-owned base to override{flag}"
            ))
        })
}

pub(super) fn blob_sha(workspace: &Path, base: &str) -> Result<String, DxError> {
    let output = capture::run_checked(
        capture::git(workspace).args(["hash-object", "--", base]),
        DEFAULT_TIMEOUT,
    )
    .map_err(|error| DxError::infra(error.to_string()))?;
    Ok(output.stdout_text().trim().to_owned())
}

const SAVED_BASES: &str = ".cache/dx/override-bases";

pub(super) fn saved_base(workspace: &Path, sha: &str) -> Option<PathBuf> {
    (matches!(sha.len(), 40 | 64) && sha.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| workspace.join(SAVED_BASES).join(sha))
}

pub(super) fn save_base(workspace: &Path, sha: &str, bytes: &[u8]) -> Result<(), DxError> {
    let Some(path) = saved_base(workspace, sha) else {
        return Ok(());
    };
    path.parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| dx_atomic_fs::write_atomic(&path, bytes))
        .map_err(|error| cannot_write(&format!("{SAVED_BASES}/{sha}"), &error))
}

fn override_tool(workspace: &Path, tool: &str) -> Result<String, DxError> {
    let config = tool_config(tool)?;
    let base = dx_generate::base_path(config).ok_or_else(|| DxError::failure("no base"))?;
    let name = Some(config.root_name)
        .filter(|name| !name.is_empty())
        .or_else(|| dx_generate::own_files(config).next())
        .ok_or_else(|| {
            DxError::usage(format!(
                "dx reads no root config file for {tool}, so a copy of its base would have no effect"
            ))
        })?;
    if config.shipped.len() > 1 {
        return Err(DxError::usage(format!(
            "the base of {tool} is more than one file, so one root file cannot replace it; edit {name} instead"
        )));
    }
    if let Some(root) = dx_generate::root_file(config, &root_names(workspace)?) {
        return Err(root_exists(root));
    }
    let text = fs::read_to_string(workspace.join(&base)).map_err(|error| {
        DxError::from_io(format!("cannot read {base}: {error}; run dx sync"), &error)
    })?;
    let header = if config.comment.is_empty() {
        String::new()
    } else {
        let sha = blob_sha(workspace, &base)?;
        save_base(workspace, &sha, text.as_bytes())?;
        format!("{} dx: override of base {sha}\n", config.comment)
    };
    let copy = format!("{header}{text}");
    if made_by_dx(workspace)?.contains(name) {
        dx_atomic_fs::write_atomic(&workspace.join(name), copy.as_bytes())
            .map_err(|error| cannot_write(name, &error))?;
    } else {
        write_new(workspace, name, &copy)?;
    }
    Ok(name.to_owned())
}

fn root_exists(name: &str) -> DxError {
    DxError::failure(format!(
        "{name} already exists; remove it first to override again"
    ))
}

fn cannot_write(name: &str, error: &io::Error) -> DxError {
    DxError::from_io(format!("cannot write {name}: {error}"), error)
}

fn write_new(workspace: &Path, name: &str, text: &str) -> Result<(), DxError> {
    let created = StagedFile::create(&workspace.join(name))
        .and_then(|mut staged| {
            staged.file_mut().write_all(text.as_bytes())?;
            staged.commit_new()
        })
        .map_err(|error| cannot_write(name, &error))?;
    if created {
        Ok(())
    } else {
        Err(root_exists(name))
    }
}

fn emit_files(
    invocation: &Invocation,
    out: &mut dyn Write,
    events: &[ConfigFileEvent],
    lines: &[String],
) -> Result<(), i32> {
    if invocation.output == OutputMode::Json {
        for event in events {
            emit_built(out, config_file_event(event))?;
        }
        return Ok(());
    }
    for line in lines {
        check_stdout_write(writeln!(out, "{line}"))?;
    }
    Ok(())
}

pub(super) fn execute_config(
    invocation: &Invocation,
    workspace: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let words: Vec<&str> = invocation.targets.iter().map(String::as_str).collect();
    let json = invocation.output == OutputMode::Json;
    let fail = |stdout: &mut dyn Write, stderr: &mut dyn Write, error: &DxError| {
        report_dx_error(
            invocation.output,
            stdout,
            stderr,
            ErrorCode::ConfigFailed,
            error,
        )
    };
    if json && let Err(code) = emit_built(out, command_started("config", "default")) {
        return code;
    }
    let result = match *words.as_slice() {
        ["diff", tool] => {
            let patched = one(workspace, tool)
                .and_then(|entry| diff(workspace, &entry).map(|patch| (entry, patch)));
            match patched {
                Ok((entry, patch)) if json => {
                    let events: Vec<ConfigFileEvent> = files(&entry)
                        .into_iter()
                        .filter(|event| event.role == "root")
                        .map(|event| ConfigFileEvent {
                            patch: Some(patch.clone()),
                            ..event
                        })
                        .collect();
                    emit_files(invocation, out, &events, &[])
                }
                Ok((_, patch)) => check_stdout_write(write!(out, "{patch}")),
                Err(error) => return fail(out, err, &error),
            }
        }
        ["override", tool] => {
            let written = override_tool(workspace, tool)
                .and_then(|name| one(workspace, tool).map(|entry| (entry, name)));
            match written {
                Ok((entry, name)) => {
                    let events: Vec<ConfigFileEvent> = files(&entry)
                        .into_iter()
                        .filter(|event| event.role == "root")
                        .collect();
                    emit_files(invocation, out, &events, &[name])
                }
                Err(error) => return fail(out, err, &error),
            }
        }
        [tool] => match one(workspace, tool) {
            Ok(entry) => {
                let events = files(&entry);
                let lines: Vec<String> = events.iter().map(|event| event.file.clone()).collect();
                emit_files(invocation, out, &events, &lines)
            }
            Err(error) => return fail(out, err, &error),
        },
        _ => match selected(workspace) {
            Ok(entries) => {
                let mut events = Vec::new();
                let mut lines = Vec::new();
                for entry in &entries {
                    let all = files(entry);
                    events.extend(
                        all.into_iter()
                            .filter(|event| event.role == "root" || entry.root.is_none()),
                    );
                    lines.push(entry.text_line());
                }
                emit_files(invocation, out, &events, &lines)
            }
            Err(error) => return fail(out, err, &error),
        },
    };
    if let Err(code) = result {
        return code;
    }
    if json && let Err(code) = emit_built(out, Ok(command_finished(0, &FinishedCounts::default())))
    {
        return code;
    }
    0
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::execute_adoption;
    use crate::test_support::{env, events_of_kind, invocation, json_events};
    use dx_error::ErrorKind;
    use serde_json::Value;

    const FILES: &[(&str, &str)] = &[
        ("MODULE.bazel", ""),
        ("a.py", ""),
        ("b.hs", ""),
        ("ruff.toml", "[lint]\nignore = [\"E501\"]\n"),
        (".cache/dx/config/ast_grep/base.yml", "ruleDirs: []\n"),
        (".cache/dx/config/pydoclint/base.toml", "[tool.pydoclint]\n"),
        (".cache/dx/config/tsconfig/base.json", "{}\n"),
        (".cache/dx/config/ruff/base.toml", "[lint]\n"),
        (".cache/dx/config/hlint/base.yaml", "- warn: {name: x}\n"),
        (".cache/dx/config/stylelint/base.json", "{}\n"),
    ];

    fn workspace(files: &[(&str, &str)]) -> dx_test_scratch::TempDir {
        let scratch = dx_test_scratch::tempdir("config-verb-");
        for &(name, text) in files {
            let _file = dx_testing::write_at(scratch.path(), name, text);
        }
        scratch
    }

    fn run(scratch: &Path, words: &[&str]) -> (i32, String) {
        let mut out = Vec::new();
        let code = execute_adoption(&invocation(words), env(scratch, &mut out, &mut Vec::new()));
        (code, String::from_utf8(out).expect("utf8"))
    }

    fn run_err(scratch: &Path, words: &[&str]) -> (i32, String) {
        let mut err = Vec::new();
        let code = execute_adoption(&invocation(words), env(scratch, &mut Vec::new(), &mut err));
        (code, String::from_utf8(err).expect("utf8"))
    }

    #[test]
    fn a_tool_without_a_base_names_its_config_flag_and_a_typo_does_not() {
        let said = |tool: &str| tool_config(tool).err().map(|error| error.to_string());
        let known = said("pmd").unwrap_or_default();
        assert!(known.contains("config:config_pmd"), "{known}");
        let typo = said("pmdd").unwrap_or_default();
        assert!(!typo.contains("config_"), "{typo}");
    }

    #[test]
    fn lists_one_line_per_selected_tool() {
        let scratch = workspace(FILES);
        let (code, out) = run(scratch.path(), &["config"]);
        assert_eq!(code, 0i32, "{out}");
        assert!(
            out.contains("tombi  -  dx base .cache/dx/config/tombi/base.toml\n"),
            "{out}"
        );
        assert!(
            out.contains("ruff  ruff.toml  override of .cache/dx/config/ruff/base.toml\n"),
            "{out}"
        );
        assert!(!out.contains("edited"), "{out}");
    }

    #[test]
    fn marks_a_root_file_with_the_override_header() {
        let mut files = FILES.to_vec();
        files.push(("ruff.toml", "# dx: override of base abc123\n[lint]\n"));
        let scratch = workspace(&files);
        let (_, out) = run(scratch.path(), &["config"]);
        assert!(
            out.contains("ruff  ruff.toml  override of .cache/dx/config/ruff/base.toml  edited\n"),
            "{out}"
        );
    }

    #[test]
    fn a_root_file_that_cannot_be_read_is_an_error() {
        let scratch = workspace(&[]);
        let root = scratch.path().join("ruff.toml");
        fs::create_dir_all(&root).expect("a directory as the root file");
        let (code, err) = run_err(scratch.path(), &["config", "ruff"]);
        assert_eq!(code, 36i32, "{err}");
        assert!(
            err.contains(&format!("cannot read {}: ", root.display())),
            "{err}"
        );
    }

    #[test]
    fn a_workspace_root_that_cannot_be_listed_is_an_error() {
        let scratch = workspace(&[]);
        let gone = scratch.path().join("gone");
        let (code, err) = run_err(&gone, &["config", "ruff"]);
        assert_eq!(code, 1i32, "{err}");
        assert!(
            err.contains(&format!("cannot list {}: ", gone.display())),
            "{err}"
        );
    }

    #[test]
    fn a_tool_lists_the_files_it_reads_in_order() {
        let mut files = FILES.to_vec();
        files.push((".hlint.yaml", "- warn: {name: y}\n"));
        let scratch = workspace(&files);
        let (code, out) = run(scratch.path(), &["config", "hlint"]);
        assert_eq!(code, 0i32);
        assert_eq!(out, ".hlint.yaml\n.cache/dx/config/hlint/base.yaml\n");
        let (_, out_2) = run(scratch.path(), &["config", "ruff"]);
        assert_eq!(out_2, "ruff.toml\n.cache/dx/config/ruff/base.toml\n");
    }

    #[test]
    fn json_has_one_event_per_tool() {
        let scratch = workspace(FILES);
        let (code, out) = run(scratch.path(), &["config", "--output=json"]);
        assert_eq!(code, 0i32);
        let events = json_events(&out);
        let files = events_of_kind(&events, "config_file");
        let ruff = files
            .iter()
            .find(|file| file["tool"] == "ruff")
            .expect("ruff");
        assert_eq!(ruff["role"], "root");
        assert_eq!(ruff["path"], "ruff.toml");
        assert_eq!(ruff["edited"], false);
    }

    #[test]
    fn diff_shows_the_override_against_its_base() {
        let mut files = FILES.to_vec();
        files.push((".hlint.yaml", "- warn: {name: y}\n"));
        let scratch = workspace(&files);
        let (code, out) = run(scratch.path(), &["config", "diff", "hlint"]);
        assert_eq!(code, 0i32);
        assert!(out.contains("-- warn: {name: x}\n"), "{out}");
        assert!(out.contains("+- warn: {name: y}\n"), "{out}");
    }

    #[test]
    fn override_copies_the_base_behind_a_header() {
        let scratch = workspace(FILES);
        let git = |args: &[&str]| dx_test_git::git_ok(scratch.path(), scratch.path(), args);
        dx_test_git::init_main(scratch.path(), scratch.path());
        let (code, out) = run(scratch.path(), &["config", "override", "hlint"]);
        assert_eq!(code, 0i32, "{out}");
        let sha = git(&["hash-object", ".cache/dx/config/hlint/base.yaml"]);
        let text = fs::read_to_string(scratch.path().join(".hlint.yaml")).expect("root");
        assert_eq!(
            text,
            format!(
                "# dx: override of base {}\n- warn: {{name: x}}\n",
                sha.trim()
            )
        );
        assert_eq!(ownership::override_base(&text), Some(sha.trim()));
        assert_ne!(
            run(scratch.path(), &["config", "override", "hlint"]).0,
            0i32
        );
    }

    fn assert_json_lines(out: &str) -> Vec<Value> {
        let lines: Vec<Value> = out
            .lines()
            .map(|line| {
                serde_json::from_str(line).unwrap_or_else(|error| panic!("{line:?}: {error}"))
            })
            .collect();
        assert!(lines.iter().all(Value::is_object), "{out}");
        assert_eq!(lines.first().expect("first")["event"], "command_started");
        assert_eq!(lines.last().expect("last")["event"], "command_finished");
        lines
    }

    #[test]
    fn json_diff_is_one_event_with_the_patch() {
        let mut files = FILES.to_vec();
        files.push((".hlint.yaml", "- warn: {name: y}\n"));
        let scratch = workspace(&files);
        let (code, out) = run(
            scratch.path(),
            &["config", "diff", "hlint", "--output=json"],
        );
        assert_eq!(code, 0i32, "{out}");
        let lines = assert_json_lines(&out);
        assert_eq!(lines.len(), 3, "{out}");
        let event = &lines[1];
        assert_eq!(event["event"], "config_file");
        assert_eq!(event["tool"], "hlint");
        assert_eq!(event["path"], ".hlint.yaml");
        assert_eq!(event["role"], "root");
        let patch = event["patch"].as_str().expect("patch");
        assert!(patch.contains("-- warn: {name: x}\n"), "{patch}");
        assert!(patch.contains("+- warn: {name: y}\n"), "{patch}");
    }

    #[test]
    fn json_override_is_one_event_with_the_written_file() {
        let scratch = workspace(FILES);
        dx_test_git::init_main(scratch.path(), scratch.path());
        let (code, out) = run(
            scratch.path(),
            &["config", "override", "hlint", "--output=json"],
        );
        assert_eq!(code, 0i32, "{out}");
        let lines = assert_json_lines(&out);
        assert_eq!(lines.len(), 3, "{out}");
        let event = &lines[1];
        assert_eq!(event["event"], "config_file");
        assert_eq!(event["path"], ".hlint.yaml");
        assert_eq!(event["role"], "root");
        assert_eq!(
            event["base"],
            "override of .cache/dx/config/hlint/base.yaml"
        );
        assert!(event.get("patch").is_none(), "{out}");
        assert!(scratch.path().join(".hlint.yaml").is_file());
    }

    #[test]
    fn diff_of_a_fresh_override_shows_no_header() {
        let scratch = workspace(FILES);
        dx_test_git::init_main(scratch.path(), scratch.path());
        assert_eq!(
            run(scratch.path(), &["config", "override", "hlint"]).0,
            0i32
        );
        let (code, out) = run(scratch.path(), &["config", "diff", "hlint"]);
        assert_eq!(code, 0i32, "{out}");
        assert_eq!(out, "");
    }

    #[test]
    fn override_keeps_an_existing_root_file() {
        let scratch = workspace(FILES);
        let root = scratch.path().join("ruff.toml");
        let before = fs::read_to_string(&root).expect("root");
        assert_ne!(run(scratch.path(), &["config", "override", "ruff"]).0, 0i32);
        assert_eq!(fs::read_to_string(&root).expect("root"), before);
    }

    #[test]
    fn override_replaces_a_root_file_dx_made() {
        let scratch = workspace(FILES);
        let root = scratch.path();
        dx_test_git::init_main(root, root);
        let config = tool_config("ruff").expect("ruff");
        fs::write(root.join("ruff.toml"), config.root_text).expect("stub");
        assert!(!root_names(root).expect("names").contains("ruff.toml"));
        let (code, out) = run(root, &["config", "override", "ruff"]);
        assert_eq!((code, out.trim()), (0i32, "ruff.toml"));
        let copy = fs::read_to_string(root.join("ruff.toml")).expect("copy");
        assert_eq!(
            ownership::split_override_header(&copy).1,
            fs::read_to_string(root.join(".cache/dx/config/ruff/base.toml")).expect("base")
        );
        assert!(root_names(root).expect("names").contains("ruff.toml"));
    }

    #[test]
    fn a_root_file_that_appears_before_the_write_is_kept() {
        let scratch = workspace(FILES);
        let root = scratch.path().join("ruff.toml");
        let before = fs::read_to_string(&root).expect("root");
        let taken = write_new(scratch.path(), "ruff.toml", "new\n").expect_err("root file exists");
        assert_eq!(taken.kind(), ErrorKind::Failure);
        assert_eq!(fs::read_to_string(&root).expect("root"), before);
    }

    #[test]
    fn override_keeps_a_root_tsconfig() {
        let mut files = FILES.to_vec();
        files.push(("tsconfig.json", "{\"files\": []}\n"));
        let scratch = workspace(&files);
        dx_test_git::init_main(scratch.path(), scratch.path());
        assert_ne!(run(scratch.path(), &["config", "override", "tsc"]).0, 0i32);
        assert_eq!(
            fs::read_to_string(scratch.path().join("tsconfig.json")).expect("root"),
            "{\"files\": []}\n"
        );
    }

    #[test]
    fn override_refuses_a_tool_that_a_copy_of_its_base_cannot_serve() {
        let scratch = workspace(FILES);
        let before = root_names(scratch.path()).expect("names");
        for (tool, reason) in [
            ("ast_grep", "dx reads no root config file for ast_grep"),
            ("pydoclint", "dx reads no root config file for pydoclint"),
            ("tsc", "dx reads no root config file for tsc"),
            ("vale", "edit .vale.ini instead"),
        ] {
            let (code, message) = run_err(scratch.path(), &["config", "override", tool]);
            assert_eq!(code, 2i32, "{message}");
            assert!(message.contains(reason), "{message}");
        }
        assert_eq!(root_names(scratch.path()), Ok(before));
    }

    #[test]
    fn override_of_a_format_without_comments_is_the_bare_base() {
        let scratch = workspace(FILES);
        let (code, out) = run(scratch.path(), &["config", "override", "stylelint"]);
        assert_eq!(code, 0i32, "{out}");
        let root = scratch.path().join(out.trim());
        assert_eq!(fs::read_to_string(root).expect("root"), "{}\n");
    }

    #[test]
    fn unknown_tool_and_missing_override_fail() {
        let scratch = workspace(FILES);
        assert_ne!(run(scratch.path(), &["config", "nope"]).0, 0i32);
        assert_ne!(run(scratch.path(), &["config", "diff", "hlint"]).0, 0i32);
    }

    #[test]
    fn errors_carry_their_kind() {
        let scratch = workspace(FILES);
        let unknown = one(scratch.path(), "nope").err().expect("unknown tool");
        assert_eq!(unknown.kind(), ErrorKind::Usage);
        let taken = override_tool(scratch.path(), "ruff").expect_err("root file exists");
        assert_eq!(taken.kind(), ErrorKind::Failure);
        let (code, _) = run_err(scratch.path(), &["config", "nope"]);
        assert_eq!(code, 2i32);
    }
}
