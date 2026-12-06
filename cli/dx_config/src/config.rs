use std::collections::BTreeMap;
use std::path::Path;

use schemars::JsonSchema;
use serde::Deserialize;

use crate::conventions::{self, ConventionProblem};

/// The optional root file for tool selection and scope.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxConfig {
    /// The branch or ref comparison and test selection settings.
    #[serde(default)]
    pub affected: AffectedConfig,
    /// Commit checks run by `dx check --affected`.
    #[serde(default)]
    pub check: CheckConfig,
    /// Coverage minimums to enforce.
    #[serde(default)]
    pub coverage: CoverageConfig,
    /// Per-family overrides, keyed by family id.
    #[serde(default)]
    pub families: BTreeMap<String, FamilyConfig>,
    /// Oversized files a change may keep.
    #[serde(default)]
    pub large_files: LargeFiles,
    /// The version of the dx.toml format.
    pub schema_version: u32,
    /// Bazel targets dx leaves out.
    #[serde(default)]
    pub scope: Scope,
    /// Tools dropped from every family.
    #[serde(default)]
    pub skip_tools: Vec<String>,
}

/// Coverage minimums to enforce.
#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoverageConfig {
    /// Minimum percent of eligible lines covered.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub min: Option<u32>,
    /// Minimum percent of added lines covered.
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub min_changed_lines: Option<u32>,
}

/// Oversized files a change may keep.
#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LargeFiles {
    /// Paths, or `dir/` prefixes, that the large-file check skips.
    #[serde(default)]
    pub allow: Vec<String>,
}

/// What `dx check --affected` runs besides the quality phases.
#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckConfig {
    /// Lint the commit subjects since the merge base.
    #[serde(default)]
    pub commits: Option<CommitsPolicy>,
}

/// How `--affected` finds the changes to select from.
#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AffectedConfig {
    /// The branch or ref whose merge base with `HEAD` `--affected` compares against.
    #[serde(default)]
    pub base: Option<String>,
    /// The test target to run when the changes select every target.
    #[serde(default)]
    pub whole_repo_tests: Option<String>,
}

/// Which commit subjects `dx check --affected` lints.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CommitsPolicy {
    /// Every subject must be a conventional commit.
    Conventional,
}

/// Changes the curated tools of one family; a list replaces them, or adds and removes with `+` and `-`.
#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FamilyConfig {
    /// Tools the audit phase runs.
    #[serde(default)]
    pub audit: Option<Vec<String>>,
    /// Turns the whole family off.
    #[serde(default)]
    pub disabled: bool,
    /// Tools the format phase runs.
    #[serde(default)]
    pub format: Option<Vec<String>>,
    /// Tools the lint phase runs.
    #[serde(default)]
    pub lint: Option<Vec<String>>,
    /// Tools the typecheck phase runs.
    #[serde(default)]
    pub typecheck: Option<Vec<String>>,
}

/// The Bazel targets a workspace check leaves out.
#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    /// Bazel label patterns that dx leaves out.
    #[serde(default)]
    pub exclude: Vec<String>,
}

/// Why dx.toml could not be loaded or validated.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum LoadProblem {
    /// The convention check failed.
    #[error("{0}")]
    Convention(#[from] ConventionProblem),
    /// The file is invalid.
    #[error("{message}")]
    Invalid {
        /// Description of the problem.
        message: String,
    },
    /// The file is not valid TOML.
    #[error("invalid TOML: {message}")]
    InvalidToml {
        /// Description of the problem.
        message: String,
    },
    /// The file uses `paths`, which is not supported yet.
    #[error("`paths` is not supported yet")]
    PathsNotSupported,
    /// The file could not be read.
    #[error("cannot read {path}: {message}")]
    Read {
        /// Description of the problem.
        message: String,
        /// Path of the file.
        path: String,
    },
}

/// Reads dx.toml from the workspace root, or returns None when the file is absent.
pub fn load(workspace: &Path) -> Result<Option<DxConfig>, LoadProblem> {
    let path = workspace.join("dx.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                && std::fs::symlink_metadata(&path).is_err() =>
        {
            return Ok(None);
        }
        Err(error) => {
            return Err(LoadProblem::Read {
                message: error.to_string(),
                path: path.display().to_string(),
            });
        }
    };
    parse(&text).map(Some)
}

fn located(text: &str, error: &toml::de::Error, message: String) -> String {
    let Some(span) = error.span() else {
        return message;
    };
    let before = text.get(..span.start).unwrap_or(text);
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .map_or(0, |last| last.chars().count())
        + 1;
    format!("dx.toml:{line}:{column}: {message}")
}

/// Parses dx.toml text and checks its values.
pub fn parse(text: &str) -> Result<DxConfig, LoadProblem> {
    let table: toml::Table =
        text.parse()
            .map_err(|error: toml::de::Error| LoadProblem::InvalidToml {
                message: located(text, &error, error.message().to_owned()),
            })?;
    if table.contains_key("paths") {
        return Err(LoadProblem::PathsNotSupported);
    }
    conventions::check_schema_version(table.get("schema_version"))?;
    let config: DxConfig =
        toml::from_str(text).map_err(|error: toml::de::Error| LoadProblem::Invalid {
            message: located(text, &error, error.message().to_owned()),
        })?;
    for (key, percent) in [
        ("min", config.coverage.min),
        ("min_changed_lines", config.coverage.min_changed_lines),
    ] {
        if let Some(over) = percent.filter(|value| *value > 100) {
            return Err(LoadProblem::Invalid {
                message: format!("[coverage] {key} = {over} is not a whole percent from 0 to 100"),
            });
        }
    }
    for pattern in &config.scope.exclude {
        if !conventions::is_valid_pattern(pattern) {
            return Err(ConventionProblem::BadPattern {
                value: pattern.clone(),
            }
            .into());
        }
    }
    Ok(config)
}
