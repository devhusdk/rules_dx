//! The crate.
#![cfg_attr(
    test,
    expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )
)]

mod references;
mod root_block;
mod sync;
extern crate alloc;
#[cfg(test)]
#[path = "render_tests.rs"]
mod render_tests;
use core::iter;

pub use dx_tool_configs as tools_gen;

use alloc::collections::{BTreeMap, BTreeSet};

pub use crate::references::dx_paths;
pub use crate::sync::{Mode, SyncError, SyncReport, plan, sync};
use dx_config::{DxConfig, SelectionProblem};

use crate::tools_gen::{TOOL_CONFIGS, ToolConfig};

/// The `GITLEAKS_BASE_PATH` constant.
pub const GITLEAKS_BASE_PATH: &str = ".dx/config/gitleaks/base.toml";

const GITLEAKS_CONFIG: &str = include_str!("../../../core/quality/configs/gitleaks/config.toml");

/// The `POLICY_LABEL` constant.
pub const POLICY_LABEL: &str = "//.dx:policy";

const CLIPPY_FILES: [&str; 2] = [".clippy.toml", "clippy.toml"];

const FLAGGED_TOOLS: &[(&str, &[&str])] = &[
    ("actionlint", &[]),
    ("ansible_lint", &[]),
    ("bicep", &[]),
    ("biome", &[]),
    ("buf", &[]),
    ("buildifier", &[]),
    ("capnp", &[]),
    ("cfn_lint", &[]),
    ("checkmake", &[]),
    ("chktex", &[]),
    ("clang_format", &[]),
    ("cmakelint", &[]),
    ("container_structure_test", &[]),
    ("credo", &[]),
    ("csharpier", &[]),
    ("cue", &[]),
    ("dart", &[]),
    ("deadnix", &[]),
    ("detekt", &[]),
    ("dialyzer", &[]),
    ("djlint", &[]),
    ("docstrfmt", &[]),
    ("dscanner", &[]),
    ("elvis", &[]),
    ("erlfmt", &[]),
    ("errcheck", &[]),
    ("eslint", &[]),
    ("fantomas", &[]),
    ("flatc", &[]),
    ("fortitude", &[]),
    ("fsharplint", &[]),
    ("gersemi", &[]),
    ("gofumpt", &[]),
    ("google_java_format", &[]),
    ("gotype", &[]),
    ("govet", &[]),
    ("gplint", &[]),
    ("graphql_eslint", &[]),
    ("hadolint", &[]),
    ("hlint", &[]),
    ("jet", &[]),
    ("jsonnet_lint", &[]),
    ("jsonnetfmt", &[]),
    ("julia_format", &[]),
    ("julialint", &[]),
    ("keep_sorted", &[]),
    ("ktfmt", &[]),
    ("kubeconform", &["helm"]),
    ("latexindent", &[]),
    ("luals", &[]),
    ("lychee", &[]),
    ("markdown_check", &[]),
    ("mbake", &[]),
    ("mix_format", &[]),
    ("modfmt", &[]),
    ("nixfmt", &[]),
    ("notebook_outputs", &[]),
    ("ormolu", &[]),
    ("perlcritic", &[]),
    ("perltidy", &[]),
    ("phpcs", &[]),
    ("phpstan", &[]),
    ("pkl", &[]),
    ("pkl_lsp", &[]),
    ("pmd", &[]),
    ("prettier", &[]),
    ("psscriptanalyzer", &[]),
    ("pydoclint", &[]),
    ("qmlformat", &[]),
    ("qmllint", &[]),
    ("redocly", &[]),
    ("regal", &[]),
    ("remark", &[]),
    ("rubocop", &[]),
    ("ruff", &[]),
    ("scalafix", &[]),
    ("scalafmt", &[]),
    ("selene", &[]),
    ("shellcheck", &["actionlint"]),
    ("shfmt", &[]),
    ("sorbet", &[]),
    ("spotbugs", &[]),
    ("sqlfluff", &[]),
    ("staticcheck", &[]),
    ("stylelint", &[]),
    ("stylua", &[]),
    ("swift_format", &[]),
    ("swift_lint", &[]),
    ("taplo", &[]),
    ("terraform", &[]),
    ("tflint", &[]),
    ("thrift", &[]),
    ("tinymist", &[]),
    ("topiary", &[]),
    ("trivy", &["trivy_config", "trivy_image_config"]),
    ("ty", &[]),
    ("typos", &[]),
    ("typstyle", &[]),
    ("vale", &[]),
    ("weeder", &[]),
    ("xml_check", &[]),
    ("yamlfmt", &[]),
    ("yamllint", &[]),
    ("zanuda", &[]),
    ("zig_ast_check", &[]),
    ("zig_fmt", &[]),
    ("zizmor", &[]),
];

