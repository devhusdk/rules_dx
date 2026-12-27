use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::config_tools::ZIZMOR_DEFAULTS;
use super::explicit_steps::staged_path;
use super::{
    BICEP_CONFIG_REL, BICEP_HOME_REL, RealBackend, RealTool, RunnerError, Scratch, execution,
    lines_of, missing_base, parent_rel,
};

pub(crate) const BASE_TOOLS: &[&str] = &[
    "bicep",
    "biome",
    "checkmake",
    "credo",
    "detekt",
    "docstrfmt",
    "dscanner",
    "elvis",
    "gersemi",
    "gplint",
    "hadolint",
    "hlint",
    "luals",
    "mbake",
    "pmd",
    "redocly",
    "regal",
    "rustfmt",
    "scalafix",
    "scalafmt",
    "selene",
    "stylelint",
    "tflint",
];

const SCALAFMT_SHIPPED_REL: &str = "core/quality/configs/scalafmt/config.conf";

const SCALAFIX_SHIPPED_REL: &str = "core/quality/configs/scalafix/config.conf";

const SCALAFIX_SCALA2_RULE: &[u8] = b"ExplicitResultTypes";

const SHFMT_CONFIG_REL: &str = ".editorconfig";

const SHFMT_EDITORCONFIG: &[u8] = b"root = true\n\n";

const FANTOMAS_CONFIG_REL: &str = ".editorconfig";

const FANTOMAS_EDITORCONFIG: &[u8] = b"root = true\n\n[*.{fs,fsi,fsx}]\nend_of_line = lf\n";

pub(super) const ZIZMOR_CONFIG_REL: &str = "dx-zizmor/zizmor.yml";

const FSHARPLINT_CONTEXT_REL: &str = "dx-fsharplint/context.json";

pub(crate) const SELENE_STD_STAGED: &str = "dx-selene/lua54.yml";

const SELENE_STD_FILE: &str = "lua54.yml";

pub(super) struct FsharplintInputs {
    pub assembly: String,
    pub compile: Vec<PathBuf>,
    pub defines: Vec<String>,
    pub langversion: String,
    pub refs: Vec<PathBuf>,
}

pub(super) struct ScalafixClasspath {
    pub classpath: Vec<PathBuf>,
    pub extracts: Vec<(PathBuf, PathBuf)>,
}

impl RealBackend {
    pub(super) fn ansible_collection_dirs(
        tool_id: &str,
        staged: &[&str],
        scratch: &Scratch,
    ) -> Result<Vec<PathBuf>, RunnerError> {
        let roots = ansible_collections_roots(staged.iter().copied())
            .map_err(|detail| execution(tool_id, detail))?;
        roots
            .iter()
            .map(|root| {
                if root.is_empty() {
                    Ok(scratch.root().to_path_buf())
                } else {
                    scratch
                        .resolve(Path::new(root))
                        .map_err(|err| execution(tool_id, format!("collections root: {err}")))
                }
            })
            .collect()
    }

    pub(super) fn biome_config_dir(
        tool: &RealTool,
        scratch: &Scratch,
    ) -> Result<PathBuf, RunnerError> {
        const TOOL_ID: &str = "biome";
        let Some(rel) = tool.config_rel.as_deref() else {
            return Err(missing_base(TOOL_ID));
        };
        let dir_rel = Path::new(rel)
            .parent()
            .and_then(|parent| parent.to_str())
            .unwrap_or_default();
        let dir = if dir_rel.is_empty() {
            scratch.root().to_path_buf()
        } else {
            scratch
                .resolve(Path::new(dir_rel))
                .map_err(|err| execution(TOOL_ID, format!("scratch config: {err}")))?
        };
        Ok(dir)
    }

    pub(super) fn config_abs(
        tool_id: &str,
        tool: &RealTool,
        scratch: &Scratch,
    ) -> Result<Option<PathBuf>, RunnerError> {
        if BASE_TOOLS.contains(&tool_id) && tool.upstream_diagnostics.is_empty() {
            let Some(rel) = tool.config_rel.as_deref() else {
                return Err(missing_base(tool_id));
            };
            return scratch
                .resolve(Path::new(rel))
                .map(Some)
                .map_err(|err| execution(tool_id, format!("scratch config: {err}")));
        }
        if tool_id == "kubeconform" && tool.upstream_diagnostics.is_empty() {
            let Some(rel) = tool.config_rel.as_deref() else {
                return Err(execution(
                    tool_id,
                    format!("{tool_id} needs a kubernetes_schemas config"),
                ));
            };
            return scratch
                .resolve(Path::new(rel))
                .map(Some)
                .map_err(|err| execution(tool_id, format!("scratch config: {err}")));
        }
        tool.config_rel
            .as_deref()
            .map(|rel| {
                scratch
                    .resolve(Path::new(rel))
                    .map_err(|err| execution(tool_id, format!("scratch config: {err}")))
            })
            .transpose()
    }

