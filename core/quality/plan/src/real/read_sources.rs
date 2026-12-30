use super::python::{checks_notebook, is_notebook};
use super::{RunnerError, execution};
use crate::FileInput;
use quality_manifest::kubernetes_preflight;
use quality_preflight::{
    cloudformation_preflight, page_links, qml_script_preflight, shell_preflight, sqlfluff_preflight,
};
use std::path::Path;

const READERS: &[&str] = &[
    "ast_grep",
    "avro_tools",
    "biome",
    "buf",
    "capnp",
    "cfn_lint",
    "cue",
    "eslint",
    "helm",
    "kubeconform",
    "lychee",
    "notebook_outputs",
    "ruff",
    "shellcheck",
    "shfmt",
    "sorbet",
    "sqlfluff",
    "ty",
];

const RESOLVE_READERS: &[&str] = &["avro_tools", "buf", "capnp", "qmllint"];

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

pub(super) fn facts(
    tool_id: &str,
    files: Vec<String>,
    sources: &[FileInput],
    subject: Option<&str>,
) -> Result<Facts, RunnerError> {
    let bytes_of = |path: &str| {
        sources
            .iter()
            .find(|source| source.path == path)
            .map(|source| source.bytes.as_slice())
            .ok_or_else(|| execution(tool_id, format!("plan did not read {path}")))
    };
    match tool_id {
        "biome" | "eslint" => {
            let mut scripts = Vec::with_capacity(files.len());
            for file in files {
                if qml_script_preflight::check_script(bytes_of(&file)?).is_none() {
                    scripts.push(file);
                }
            }
            Ok(Facts {
                documents: Vec::new(),
                spawns: !scripts.is_empty(),
                files: scripts,
            })
        }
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
                let bytes = bytes_of(&file)?;
                let runs = if tool_id == "shfmt" {
                    shell_preflight::check_format(&file, bytes, subject.unwrap_or_default())
                        .is_empty()
                } else {
                    shell_preflight::check_script(&file, bytes).is_none()
                };
                if runs {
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
        "lychee" => {
            let mut pages = Vec::new();
            for file in files.iter().filter(|file| page_links::lists_links(file)) {
                pages.push(page_links::page(
                    file,
                    &String::from_utf8_lossy(bytes_of(file)?),
                ));
            }
            Ok(Facts {
                documents: pages,
                files,
                spawns: true,
            })
        }
        "ast_grep" | "notebook_outputs" | "ruff" | "ty" => {
            let mut readable = Vec::with_capacity(files.len());
            for file in files {
                if !is_notebook(Path::new(&file))
                    || checks_notebook(tool_id, &file, bytes_of(&file)?)?
                {
                    readable.push(file);
                }
            }
            Ok(Facts {
                documents: Vec::new(),
                spawns: !readable.is_empty(),
                files: readable,
            })
        }
        "sorbet" => {
            let mut typed = false;
            for file in &files {
                typed |= has_typed_sigil(bytes_of(file)?);
            }
            Ok(Facts {
                documents: Vec::new(),
                files,
                spawns: typed,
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

fn has_typed_sigil(source: &[u8]) -> bool {
    source.split(|byte| *byte == b'\n').any(|line| {
        line.trim_ascii_start()
            .strip_prefix(b"#")
            .is_some_and(|comment| comment.trim_ascii_start().starts_with(b"typed:"))
    })
}