/// The `RootBuild` struct.
#[derive(Debug)]
pub struct RootBuild {
    /// The `name` field.
    pub name: String,
    /// The `text` field.
    pub text: String,
}

/// The `Inputs` struct.
#[derive(Debug)]
pub struct Inputs {
    /// The `config` field.
    pub config: Option<DxConfig>,
    /// The `families` field.
    pub families: BTreeSet<String>,
    /// The `files` field.
    pub files: BTreeSet<String>,
    /// The `repo` field.
    pub repo: String,
    /// The `root_build` field.
    pub root_build: Option<RootBuild>,
    /// The `root_files` field.
    pub root_files: BTreeSet<String>,
    /// The `root_texts` field.
    pub root_texts: BTreeMap<String, String>,
}

/// The `GenerateError` enum.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum GenerateError {
    /// The `Merge` variant.
    #[error("{build}: {source}")]
    Merge {
        /// The `build` field.
        build: String,
        /// The `source` field.
        source: dx_merge::Error,
    },
    /// The `NarrowExport` variant.
    #[error(
        "{build} exports `{file}` with visibility [{visibility}], which //.dx cannot see; \
         add \"//.dx:__pkg__\" to that visibility"
    )]
    NarrowExport {
        /// The `build` field.
        build: String,
        /// The `file` field.
        file: String,
        /// The `visibility` field.
        visibility: String,
    },
    /// The `NonLiteralExport` variant.
    #[error(
        "{build} has an exports_files call with a non-literal argument ({argument}); \
         list its files and visibility as plain strings so dx can read them"
    )]
    NonLiteralExport {
        /// Build file concerned.
        build: String,
        /// Argument that is not a literal.
        argument: String,
    },
    /// The `Reference` variant.
    #[error("{file}: the {tool} reference `{path}` cannot be bound: {problem}")]
    Reference {
        /// The `tool` field.
        tool: String,
        /// The `file` field.
        file: String,
        /// The `path` field.
        path: String,
        /// The `problem` field.
        problem: String,
    },
    /// The `Selection` variant.
    #[error(transparent)]
    Selection(#[from] SelectionProblem),
}

struct Tool {
    config: &'static ToolConfig,
}

impl Tool {
    fn base(&self) -> Option<String> {
        base_path(self.config).map(|path| path.replacen(".dx/", "", 1))
    }

    fn root_file<'input>(&self, root_files: &'input BTreeSet<String>) -> Option<&'input str> {
        root_file(self.config, root_files)
    }
}

enum Value {
    Dict(Vec<(String, Self)>),
    List(Vec<Self>),
    Str(String),
}

struct Literal<'input> {
    rest: &'input str,
}

impl Literal<'_> {
    fn eat(&mut self, token: char) -> bool {
        loop {
            self.rest = self.rest.trim_start();
            let Some(comment) = self.rest.strip_prefix('#') else {
                break;
            };
            self.rest = comment.split_once('\n').map_or("", |(_, rest)| rest);
        }
        match self.rest.strip_prefix(token) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn value(&mut self) -> Option<Value> {
        if self.eat('"') {
            let (text, rest) = self.rest.split_once('"')?;
            self.rest = rest;
            return Some(Value::Str(text.to_owned()));
        }
        if self.eat('[') {
            let mut items = Vec::new();
            while !self.eat(']') {
                items.push(self.value()?);
                if !self.eat(',') {
                    return self.eat(']').then_some(Value::List(items));
                }
            }
            return Some(Value::List(items));
        }
        if self.eat('{') {
            let mut fields = Vec::new();
            while !self.eat('}') {
                let Value::Str(key) = self.value()? else {
                    return None;
                };
                if !self.eat(':') {
                    return None;
                }
                fields.push((key, self.value()?));
                if !self.eat(',') {
                    return self.eat('}').then_some(Value::Dict(fields));
                }
            }
            return Some(Value::Dict(fields));
        }
        None
    }
}

