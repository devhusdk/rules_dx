use alloc::collections::{BTreeMap, BTreeSet};
use quality_plan_types::outcome::StageSpec;
use serde::Deserialize;
use std::path::PathBuf;

pub const PATH_TOOL_ALLOWLIST: &[(&str, &[&str])] = &[
    ("vale", &["rst2html", "asciidoctor"]),
    ("helm", &["kubeconform"]),
    ("trivy_config", &["bicep", "terraform_preflight"]),
    ("terraform", &["terraform_preflight"]),
    ("pkl_lsp", &["java", "pkl-lsp.jar", "pkl-lsp-natives.jar"]),
    ("buf", &["diff"]),
    ("actionlint", &["shellcheck"]),
];

pub const REQUEST_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RequestError {
    #[error("invalid {role} {path:?}: {reason}")]
    BadPath {
        role: String,
        path: String,
        reason: String,
    },
    #[error("duplicate {role} {path:?}")]
    DuplicateMapping { role: String, path: String },
    #[error("duplicate stage for tool {tool:?} on {path:?}")]
    DuplicateStage { path: String, tool: String },
    #[error("empty class ids at stage {stage}")]
    EmptyClassIds { stage: usize },
    #[error("empty exec path for {role} {workspace:?}")]
    EmptyExec { role: String, workspace: String },
    #[error("empty producer: want a non-empty producer")]
    EmptyProducer,
    #[error("empty stage sources at stage {stage}")]
    EmptyStageSources { stage: usize },
    #[error("empty stages: want at least one stage")]
    EmptyStages,
    #[error("empty tool id at stage {stage}")]
    EmptyToolId { stage: usize },
    #[error("malformed request: {detail}")]
    Json { detail: String },
    #[error("stage source {path:?} has no declared source input")]
    MissingSource { path: String },
    #[error("stage tool {tool:?} has no declared tool entry")]
    MissingTool { tool: String },
    #[error("{role} {path:?} shadows a checked source")]
    ShadowedMapping { role: String, path: String },
    #[error("tool entry {tool:?} has neither a binary nor upstream diagnostics")]
    ToolWithoutBinary { tool: String },
    #[error("unknown capability {capability:?}: want lint, typecheck, or format")]
    UnknownCapability { capability: String },
    #[error("tool {tool:?} may not be given {name:?} on its PATH")]
    UnknownPathTool { tool: String, name: String },
    #[error("{role} {list:?} is not among the request's lists")]
    UnknownList { role: String, list: String },
    #[error("unknown tool {tool:?}: want a real adapter tool")]
    UnknownTool { tool: String },
    #[error("tool entry {tool:?} is used by no stage")]
    UnreferencedTool { tool: String },
    #[error("unsupported request schema {found}: want {REQUEST_SCHEMA_VERSION}")]
    UnsupportedSchema { found: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct EnvDoc {
    key: String,
    value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct MappingDoc {
    exec: String,
    workspace: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathTool {
    pub args: Vec<String>,
    pub binary: PathBuf,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct PathToolDoc {
    #[serde(default)]
    args: Vec<String>,
    binary: String,
    name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealRequest {
    pub capability: String,
    pub producer: String,
    pub resolve_lists: Vec<ResolveList>,
    pub resolves: Vec<(String, String)>,
    pub scratch_parent: Option<String>,
    pub siblings: Vec<(String, String)>,
    pub sources: Vec<(String, String)>,
    pub stages: Vec<StageSpec>,
    pub tools: BTreeMap<String, RequestTool>,
    pub unsafe_fixes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestDoc {
    capability: String,
    producer: String,
    #[serde(default)]
    resolve_lists: Vec<ResolveListDoc>,
    #[serde(default)]
    resolves: Vec<MappingDoc>,
    schema_version: u32,
    #[serde(default)]
    scratch_parent: Option<String>,
    #[serde(default)]
    siblings: Vec<MappingDoc>,
    sources: Vec<MappingDoc>,
    stages: Vec<StageDoc>,
    #[serde(default)]
    tools: BTreeMap<String, ToolDoc>,
    #[serde(default)]
    unsafe_fixes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestTool {
    pub args: Vec<String>,
    pub binary: Option<PathBuf>,
    pub classpath_lists: Vec<Listed>,
    pub config_rel: Option<String>,
    pub dep_lists: Vec<Listed>,
    pub dialect: Option<String>,
    pub dll_lists: Vec<Listed>,
    pub edition: Option<String>,
    pub env: Vec<(String, String)>,
    pub file_lists: Vec<Listed>,
    pub files: Vec<(String, String)>,
    pub name_lists: Vec<Listed>,
    pub path_tools: Vec<PathTool>,
    pub search_lists: Vec<SearchList>,
    pub search_paths: Vec<PathBuf>,
    pub upstream: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchList {
    pub keys: Option<Listed>,
    pub list: Listed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub text: String,
}

pub type Lists = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchListDoc {
    #[serde(default)]
    keys: Option<String>,
    list: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolveList {
    pub extensions: Vec<String>,
    pub list: Listed,
    pub strip_roots: Option<Listed>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResolveListDoc {
    #[serde(default)]
    extensions: Vec<String>,
    list: String,
    #[serde(default)]
    strip_roots: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct StageDoc {
    #[serde(default)]
    check_only: Vec<String>,
    classes: Vec<String>,
    #[serde(default)]
    config: Option<String>,
    sources: Vec<String>,
    tool: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolDoc {
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    binary: Option<String>,
    #[serde(default)]
    classpath_lists: Vec<String>,
    #[serde(default)]
    config: Option<String>,
    #[serde(default)]
    dep_lists: Vec<String>,
    #[serde(default)]
    dialect: Option<String>,
    #[serde(default)]
    dll_lists: Vec<String>,
    #[serde(default)]
    edition: Option<String>,
    #[serde(default)]
    env: Vec<EnvDoc>,
    #[serde(default)]
    file_lists: Vec<String>,
    #[serde(default)]
    files: Vec<ToolFileDoc>,
    #[serde(default)]
    name_lists: Vec<String>,
    #[serde(default)]
    path_tools: Vec<PathToolDoc>,
    #[serde(default)]
    search_lists: Vec<SearchListDoc>,
    #[serde(default)]
    search_paths: Vec<String>,
    #[serde(default)]
    upstream: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolFileDoc {
    exec: String,
    mirror_rel: String,
}

fn check_mappings(
    role: &str,
    mappings: &[MappingDoc],
    seen: &mut BTreeSet<String>,
    forbid_shadow: bool,
) -> Result<Vec<(String, String)>, RequestError> {
    let mut out = Vec::with_capacity(mappings.len());
    let mut local = BTreeSet::new();
    for mapping in mappings {
        check_workspace(role, &mapping.workspace)?;
        if mapping.exec.is_empty() {
            return Err(RequestError::EmptyExec {
                role: role.to_owned(),
                workspace: mapping.workspace.clone(),
            });
        }
        if !local.insert(mapping.workspace.clone()) {
            return Err(RequestError::DuplicateMapping {
                role: role.to_owned(),
                path: mapping.workspace.clone(),
            });
        }
        if forbid_shadow && seen.contains(&mapping.workspace) {
            return Err(RequestError::ShadowedMapping {
                role: role.to_owned(),
                path: mapping.workspace.clone(),
            });
        }
        let _unused = seen.insert(mapping.workspace.clone());
        out.push((mapping.workspace.clone(), mapping.exec.clone()));
    }
    Ok(out)
}

fn check_path_tools(tool_id: &str, doc: &ToolDoc) -> Result<Vec<PathTool>, RequestError> {
    let mut path_tools: Vec<PathTool> = Vec::with_capacity(doc.path_tools.len());
    for helper in &doc.path_tools {
        let allowed = PATH_TOOL_ALLOWLIST.iter().any(|pair| {
            let tool = &pair.0;
            let names = &pair.1;
            *tool == tool_id && names.contains(&helper.name.as_str())
        });
        if !allowed {
            return Err(RequestError::UnknownPathTool {
                tool: tool_id.to_owned(),
                name: helper.name.clone(),
            });
        }
        if helper.binary.is_empty() {
            return Err(RequestError::EmptyExec {
                role: "tool path helper".to_owned(),
                workspace: helper.name.clone(),
            });
        }
        if path_tools.iter().any(|tool| tool.name == helper.name) {
            return Err(RequestError::DuplicateMapping {
                role: "tool path helper".to_owned(),
                path: helper.name.clone(),
            });
        }
        path_tools.push(PathTool {
            name: helper.name.clone(),
            binary: PathBuf::from(&helper.binary),
            args: helper.args.clone(),
        });
    }
    Ok(path_tools)
}

fn listed(role: &str, name: &str, lists: &Lists) -> Result<Listed, RequestError> {
    lists
        .get(name)
        .map(|text| Listed {
            name: name.to_owned(),
            text: text.clone(),
        })
        .ok_or_else(|| RequestError::UnknownList {
            list: name.to_owned(),
            role: role.to_owned(),
        })
}

fn check_resolve_lists(
    docs: &[ResolveListDoc],
    lists: &Lists,
) -> Result<Vec<ResolveList>, RequestError> {
    let mut out = Vec::with_capacity(docs.len());
    for doc in docs {
        if doc.list.is_empty() {
            return Err(RequestError::EmptyExec {
                role: "resolve list".to_owned(),
                workspace: String::new(),
            });
        }
        if doc.extensions.iter().any(String::is_empty) {
            return Err(RequestError::EmptyExec {
                role: "resolve list extension".to_owned(),
                workspace: doc.list.clone(),
            });
        }
        if doc.strip_roots.as_deref() == Some("") {
            return Err(RequestError::EmptyExec {
                role: "resolve list strip roots".to_owned(),
                workspace: doc.list.clone(),
            });
        }
        out.push(ResolveList {
            list: listed("resolve list", &doc.list, lists)?,
            extensions: doc.extensions.clone(),
            strip_roots: doc
                .strip_roots
                .as_ref()
                .map(|name| listed("resolve list strip roots", name, lists))
                .transpose()?,
        });
    }
    Ok(out)
}

fn check_search_lists(
    tool_id: &str,
    docs: &[SearchListDoc],
    lists: &Lists,
) -> Result<Vec<SearchList>, RequestError> {
    let mut out = Vec::with_capacity(docs.len());
    for doc in docs {
        if doc.list.is_empty() || doc.keys.as_deref() == Some("") {
            return Err(RequestError::EmptyExec {
                role: "tool search list".to_owned(),
                workspace: tool_id.to_owned(),
            });
        }
        out.push(SearchList {
            keys: doc
                .keys
                .as_ref()
                .map(|name| listed("tool search keys", name, lists))
                .transpose()?,
            list: listed("tool search list", &doc.list, lists)?,
        });
    }
    Ok(out)
}

fn check_tool(
    tool_id: &str,
    doc: &ToolDoc,
    staged: &BTreeSet<String>,
    lists: &Lists,
) -> Result<RequestTool, RequestError> {
    if !staged.contains(tool_id) {
        return Err(RequestError::UnreferencedTool {
            tool: tool_id.to_owned(),
        });
    }
    let binary = match doc.binary {
        Some(ref path) if path.is_empty() => {
            return Err(RequestError::EmptyExec {
                role: "tool binary".to_owned(),
                workspace: tool_id.to_owned(),
            });
        }
        Some(ref path) => Some(PathBuf::from(path)),
        None => None,
    };
    if let Some(ref config) = doc.config {
        check_workspace("tool config", config)?;
    }
    if let Some(ref edition) = doc.edition
        && edition.is_empty()
    {
        return Err(RequestError::EmptyExec {
            role: "tool edition".to_owned(),
            workspace: tool_id.to_owned(),
        });
    }
    if doc.dialect.as_deref() == Some("") {
        return Err(RequestError::EmptyExec {
            role: "tool dialect".to_owned(),
            workspace: tool_id.to_owned(),
        });
    }
    let mut files = Vec::with_capacity(doc.files.len());
    for file in &doc.files {
        check_workspace("tool file", &file.mirror_rel)?;
        if file.exec.is_empty() {
            return Err(RequestError::EmptyExec {
                role: "tool file".to_owned(),
                workspace: file.mirror_rel.clone(),
            });
        }
        files.push((file.mirror_rel.clone(), file.exec.clone()));
    }
    let mut env = Vec::with_capacity(doc.env.len());
    for entry in &doc.env {
        if entry.key.is_empty() {
            return Err(RequestError::EmptyExec {
                role: "tool env".to_owned(),
                workspace: tool_id.to_owned(),
            });
        }
        env.push((entry.key.clone(), entry.value.clone()));
    }
    let upstream = non_empty_paths("upstream diagnostics", tool_id, &doc.upstream)?;
    let search_paths = non_empty_paths("tool search path", tool_id, &doc.search_paths)?;
    let search_lists = check_search_lists(tool_id, &doc.search_lists, lists)?;
    let file_lists = all_listed("tool file list", &doc.file_lists, lists)?;
    let name_lists = all_listed("tool name list", &doc.name_lists, lists)?;
    let dep_lists = all_listed("tool dependency list", &doc.dep_lists, lists)?;
    let classpath_lists = all_listed("tool classpath list", &doc.classpath_lists, lists)?;
    let dll_lists = all_listed("tool dll list", &doc.dll_lists, lists)?;
    let path_tools = check_path_tools(tool_id, doc)?;
    if binary.is_none() && upstream.is_empty() {
        return Err(RequestError::ToolWithoutBinary {
            tool: tool_id.to_owned(),
        });
    }
    Ok(RequestTool {
        binary,
        config_rel: doc.config.clone(),
        dll_lists,
        edition: doc.edition.clone(),
        dialect: doc.dialect.clone(),
        args: doc.args.clone(),
        files,
        file_lists,
        name_lists,
        dep_lists,
        classpath_lists,
        env,
        upstream,
        search_lists,
        search_paths,
        path_tools,
    })
}

fn check_workspace(role: &str, path: &str) -> Result<(), RequestError> {
    if let Some(reason) = dx_path_core::reject_reason(path) {
        return Err(RequestError::BadPath {
            role: role.to_owned(),
            path: path.to_owned(),
            reason: reason.to_owned(),
        });
    }
    Ok(())
}

fn all_listed(role: &str, names: &[String], lists: &Lists) -> Result<Vec<Listed>, RequestError> {
    names.iter().map(|name| listed(role, name, lists)).collect()
}

fn non_empty_paths(
    role: &str,
    tool_id: &str,
    values: &[String],
) -> Result<Vec<PathBuf>, RequestError> {
    let mut out = Vec::with_capacity(values.len());
    for value in values {
        if value.is_empty() {
            return Err(RequestError::EmptyExec {
                role: role.to_owned(),
                workspace: tool_id.to_owned(),
            });
        }
        out.push(PathBuf::from(value));
    }
    Ok(out)
}

impl RealRequest {
    #[inline]
    pub fn check_tools(&self, known: &[&str]) -> Result<(), RequestError> {
        self.stages
            .iter()
            .find(|stage| !known.contains(&stage.tool_id.as_str()))
            .map_or(Ok(()), |stage| {
                Err(RequestError::UnknownTool {
                    tool: stage.tool_id.clone(),
                })
            })
    }
}

#[inline]
pub fn parse_real_request(bytes: &[u8], lists: &Lists) -> Result<RealRequest, RequestError> {
    let doc: RequestDoc = serde_json::from_slice(bytes).map_err(|error| RequestError::Json {
        detail: error.to_string(),
    })?;
    if doc.schema_version != REQUEST_SCHEMA_VERSION {
        return Err(RequestError::UnsupportedSchema {
            found: doc.schema_version,
        });
    }
    if doc.producer.is_empty() {
        return Err(RequestError::EmptyProducer);
    }
    match doc.capability.as_str() {
        "lint" | "typecheck" | "format" => {}
        _ => {
            return Err(RequestError::UnknownCapability {
                capability: doc.capability.clone(),
            });
        }
    }
    if doc.stages.is_empty() {
        return Err(RequestError::EmptyStages);
    }
    let mut stages = Vec::with_capacity(doc.stages.len());
    let mut staged_tools = BTreeSet::new();
    let mut staged_sources = BTreeSet::new();
    for (index, stage) in doc.stages.iter().enumerate() {
        if stage.tool.is_empty() {
            return Err(RequestError::EmptyToolId { stage: index });
        }
        let _unused = staged_tools.insert(stage.tool.clone());
        if stage.classes.is_empty() || stage.classes.iter().any(String::is_empty) {
            return Err(RequestError::EmptyClassIds { stage: index });
        }
        if stage.sources.is_empty() {
            return Err(RequestError::EmptyStageSources { stage: index });
        }
        if let Some(ref config) = stage.config {
            check_workspace("stage config", config)?;
        }
        for path in &stage.sources {
            check_workspace("stage source", path)?;
            if !staged_sources.insert((stage.tool.as_str(), path.as_str())) {
                return Err(RequestError::DuplicateStage {
                    path: path.clone(),
                    tool: stage.tool.clone(),
                });
            }
        }
        stages.push(StageSpec {
            check_only: stage.check_only.clone(),
            tool_id: stage.tool.clone(),
            class_ids: stage.classes.clone(),
            config: stage
                .config
                .clone()
                .or_else(|| doc.tools.get(&stage.tool)?.config.clone()),
            source_paths: stage.sources.clone(),
        });
    }
    let mut seen = BTreeSet::new();
    let sources = check_mappings("source", &doc.sources, &mut seen, false)?;
    let declared: BTreeSet<&str> = sources.iter().map(|pair| pair.0.as_str()).collect();
    for stage in &stages {
        for path in &stage.source_paths {
            if !declared.contains(path.as_str()) {
                return Err(RequestError::MissingSource { path: path.clone() });
            }
        }
    }
    let siblings = check_mappings("sibling", &doc.siblings, &mut seen, true)?;
    let resolves = check_mappings("resolve", &doc.resolves, &mut seen, true)?;
    let resolve_lists = check_resolve_lists(&doc.resolve_lists, lists)?;
    let mut tools = BTreeMap::new();
    for (tool_id, entry) in &doc.tools {
        let _unused = tools.insert(
            tool_id.clone(),
            check_tool(tool_id, entry, &staged_tools, lists)?,
        );
    }
    for tool_id in &staged_tools {
        if !tools.contains_key(tool_id) {
            return Err(RequestError::MissingTool {
                tool: tool_id.clone(),
            });
        }
    }
    Ok(RealRequest {
        producer: doc.producer,
        capability: doc.capability,
        stages,
        sources,
        siblings,
        resolves,
        resolve_lists,
        tools,
        scratch_parent: doc.scratch_parent,
        unsafe_fixes: doc.unsafe_fixes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn binary_tool(binary: &str) -> serde_json::Value {
        json!({"binary": binary, "files": [], "env": [], "upstream": []})
    }

    #[test]
    fn delegated_tools_carry_upstream_diagnostics_without_a_binary() {
        let bytes = serde_json::to_vec(&json!({
            "schema_version": 1i32,
            "producer": "//pkg:target",
            "capability": "lint",
            "stages": [{"tool": "clippy", "classes": ["rust"], "sources": ["src/lib.rs"]}],
            "sources": [{"workspace": "src/lib.rs", "exec": "exec/lib.rs"}],
            "siblings": [],
            "resolves": [],
            "tools": {"clippy": {"files": [], "env": [], "upstream": ["out/clippy.diag"]}},
        }))
        .expect("delegated encodes");
        let request = parse_real_request(&bytes, &Lists::new()).expect("delegated parses");
        let tool = &request.tools["clippy"];
        assert_eq!(tool.binary, None);
        assert_eq!(tool.upstream, [PathBuf::from("out/clippy.diag")]);
    }

    #[test]
    fn duplicates_and_shadows_fail() {
        let (stages, _sources, tools) = one_source();
        assert_eq!(
            parse_skeleton(
                stages.clone(),
                json!([
                    mapping("a.py", "exec/a.py"),
                    mapping("a.py", "exec/other.py")
                ]),
                tools.clone(),
            )
            .expect_err("duplicate source"),
            RequestError::DuplicateMapping {
                role: "source".to_owned(),
                path: "a.py".to_owned()
            }
        );
        let bytes = serde_json::to_vec(&json!({
            "schema_version": 1i32,
            "producer": "//pkg:target",
            "capability": "lint",
            "stages": stages,
            "sources": [mapping("a.py", "exec/a.py")],
            "siblings": [mapping("a.py", "exec/sib.py")],
            "resolves": [],
            "tools": tools,
        }))
        .expect("sibling shadow encodes");
        assert_eq!(
            parse_real_request(&bytes, &Lists::new()).expect_err("sibling shadow"),
            RequestError::ShadowedMapping {
                role: "sibling".to_owned(),
                path: "a.py".to_owned()
            }
        );
        let (dup_stages, sources, dup_tools) = one_source();
        let doubled = json!([dup_stages[0].clone(), dup_stages[0].clone()]);
        assert_eq!(
            parse_skeleton(doubled, sources, dup_tools).expect_err("duplicate stage"),
            RequestError::DuplicateStage {
                path: "a.py".to_owned(),
                tool: "ruff".to_owned()
            }
        );
    }

    #[test]
    fn a_tool_runs_on_one_config_per_stage() {
        let mut stages = json!([
            stage("ruff", &["python"], &["a.py".to_owned()]),
            stage("ruff", &["python"], &["sub/b.py".to_owned()]),
        ]);
        stages[1]["config"] = json!("sub/ruff.toml");
        let sources = json!([
            mapping("a.py", "exec/a.py"),
            mapping("sub/b.py", "exec/b.py")
        ]);
        let mut tools = json!({"ruff": binary_tool("bin/ruff")});
        tools["ruff"]["config"] = json!("ruff.toml");
        let request = parse_skeleton(stages.clone(), sources.clone(), tools.clone())
            .expect("two stages of one tool");
        assert_eq!(
            request
                .stages
                .iter()
                .map(|parsed| parsed.config.as_deref())
                .collect::<Vec<_>>(),
            [Some("ruff.toml"), Some("sub/ruff.toml")]
        );
        stages[1]["config"] = json!("../ruff.toml");
        assert!(matches!(
            parse_skeleton(stages, sources, tools).expect_err("escaping config"),
            RequestError::BadPath { path, .. } if path == "../ruff.toml"
        ));
    }

    #[test]
    fn empty_envelope_fields_fail_before_any_tool_launch() {
        let (stages, sources, tools) = one_source();
        let mut raw: serde_json::Value =
            serde_json::from_slice(&skeleton(stages, sources, tools)).expect("skeleton decodes");
        raw["producer"] = json!("");
        assert_eq!(
            parse_real_request(&serde_json::to_vec(&raw).expect("encodes"), &Lists::new())
                .expect_err("producer"),
            RequestError::EmptyProducer
        );
        let (cap_stages, cap_sources, cap_tools) = one_source();
        let mut cap_raw: serde_json::Value =
            serde_json::from_slice(&skeleton(cap_stages, cap_sources, cap_tools))
                .expect("skeleton decodes");
        cap_raw["capability"] = json!("frobnicate");
        assert_eq!(
            parse_real_request(
                &serde_json::to_vec(&cap_raw).expect("encodes"),
                &Lists::new()
            )
            .expect_err("capability"),
            RequestError::UnknownCapability {
                capability: "frobnicate".to_owned()
            }
        );
        assert_eq!(
            parse_skeleton(json!([]), json!([]), json!({})).expect_err("no stages"),
            RequestError::EmptyStages
        );
        assert_eq!(
            parse_skeleton(
                json!([{"tool": "", "classes": ["python"], "sources": ["a.py"]}]),
                json!([mapping("a.py", "exec/a.py")]),
                json!({"ruff": binary_tool("bin/ruff")}),
            )
            .expect_err("empty tool"),
            RequestError::EmptyToolId { stage: 0 }
        );
        assert_eq!(
            parse_skeleton(
                json!([{"tool": "ruff", "classes": [""], "sources": ["a.py"]}]),
                json!([mapping("a.py", "exec/a.py")]),
                json!({"ruff": binary_tool("bin/ruff")}),
            )
            .expect_err("empty class"),
            RequestError::EmptyClassIds { stage: 0 }
        );
        assert_eq!(
            parse_skeleton(
                json!([{"tool": "ruff", "classes": ["python"], "sources": []}]),
                json!([]),
                json!({"ruff": binary_tool("bin/ruff")}),
            )
            .expect_err("no sources"),
            RequestError::EmptyStageSources { stage: 0 }
        );
    }

    #[test]
    fn escaping_paths_are_rejected_at_every_mapping() {
        let (_stages, _sources, tools) = one_source();
        assert!(
            matches!(
                parse_skeleton(
                    json!([{"tool": "ruff", "classes": ["python"], "sources": ["../escape.py"]}]),
                    json!([mapping("../escape.py", "exec/escape.py")]),
                    tools,
                ),
                Err(RequestError::BadPath { role, .. }) if role == "stage source"
            ),
            "a '..' stage source must fail"
        );
        let (abs_stages, _, abs_tools) = one_source();
        assert!(
            matches!(
                parse_skeleton(
                    abs_stages,
                    json!([mapping("/abs.py", "exec/abs.py")]),
                    abs_tools,
                ),
                Err(RequestError::BadPath { role, .. }) if role == "source"
            ),
            "an absolute source must fail"
        );
        let (stages, sources, _tools) = one_source();
        assert!(
            matches!(
                parse_skeleton(
                    stages,
                    sources,
                    json!({"ruff": {
                        "binary": "bin/ruff",
                        "files": [{"mirror_rel": "a\\b.toml", "exec": "exec/b.toml"}],
                        "env": [],
                        "upstream": [],
                    }}),
                ),
                Err(RequestError::BadPath { role, .. }) if role == "tool file"
            ),
            "a backslash tool file must fail"
        );
        let (empty_stages, empty_sources, _) = one_source();
        assert!(
            matches!(
                parse_skeleton(
                    empty_stages,
                    empty_sources,
                    json!({"ruff": {
                        "binary": "",
                        "files": [],
                        "env": [],
                        "upstream": [],
                    }}),
                ),
                Err(RequestError::EmptyExec { .. })
            ),
            "an empty binary must fail"
        );
    }

    #[test]
    fn large_source_sets_parse_in_order() {
        let count: usize = 3000;
        let names: Vec<String> = (0..count)
            .map(|index| format!("src/file{index:05}.py"))
            .collect();
        let mappings: Vec<serde_json::Value> = names
            .iter()
            .map(|name| mapping(name, &format!("exec/{name}")))
            .collect();
        let request = parse_skeleton(
            json!([stage("ruff", &["python"], &names)]),
            serde_json::Value::Array(mappings),
            json!({"ruff": binary_tool("bin/ruff")}),
        )
        .expect("large request parses");
        assert_eq!(request.stages[0].source_paths, names);
        assert_eq!(request.sources.len(), count);
        assert_eq!(request.sources[0].0, "src/file00000.py");
        assert_eq!(request.sources[count - 1].0, "src/file02999.py");
    }

    fn mapping(workspace: &str, exec: &str) -> serde_json::Value {
        json!({"workspace": workspace, "exec": exec})
    }

    fn one_source() -> (serde_json::Value, serde_json::Value, serde_json::Value) {
        (
            json!([{"tool": "ruff", "classes": ["python"], "sources": ["a.py"]}]),
            json!([{"workspace": "a.py", "exec": "exec/a.py"}]),
            json!({"ruff": {"binary": "bin/ruff", "files": [], "env": [], "upstream": []}}),
        )
    }

    fn parse_skeleton(
        stages: serde_json::Value,
        sources: serde_json::Value,
        tools: serde_json::Value,
    ) -> Result<RealRequest, RequestError> {
        parse_real_request(&skeleton(stages, sources, tools), &Lists::new())
    }

    #[test]
    fn resolve_lists_parse_and_reject_empty_entries() {
        let (stages, sources, tools) = one_source();
        let request =
            parse_skeleton(stages.clone(), sources.clone(), tools.clone()).expect("parses");
        assert_eq!(request.resolve_lists, Vec::<ResolveList>::new());

        let mut doc: serde_json::Value =
            serde_json::from_slice(&skeleton(stages, sources, tools)).expect("decodes");
        let lists: Lists = [("list-0", "a.py\tx/a.py\n"), ("list-1", "out\n")]
            .into_iter()
            .map(|(name, text)| (name.to_owned(), text.to_owned()))
            .collect();
        let listed = |name: &str| Listed {
            name: name.to_owned(),
            text: lists[name].clone(),
        };
        doc["resolve_lists"] = json!([{"list": "list-0", "extensions": ["py", "pyi"]}]);
        let with_lists = parse_real_request(&serde_json::to_vec(&doc).expect("encodes"), &lists)
            .expect("parses");
        assert_eq!(
            with_lists.resolve_lists,
            [ResolveList {
                list: listed("list-0"),
                extensions: vec!["py".to_owned(), "pyi".to_owned()],
                strip_roots: None,
            }]
        );
        doc["resolve_lists"] = json!([{"list": "list-0", "strip_roots": "list-1"}]);
        let with_strip = parse_real_request(&serde_json::to_vec(&doc).expect("encodes"), &lists)
            .expect("parses");
        assert_eq!(
            with_strip.resolve_lists,
            [ResolveList {
                list: listed("list-0"),
                extensions: Vec::new(),
                strip_roots: Some(listed("list-1")),
            }]
        );
        doc["resolve_lists"] = json!([{"list": "list-0", "strip_roots": "list-2"}]);
        assert!(matches!(
            parse_real_request(&serde_json::to_vec(&doc).expect("encodes"), &lists),
            Err(RequestError::UnknownList { .. })
        ));
        for bad in [
            json!({"list": ""}),
            json!({"list": "a.txt", "extensions": [""]}),
            json!({"list": "a.txt", "strip_roots": ""}),
        ] {
            doc["resolve_lists"] = json!([bad]);
            assert!(matches!(
                parse_real_request(&serde_json::to_vec(&doc).expect("encodes"), &Lists::new()),
                Err(RequestError::EmptyExec { .. })
            ));
        }
    }

    #[test]
    fn schema_version_is_pinned_and_unknown_fields_rejected() {
        let (stages, sources, tools) = one_source();
        let mut raw: serde_json::Value =
            serde_json::from_slice(&skeleton(stages.clone(), sources.clone(), tools.clone()))
                .expect("skeleton decodes");
        raw["schema_version"] = json!(2i32);
        assert_eq!(
            parse_real_request(&serde_json::to_vec(&raw).expect("encodes"), &Lists::new())
                .expect_err("v2"),
            RequestError::UnsupportedSchema { found: 2 }
        );
        raw["schema_version"] = json!("1");
        assert!(
            matches!(
                parse_real_request(&serde_json::to_vec(&raw).expect("encodes"), &Lists::new()),
                Err(RequestError::Json { .. })
            ),
            "a string schema version must fail"
        );
        let mut with_bogus: serde_json::Value =
            serde_json::from_slice(&skeleton(stages, sources, tools)).expect("skeleton decodes");
        with_bogus["bogus"] = json!(true);
        assert!(
            matches!(
                parse_real_request(
                    &serde_json::to_vec(&with_bogus).expect("encodes"),
                    &Lists::new()
                ),
                Err(RequestError::Json { .. })
            ),
            "an unknown field must fail"
        );
        assert!(
            matches!(
                parse_real_request(b"{not json", &Lists::new()),
                Err(RequestError::Json { .. })
            ),
            "non-JSON must fail"
        );
    }

    fn skeleton(
        stages: serde_json::Value,
        sources: serde_json::Value,
        tools: serde_json::Value,
    ) -> Vec<u8> {
        let mut document = json!({
            "schema_version": 1i32,
            "producer": "//pkg:target",
            "capability": "lint",
            "siblings": [],
            "resolves": [],
        });
        document["stages"] = stages;
        document["sources"] = sources;
        document["tools"] = tools;
        serde_json::to_vec(&document).expect("skeleton encodes")
    }

    fn stage(tool: &str, classes: &[&str], sources: &[String]) -> serde_json::Value {
        json!({"tool": tool, "classes": classes, "sources": sources})
    }

    #[test]
    fn stage_sources_must_be_declared() {
        let (_stages, _sources, tools) = one_source();
        assert_eq!(
            parse_skeleton(
                json!([{"tool": "ruff", "classes": ["python"], "sources": ["absent.py"]}]),
                json!([mapping("a.py", "exec/a.py")]),
                tools,
            )
            .expect_err("absent source"),
            RequestError::MissingSource {
                path: "absent.py".to_owned()
            }
        );
    }

    #[test]
    fn stage_tools_must_be_declared_known_and_used() {
        let (stages, sources, _tools) = one_source();
        assert_eq!(
            parse_skeleton(stages, sources, json!({})).expect_err("no tool entry"),
            RequestError::MissingTool {
                tool: "ruff".to_owned()
            }
        );
        let (extra_stages, extra_sources, extra_tools) = one_source();
        let mut with_extra: serde_json::Value = extra_tools;
        with_extra["ty"] = binary_tool("bin/ty");
        assert_eq!(
            parse_skeleton(extra_stages, extra_sources, with_extra).expect_err("unreferenced tool"),
            RequestError::UnreferencedTool {
                tool: "ty".to_owned()
            }
        );
        let (bare_stages, bare_sources, _) = one_source();
        assert_eq!(
            parse_skeleton(
                bare_stages,
                bare_sources,
                json!({"ruff": {"files": [], "env": [], "upstream": []}}),
            )
            .expect_err("no binary"),
            RequestError::ToolWithoutBinary {
                tool: "ruff".to_owned()
            }
        );
        let frobnicate = parse_skeleton(
            json!([{"tool": "frobnicate", "classes": ["python"], "sources": ["a.py"]}]),
            json!([mapping("a.py", "exec/a.py")]),
            json!({"frobnicate": binary_tool("bin/frobnicate")}),
        )
        .expect("parses without a list of tools");
        assert_eq!(frobnicate.check_tools(&["ruff", "frobnicate"]), Ok(()));
        assert_eq!(
            frobnicate.check_tools(&["ruff"]).expect_err("unknown tool"),
            RequestError::UnknownTool {
                tool: "frobnicate".to_owned()
            }
        );
    }

    #[test]
    fn tools_carry_a_dialect_and_reject_an_empty_one() {
        let doc = |dialect: &str| {
            serde_json::to_vec(&json!({
                "schema_version": 1i32,
                "producer": "//pkg:target",
                "capability": "format",
                "stages": [{"tool": "prettier", "classes": ["sql"], "sources": ["a.sql"]}],
                "sources": [{"workspace": "a.sql", "exec": "exec/a.sql"}],
                "siblings": [],
                "resolves": [],
                "tools": {"prettier": {"binary": "bin/prettier", "dialect": dialect, "files": [], "env": [], "upstream": []}},
            }))
            .expect("encodes")
        };
        let request = parse_real_request(&doc("postgresql"), &Lists::new()).expect("parses");
        assert_eq!(
            request.tools["prettier"].dialect.as_deref(),
            Some("postgresql")
        );
        let _unused1 = parse_real_request(&doc(""), &Lists::new()).unwrap_err();
    }

    #[test]
    fn tools_carry_allowlisted_path_helpers_only() {
        let doc = |tool: &str, helpers: serde_json::Value| {
            serde_json::to_vec(&json!({
                "schema_version": 1i32,
                "producer": "//pkg:target",
                "capability": "lint",
                "stages": [{"tool": tool, "classes": ["rst"], "sources": ["a.rst"]}],
                "sources": [{"workspace": "a.rst", "exec": "exec/a.rst"}],
                "siblings": [],
                "resolves": [],
                "tools": {tool: {"binary": "bin/t", "files": [], "env": [], "upstream": [], "path_tools": helpers}},
            }))
            .expect("encodes")
        };
        let helper = |name: &str, binary: &str, args: &[&str]| PathTool {
            name: name.to_owned(),
            binary: PathBuf::from(binary),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        };
        let ok = json!([{"name": "rst2html", "binary": "bin/rst2html"}]);
        let request = parse_real_request(&doc("vale", ok.clone()), &Lists::new()).expect("parses");
        assert_eq!(
            request.tools["vale"].path_tools,
            [helper("rst2html", "bin/rst2html", &[])]
        );
        let _unused1 = parse_real_request(
            &doc("vale", json!([{"name": "ruby", "binary": "x"}])),
            &Lists::new(),
        )
        .unwrap_err();
        let _unused2 = parse_real_request(
            &doc("vale", json!([{"name": "rst2html", "binary": ""}])),
            &Lists::new(),
        )
        .unwrap_err();
        let _unused3 = parse_real_request(
            &doc("vale", json!([ok[0].clone(), ok[0].clone()])),
            &Lists::new(),
        )
        .unwrap_err();
        let _unused4 = parse_real_request(&doc("chktex", ok.clone()), &Lists::new()).unwrap_err();
        let diff = json!([{"name": "diff", "binary": "bin/dx", "args": ["quality_parse"]}]);
        assert_eq!(
            parse_real_request(&doc("buf", diff.clone()), &Lists::new())
                .expect("parses")
                .tools["buf"]
                .path_tools,
            [helper("diff", "bin/dx", &["quality_parse"])]
        );
        let _unused5 = parse_real_request(&doc("buf", ok), &Lists::new()).unwrap_err();
        let _unused6 = parse_real_request(&doc("vale", diff), &Lists::new()).unwrap_err();
        let shellcheck = json!([{"name": "shellcheck", "binary": "bin/shellcheck"}]);
        assert_eq!(
            parse_real_request(&doc("actionlint", shellcheck.clone()), &Lists::new())
                .expect("parses")
                .tools["actionlint"]
                .path_tools,
            [helper("shellcheck", "bin/shellcheck", &[])]
        );
        let _unused7 = parse_real_request(
            &doc(
                "actionlint",
                json!([{"name": "diff", "binary": "bin/diff"}]),
            ),
            &Lists::new(),
        )
        .unwrap_err();
        let _unused8 = parse_real_request(&doc("vale", shellcheck), &Lists::new()).unwrap_err();
    }

    #[test]
    fn tools_carry_args() {
        let doc = |tool: serde_json::Value| {
            serde_json::to_vec(&json!({
                "schema_version": 1i32,
                "producer": "//pkg:target",
                "capability": "lint",
                "stages": [{"tool": "clang_tidy", "classes": ["c"], "sources": ["a.c"]}],
                "sources": [{"workspace": "a.c", "exec": "exec/a.c"}],
                "siblings": [],
                "resolves": [],
                "tools": {"clang_tidy": tool},
            }))
            .expect("encodes")
        };
        let with = doc(
            json!({"binary": "bin/clang_tidy", "args": ["warning", "style"], "files": [], "env": [], "upstream": []}),
        );
        assert_eq!(
            parse_real_request(&with, &Lists::new())
                .expect("parses")
                .tools["clang_tidy"]
                .args,
            ["warning", "style"]
        );
        let without =
            doc(json!({"binary": "bin/clang_tidy", "files": [], "env": [], "upstream": []}));
        assert_eq!(
            parse_real_request(&without, &Lists::new())
                .expect("parses")
                .tools["clang_tidy"]
                .args,
            Vec::<String>::new()
        );
    }

    #[test]
    fn tools_carry_search_paths() {
        let bytes = serde_json::to_vec(&json!({
            "schema_version": 1i32,
            "producer": "//pkg:target",
            "capability": "typecheck",
            "stages": [{"tool": "ty", "classes": ["python"], "sources": ["a.py"]}],
            "sources": [{"workspace": "a.py", "exec": "exec/a.py"}],
            "siblings": [],
            "resolves": [],
            "tools": {"ty": {"binary": "bin/ty", "files": [], "env": [], "upstream": [], "search_paths": ["wheels/click.install"]}},
        }))
        .expect("encodes");
        let request = parse_real_request(&bytes, &Lists::new()).expect("parses");
        assert_eq!(
            request.tools["ty"].search_paths,
            [PathBuf::from("wheels/click.install")]
        );
    }

    #[test]
    fn tools_carry_search_lists() {
        let ty = |lists: serde_json::Value| {
            serde_json::to_vec(&json!({
                "schema_version": 1i32,
                "producer": "//pkg:target",
                "capability": "typecheck",
                "stages": [{"tool": "ty", "classes": ["python"], "sources": ["a.py"]}],
                "sources": [{"workspace": "a.py", "exec": "exec/a.py"}],
                "siblings": [],
                "resolves": [],
                "tools": {"ty": {"binary": "bin/ty", "files": [], "env": [], "upstream": [], "search_lists": lists}},
            }))
            .expect("encodes")
        };
        let lists: Lists = [
            ("list-0", "a\n"),
            ("list-1", "ext+\tb\n"),
            ("list-2", "ext+\n"),
        ]
        .into_iter()
        .map(|(name, text)| (name.to_owned(), text.to_owned()))
        .collect();
        let listed = |name: &str| Listed {
            name: name.to_owned(),
            text: lists[name].clone(),
        };
        let request = parse_real_request(
            &ty(json!([
                {"list": "list-0"},
                {"list": "list-1", "keys": "list-2"},
            ])),
            &lists,
        )
        .expect("parses");
        assert_eq!(
            request.tools["ty"].search_lists,
            [
                SearchList {
                    keys: None,
                    list: listed("list-0"),
                },
                SearchList {
                    keys: Some(listed("list-2")),
                    list: listed("list-1"),
                },
            ]
        );
        assert!(matches!(
            parse_real_request(&ty(json!([{"list": "list-3"}])), &lists),
            Err(RequestError::UnknownList { .. })
        ));
        assert!(matches!(
            parse_real_request(
                &ty(json!([{"list": "out/roots.txt", "keys": ""}])),
                &Lists::new()
            ),
            Err(RequestError::EmptyExec { .. })
        ));
    }

    #[test]
    fn unsafe_fixes_default_off_and_parse_when_set() {
        let (stages, sources, tools) = one_source();
        let request = parse_skeleton(stages, sources, tools).expect("parses");
        assert!(!request.unsafe_fixes);

        let (on_stages, on_sources, on_tools) = one_source();
        let mut doc: serde_json::Value =
            serde_json::from_slice(&skeleton(on_stages, on_sources, on_tools)).expect("decodes");
        doc["unsafe_fixes"] = json!(true);
        let enabled =
            parse_real_request(&serde_json::to_vec(&doc).expect("encodes"), &Lists::new())
                .expect("parses");
        assert!(enabled.unsafe_fixes);
    }

    #[test]
    fn unusual_filenames_survive_the_request_verbatim() {
        let weird: Vec<String> = [
            "a,b.py",
            "a;b.py",
            "a=b.py",
            "a b.py",
            "dir=x/a;b,c.py",
            "caf\u{e9}.py",
            "\u{65e5}\u{672c}\u{8a9e}.py",
        ]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
        let sources: Vec<serde_json::Value> = weird
            .iter()
            .enumerate()
            .map(|(index, name)| mapping(name, &format!("exec/{index}.py")))
            .collect();
        let request = parse_skeleton(
            json!([stage("ruff", &["python"], &weird)]),
            serde_json::Value::Array(sources),
            json!({"ruff": {
                "binary": "bin/ruff",
                "config": "ruff,;=.toml",
                "files": [{"mirror_rel": "conf,ig/x=y.toml", "exec": "exec/conf.toml"}],
                "env": [{"key": "EXTRA", "value": "a=b;c,d"}],
                "upstream": [],
            }}),
        )
        .expect("weird names parse");
        assert_eq!(request.stages[0].source_paths, weird);
        assert_eq!(
            request.sources,
            weird
                .iter()
                .enumerate()
                .map(|(index, name)| (name.clone(), format!("exec/{index}.py")))
                .collect::<Vec<(String, String)>>()
        );
        let tool = &request.tools["ruff"];
        assert_eq!(tool.config_rel.as_deref(), Some("ruff,;=.toml"));
        assert_eq!(
            tool.files,
            [("conf,ig/x=y.toml".to_owned(), "exec/conf.toml".to_owned())]
        );
        assert_eq!(tool.env, [("EXTRA".to_owned(), "a=b;c,d".to_owned())]);
    }
}
