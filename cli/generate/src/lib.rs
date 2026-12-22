mod references;
mod sync;
extern crate alloc;
#[cfg(test)]
#[path = "render_tests.rs"]
mod render_tests;
use core::fmt::Write as _;

pub use dx_tool_configs as tools_gen;

use alloc::collections::{BTreeMap, BTreeSet};

pub use crate::references::dx_paths;
pub use crate::sync::{SyncError, SyncReport, plan, plan_with, sync, sync_files};
use dx_config::{DxConfig, Selection, SelectionProblem};
use dx_path::state;
use serde_json::{Map, Value};

use crate::tools_gen::{TOOL_CONFIGS, ToolConfig};

pub type ShippedConfigs<'configs> = &'configs [(&'configs str, &'configs str)];

const CLIPPY_FILES: [&str; 2] = [".clippy.toml", "clippy.toml"];

#[derive(Debug)]
pub struct Inputs {
    pub config: Option<DxConfig>,
    pub families: BTreeSet<String>,
    pub repo: String,
    pub root_files: BTreeSet<String>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum GenerateError {
    #[error("no shipped config `{path}`")]
    MissingConfig { path: String },
    #[error(transparent)]
    Selection(#[from] SelectionProblem),
}

struct Tool<'configs> {
    config: &'static ToolConfig,
    shipped: &'configs str,
}

impl<'configs> Tool<'configs> {
    fn new(
        config: &'static ToolConfig,
        configs: ShippedConfigs<'configs>,
    ) -> Result<Self, GenerateError> {
        let shipped = match config.shipped {
            "" => "",
            path => configs
                .iter()
                .find(|entry| entry.0 == path)
                .map(|entry| entry.1)
                .ok_or_else(|| GenerateError::MissingConfig {
                    path: path.to_owned(),
                })?,
        };
        Ok(Self { config, shipped })
    }
}

#[must_use]
#[inline]
pub fn bases_dir() -> String {
    format!("{}/{}", state::LOCAL_DIR, state::CONFIG)
}

#[must_use]
#[inline]
pub fn base_path(config: &ToolConfig) -> Option<String> {
    (config.kind == "file" && config.ships_config && !config.ext.is_empty())
        .then(|| format!("{}/{}/base.{}", bases_dir(), config_dir(config), config.ext))
}

#[must_use]
#[inline]
pub const fn config_dir(config: &ToolConfig) -> &str {
    if config.config_dir.is_empty() {
        config.id
    } else {
        config.config_dir
    }
}

#[inline]
pub fn root_file<'input>(
    config: &ToolConfig,
    root_files: &'input BTreeSet<String>,
) -> Option<&'input str> {
    own_files(config)
        .find_map(|name| root_files.get(name))
        .map(String::as_str)
}

fn own_files(config: &ToolConfig) -> impl Iterator<Item = &'static str> {
    config
        .files
        .iter()
        .copied()
        .filter(|name| config.suffixes.iter().any(|suffix| name.ends_with(suffix)))
}

#[inline]
pub fn root_config_names() -> impl Iterator<Item = &'static str> {
    TOOL_CONFIGS.iter().flat_map(own_files).chain(CLIPPY_FILES)
}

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
    selection: &'input Selection,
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

#[inline]
pub fn render(
    inputs: &Inputs,
    configs: ShippedConfigs<'_>,
) -> Result<BTreeMap<String, Vec<u8>>, GenerateError> {
    let selection = dx_config::effective(inputs.config.as_ref())?;
    let detected = with_named(inputs.config.as_ref(), &inputs.families);
    let selected = selected_tools(&selection, &detected);
    let tools: Vec<Tool<'_>> = TOOL_CONFIGS
        .iter()
        .filter(|config| selected.contains(config.id))
        .map(|config| Tool::new(config, configs))
        .collect::<Result<_, _>>()?;
    let mut out: BTreeMap<String, Vec<u8>> = tools
        .iter()
        .filter_map(|tool| Some((base_path(tool.config)?, tool.shipped.as_bytes().to_vec())))
        .collect();
    let policy = customized_policy(&selection, &dx_config::effective(None)?);
    let _unused1 = out.insert(
        dx_preset::PRESET_FILE.to_owned(),
        bazelrc(inputs, &selection, &detected, &tools, policy.as_ref()).into_bytes(),
    );
    Ok(out)
}