/// The `base_path` function.
#[must_use]
#[inline]
pub fn base_path(config: &ToolConfig) -> Option<String> {
    (config.kind == "file" && config.ships_config && !config.ext.is_empty())
        .then(|| format!(".dx/config/{}/base.{}", config_dir(config), config.ext))
}

/// The `config_dir` function.
#[must_use]
#[inline]
pub const fn config_dir(config: &ToolConfig) -> &str {
    if config.config_dir.is_empty() {
        config.id
    } else {
        config.config_dir
    }
}

/// The `root_file` function.
#[inline]
pub fn root_file<'input>(
    config: &ToolConfig,
    root_files: &'input BTreeSet<String>,
) -> Option<&'input str> {
    config
        .files
        .iter()
        .filter(|name| config.suffixes.iter().any(|suffix| name.ends_with(suffix)))
        .find_map(|name| root_files.get(*name))
        .map(String::as_str)
}

/// The `selected_configs` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn selected_configs(
    config: Option<&DxConfig>,
    families: &BTreeSet<String>,
) -> Result<Vec<&'static ToolConfig>, GenerateError> {
    let selection = dx_config::effective(config)?;
    let families = &with_named(config, families);
    let selected = selected_tools(&selection, families);
    Ok(TOOL_CONFIGS
        .iter()
        .filter(|tool| selected.contains(tool.id))
        .collect())
}

fn with_named(config: Option<&DxConfig>, families: &BTreeSet<String>) -> BTreeSet<String> {
    let mut all = families.clone();
    all.extend(
        config
            .into_iter()
            .flat_map(|config| config.families.keys().cloned()),
    );
    all
}

fn selected_tools<'input>(
    selection: &'input dx_config::Selection,
    families: &BTreeSet<String>,
) -> BTreeSet<&'input str> {
    let mut selected = BTreeSet::new();
    for (id, family) in &selection.families {
        if !families.contains(id) {
            continue;
        }
        for tool in family
            .lint
            .iter()
            .chain(&family.format)
            .chain(&family.typecheck)
            .chain(&family.audit)
        {
            let _unused1 = selected.insert(tool.as_str());
        }
    }
    selected
}

/// The `bound_configs` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn bound_configs(
    config: Option<&DxConfig>,
    families: &BTreeSet<String>,
    root_files: &BTreeSet<String>,
) -> Result<Vec<(&'static str, String)>, GenerateError> {
    let selection = dx_config::effective(config)?;
    let families = &with_named(config, families);
    let selected = selected_tools(&selection, families);
    let mut bound: Vec<(&'static str, String)> = TOOL_CONFIGS
        .iter()
        .filter(|tool| !tool.suffixes.is_empty() && selected.contains(tool.id))
        .filter_map(|tool| Some((tool.id, root_file(tool, root_files)?.to_owned())))
        .collect();
    bound.sort();
    Ok(bound)
}

/// The `render` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn render(inputs: &Inputs) -> Result<BTreeMap<String, Vec<u8>>, GenerateError> {
    let selection = dx_config::effective(inputs.config.as_ref())?;
    let detected = with_named(inputs.config.as_ref(), &inputs.families);
    let selected = selected_tools(&selection, &detected);
    let families: BTreeMap<&str, &dx_config::FamilySelection> = selection
        .families
        .iter()
        .filter(|entry| {
            let id = &entry.0;
            detected.contains(*id)
        })
        .map(|(id, family)| (id.as_str(), family))
        .collect();
    let mut tools: Vec<Tool> = TOOL_CONFIGS
        .iter()
        .filter(|config| selected.contains(config.id))
        .map(|config| Tool { config })
        .collect();
    tools.sort_by_key(|tool| tool.config.id);

    let mut out = BTreeMap::new();
    for tool in &tools {
        if let Some(base) = tool.base() {
            let _unused2 = out.insert(
                format!(".dx/{base}"),
                tool.config.shipped.as_bytes().to_vec(),
            );
        }
    }
    let _unused3 = out.insert(
        GITLEAKS_BASE_PATH.to_owned(),
        GITLEAKS_CONFIG.as_bytes().to_vec(),
    );
    let bound: Vec<(&Tool, &str)> = tools
        .iter()
        .filter(|tool| !tool.config.suffixes.is_empty())
        .filter_map(|tool| Some((tool, tool.root_file(&inputs.root_files)?)))
        .collect();
    let mut data: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut exports: BTreeSet<&str> = bound
        .iter()
        .map(|entry| {
            let file = &entry.1;
            *file
        })
        .collect();
    let mut referenced: BTreeSet<String> = BTreeSet::new();
    for entry in &bound {
        let (tool, file) = (&entry.0, &entry.1);
        let Some(text) = inputs.root_texts.get(*file) else {
            continue;
        };
        let mut labels = Vec::new();
        for reference in references::resolve(tool.config, file, text, &inputs.files)? {
            labels.push(reference.label);
            referenced.extend(reference.export);
        }
        let _unused4 = data.insert(tool.config.id, labels);
    }
    exports.extend(referenced.iter().map(String::as_str));
    let clippy_toml = tools
        .iter()
        .any(|tool| tool.config.kind == "flags")
        .then(|| {
            CLIPPY_FILES
                .iter()
                .find_map(|name| inputs.root_files.get(*name))
        })
        .flatten()
        .map(String::as_str);
    exports.extend(clippy_toml);
    let _unused5 = out.insert(
        ".dx/BUILD.bazel".to_owned(),
        dx_build(&inputs.repo, &families, &selection.disabled, &bound, &data).into_bytes(),
    );
    let _unused6 = out.insert(
        dx_preset::PRESET_FILE.to_owned(),
        bazelrc(
            &inputs.repo,
            &tools,
            &selected,
            &detected,
            &bound,
            clippy_toml,
        )
        .into_bytes(),
    );
    if let Some((path, text)) = root_block::render(inputs.root_build.as_ref(), &exports)? {
        let _unused7 = out.insert(path, text.into_bytes());
    }
    Ok(out)
}

