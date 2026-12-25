mod references;
mod roots;
mod sync;
extern crate alloc;
#[cfg(test)]
#[path = "render_tests.rs"]
mod render_tests;
use core::fmt::Write as _;

pub use dx_tool_configs as tools_gen;

use alloc::collections::{BTreeMap, BTreeSet};

pub use crate::references::dx_paths;
pub use crate::roots::{
    Detected, GITIGNORE, is_clippy_name, is_config_name, is_nested_config, made_by_dx,
};
pub use crate::sync::{SyncError, SyncReport, plan, plan_changes, plan_with, sync, sync_files};
use dx_audit_schema::ConfigSchema;
use dx_error::DxError;
use dx_path::state;
use dx_settings::Settings;

use crate::tools_gen::{TOOL_CONFIGS, ToolConfig};

pub type ShippedConfigs<'configs> = &'configs [(&'configs str, &'configs str)];

pub const GITLAB_CI: &str = ".gitlab-ci.yml";

const CLIPPY_FILES: [&str; 2] = [".clippy.toml", "clippy.toml"];

#[derive(Debug)]
pub struct Inputs {
    pub configs: BTreeSet<String>,
    pub families: BTreeSet<String>,
    pub gitlab: bool,
    pub repo: String,
    pub schemas: Vec<&'static ConfigSchema>,
    pub settings: Settings,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum GenerateError {
    #[error("no shipped config `{path}`")]
    MissingConfig { path: String },
}

impl From<GenerateError> for DxError {
    #[inline]
    fn from(error: GenerateError) -> Self {
        Self::failure(error.to_string())
    }
}

struct Tool<'configs> {
    config: &'static ToolConfig,
    files: BTreeMap<String, &'configs str>,
}

impl<'configs> Tool<'configs> {
    fn new(
        config: &'static ToolConfig,
        configs: ShippedConfigs<'configs>,
    ) -> Result<Self, GenerateError> {
        let files = config
            .shipped
            .iter()
            .map(|entry| {
                configs
                    .iter()
                    .find(|found| found.0 == entry.1)
                    .map(|found| (written_path(entry.0), found.1))
                    .ok_or_else(|| GenerateError::MissingConfig {
                        path: entry.1.to_owned(),
                    })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { config, files })
    }
}

#[must_use]
#[inline]
pub const fn generated_attributes(gitlab: bool) -> &'static str {
    if gitlab {
        "linguist-generated=true gitlab-generated"
    } else {
        "linguist-generated=true"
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
    config.shipped.first().map(|entry| written_path(entry.0))
}

fn written_path(path: &str) -> String {
    format!("{}/{path}", bases_dir())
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

#[inline]
pub fn own_files(config: &ToolConfig) -> impl Iterator<Item = &'static str> {
    config.files.iter().copied().filter(|name| {
        !name.contains('*') && config.suffixes.iter().any(|suffix| name.ends_with(suffix))
    })
}

#[inline]
pub fn root_config_names() -> impl Iterator<Item = &'static str> {
    TOOL_CONFIGS.iter().flat_map(own_files).chain(CLIPPY_FILES)
}

#[inline]
#[must_use]
pub fn selected_configs(
    settings: &Settings,
    families: &BTreeSet<String>,
) -> Vec<&'static ToolConfig> {
    let selected = selected_tools(settings, &with_named(settings, families));
    TOOL_CONFIGS
        .iter()
        .filter(|tool| selected.contains(tool.id))
        .collect()
}

fn with_named(settings: &Settings, families: &BTreeSet<String>) -> BTreeSet<String> {
    families | &settings.named
}

fn selected_tools<'input>(
    settings: &'input Settings,
    families: &BTreeSet<String>,
) -> BTreeSet<&'input str> {
    settings
        .families
        .iter()
        .filter(|entry| families.contains(entry.0))
        .flat_map(|(_, family)| family.tools())
        .map(String::as_str)
        .collect()
}

