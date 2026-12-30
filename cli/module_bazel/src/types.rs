use core::ops::Range;

use crate::text::check_safe;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Str {
    pub span: Range<usize>,
    pub value: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Value {
    Computed { line: usize },
    Dict(Vec<(Self, Self)>),
    Ident(String),
    Int(i32),
    List(Vec<Self>),
    Str(Str),
}

impl Value {
    #[must_use]
    #[inline]
    pub fn as_dict(&self) -> Option<&[(Self, Self)]> {
        match *self {
            Self::Dict(ref entries) => Some(entries),
            _ => None,
        }
    }

    #[must_use]
    #[inline]
    pub fn as_ident(&self) -> Option<&str> {
        match *self {
            Self::Ident(ref word) => Some(word),
            _ => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn as_int(&self) -> Option<i32> {
        match *self {
            Self::Int(number) => Some(number),
            _ => None,
        }
    }

    #[must_use]
    #[inline]
    pub fn as_list(&self) -> Option<&[Self]> {
        match *self {
            Self::List(ref items) => Some(items),
            _ => None,
        }
    }

    #[must_use]
    #[inline]
    pub const fn as_str_literal(&self) -> Option<&Str> {
        match *self {
            Self::Str(ref literal) => Some(literal),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Call {
    pub binding: Option<String>,
    pub kwargs: Vec<(String, Value)>,
    pub line: usize,
    pub name: String,
    pub named: Vec<(String, Value)>,
    pub named_spans: Vec<Range<usize>>,
    pub positional: Vec<Value>,
    pub span: Range<usize>,
    pub unpacked: bool,
}

impl Call {
    #[must_use]
    #[inline]
    pub fn arg(&self, key: &str) -> Option<&Value> {
        self.named
            .iter()
            .find(|entry| entry.0 == key)
            .map(|entry| &entry.1)
    }

    #[must_use]
    #[inline]
    pub fn str(&self, key: &str) -> Option<&str> {
        self.arg(key)
            .and_then(Value::as_str_literal)
            .map(|literal| literal.value.as_str())
    }

    #[must_use]
    #[inline]
    pub fn str_list(&self, key: &str) -> Vec<&str> {
        self.arg(key)
            .and_then(Value::as_list)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str_literal)
                    .map(|literal| literal.value.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ModuleError {
    #[error("{name:?} is already declared in MODULE.bazel")]
    AlreadyDeclared { name: String },
    #[error("{count} bazel_dep calls declare {name:?} in MODULE.bazel")]
    Ambiguous { count: usize, name: String },
    #[error("crate.from_cargo at line {line} needs literal name, cargo_lock and cargo_toml")]
    ComputedCargoHub { line: usize },
    #[error("{tag} at line {line} needs literal arguments")]
    ComputedHub { line: usize, tag: &'static str },
    #[error(
        "ignore_directories at line {line} is not the only call with one list of string literals; Gazelle reads nothing else"
    )]
    ComputedIgnore { line: usize },
    #[error("maven.install at line {line} needs a literal name and lock_file")]
    ComputedMavenHub { line: usize },
    #[error("maven.install at line {line} needs a literal list of repositories")]
    ComputedMavenRepositories { line: usize },
    #[error("bazel_dep at line {line} has no literal name")]
    ComputedName { line: usize },
    #[error("the repo_name of {name:?} at line {line} is computed; write it as a string")]
    ComputedRepoName { line: usize, name: String },
    #[error("bazel_dep {name:?} at line {line} has a computed version")]
    ComputedVersion { line: usize, name: String },
    #[error("bazel_dep {name:?} at line {line} has repo_name = None, so no label can name it")]
    HiddenRepo { line: usize, name: String },
    #[error(
        "ignore_directories at line {line} lists {pattern:?}, which Bazel and Gazelle do not match alike; write a path from the root with *, ? and **"
    )]
    IgnorePattern { line: usize, pattern: String },
    #[error("the repo_name {repo:?} of {name:?} at line {line} is not a repository name")]
    InvalidRepoName {
        line: usize,
        name: String,
        repo: String,
    },
    #[error("{call} does not list {item:?}")]
    ItemNotListed { call: String, item: String },
    #[error("bazel_dep {name:?} at line {line} has no version")]
    MissingVersion { line: usize, name: String },
    #[error("cannot insert into MODULE.bazel: {reason}")]
    NoInsertPoint { reason: String },
    #[error("no bazel_dep {name:?} in MODULE.bazel")]
    NotFound { name: String },
    #[error("{count} single_version_override calls name {name:?} in MODULE.bazel")]
    OverrideAmbiguous { count: usize, name: String },
    #[error("single_version_override at line {line} has no literal module_name")]
    OverrideComputedName { line: usize },
    #[error("single_version_override {name:?} at line {line} has a computed version")]
    OverrideComputedVersion { line: usize, name: String },
    #[error("single_version_override {name:?} at line {line} has no version")]
    OverrideMissingVersion { line: usize, name: String },
    #[error("no single_version_override for {name:?} in MODULE.bazel")]
    OverrideNotFound { name: String },
    #[error("Starlark file does not parse{}: {message}", at_line(*line))]
    StarlarkSyntax {
        line: Option<usize>,
        message: String,
    },
    #[error("MODULE.bazel does not parse{}: {message}", at_line(*line))]
    Syntax {
        line: Option<usize>,
        message: String,
    },
    #[error("{value:?} cannot be written into a Starlark string literal")]
    UnsafeString { value: String },
}

fn at_line(line: Option<usize>) -> String {
    line.map(|line| format!(" at line {line}"))
        .unwrap_or_default()
}

impl ModuleError {
    #[inline]
    #[must_use]
    pub const fn line(&self) -> Option<usize> {
        match *self {
            Self::ComputedCargoHub { line }
            | Self::ComputedHub { line, .. }
            | Self::ComputedIgnore { line }
            | Self::ComputedMavenHub { line }
            | Self::ComputedMavenRepositories { line }
            | Self::ComputedName { line }
            | Self::ComputedRepoName { line, .. }
            | Self::ComputedVersion { line, .. }
            | Self::HiddenRepo { line, .. }
            | Self::IgnorePattern { line, .. }
            | Self::InvalidRepoName { line, .. }
            | Self::MissingVersion { line, .. }
            | Self::OverrideComputedName { line }
            | Self::OverrideComputedVersion { line, .. }
            | Self::OverrideMissingVersion { line, .. } => Some(line),
            Self::StarlarkSyntax { line, .. } | Self::Syntax { line, .. } => line,
            Self::AlreadyDeclared { .. }
            | Self::Ambiguous { .. }
            | Self::ItemNotListed { .. }
            | Self::NoInsertPoint { .. }
            | Self::NotFound { .. }
            | Self::OverrideAmbiguous { .. }
            | Self::OverrideNotFound { .. }
            | Self::UnsafeString { .. } => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Arg {
    Bool(bool),
    Dict(Vec<(String, String)>),
    List(Vec<String>),
    Str(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExtensionUse<'use_a> {
    pub binding: &'use_a str,
    pub bzl: &'use_a str,
    pub isolate: bool,
    pub name: &'use_a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NewTag {
    pub args: Vec<(String, Arg)>,
    pub name: String,
}

impl NewTag {
    pub(crate) fn check(&self) -> Result<(), ModuleError> {
        check_safe(&self.name)?;
        for pair in &self.args {
            let (key, arg) = (&pair.0, &pair.1);
            check_safe(key)?;
            match *arg {
                Arg::Bool(_) => {}
                Arg::Str(ref value) => check_safe(value)?,
                Arg::List(ref values) => values
                    .iter()
                    .try_for_each(|value_value| check_safe(value_value))?,
                Arg::Dict(ref entries) => entries.iter().try_for_each(|entry| {
                    check_safe(&entry.0)?;
                    check_safe(&entry.1)
                })?,
            }
        }
        Ok(())
    }

    pub(crate) fn render(&self, binding: &str) -> String {
        let mut out = format!("{binding}.{}(\n", self.name);
        for pair in &self.args {
            let (key, arg) = (&pair.0, &pair.1);
            match *arg {
                Arg::Bool(value) => {
                    let value = if value { "True" } else { "False" };
                    out.push_str(&["    ", key.as_str(), " = ", value, ",\n"].concat());
                }
                Arg::Str(ref value) => {
                    out.push_str(
                        &["    ", key.as_str(), " = \"", value.as_str(), "\",\n"].concat(),
                    );
                }
                Arg::List(ref values) => {
                    if let [ref only] = *values.as_slice() {
                        out.push_str(
                            &["    ", key.as_str(), " = [\"", only.as_str(), "\"],\n"].concat(),
                        );
                        continue;
                    }
                    out.push_str(&["    ", key.as_str(), " = [\n"].concat());
                    for value in values {
                        out.push_str(&["        \"", value.as_str(), "\",\n"].concat());
                    }
                    out.push_str("    ],\n");
                }
                Arg::Dict(ref entries) => {
                    out.push_str(&["    ", key.as_str(), " = {\n"].concat());
                    for entry in entries {
                        out.push_str(
                            &[
                                "        \"",
                                entry.0.as_str(),
                                "\": \"",
                                entry.1.as_str(),
                                "\",\n",
                            ]
                            .concat(),
                        );
                    }
                    out.push_str("    },\n");
                }
            }
        }
        out.push(')');
        out
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CargoHub<'life_a> {
    pub cargo_lock: Option<&'life_a str>,
    pub cargo_toml: Option<&'life_a str>,
    pub line: usize,
    pub name: &'life_a str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RepinPolicy {
    Computed,
    False,
    True,
    Unset,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MavenInstall<'life_a> {
    pub fail_if_repin_required: RepinPolicy,
    pub line: usize,
    pub lock_file: Option<&'life_a str>,
    pub name: &'life_a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NpmLock<'life_a> {
    pub line: usize,
    pub name: &'life_a str,
    pub pnpm_lock: Option<&'life_a str>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UvProject<'life_a> {
    pub hub_name: &'life_a str,
    pub line: usize,
    pub lock: &'life_a str,
    pub pyproject: &'life_a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GoModFile<'life_a> {
    pub go_mod: &'life_a str,
    pub isolated: Option<&'life_a str>,
    pub line: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GoWorkFile<'life_a> {
    pub go_work: &'life_a str,
    pub isolated: Option<&'life_a str>,
    pub line: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GoRepoName<'life_a> {
    pub isolated: Option<&'life_a str>,
    pub name: &'life_a str,
    pub path: &'life_a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RubyLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CpanInstall<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JuliaManifest<'life_a> {
    pub line: usize,
    pub lockfile: &'life_a str,
    pub name: &'life_a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComposerLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LuaRocksLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PowerShellLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FpmLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ZigLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DubLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NugetLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnsibleCollections<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BicepLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AptLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DenoLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TerraformLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpamPackages<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwiftPmLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HaskellPackages<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PubLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MixLock<'life_a> {
    pub line: usize,
    pub lock: &'life_a str,
    pub name: &'life_a str,
}