    pub(super) fn cwd_rel(tool_id: &str, config_rel: Option<&str>) -> String {
        match tool_id {
            "biome" | "buildifier" | "vale" | "staticcheck" | "tombi" => {
                config_rel.map(parent_rel).unwrap_or_default()
            }
            "ruff" => config_rel
                .filter(|rel| !rel.starts_with("_external/"))
                .map(parent_rel)
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    pub(super) fn fsharplint_context(
        tool_id: &str,
        tool: &RealTool,
        scratch: &Scratch,
        pairs: &[(String, PathBuf)],
    ) -> Result<FsharplintInputs, RunnerError> {
        let bytes = tool
            .tool_files
            .iter()
            .find(|entry| entry.0 == FSHARPLINT_CONTEXT_REL)
            .map(|entry| &entry.1)
            .ok_or_else(|| {
                execution(
                    tool_id,
                    "fsharplint needs the target compile context; the F# aspect did not supply it"
                        .to_owned(),
                )
            })?;
        let doc: serde_json::Value = serde_json::from_slice(bytes)
            .map_err(|err| execution(tool_id, format!("fsharplint context: {err}")))?;
        let strings = |key: &str| -> Result<Vec<String>, RunnerError> {
            doc.get(key)
                .and_then(serde_json::Value::as_array)
                .ok_or_else(|| execution(tool_id, format!("fsharplint context: missing {key}")))?
                .iter()
                .map(|item| {
                    item.as_str().map(str::to_owned).ok_or_else(|| {
                        execution(tool_id, format!("fsharplint context: bad {key} entry"))
                    })
                })
                .collect()
        };
        let mut compile = Vec::new();
        for source in strings("sources")? {
            let Some(entry) = pairs.iter().find(|pair| pair.0 == source) else {
                return Err(execution(
                    tool_id,
                    format!("fsharplint context: compile source {source} was not staged"),
                ));
            };
            compile.push(entry.1.clone());
        }
        let refs = strings("refs")?
            .iter()
            .map(|rel| staged_path(scratch.root(), rel))
            .collect();
        let assembly = doc
            .get("assembly")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| execution(tool_id, "fsharplint context: missing assembly".to_owned()))?
            .to_owned();
        Ok(FsharplintInputs {
            assembly,
            compile,
            defines: strings("defines")?,
            langversion: doc
                .get("langversion")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            refs,
        })
    }

    pub(super) fn gofumpt_lang(tool: &RealTool) -> Result<&str, RunnerError> {
        const TOOL_ID: &str = "gofumpt";
        tool.edition.as_deref().ok_or_else(|| {
            execution(
                TOOL_ID,
                "missing tool edition: the quality aspect must pass the Go language version via --tool-edition".to_owned(),
            )
        })
    }

    pub(super) fn latexindent_cruft(root: &Path) -> PathBuf {
        staged_path(root, super::tool_env::LATEXINDENT_CRUFT_REL)
    }

    pub(super) fn rustfmt_edition(tool: &RealTool) -> Result<&str, RunnerError> {
        const TOOL_ID: &str = "rustfmt";
        tool.edition.as_deref().ok_or_else(|| {
            execution(
                TOOL_ID,
                "missing tool edition: the quality aspect must pass the CrateInfo edition as the request tool edition".to_owned(),
            )
        })
    }
}

pub(super) fn written_config<'tool>(
    tool_id: &str,
    tool: &'tool RealTool,
    root: &Path,
) -> Option<(&'tool str, Vec<u8>)> {
    let bound = tool.bound_config();
    match tool_id {
        "bicep" => Some((
            BICEP_CONFIG_REL,
            pin_bicep_cache(bound.map(<[u8]>::to_vec), root),
        )),
        "fantomas" => Some((FANTOMAS_CONFIG_REL, FANTOMAS_EDITORCONFIG.to_vec())),
        "scalafix" => {
            let rel = tool.config_rel.as_deref()?;
            let scala3 = tool.args.iter().any(|arg| arg == "--scala-version");
            (scala3 && Path::new(rel).ends_with(SCALAFIX_SHIPPED_REL))
                .then(|| bound.map(|conf| (rel, scala3_rules(conf))))?
        }
        "scalafmt" => {
            let rel = tool.config_rel.as_deref()?;
            Some((rel, scalafmt_config(rel, bound?, tool.dialect.as_deref()?)))
        }
        "shfmt" => Some((SHFMT_CONFIG_REL, shfmt_editorconfig(bound))),
        "zizmor" => Some((ZIZMOR_CONFIG_REL, zizmor_config(bound))),
        _ => None,
    }
}