fn customized_policy(selection: &Selection, defaults: &Selection) -> Option<Value> {
    let families: Map<String, Value> = selection
        .families
        .iter()
        .filter(|&(id, family)| defaults.families.get(id) != Some(family))
        .map(|(id, family)| {
            let capabilities: Map<String, Value> = [
                ("audit", &family.audit),
                ("format", &family.format),
                ("lint", &family.lint),
                ("typecheck", &family.typecheck),
            ]
            .into_iter()
            .filter(|entry| !entry.1.is_empty())
            .map(|(capability, tools)| (capability.to_owned(), Value::from(tools.clone())))
            .collect();
            (id.clone(), Value::from(capabilities))
        })
        .collect();
    let mut policy = Map::new();
    if !selection.disabled.is_empty() {
        let disabled: Vec<String> = selection.disabled.iter().cloned().collect();
        let _unused2 = policy.insert("disabled".to_owned(), Value::from(disabled));
    }
    if !families.is_empty() {
        let _unused3 = policy.insert("families".to_owned(), Value::from(families));
    }
    (!policy.is_empty()).then(|| Value::from(policy))
}

fn bazelrc(
    inputs: &Inputs,
    selection: &Selection,
    detected: &BTreeSet<String>,
    tools: &[Tool<'_>],
    policy: Option<&Value>,
) -> String {
    let repo = &inputs.repo;
    let mut text = dx_preset::render_with(repo, Some(true));
    let families: Vec<&str> = selection
        .families
        .keys()
        .filter(|id| detected.contains(*id))
        .map(String::as_str)
        .collect();
    writeln!(
        text,
        "\n# The families dx detects and dx.toml names.\ncommon --repo_env=DX_FAMILIES={}",
        families.join(",")
    )
    .unwrap_or_default();
    if let Some(policy) = policy {
        writeln!(
            text,
            "\n# The families dx.toml changes.\ncommon '--repo_env=DX_POLICY={policy}'"
        )
        .unwrap_or_default();
    }
    let flag_tools = || tools.iter().filter(|tool| tool.config.kind == "flags");
    for tool in flag_tools() {
        writeln!(text, "\n# The {} config.", tool.config.id).unwrap_or_default();
        let lines = tool
            .shipped
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && *line != "-Dwarnings");
        for line in lines.chain(["-Dwarnings"]) {
            writeln!(text, "common --@{repo}//config:clippy_flag={line}").unwrap_or_default();
        }
    }
    if flag_tools().next().is_some()
        && CLIPPY_FILES
            .iter()
            .any(|name| inputs.root_files.contains(*name))
    {
        writeln!(
            text,
            "\n# The workspace clippy config.\ncommon --@{repo}//config:clippy_toml=@{repo}//config:workspace_clippy_toml"
        )
        .unwrap_or_default();
    }
    for (language, flags) in dx_families::setup_flags(detected.iter().map(String::as_str)) {
        writeln!(text, "\n# The {language} setup flags.").unwrap_or_default();
        for flag in flags {
            text.push_str(&flag.replace("@rules_dx//", &format!("@{repo}//")));
            text.push('\n');
        }
    }
    if dx_families::rust_settings_off(detected.iter().map(String::as_str)) {
        text.push_str(&dx_preset::render_rust_off());
    }
    if dx_families::cc_toolchains_off(detected.iter().map(String::as_str)) {
        text.push_str(&dx_preset::render_cc_off(repo));
    }
    text
}
