use super::python::{is_notebook, notebook_text};
use super::{RunnerError, execution};
use crate::FileInput;
use quality_manifest::kubernetes_preflight;
use quality_preflight::{cloudformation_preflight, sqlfluff_preflight};
use std::path::Path;

const READERS: &[&str] = &[
    "buf",
    "cfn_lint",
    "cue",
    "helm",
    "kubeconform",
    "notebook_outputs",
    "pkl",
    "ruff",
    "shellcheck",
    "shfmt",
    "sqlfluff",
    "taplo",
    "ty",
];

const SHELLS: &[&str] = &["ash", "bash", "dash", "ksh", "mksh", "sh"];

const RESOLVE_READERS: &[&str] = &["buf", "qmllint", "taplo"];

pub(super) struct Facts {
    pub documents: Vec<String>,
    pub files: Vec<String>,
    pub spawns: bool,
}

pub(crate) fn reads_resolves(tool_id: &str) -> bool {
    RESOLVE_READERS.contains(&tool_id)
}

pub(crate) fn plans_search_paths(tool_id: &str) -> bool {
    ["dart", "ty"].contains(&tool_id)
}

pub(crate) fn reads_sources(tool_id: &str) -> bool {
    READERS.contains(&tool_id)
}

fn has_shell_shebang(bytes: &[u8]) -> bool {
    let line = bytes.split(|byte| *byte == b'\n').next().unwrap_or(bytes);
    let Some(command) = line
        .strip_prefix(b"#!")
        .and_then(|command| core::str::from_utf8(command).ok())
    else {
        return false;
    };
    let mut words = command
        .split_ascii_whitespace()
        .map(|word| word.rsplit('/').next().unwrap_or(word));
    let program = match words.next() {
        Some("env") => words.find(|word| !word.starts_with('-') && !word.contains('=')),
        program => program,
    };
    program.is_some_and(|name| SHELLS.contains(&name))
}

pub(super) fn facts(
    tool_id: &str,
    files: Vec<String>,
    sources: &[FileInput],
) -> Result<Facts, RunnerError> {
    let bytes_of = |path: &str| {
        sources
            .iter()
            .find(|source| source.path == path)
            .map(|source| source.bytes.as_slice())
            .ok_or_else(|| execution(tool_id, format!("plan did not read {path}")))
    };
    match tool_id {
        "cfn_lint" => {
            let mut linted = Vec::with_capacity(files.len());
            for file in files {
                if cloudformation_preflight::check_template(&file, bytes_of(&file)?).is_none() {
                    linted.push(file);
                }
            }
            Ok(Facts {
                documents: Vec::new(),
                spawns: !linted.is_empty(),
                files: linted,
            })
        }
        "shellcheck" | "shfmt" => {
            let mut scripts = Vec::with_capacity(files.len());
            for file in files {
                if Path::new(&file).extension().is_some() || has_shell_shebang(bytes_of(&file)?) {
                    scripts.push(file);
                }
            }
            Ok(Facts {
                documents: Vec::new(),
                spawns: !scripts.is_empty(),
                files: scripts,
            })
        }
        "kubeconform" => {
            let mut documents = Vec::new();
            let mut ordered: Vec<&String> = files.iter().collect();
            ordered.sort();
            for file in ordered {
                let checked = kubernetes_preflight::check_file(file, bytes_of(file)?);
                documents.extend(checked.documents.into_iter().map(|document| document.text));
            }
            Ok(Facts {
                spawns: !documents.is_empty(),
                documents,
                files,
            })
        }
        "notebook_outputs" | "ruff" => {
            for file in files.iter().filter(|file| is_notebook(Path::new(file))) {
                let _unused = notebook_text(tool_id, file, bytes_of(file)?.to_vec())?;
            }
            Ok(Facts {
                documents: Vec::new(),
                files,
                spawns: true,
            })
        }
        "sqlfluff" => {
            for file in &files {
                sqlfluff_preflight::check_inline_config(bytes_of(file)?)
                    .map_err(|error| execution(tool_id, format!("{error} (in {file})")))?;
            }
            Ok(Facts {
                documents: Vec::new(),
                files,
                spawns: true,
            })
        }
        _ => Ok(Facts {
            documents: Vec::new(),
            files,
            spawns: true,
        }),
    }
}