fn scalafmt_config(rel: &str, bound: &[u8], dialect: &str) -> Vec<u8> {
    let at = if Path::new(rel).ends_with(SCALAFMT_SHIPPED_REL) {
        bound.len()
    } else {
        first_setting(bound)
    };
    let (before, settings) = bound.split_at(at);
    [
        before,
        format!("runner.dialect = {dialect}\n").as_bytes(),
        settings,
    ]
    .concat()
}

fn scala3_rules(conf: &[u8]) -> Vec<u8> {
    conf.split_inclusive(|byte| *byte == b'\n')
        .filter(|line| line.trim_ascii() != SCALAFIX_SCALA2_RULE)
        .flatten()
        .copied()
        .collect()
}

fn first_setting(hocon: &[u8]) -> usize {
    let mut rest = hocon.strip_prefix("\u{feff}".as_bytes()).unwrap_or(hocon);
    loop {
        rest = rest.trim_ascii_start();
        if !rest.starts_with(b"#") && !rest.starts_with(b"//") {
            break;
        }
        let line = rest
            .iter()
            .position(|byte| *byte == b'\n')
            .unwrap_or(rest.len());
        rest = rest.split_at(line).1;
    }
    hocon.len() - rest.strip_prefix(b"{").unwrap_or(rest).len()
}

fn shfmt_editorconfig(bound: Option<&[u8]>) -> Vec<u8> {
    let mut out = SHFMT_EDITORCONFIG.to_vec();
    out.extend_from_slice(bound.unwrap_or_default());
    out
}

fn zizmor_config(bound: Option<&[u8]>) -> Vec<u8> {
    let lines = bound.map_or(Cow::Borrowed(ZIZMOR_DEFAULTS), String::from_utf8_lossy);
    let rules: serde_json::Map<String, serde_json::Value> = lines_of(&lines)
        .into_iter()
        .skip(1)
        .map(|rule| (rule, serde_json::json!({"disable": true})))
        .collect();
    serde_json::json!({ "rules": rules })
        .to_string()
        .into_bytes()
}

fn strip_json_comments(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let Some(&byte) = bytes.get(i) else {
            break;
        };
        if in_string {
            out.push(byte);
            if let (b'\\', Some(&next)) = (byte, bytes.get(i + 1)) {
                out.push(next);
                i += 1;
            } else if byte == b'"' {
                in_string = false;
            }
        } else if byte == b'"' {
            in_string = true;
            out.push(byte);
        } else if byte == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while bytes.get(i).is_some_and(|ch| *ch != b'\n') {
                i += 1;
            }
            continue;
        } else if byte == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < bytes.len() && bytes.get(i..i + 2) != Some(b"*/".as_slice()) {
                i += 1;
            }
            i += 2;
            out.push(b' ');
            continue;
        } else {
            out.push(byte);
        }
        i += 1;
    }
    out
}

fn pin_bicep_cache(bound: Option<Vec<u8>>, root: &Path) -> Vec<u8> {
    let mut config = match bound {
        None => serde_json::Value::Object(serde_json::Map::new()),
        Some(bytes) => {
            match serde_json::from_slice::<serde_json::Value>(&strip_json_comments(&bytes)) {
                Ok(value) if value.is_object() => value,
                _ => return bytes,
            }
        }
    };
    if let Some(object) = config.as_object_mut() {
        let _unused = object.insert(
            "cacheRootDirectory".to_owned(),
            serde_json::Value::String(
                staged_path(root, BICEP_HOME_REL)
                    .join(".bicep")
                    .to_string_lossy()
                    .into_owned(),
            ),
        );
    }
    let mut out = serde_json::to_vec_pretty(&config).unwrap_or_else(|_| b"{}\n".to_vec());
    out.push(b'\n');
    out
}

