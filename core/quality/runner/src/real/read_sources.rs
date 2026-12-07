use super::{RunnerError, execution};
use crate::FileInput;
use quality_manifest::kubernetes_preflight;
use quality_preflight::cloudformation_preflight;

/// The tools whose plan reads the source files; the Starlark `reads_sources` table key adds those files to the plan action's inputs.
const READERS: &[&str] = &[
    "buf",
    "cfn_lint",
    "cue",
    "kubeconform",
    "pkl",
    "taplo",
    "ty",
];

/// The tools whose plan also reads the resolve files, as qmllint reads the `qmldir` files that name its import roots.
const RESOLVE_READERS: &[&str] = &["buf", "qmllint"];

/// What the plan derives from the sources of one stage: the files its spawn reads, the documents it writes for the spawn, and whether it spawns at all.
pub(super) struct Facts {
    pub documents: Vec<String>,
    pub files: Vec<String>,
    pub spawns: bool,
}

pub(crate) fn reads_resolves(tool_id: &str) -> bool {
    RESOLVE_READERS.contains(&tool_id)
}

/// The tools whose search paths are install trees the plan and the parse look into, as ty finds the `site-packages` directory of a wheel install.
pub(crate) fn reads_search_paths(tool_id: &str) -> bool {
    tool_id == "ty"
}

pub(crate) fn reads_sources(tool_id: &str) -> bool {
    READERS.contains(&tool_id)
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
        "kubeconform" => {
            let mut documents = Vec::new();
            for file in &files {
                let checked = kubernetes_preflight::check_file(file, bytes_of(file)?);
                documents.extend(checked.documents.into_iter().map(|document| document.text));
            }
            Ok(Facts {
                spawns: !documents.is_empty(),
                documents,
                files,
            })
        }
        _ => Ok(Facts {
            documents: Vec::new(),
            files,
            spawns: true,
        }),
    }
}