#[inline]
#[must_use]
pub fn bound_configs(
    settings: &Settings,
    families: &BTreeSet<String>,
    root_files: &BTreeSet<String>,
) -> Vec<(&'static str, String)> {
    let selected = selected_tools(settings, &with_named(settings, families));
    let mut bound: Vec<(&'static str, String)> = TOOL_CONFIGS
        .iter()
        .filter(|tool| !tool.suffixes.is_empty() && selected.contains(tool.id))
        .filter_map(|tool| Some((tool.id, root_file(tool, root_files)?.to_owned())))
        .collect();
    bound.sort();
    bound
}

#[inline]
pub fn render(
    inputs: &Inputs,
    configs: ShippedConfigs<'_>,
) -> Result<BTreeMap<String, Vec<u8>>, GenerateError> {
    let detected = with_named(&inputs.settings, &inputs.families);
    let selected = selected_tools(&inputs.settings, &detected);
    let tools: Vec<Tool<'_>> = TOOL_CONFIGS
        .iter()
        .filter(|config| selected.contains(config.id))
        .map(|config| Tool::new(config, configs))
        .collect::<Result<_, _>>()?;
    let mut out: BTreeMap<String, Vec<u8>> = tools
        .iter()
        .flat_map(|tool| &tool.files)
        .map(|(path, text)| (path.clone(), text.as_bytes().to_vec()))
        .collect();
    out.extend([
        (
            dx_preset::PRESET_FILE.to_owned(),
            bazelrc(inputs, &detected, &tools).into_bytes(),
        ),
        (
            state::ATTRIBUTES.to_owned(),
            gitattributes(inputs.gitlab).into_bytes(),
        ),
    ]);
    out.extend(
        inputs
            .schemas
            .iter()
            .map(|schema| (schema.path(), schema.text.as_bytes().to_vec())),
    );
    Ok(out)
}

fn gitattributes(gitlab: bool) -> String {
    let attributes = generated_attributes(gitlab);
    let schemas = format!("{}/**", state::SCHEMA_DIR);
    state::RENDERED
        .into_iter()
        .chain([schemas.as_str()])
        .filter_map(|path| path.strip_prefix(state::DX_DIR))
        .flat_map(|pattern| [pattern, " ", attributes, "\n"])
        .collect()
}

fn bazelrc(inputs: &Inputs, detected: &BTreeSet<String>, tools: &[Tool<'_>]) -> String {
    let repo = &inputs.repo;
    let mut text = dx_preset::render(repo);
    let families: Vec<&str> = inputs
        .settings
        .families
        .keys()
        .filter(|id| detected.contains(*id))
        .map(String::as_str)
        .collect();
    writeln!(
        text,
        "\n# The families dx detects and dx.tools names.\ncommon --repo_env=DX_FAMILIES={}",
        families.join(",")
    )
    .unwrap_or_default();
    let configs: Vec<&str> = inputs.configs.iter().map(String::as_str).collect();
    writeln!(
        text,
        "\n# Your own config files that dx check uses.\ncommon --repo_env=DX_CONFIGS={}",
        configs.join(",")
    )
    .unwrap_or_default();
    if tools.iter().any(|tool| tool.config.kind == "flags") {
        if CLIPPY_FILES
            .iter()
            .any(|name| inputs.configs.contains(*name))
        {
            writeln!(
                text,
                "\n# The workspace clippy config.\ncommon --@{repo}//config:clippy_toml=@{repo}//config:workspace_clippy_toml"
            )
            .unwrap_or_default();
        }
        if inputs
            .configs
            .iter()
            .filter_map(|path| path.rsplit_once('/'))
            .any(|(_, name)| is_clippy_name(name))
        {
            writeln!(
                text,
                "\n# The clippy configs in subfolders.\ncommon --@{repo}//config:nested_clippy_configs=@{repo}//config:workspace_nested_clippy_configs"
            )
            .unwrap_or_default();
        }
    }
    for (language, flags) in dx_families::setup_flags(detected.iter().map(String::as_str)) {
        writeln!(text, "\n# The {language} setup flags.").unwrap_or_default();
        for flag in flags {
            text.push_str(&flag.replace("@rules_dx//", &format!("@{repo}//")));
            text.push('\n');
        }
    }
    text.push_str(&dx_preset::render_build_settings_off(
        &dx_families::build_settings_off(detected.iter().map(String::as_str)),
    ));
    if dx_families::cc_toolchains_off(detected.iter().map(String::as_str)) {
        text.push_str(&dx_preset::render_cc_off(repo));
    }
    text
}
