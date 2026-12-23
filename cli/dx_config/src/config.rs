use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dx_error::{DxError, Location, line_at};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::conventions::{self, ConventionProblem};

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DxConfig {
    #[serde(default)]
    pub cache: CacheConfig,
    #[serde(default)]
    pub check: CheckConfig,
    #[serde(default)]
    pub coverage: CoverageConfig,
    #[serde(default)]
    pub families: BTreeMap<String, FamilyConfig>,
    #[serde(default)]
    pub generate: GenerateConfig,
    #[serde(default)]
    pub git: GitConfig,
    #[serde(default)]
    pub large_files: LargeFiles,
    #[serde(default)]
    pub scope: Scope,
    #[serde(default)]
    pub skip_tools: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoverageConfig {
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub min: Option<u32>,
    #[serde(default)]
    #[schemars(range(max = 100))]
    pub min_changed_lines: Option<u32>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LargeFiles {
    #[serde(default)]
    pub allow: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CacheConfig {
    #[serde(default)]
    pub header: Option<String>,
    #[serde(default)]
    pub remote: Option<String>,
    #[serde(default = "uploads_by_default")]
    pub upload: bool,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            header: None,
            remote: None,
            upload: true,
        }
    }
}

const fn uploads_by_default() -> bool {
    true
}

const REMOTE_SCHEMES: [&str; 4] = ["grpc://", "grpcs://", "http://", "https://"];

fn cache_problem(cache: &CacheConfig) -> Option<String> {
    if let Some(remote) = cache.remote.as_deref() {
        let rest = REMOTE_SCHEMES
            .iter()
            .find_map(|scheme| remote.strip_prefix(scheme));
        let Some(rest) = rest else {
            return Some(format!(
                "[cache] remote = \"{remote}\" must start with grpc://, grpcs://, http:// or https://"
            ));
        };
        let host = rest.split('/').next().unwrap_or_default();
        if host.is_empty() || host.contains('@') || rest.chars().any(char::is_whitespace) {
            return Some(format!(
                "[cache] remote = \"{remote}\" must name a host and hold no credentials; put the key in DX_REMOTE_CACHE_KEY"
            ));
        }
    } else if cache.header.is_some() {
        return Some("[cache] header needs [cache] remote".to_owned());
    }
    let header = cache.header.as_deref()?;
    let token = |ch: char| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_';
    (header.is_empty() || !header.chars().all(token)).then(|| {
        format!("[cache] header = \"{header}\" must be an HTTP header name, such as x-buildbuddy-api-key")
    })
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckConfig {
    #[serde(default)]
    pub commits: Option<CommitsPolicy>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerateConfig {
    #[serde(default)]
    pub targets: Vec<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GitConfig {
    #[serde(default)]
    pub base: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CommitsPolicy {
    Conventional,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FamilyConfig {
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub format: Option<Vec<String>>,
    #[serde(default)]
    pub lint: Option<Vec<String>>,
    #[serde(default)]
    pub typecheck: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct At(Option<(usize, usize)>);

impl At {
    fn of(text: &str, error: &toml::de::Error) -> Self {
        let Some(span) = error.span() else {
            return Self::default();
        };
        let before = text.get(..span.start).unwrap_or(text);
        let line = line_at(text, span.start);
        let column = before
            .rsplit('\n')
            .next()
            .map_or(0, |last| last.chars().count())
            + 1;
        Self(Some((line, column)))
    }
}

impl fmt::Display for At {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(FILE)?;
        match self.0 {
            Some((line, column)) => write!(f, ":{line}:{column}"),
            None => Ok(()),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum LoadProblem {
    #[error("dx.toml: {0}")]
    Convention(#[from] ConventionProblem),
    #[error("{at}: {message}")]
    Invalid { at: At, message: String },
    #[error("{at}: invalid TOML: {message}")]
    InvalidToml { at: At, message: String },
    #[error("dx.toml: `paths` is not supported yet")]
    PathsNotSupported,
    #[error("cannot read {path}: {message}")]
    Read { message: String, path: String },
}

impl LoadProblem {
    #[must_use]
    pub fn location(&self) -> Location {
        let line = match *self {
            Self::Invalid { at, .. } | Self::InvalidToml { at, .. } => at.0.map(|(line, _)| line),
            Self::Convention(_) | Self::PathsNotSupported | Self::Read { .. } => None,
        };
        Location::new(FILE).with_line(line)
    }
}

impl From<LoadProblem> for DxError {
    fn from(problem: LoadProblem) -> Self {
        Self::failure(problem.to_string()).with_location(Some(problem.location()))
    }
}

pub fn load(workspace: &Path) -> Result<Option<DxConfig>, LoadProblem> {
    let path = workspace.join(FILE);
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

pub(crate) const FILE: &str = "dx.toml";

static LAST_PARSED: Mutex<Option<(String, DxConfig)>> = Mutex::new(None);

fn last_parsed() -> MutexGuard<'static, Option<(String, DxConfig)>> {
    LAST_PARSED.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn parse(text: &str) -> Result<DxConfig, LoadProblem> {
    if let Some((last, config)) = last_parsed().as_ref()
        && last == text
    {
        return Ok(config.clone());
    }
    let config = parse_text(text)?;
    *last_parsed() = Some((text.to_owned(), config.clone()));
    Ok(config)
}

fn parse_text(text: &str) -> Result<DxConfig, LoadProblem> {
    let table: toml::Table =
        text.parse()
            .map_err(|error: toml::de::Error| LoadProblem::InvalidToml {
                at: At::of(text, &error),
                message: error.message().to_owned(),
            })?;
    if table.contains_key("paths") {
        return Err(LoadProblem::PathsNotSupported);
    }
    let config: DxConfig =
        toml::from_str(text).map_err(|error: toml::de::Error| LoadProblem::Invalid {
            at: At::of(text, &error),
            message: error.message().to_owned(),
        })?;
    for (key, percent) in [
        ("min", config.coverage.min),
        ("min_changed_lines", config.coverage.min_changed_lines),
    ] {
        if let Some(over) = percent.filter(|value| *value > 100) {
            return Err(LoadProblem::Invalid {
                at: At::default(),
                message: format!("[coverage] {key} = {over} is not a whole percent from 0 to 100"),
            });
        }
    }
    if let Some(message) = cache_problem(&config.cache) {
        return Err(LoadProblem::Invalid {
            at: At::default(),
            message,
        });
    }
    if let Some(target) = config
        .generate
        .targets
        .iter()
        .find(|target| !conventions::is_target(target))
    {
        return Err(LoadProblem::Invalid {
            at: At::default(),
            message: format!(
                "[generate] targets has \"{target}\", which must be the label of one target, such as //tools:update"
            ),
        });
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