pub(crate) fn selene_std_rel<'rel, I>(tool: &RealTool, rels: I) -> Option<&'static str>
where
    I: IntoIterator<Item = &'rel Path>,
{
    let config_dir = tool
        .config_rel
        .as_deref()
        .and_then(|rel| Path::new(rel).parent())
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let rels: Vec<&Path> = rels
        .into_iter()
        .filter(|rel| *rel != Path::new(SELENE_STD_STAGED))
        .collect();
    let ships = ["lua54.yml", "lua54.yaml", "lua54.toml"]
        .iter()
        .any(|name| {
            rels.contains(&Path::new(name)) || rels.contains(&config_dir.join(name).as_path())
        });
    (!ships).then_some(SELENE_STD_FILE)
}

pub(super) fn ansible_collections_roots<'a, I>(rels: I) -> Result<Vec<String>, String>
where
    I: IntoIterator<Item = &'a str>,
{
    let mut owners: BTreeMap<(String, String), String> = BTreeMap::new();
    let mut roots = alloc::collections::BTreeSet::new();
    for rel in rels {
        let parts: Vec<&str> = rel.split('/').collect();
        let Some(at) = parts.iter().position(|part| *part == "ansible_collections") else {
            continue;
        };
        if parts.len() < at + 4 {
            continue;
        }
        let (Some(prefix), Some(namespace), Some(name)) =
            (parts.get(..at), parts.get(at + 1), parts.get(at + 2))
        else {
            continue;
        };
        let root = prefix.join("/");
        let key = ((*namespace).to_owned(), (*name).to_owned());
        match owners.get(&key) {
            Some(first) if *first != root => {
                return Err(format!(
                    "ansible collection {}.{} is staged under two roots ({first:?} and {root:?})",
                    key.0, key.1
                ));
            }
            Some(_) => {}
            None => {
                let _unused = owners.insert(key, root.clone());
            }
        }
        let _unused = roots.insert(root);
    }
    Ok(roots.into_iter().collect())
}

fn is_qmldir(path: &Path) -> bool {
    path.file_name().and_then(std::ffi::OsStr::to_str) == Some("qmldir")
}

pub(super) fn qml_import_roots_of_texts<'text>(
    context: impl IntoIterator<Item = (&'text Path, &'text str)>,
) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for (absolute, text) in context {
        if is_qmldir(absolute) {
            add_qml_root(&mut roots, absolute, text);
        }
    }
    roots
}

fn add_qml_root(roots: &mut Vec<PathBuf>, qmldir: &Path, text: &str) {
    let Some(uri) = text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("module "))
        .map(str::trim)
        .next()
    else {
        return;
    };
    let mut root = qmldir.parent().map(Path::to_path_buf).unwrap_or_default();
    for segment in uri.rsplit('.') {
        if root.file_name().and_then(std::ffi::OsStr::to_str) != Some(segment) {
            return;
        }
        let _unused = root.pop();
    }
    if !roots.contains(&root) {
        roots.push(root);
    }
}

pub(super) fn scalafix_classpath(staged: &[&str], root: &Path) -> ScalafixClasspath {
    let jars = |prefix: &'static str| {
        staged
            .iter()
            .filter(move |name| name.starts_with(prefix) && super::has_extension(name, "jar"))
            .map(|name| staged_path(root, name))
    };
    let semanticdb = root.join("dx-scalafix").join("semanticdb");
    let mut classpath = Vec::new();
    let mut extracts = Vec::new();
    for (index, jar) in jars("dx-scalafix/owned/").enumerate() {
        let into = semanticdb.join(index.to_string());
        classpath.push(into.clone());
        extracts.push((jar, into));
    }
    classpath.extend(jars("dx-scalafix/owned/"));
    classpath.extend(jars("dx-scalafix/aux/"));
    ScalafixClasspath {
        classpath,
        extracts,
    }
}

#[cfg(test)]
#[path = "staging_ansible_roots_tests.rs"]
mod ansible_roots_tests;

#[cfg(test)]
#[path = "staging_bicep_config_tests.rs"]
mod bicep_config_tests;