fn list(items: &[String], indent: usize) -> String {
    match items {
        [] => "[]".to_owned(),
        [one] => format!("[\"{one}\"]"),
        _ => {
            let pad = " ".repeat(indent + 4);
            let body: String = items
                .iter()
                .map(|item| format!("{pad}\"{item}\",\n"))
                .collect();
            format!("[\n{body}{}]", " ".repeat(indent))
        }
    }
}

fn dx_build(
    repo: &str,
    families: &BTreeMap<&str, &dx_config::FamilySelection>,
    disabled: &BTreeSet<String>,
    bound: &[(&Tool, &str)],
    referenced: &BTreeMap<&str, Vec<String>>,
) -> String {
    let mut text = String::from(
        "# gazelle:ignore\n# Generated by dx from dx.toml; dx generate rewrites this file.\n\n",
    );
    let mut symbols: Vec<String> = bound
        .iter()
        .map(|entry| format!("\"{}_config\"", entry.0.config.id))
        .chain(iter::once("\"dx_generated_policy\"".to_owned()))
        .collect();
    symbols.sort();
    text.push_str(&format!(
        "load(\"@{repo}//core:defs.bzl\", {})\n\n\
         package(default_visibility = [\"//visibility:public\"])\n",
        symbols.join(", ")
    ));
    for entry in bound {
        let (tool, file) = (&entry.0, &entry.1);
        let mut data: Vec<String> = tool.base().into_iter().collect();
        data.extend(
            referenced
                .get(tool.config.id)
                .into_iter()
                .flatten()
                .cloned(),
        );
        text.push_str(&format!(
            "\n{id}_config(\n    name = \"{id}\",\n    src = \"//:{file}\",\n",
            id = tool.config.id
        ));
        if !data.is_empty() {
            text.push_str(&format!("    data = {},\n", list(&data, 4)));
        }
        text.push_str(")\n");
    }
    text.push_str("\ndx_generated_policy(\n    name = \"policy\",\n");
    if !disabled.is_empty() {
        let disabled: Vec<String> = disabled.iter().cloned().collect();
        text.push_str(&format!("    disabled = {},\n", list(&disabled, 4)));
    }
    text.push_str("    families = {");
    if families.is_empty() {
        text.push_str("},\n");
    } else {
        text.push('\n');
        for (id, family) in families {
            text.push_str(&format!("        \"{id}\": {{"));
            let capabilities = [
                ("audit", &family.audit),
                ("format", &family.format),
                ("lint", &family.lint),
                ("typecheck", &family.typecheck),
            ];
            let mut fields: Vec<String> = capabilities
                .iter()
                .filter(|entry| !entry.1.is_empty())
                .map(|entry| {
                    let (key, tools) = (&entry.0, &entry.1);
                    format!("            \"{key}\": {},\n", list(tools, 12))
                })
                .collect();
            let empty_capabilities: Vec<String> = capabilities
                .iter()
                .filter(|entry| entry.1.is_empty())
                .map(|entry| (*entry.0).to_owned())
                .collect();
            if !empty_capabilities.is_empty() {
                fields.push(format!(
                    "            \"disabled\": {},\n",
                    list(&empty_capabilities, 12)
                ));
            }
            fields.sort();
            if fields.is_empty() {
                text.push_str("},\n");
            } else {
                text.push_str(&format!("\n{}        }},\n", fields.concat()));
            }
        }
        text.push_str("    },\n");
    }
    text.push_str(")\n");
    text
}

/// The `policy_families` function.
#[must_use]
#[inline]
pub fn policy_families(text: &str) -> BTreeMap<String, BTreeMap<String, Vec<String>>> {
    let Some(rest) = text
        .find("families = {")
        .and_then(|start| text.get(start + "families = ".len()..))
    else {
        return BTreeMap::new();
    };
    let mut literal = Literal { rest };
    let Some(Value::Dict(families)) = literal.value() else {
        return BTreeMap::new();
    };
    families
        .into_iter()
        .filter_map(|(family, fields)| {
            let Value::Dict(fields) = fields else {
                return None;
            };
            let capabilities = fields
                .into_iter()
                .filter_map(|(capability, tools)| match tools {
                    Value::List(tools) if capability != "disabled" => Some((
                        capability,
                        tools
                            .into_iter()
                            .filter_map(|tool| match tool {
                                Value::Str(tool) => Some(tool),
                                Value::List(_) | Value::Dict(_) => None,
                            })
                            .collect(),
                    )),
                    Value::Str(_) | Value::List(_) | Value::Dict(_) => None,
                })
                .collect();
            Some((family, capabilities))
        })
        .collect()
}

fn bazelrc(
    repo: &str,
    tools: &[Tool],
    selected: &BTreeSet<&str>,
    detected: &BTreeSet<String>,
    bound: &[(&Tool, &str)],
    clippy_toml: Option<&str>,
) -> String {
    let mut text = dx_preset::render_with(repo, Some(true));
    text.push_str(&format!("\n# The workspace policy dx generates from dx.toml.\ncommon --@{repo}//config:workspace={POLICY_LABEL}\n"));
    if !bound.is_empty() {
        text.push_str("\n# The workspace tool configs.\n");
        for entry in bound {
            let id = entry.0.config.id;
            text.push_str(&format!(
                "common --@{repo}//config:config_{id}=//.dx:{id}\n"
            ));
        }
    }
    let off: Vec<&str> = FLAGGED_TOOLS
        .iter()
        .filter(|entry| {
            let (tool, runners) = (&entry.0, &entry.1);
            !selected.contains(tool) && !runners.iter().any(|runner| selected.contains(runner))
        })
        .map(|entry| {
            let tool = &entry.0;
            *tool
        })
        .collect();
    if !off.is_empty() {
        text.push_str("\n# The tools no family runs.\n");
        for tool in off {
            text.push_str(&format!(
                "common --@{repo}//config:tool_{tool}=@{repo}//config:off_tool\n"
            ));
        }
    }
    for tool in tools.iter().filter(|tool| tool.config.kind == "flags") {
        text.push_str(&format!("\n# The {} config.\n", tool.config.id));
        let lines = tool
            .config
            .shipped
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && *line != "-Dwarnings");
        for line in lines.chain(["-Dwarnings"]) {
            text.push_str(&format!("common --@{repo}//config:clippy_flag={line}\n"));
        }
    }
    if let Some(file) = clippy_toml {
        text.push_str(&format!(
            "\n# The workspace clippy config.\ncommon --@{repo}//config:clippy_toml=//:{file}\n"
        ));
    }
    for (language, flags) in dx_families::setup_flags(detected.iter().map(String::as_str)) {
        text.push_str(&format!("\n# The {language} setup flags.\n"));
        for flag in flags {
            text.push_str(&flag.replace("@rules_dx//", &format!("@{repo}//")));
            text.push('\n');
        }
    }
    if dx_families::cc_toolchains_off(detected.iter().map(String::as_str)) {
        text.push_str(&dx_preset::render_cc_off(repo));
    }
    text
}
