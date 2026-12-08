//! The crate.
#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "the Starlark syntax tree has dozens of variants and each match names the few it reads"
)]

/// The `build_edit` module.
pub mod build_edit;
/// The `flow` module.
pub mod flow;
/// The `identity` module.
pub mod identity;

extern crate alloc;

#[cfg(test)]
mod tests;
use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Ordering;
use core::error;
use core::fmt::Debug;
use core::fmt::Display;
use core::fmt::Formatter;
use core::ops::Range;
use core::slice;
use core::slice::SliceIndex;
use std::collections::HashMap;
use std::fs;

use starlark_syntax::codemap::Span;
use starlark_syntax::syntax::ast::{
    ArgumentP, AssignTargetP, AstAssignTarget, AstExpr, AstLiteral, AstStmt, ExprP, StmtP,
};
use starlark_syntax::syntax::uniplate::Visit;
use std::path::Path;

use starlark_syntax::syntax::{AstModule, Dialect};

/// The `FLOOR_MARKER` constant.
pub const FLOOR_MARKER: &str = "# floor: ";

const MAVEN_MODULE: &str = "rules_jvm_external";

const RUST_MODULE: &str = "rules_rust";

const JS_MODULE: &str = "aspect_rules_js";

const PY_MODULE: &str = "rules_py";

const DX_UV_EXTENSIONS: [&str; 3] = ["uv", "quality_uv", "grpc_uv"];

const GAZELLE_MODULE: &str = "gazelle";

const RUBY_MODULE: &str = "rules_dx";

const DART_MODULE: &str = "rules_dart";

const FLUTTER_MODULE: &str = "rules_flutter";

const JULIA_MODULE: &str = "rules_julia";

const PURE_BUILTINS: &[&str] = &[
    "Label",
    "aspect",
    "depset",
    "module_extension",
    "provider",
    "repository_rule",
    "rule",
    "select",
    "struct",
    "tag_class",
];

const PURE_MODULES: &[&str] = &["attr"];

const RULES_DX: &str = "rules_dx";

type Dicts = HashMap<String, Vec<(String, String)>>;

/// The `Str` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Str {
    /// The `span` field.
    pub span: Range<usize>,
    /// The `value` field.
    pub value: String,
}

/// The `Value` enum.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Value {
    /// The `Computed` variant.
    Computed {
        /// One-based line number in the file.
        line: usize,
    },
    /// The `Dict` variant.
    Dict(Vec<(Self, Self)>),
    /// The `Ident` variant.
    Ident(String),
    /// The `List` variant.
    List(Vec<Self>),
    /// The `Str` variant.
    Str(Str),
}

impl Value {
    /// The entries, when the value is a dict.
    #[must_use]
    #[inline]
    pub fn as_dict(&self) -> Option<&[(Self, Self)]> {
        match *self {
            Self::Dict(ref entries) => Some(entries),
            _ => None,
        }
    }

    /// The word, when the value is an identifier.
    #[must_use]
    #[inline]
    pub fn as_ident(&self) -> Option<&str> {
        match *self {
            Self::Ident(ref word) => Some(word),
            _ => None,
        }
    }

    /// The items, when the value is a list.
    #[must_use]
    #[inline]
    pub fn as_list(&self) -> Option<&[Self]> {
        match *self {
            Self::List(ref items) => Some(items),
            _ => None,
        }
    }

    /// The literal, when the value is a string.
    #[must_use]
    #[inline]
    pub const fn as_str_literal(&self) -> Option<&Str> {
        match *self {
            Self::Str(ref literal) => Some(literal),
            _ => None,
        }
    }
}

/// The `Call` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Call {
    /// The `binding` field.
    pub binding: Option<String>,
    /// The `line` field.
    pub line: usize,
    /// The `name` field.
    pub name: String,
    /// The `named` field.
    pub named: Vec<(String, Value)>,
    /// The `named_spans` field.
    pub named_spans: Vec<Range<usize>>,
    /// The `positional` field.
    pub positional: Vec<Value>,
    /// The `span` field.
    pub span: Range<usize>,
    /// The `unpacked` field.
    pub unpacked: bool,
}

impl Call {
    /// The `arg` function.
    #[must_use]
    #[inline]
    pub fn arg(&self, key: &str) -> Option<&Value> {
        self.named
            .iter()
            .find(|entry| entry.0 == key)
            .map(|entry| &entry.1)
    }

    /// The repo a `bazel_dep` call binds: its `name` when `repo_name` is
    /// absent, the `repo_name` literal when it is a string, and `None` when
    /// `repo_name` is `None` or not a literal.
    #[must_use]
    #[inline]
    pub fn dep_repo_name(&self) -> Option<&str> {
        self.arg("repo_name").map_or_else(
            || self.str("name"),
            |value| value.as_str_literal().map(|literal| literal.value.as_str()),
        )
    }

    /// The `str` function.
    #[must_use]
    #[inline]
    pub fn str(&self, key: &str) -> Option<&str> {
        self.arg(key)
            .and_then(Value::as_str_literal)
            .map(|literal| literal.value.as_str())
    }

    /// The `str_list` function.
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

/// The `ModuleError` enum.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ModuleError {
    /// The `AlreadyDeclared` variant.
    #[error("{name:?} is already declared in MODULE.bazel")]
    AlreadyDeclared {
        /// Name of the module or repo.
        name: String,
    },
    /// The `Ambiguous` variant.
    #[error("{count} bazel_dep calls declare {name:?} in MODULE.bazel")]
    Ambiguous {
        /// Number of matching entries.
        count: usize,
        /// Name of the module or repo.
        name: String,
    },
    /// The `ComputedArtifacts` variant.
    #[error("maven artifacts at line {line} are not a list of string literals")]
    ComputedArtifacts {
        /// One-based line number in the file.
        line: usize,
    },
    /// The `ComputedCargoHub` variant.
    #[error("crate.from_cargo at line {line} needs literal name, cargo_lockfile and manifests")]
    ComputedCargoHub {
        /// One-based line number in the file.
        line: usize,
    },
    /// The `ComputedHub` variant.
    #[error("{tag} at line {line} needs literal arguments")]
    ComputedHub {
        /// One-based line number in the file.
        line: usize,
        /// Name of the hub tag.
        tag: &'static str,
    },
    /// The `ComputedMavenHub` variant.
    #[error("maven.install at line {line} needs a literal name and lock_file")]
    ComputedMavenHub {
        /// One-based line number in the file.
        line: usize,
    },
    /// The `ComputedName` variant.
    #[error("bazel_dep at line {line} has no literal name")]
    ComputedName {
        /// One-based line number in the file.
        line: usize,
    },
    /// The `ComputedVersion` variant.
    #[error("bazel_dep {name:?} at line {line} has a computed version")]
    ComputedVersion {
        /// One-based line number in the file.
        line: usize,
        /// Name of the module or repo.
        name: String,
    },
    /// The `ItemNotListed` variant.
    #[error("{call} does not list {item:?}")]
    ItemNotListed {
        /// Name of the call.
        call: String,
        /// Item that was not listed.
        item: String,
    },
    /// The `MissingVersion` variant.
    #[error("bazel_dep {name:?} at line {line} has no version")]
    MissingVersion {
        /// One-based line number in the file.
        line: usize,
        /// Name of the module or repo.
        name: String,
    },
    /// The `NoInsertPoint` variant.
    #[error("cannot insert into MODULE.bazel: {reason}")]
    NoInsertPoint {
        /// Why the edit has no insert point.
        reason: String,
    },
    /// The `NotFound` variant.
    #[error("no bazel_dep {name:?} in MODULE.bazel")]
    NotFound {
        /// Name of the module or repo.
        name: String,
    },
    /// The `OverrideAmbiguous` variant.
    #[error("{count} single_version_override calls name {name:?} in MODULE.bazel")]
    OverrideAmbiguous {
        /// Number of matching entries.
        count: usize,
        /// Name of the module or repo.
        name: String,
    },
    /// The `OverrideComputedName` variant.
    #[error("single_version_override at line {line} has no literal module_name")]
    OverrideComputedName {
        /// One-based line number in the file.
        line: usize,
    },
    /// The `OverrideComputedVersion` variant.
    #[error("single_version_override {name:?} at line {line} has a computed version")]
    OverrideComputedVersion {
        /// One-based line number in the file.
        line: usize,
        /// Name of the module or repo.
        name: String,
    },
    /// The `OverrideMissingVersion` variant.
    #[error("single_version_override {name:?} at line {line} has no version")]
    OverrideMissingVersion {
        /// One-based line number in the file.
        line: usize,
        /// Name of the module or repo.
        name: String,
    },
    /// The `OverrideNotFound` variant.
    #[error("no single_version_override for {name:?} in MODULE.bazel")]
    OverrideNotFound {
        /// Name of the module or repo.
        name: String,
    },
    /// The `StarlarkSyntax` variant.
    #[error("Starlark file does not parse at line {line}: {message}")]
    StarlarkSyntax {
        /// One-based line number in the file.
        line: usize,
        /// Message of the parser.
        message: String,
    },
    /// The `Syntax` variant.
    #[error("MODULE.bazel does not parse at line {line}: {message}")]
    Syntax {
        /// One-based line number in the file.
        line: usize,
        /// Message of the parser.
        message: String,
    },
    /// The `UnsafeString` variant.
    #[error("{value:?} cannot be written into a Starlark string literal")]
    UnsafeString {
        /// Offending value.
        value: String,
    },
}

/// The `Arg` enum.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Arg {
    /// The `Dict` variant.
    Dict(Vec<(String, String)>),
    /// The `List` variant.
    List(Vec<String>),
    /// The `Str` variant.
    Str(String),
}

/// The `NewTag` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NewTag {
    /// The `args` field.
    pub args: Vec<(String, Arg)>,
    /// The `name` field.
    pub name: String,
}

impl NewTag {
    fn check(&self) -> Result<(), ModuleError> {
        check_safe(&self.name)?;
        for pair in &self.args {
            let (key, arg) = (&pair.0, &pair.1);
            check_safe(key)?;
            match *arg {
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

    fn render(&self, binding: &str) -> String {
        let mut out = format!("{binding}.{}(\n", self.name);
        for pair in &self.args {
            let (key, arg) = (&pair.0, &pair.1);
            match *arg {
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

/// The `CargoHub` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CargoHub<'life_a> {
    /// The `cargo_lockfile` field.
    pub cargo_lockfile: Option<&'life_a str>,
    /// The `line` field.
    pub line: usize,
    /// The `lockfile` field.
    pub lockfile: Option<&'life_a str>,
    /// The `manifests` field.
    pub manifests: Vec<&'life_a Str>,
    /// The `name` field.
    pub name: &'life_a str,
}

/// The `RepinPolicy` enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RepinPolicy {
    /// The `Computed` variant.
    Computed,
    /// The `False` variant.
    False,
    /// The `True` variant.
    True,
    /// The `Unset` variant.
    Unset,
}

/// The `MavenInstall` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MavenInstall<'life_a> {
    /// The `fail_if_repin_required` field.
    pub fail_if_repin_required: RepinPolicy,
    /// The `line` field.
    pub line: usize,
    /// The `lock_file` field.
    pub lock_file: Option<&'life_a str>,
    /// The `name` field.
    pub name: &'life_a str,
}

/// The `NpmLock` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NpmLock<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `name` field.
    pub name: &'life_a str,
    /// The `pnpm_lock` field.
    pub pnpm_lock: Option<&'life_a str>,
}

/// The `UvProject` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UvProject<'life_a> {
    /// The `hub_name` field.
    pub hub_name: &'life_a str,
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `pyproject` field.
    pub pyproject: &'life_a str,
}

/// The `GoModFile` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GoModFile<'life_a> {
    /// The `go_mod` field.
    pub go_mod: &'life_a str,
    /// The `line` field.
    pub line: usize,
}

/// The `RubyLock` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RubyLock<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}

/// The `CpanInstall` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CpanInstall<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}

/// The `JuliaManifest` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JuliaManifest<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lockfile` field.
    pub lockfile: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}

/// The `ComposerLock` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComposerLock<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}
/// The `LuaRocksLock` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LuaRocksLock<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}
/// The `FpmLock` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FpmLock<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}
/// The `ZigLock` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ZigLock<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}
/// The `DubLock` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DubLock<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}
/// The `NugetLock` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NugetLock<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}
/// The `AnsibleCollections` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnsibleCollections<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}
/// The `BicepLock` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BicepLock<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}
/// The `OpamPackages` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpamPackages<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}
/// The `SwiftPmLock` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwiftPmLock<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}

/// The `HaskellPackages` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HaskellPackages<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}

/// The `PubLock` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PubLock<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}

/// The `MixLock` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MixLock<'life_a> {
    /// The `line` field.
    pub line: usize,
    /// The `lock` field.
    pub lock: &'life_a str,
    /// The `name` field.
    pub name: &'life_a str,
}

/// The `ModuleFile` struct.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleFile {
    calls: Vec<Call>,
    source: String,
}

impl ModuleFile {
    /// The `ansible_collections` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn ansible_collections(&self) -> Result<Vec<AnsibleCollections<'_>>, ModuleError> {
        const TAG: &str = "ansible.lock";
        let own = self.tags_of("//ansible:extensions.bzl", "ansible", "lock");
        self.tags(
            RUBY_MODULE,
            "ansible:extensions.bzl",
            "ansible",
            "collections",
        )
        .chain(own)
        .map(|call| {
            Ok(AnsibleCollections {
                line: call.line,
                lock: required(call, TAG, "lock")?,
                name: required(call, TAG, "name")?,
            })
        })
        .collect()
    }

    /// The `bazel_dep` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn bazel_dep(&self, name: &str) -> Result<&Call, ModuleError> {
        let mut found = Vec::new();
        for call in self.calls_named("bazel_dep") {
            match call.arg("name").and_then(Value::as_str_literal) {
                Some(literal) => {
                    if literal.value == name {
                        found.push(call);
                    }
                }
                None => return Err(ModuleError::ComputedName { line: call.line }),
            }
        }
        match found.as_slice() {
            &[] => Err(ModuleError::NotFound {
                name: name.to_owned(),
            }),
            &[call] => Ok(call),
            many => Err(ModuleError::Ambiguous {
                count: many.len(),
                name: name.to_owned(),
            }),
        }
    }

    /// The `bazel_dep_version` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn bazel_dep_version(&self, name: &str) -> Result<&Str, ModuleError> {
        let call = self.bazel_dep(name)?;
        match call.arg("version").map(Value::as_str_literal) {
            Some(Some(literal)) => Ok(literal),
            Some(None) => Err(ModuleError::ComputedVersion {
                line: call.line,
                name: name.to_owned(),
            }),
            None if call.unpacked => Err(ModuleError::ComputedVersion {
                line: call.line,
                name: name.to_owned(),
            }),
            None => Err(ModuleError::MissingVersion {
                line: call.line,
                name: name.to_owned(),
            }),
        }
    }

    /// The `bicep_locks` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn bicep_locks(&self) -> Result<Vec<BicepLock<'_>>, ModuleError> {
        const TAG: &str = "bicep.lock";
        let own = self.tags_of("//bicep:extensions.bzl", "bicep", "lock");
        self.tags(RUBY_MODULE, "bicep:extensions.bzl", "bicep", "lock")
            .chain(own)
            .map(|call| {
                Ok(BicepLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    /// The `calls` function.
    #[must_use]
    #[inline]
    pub fn calls(&self) -> &[Call] {
        &self.calls
    }

    /// The `calls_named` function.
    #[inline]
    #[must_use]
    pub fn calls_named<'life_a>(
        &'life_a self,
        name: &'life_a str,
    ) -> impl Iterator<Item = &'life_a Call> + 'life_a {
        self.calls.iter().filter(move |call| call.name == name)
    }

    /// The `cargo_apparent` function.
    #[must_use]
    #[inline]
    pub fn cargo_apparent(&self, hub: &CargoHub<'_>) -> Option<&str> {
        let proxies = self.crate_proxies();
        for call in self.calls_named("use_repo") {
            if !call
                .positional
                .first()
                .and_then(Value::as_ident)
                .is_some_and(|word| proxies.contains(&word))
            {
                continue;
            }
            for value in call.positional.iter().skip(1) {
                if let Some(repo) = value.as_str_literal()
                    && repo.value == hub.name
                {
                    return Some(repo.value.as_str());
                }
            }
            for entry in &call.named {
                let (alias, value) = (&entry.0, &entry.1);
                if value
                    .as_str_literal()
                    .is_some_and(|repo| repo.value == hub.name)
                {
                    return Some(alias.as_str());
                }
            }
        }
        None
    }

    /// The `cargo_hubs` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn cargo_hubs(&self) -> Result<Vec<CargoHub<'_>>, ModuleError> {
        let proxies = self.crate_proxies();
        let mut hubs = Vec::new();
        for call in &self.calls {
            let Some((proxy, "from_cargo")) = call.name.rsplit_once('.') else {
                continue;
            };
            if !proxies.contains(&proxy) {
                continue;
            }
            let computed = ModuleError::ComputedCargoHub { line: call.line };
            if call.unpacked {
                return Err(computed);
            }
            let Some(name) = call.arg("name").and_then(Value::as_str_literal) else {
                return Err(computed);
            };
            let cargo_lockfile = match call.arg("cargo_lockfile").map(Value::as_str_literal) {
                None => None,
                Some(Some(literal)) => Some(literal.value.as_str()),
                Some(None) => return Err(computed),
            };
            let lockfile = match call.arg("lockfile").map(Value::as_str_literal) {
                None => None,
                Some(Some(literal)) => Some(literal.value.as_str()),
                Some(None) => return Err(computed),
            };
            let mut manifests = Vec::new();
            match call.arg("manifests").map(Value::as_list) {
                None => {}
                Some(Some(items)) => {
                    for item in items {
                        match item.as_str_literal() {
                            Some(literal) => manifests.push(literal),
                            None => return Err(computed),
                        }
                    }
                }
                Some(None) => return Err(computed),
            }
            hubs.push(CargoHub {
                cargo_lockfile,
                line: call.line,
                lockfile,
                manifests,
                name: &name.value,
            });
        }
        Ok(hubs)
    }

    /// The `composer_locks` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn composer_locks(&self) -> Result<Vec<ComposerLock<'_>>, ModuleError> {
        const TAG: &str = "php:extensions.bzl composer lock";
        self.tags(RUBY_MODULE, "php:extensions.bzl", "composer", "lock")
            .map(|call| {
                Ok(ComposerLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    /// The `cpan_installs` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn cpan_installs(&self) -> Result<Vec<CpanInstall<'_>>, ModuleError> {
        const TAG: &str = "cpan.lock";
        self.dx_tags("perl", "cpan", "lock")
            .map(|call| {
                Ok(CpanInstall {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    fn crate_proxies(&self) -> Vec<&str> {
        let repo = self.repo_name(RUST_MODULE).unwrap_or(RUST_MODULE);
        let dx = self.repo_name(RUBY_MODULE).unwrap_or(RUBY_MODULE);
        let known = [
            (format!("@{repo}//crate_universe:extensions.bzl"), "crate"),
            (format!("@{dx}//rust:extensions.bzl"), "cargo"),
            ("//rust:extensions.bzl".to_owned(), "cargo"),
            (
                "//third_party/rules_rust/crate_universe:extensions.bzl".to_owned(),
                "crate",
            ),
        ];
        self.calls_named("use_extension")
            .filter(|call| {
                let file = extension_arg(call, 0, "extension_bzl_file");
                let extension = extension_arg(call, 1, "extension_name");
                known
                    .iter()
                    .any(|entry| file == Some(entry.0.as_str()) && extension == Some(entry.1))
            })
            .filter_map(|call| call.binding.as_deref())
            .collect()
    }

    fn cut(&self, spans: &[Range<usize>]) -> Result<String, ModuleError> {
        let mut sorted = spans.to_vec();
        sorted.sort_by_key(|span| span.start);
        let mut runs: Vec<Range<usize>> = Vec::new();
        for span in sorted {
            if let Some(run) = runs.last_mut()
                && matches!(text_at(&self.source, run.end..span.start)?.trim(), "" | ",")
            {
                run.end = run.end.max(span.end);
            } else {
                runs.push(span);
            }
        }
        let ranges = runs
            .iter()
            .map(|span| self.erase(span))
            .collect::<Result<Vec<_>, _>>()?;
        let mut text = String::with_capacity(self.source.len());
        let mut at = 0;
        for range in ranges {
            if range.start > at {
                text.push_str(text_at(&self.source, at..range.start)?);
            }
            at = at.max(range.end);
        }
        text.push_str(text_at(&self.source, at..)?);
        Ok(text)
    }

    /// The `dub_locks` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn dub_locks(&self) -> Result<Vec<DubLock<'_>>, ModuleError> {
        const TAG: &str = "dub.lock";
        let own = self.tags_of("//d:extensions.bzl", "dub", "lock");
        self.tags(RUBY_MODULE, "d:extensions.bzl", "dub", "lock")
            .chain(own)
            .map(|call| {
                Ok(DubLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    fn dx_tags<'life_a>(
        &'life_a self,
        lang: &str,
        name: &str,
        tag: &'life_a str,
    ) -> impl Iterator<Item = &'life_a Call> + 'life_a {
        let repo = self.repo_name(RUBY_MODULE).unwrap_or(RUBY_MODULE);
        self.tags_of(&format!("@{repo}//{lang}:extensions.bzl"), name, tag)
            .chain(self.tags_of(&format!("//{lang}:extensions.bzl"), name, tag))
    }

    fn erase(&self, span: &Range<usize>) -> Result<Range<usize>, ModuleError> {
        let before = text_at(&self.source, ..span.start)?;
        let rest = text_at(&self.source, span.end..)?;
        let line_start = before.rfind('\n').map_or(0, |at| at + 1);
        let line_end = rest.find('\n').map_or(rest.len(), |at| at + 1);
        let lead = text_at(before, line_start..)?;
        let tail = text_at(rest, ..line_end)?;
        if lead.trim().is_empty() && matches!(tail.trim(), "" | ",") {
            return Ok(line_start..span.end + line_end);
        }
        if let Some(after) = rest.trim_start().strip_prefix(',') {
            return Ok(span.start..self.source.len() - after.trim_start_matches(' ').len());
        }
        let start = before
            .trim_end()
            .strip_suffix(',')
            .map_or(span.start, str::len);
        Ok(start..span.end)
    }

    /// The `extension_bindings` function.
    #[must_use]
    #[inline]
    pub fn extension_bindings(&self, bzl: &str, name: &str) -> Vec<(&str, usize)> {
        self.calls_named("use_extension")
            .filter_map(|call| {
                if extension_arg(call, 0, "extension_bzl_file")? != bzl
                    || extension_arg(call, 1, "extension_name")? != name
                {
                    return None;
                }
                Some((call.binding.as_deref()?, call.line))
            })
            .collect()
    }

    /// The `extensions` function.
    #[must_use]
    #[inline]
    pub fn extensions(&self) -> Vec<(&str, &str)> {
        self.calls_named("use_extension")
            .filter_map(|call| {
                Some((
                    extension_arg(call, 0, "extension_bzl_file")?,
                    extension_arg(call, 1, "extension_name")?,
                ))
            })
            .collect()
    }

    /// The `floor_comment` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn floor_comment(&self, name: &str) -> Result<Option<String>, ModuleError> {
        let call = self.bazel_dep(name)?;
        let (_, lines) = self.floor_lines(call)?;
        if lines.is_empty() {
            return Ok(None);
        }
        let reasons: Vec<&str> = lines
            .iter()
            .map(|line| {
                line.trim_start()
                    .strip_prefix(FLOOR_MARKER)
                    .unwrap_or_default()
                    .trim()
            })
            .collect();
        Ok(Some(reasons.join(" ")))
    }

    fn floor_lines(&self, call: &Call) -> Result<(usize, Vec<&str>), ModuleError> {
        let line_start = text_at(&self.source, ..call.span.start)?
            .rfind('\n')
            .map_or(0, |at| at + 1);
        if !text_at(&self.source, line_start..call.span.start)?
            .trim()
            .is_empty()
        {
            return Err(ModuleError::NoInsertPoint {
                reason: format!(
                    "bazel_dep at line {} does not start its own line",
                    call.line
                ),
            });
        }
        let mut start = line_start;
        let mut lines = Vec::new();
        while start > 0 {
            let prev_end = start - 1;
            let prev_start = text_at(&self.source, ..prev_end)?
                .rfind('\n')
                .map_or(0, |at| at + 1);
            let line = text_at(&self.source, prev_start..prev_end)?.trim_end_matches('\r');
            if !line.trim_start().starts_with(FLOOR_MARKER) {
                break;
            }
            lines.push(line);
            start = prev_start;
        }
        lines.reverse();
        Ok((start, lines))
    }

    /// The `fpm_locks` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn fpm_locks(&self) -> Result<Vec<FpmLock<'_>>, ModuleError> {
        const TAG: &str = "fpm.lock";
        let own = self.tags_of("//fortran:extensions.bzl", "fpm", "lock");
        self.tags(RUBY_MODULE, "fortran:extensions.bzl", "fpm", "lock")
            .chain(own)
            .map(|call| {
                Ok(FpmLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    /// The `go_deps_files` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn go_deps_files(&self) -> Result<Vec<GoModFile<'_>>, ModuleError> {
        const TAG: &str = "go_deps.from_file";
        let mut out = Vec::new();
        let calls = self
            .tags(GAZELLE_MODULE, ":extensions.bzl", "go_deps", "from_file")
            .chain(self.dx_tags("go", "go", "from_file"));
        for call in calls {
            if let Some(go_mod) = literal(call, TAG, "go_mod")? {
                out.push(GoModFile {
                    go_mod,
                    line: call.line,
                });
            }
        }
        Ok(out)
    }

    /// The `haskell_packages` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn haskell_packages(&self) -> Result<Vec<HaskellPackages<'_>>, ModuleError> {
        const TAG: &str = "cabal.lock";
        let own = self.tags_of("//haskell:extensions.bzl", "cabal", "lock");
        self.tags(RUBY_MODULE, "haskell:extensions.bzl", "cabal", "lock")
            .chain(own)
            .map(|call| {
                Ok(HaskellPackages {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    /// The `hub_bindings` function.
    #[must_use]
    #[inline]
    pub fn hub_bindings(&self, extension: &str, name: &str) -> Vec<(&str, usize)> {
        let Some(lang) = extension
            .strip_prefix("@rules_dx//")
            .and_then(|rest| rest.split_once(':'))
            .map(|(lang, _)| lang)
        else {
            return self.extension_bindings(extension, name);
        };
        let dx = self.repo_name(RUBY_MODULE).unwrap_or(RUBY_MODULE);
        let mut found = self.extension_bindings(&format!("@{dx}//{lang}:extensions.bzl"), name);
        found.extend(self.extension_bindings(&format!("//{lang}:extensions.bzl"), name));
        let upstream = match (lang, name) {
            ("rust", "cargo") => Some((RUST_MODULE, "crate_universe:extensions.bzl", "crate")),
            ("python", "uv") => Some((PY_MODULE, "uv:extensions.bzl", "uv")),
            ("javascript", "npm" | "pnpm") => Some((JS_MODULE, "npm:extensions.bzl", name)),
            ("typescript", "typescript") => {
                Some(("aspect_rules_ts", "ts:extensions.bzl", "typescript"))
            }
            ("dart", "pub") => Some((DART_MODULE, "dart/pub:extensions.bzl", "pub")),
            _ => None,
        };
        if let Some((module, file, ext)) = upstream {
            let repo = self.repo_name(module).unwrap_or(module);
            found.extend(self.extension_bindings(&format!("@{repo}//{file}"), ext));
        }
        found
    }

    /// The `insert_bazel_dep` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn insert_bazel_dep(&self, name: &str, version: &str) -> Result<String, ModuleError> {
        for value in [name, version] {
            check_safe(value)?;
        }
        match self.bazel_dep(name) {
            Ok(_) | Err(ModuleError::Ambiguous { .. }) => {
                return Err(ModuleError::AlreadyDeclared {
                    name: name.to_owned(),
                });
            }
            Err(ModuleError::NotFound { name: _name }) => {}
            Err(other) => return Err(other),
        }
        let eol = line_ending(&self.source);
        let line = format!("bazel_dep(name = \"{name}\", version = \"{version}\")");
        let anchor = self
            .calls_named("bazel_dep")
            .last()
            .map(|call| (call.span.end, false))
            .or_else(|| {
                self.calls_named("module")
                    .last()
                    .map(|call| (call.span.end, true))
            });
        let out = if let Some((end, after_module)) = anchor {
            let at = line_end(&self.source, end);
            let mut text = String::new();
            if at == self.source.len() && !self.source.ends_with('\n') {
                text.push_str(eol);
            }
            if after_module {
                text.push_str(eol);
            }
            text.push_str(&line);
            text.push_str(eol);
            splice(&self.source, at, &text)?
        } else {
            let mut text = String::new();
            if !self.source.is_empty() && !self.source.ends_with('\n') {
                text.push_str(eol);
            }
            if !self.source.trim().is_empty() {
                text.push_str(eol);
            }
            text.push_str(&line);
            text.push_str(eol);
            splice(&self.source, self.source.len(), &text)?
        };
        let reparsed = Self::parse(&out)?;
        if reparsed
            .bazel_dep_version(name)
            .map(|value_value| value_value.value.as_str())
            != Ok(version)
        {
            return Err(ModuleError::NoInsertPoint {
                reason: "insert did not round-trip".to_owned(),
            });
        }
        Ok(out)
    }

    /// The `insert_extension_block` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn insert_extension_block(
        &self,
        binding: &str,
        bzl: &str,
        ext: &str,
        tags: &[NewTag],
        repos: &[&str],
    ) -> Result<String, ModuleError> {
        for value in [binding, bzl, ext].into_iter().chain(repos.iter().copied()) {
            check_safe(value)?;
        }
        for tag in tags {
            tag.check()?;
        }
        let bound = self
            .extension_bindings(bzl, ext)
            .iter()
            .any(|entry| entry.0 == binding);
        if !bound
            && self
                .calls_named("use_extension")
                .any(|call| call.binding.as_deref() == Some(binding))
        {
            return Err(ModuleError::NoInsertPoint {
                reason: format!("{binding} is already bound to another extension"),
            });
        }
        let imported = self.use_repos(binding);
        let missing: Vec<&str> = repos
            .iter()
            .copied()
            .filter(|repo| !imported.iter().any(|entry| entry.0 == *repo))
            .collect();
        let eol = line_ending(&self.source);
        let mut text = String::new();
        if !self.source.is_empty() && !self.source.ends_with('\n') {
            text.push_str(eol);
        }
        if !self.source.trim().is_empty() {
            text.push_str(eol);
        }
        let mut lines = Vec::new();
        if !bound {
            lines.push(format!("{binding} = use_extension(\"{bzl}\", \"{ext}\")"));
        }
        lines.extend(tags.iter().map(|tag| tag.render(binding)));
        if !missing.is_empty() {
            let quoted: Vec<String> = missing.iter().map(|repo| format!("\"{repo}\"")).collect();
            lines.push(format!("use_repo({binding}, {})", quoted.join(", ")));
        }
        for line in lines {
            for part in line.split('\n') {
                text.push_str(part);
                text.push_str(eol);
            }
        }
        let out = splice(&self.source, self.source.len(), &text)?;
        let reparsed = Self::parse(&out)?;
        let tag_name = |tag: &NewTag| format!("{binding}.{}", tag.name);
        let count = |file: &Self, name: &str| file.calls_named(name).count();
        let round_trips = tags.iter().all(|tag| {
            let name = tag_name(tag);
            count(&reparsed, &name) > count(self, &name)
        });
        if !round_trips {
            return Err(ModuleError::NoInsertPoint {
                reason: "insert did not round-trip".to_owned(),
            });
        }
        Ok(out)
    }

    /// The `insert_maven_artifact` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn insert_maven_artifact(&self, coordinate: &str) -> Result<String, ModuleError> {
        self.insert_maven_artifact_in("maven", coordinate)
    }

    /// The `insert_maven_artifact_in` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn insert_maven_artifact_in(
        &self,
        repository: &str,
        coordinate: &str,
    ) -> Result<String, ModuleError> {
        check_safe(coordinate)?;
        let call = self.maven_install_for(repository)?;
        let Some(items) = call.arg("artifacts").and_then(Value::as_list) else {
            return Err(ModuleError::ComputedArtifacts { line: call.line });
        };
        let mut last = None;
        for item in items {
            match item.as_str_literal() {
                Some(literal) => last = Some(literal),
                None => return Err(ModuleError::ComputedArtifacts { line: call.line }),
            }
        }
        let Some(last) = last else {
            return Err(ModuleError::NoInsertPoint {
                reason: format!("maven.install artifacts at line {} is empty", call.line),
            });
        };
        let source = &self.source;
        let line_start = text_at(source, ..last.span.start)?
            .rfind('\n')
            .map_or(0, |at| at + 1);
        let before = text_at(source, line_start..last.span.start)?;
        let quote = if text_at(source, last.span.clone())?.starts_with('\'') {
            '\''
        } else {
            '"'
        };
        let literal = format!("{quote}{coordinate}{quote}");
        let out = if before.trim().is_empty() {
            let rest = text_at(source, last.span.end..)?;
            let comma = rest.trim_start_matches([' ', '\t']).starts_with(',');
            let eol = line_ending(source);
            if comma {
                let at = line_end(source, last.span.end);
                let mut text = String::new();
                if at == source.len() {
                    text.push_str(eol);
                }
                text.push_str(before);
                text.push_str(&literal);
                text.push(',');
                text.push_str(eol);
                splice(source, at, &text)?
            } else {
                splice(source, last.span.end, &format!(",{eol}{before}{literal}"))?
            }
        } else {
            splice(source, last.span.end, &format!(", {literal}"))?
        };
        let reparsed = Self::parse(&out)?;
        let mut expected: Vec<String> = self
            .maven_artifacts()?
            .iter()
            .map(|text_value| text_value.value.clone())
            .collect();
        expected.push(coordinate.to_owned());
        let after: Vec<String> = reparsed
            .maven_artifacts()?
            .iter()
            .map(|text_value| text_value.value.clone())
            .collect();
        let mut sorted_expected = expected.clone();
        sorted_expected.sort();
        let mut sorted_after = after;
        sorted_after.sort();
        if sorted_after != sorted_expected {
            return Err(ModuleError::NoInsertPoint {
                reason: "insert did not round-trip".to_owned(),
            });
        }
        Ok(out)
    }

    /// The `julia_manifests` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn julia_manifests(&self) -> Result<Vec<JuliaManifest<'_>>, ModuleError> {
        const TAG: &str = "julia_pkg.from_manifest";
        self.tags(
            JULIA_MODULE,
            "julia/pkg:extensions.bzl",
            "pkg",
            "from_manifest",
        )
        .chain(self.dx_tags("julia", "julia", "from_manifest"))
        .map(|call| {
            Ok(JuliaManifest {
                line: call.line,
                lockfile: required(call, TAG, "lockfile")?,
                name: required(call, TAG, "name")?,
            })
        })
        .collect()
    }

    /// The `luarocks_locks` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn luarocks_locks(&self) -> Result<Vec<LuaRocksLock<'_>>, ModuleError> {
        const TAG: &str = "luarocks.lock";
        self.tags(RUBY_MODULE, "lua:extensions.bzl", "luarocks", "lock")
            .map(|call| {
                Ok(LuaRocksLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    /// The `maven_artifacts` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn maven_artifacts(&self) -> Result<Vec<&Str>, ModuleError> {
        self.maven_artifacts_matching(None)
    }

    fn maven_artifacts_matching(&self, install: Option<&str>) -> Result<Vec<&Str>, ModuleError> {
        let proxies = self.maven_proxies();
        let mut artifacts = Vec::new();
        for call in &self.calls {
            let Some((proxy, "install")) = call.name.rsplit_once('.') else {
                continue;
            };
            if !proxies.contains(&proxy) {
                continue;
            }
            if let Some(wanted) = install {
                let computed = ModuleError::ComputedMavenHub { line: call.line };
                if call.unpacked {
                    return Err(computed);
                }
                let name = match call.arg("name").map(Value::as_str_literal) {
                    None => "maven",
                    Some(Some(literal)) => literal.value.as_str(),
                    Some(None) => return Err(computed),
                };
                if name != wanted {
                    continue;
                }
            }
            match call.arg("artifacts").map(Value::as_list) {
                None if !call.unpacked => {}
                Some(Some(items)) => {
                    for item in items {
                        match item.as_str_literal() {
                            Some(literal) => artifacts.push(literal),
                            None => {
                                return Err(ModuleError::ComputedArtifacts { line: call.line });
                            }
                        }
                    }
                }
                _ => return Err(ModuleError::ComputedArtifacts { line: call.line }),
            }
        }
        Ok(artifacts)
    }

    /// The `maven_artifacts_of` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn maven_artifacts_of(&self, install: &str) -> Result<Vec<&Str>, ModuleError> {
        self.maven_artifacts_matching(Some(install))
    }

    /// The `maven_from_tomls` function.
    #[must_use]
    #[inline]
    pub fn maven_from_tomls(&self) -> Vec<(&str, &str)> {
        let proxies = self.maven_proxies();
        self.calls
            .iter()
            .filter(|call| {
                call.name
                    .rsplit_once('.')
                    .is_some_and(|(proxy, tag)| tag == "from_toml" && proxies.contains(&proxy))
            })
            .filter_map(|call| {
                Some((
                    call.str("name").unwrap_or("maven"),
                    call.str("libs_versions_toml")?,
                ))
            })
            .collect()
    }

    fn maven_install_for(&self, repository: &str) -> Result<&Call, ModuleError> {
        let proxies = self.maven_proxies();
        let mut installs: Vec<&Call> = Vec::new();
        for call in &self.calls {
            let is_install = call
                .name
                .rsplit_once('.')
                .is_some_and(|(proxy, tag)| tag == "install" && proxies.contains(&proxy));
            if !is_install {
                continue;
            }
            match call.arg("name").map(Value::as_str_literal) {
                None if call.unpacked => {
                    return Err(ModuleError::NoInsertPoint {
                        reason: format!("maven.install at line {} has a computed name", call.line),
                    });
                }
                None if repository == "maven" => installs.push(call),
                Some(Some(literal)) if literal.value == repository => {
                    installs.push(call);
                }
                None | Some(Some(_)) => {}
                Some(None) => {
                    return Err(ModuleError::NoInsertPoint {
                        reason: format!("maven.install at line {} has a computed name", call.line),
                    });
                }
            }
        }
        match installs.as_slice() {
            &[call] => Ok(call),
            &[] => Err(ModuleError::NoInsertPoint {
                reason: format!("no maven.install tag for the @{repository} repository"),
            }),
            many => Err(ModuleError::NoInsertPoint {
                reason: format!(
                    "{} maven.install tags feed the @{repository} repository",
                    many.len()
                ),
            }),
        }
    }

    /// The `maven_installs` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn maven_installs(&self) -> Result<Vec<MavenInstall<'_>>, ModuleError> {
        let proxies = self.maven_proxies();
        let mut installs = Vec::new();
        for call in &self.calls {
            let Some((proxy, "install")) = call.name.rsplit_once('.') else {
                continue;
            };
            if !proxies.contains(&proxy) {
                continue;
            }
            let computed = ModuleError::ComputedMavenHub { line: call.line };
            if call.unpacked {
                return Err(computed);
            }
            let name = match call.arg("name").map(Value::as_str_literal) {
                None => "maven",
                Some(Some(literal)) => literal.value.as_str(),
                Some(None) => return Err(computed),
            };
            let lock_file = match call.arg("lock_file").map(Value::as_str_literal) {
                None => None,
                Some(Some(literal)) => Some(literal.value.as_str()),
                Some(None) => return Err(computed),
            };
            let fail_if_repin_required =
                match call.arg("fail_if_repin_required").map(Value::as_ident) {
                    None => RepinPolicy::Unset,
                    Some(Some("True")) => RepinPolicy::True,
                    Some(Some("False")) => RepinPolicy::False,
                    Some(_) => RepinPolicy::Computed,
                };
            installs.push(MavenInstall {
                fail_if_repin_required,
                line: call.line,
                lock_file,
                name,
            });
        }
        Ok(installs)
    }

    /// The `maven_proxies` function.
    #[must_use]
    #[inline]
    pub fn maven_proxies(&self) -> Vec<&str> {
        let repo = self.repo_name(MAVEN_MODULE).unwrap_or(MAVEN_MODULE);
        let label = format!("@{repo}//:extensions.bzl");
        self.calls_named("use_extension")
            .filter(|call| {
                let file = extension_arg(call, 0, "extension_bzl_file");
                let extension = extension_arg(call, 1, "extension_name");
                file == Some(label.as_str()) && extension == Some("maven")
            })
            .filter_map(|call| call.binding.as_deref())
            .collect()
    }

    /// The `mix_locks` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn mix_locks(&self) -> Result<Vec<MixLock<'_>>, ModuleError> {
        const TAG: &str = "hex.lock";
        let external = self.tags(RUBY_MODULE, "elixir:extensions.bzl", "hex", "lock");
        let own = self.tags_of("//elixir:extensions.bzl", "hex", "lock");
        external
            .chain(own)
            .map(|call| {
                Ok(MixLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    /// The `npm_translate_locks` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn npm_translate_locks(&self) -> Result<Vec<NpmLock<'_>>, ModuleError> {
        const TAG: &str = "npm.npm_translate_lock";
        self.tags(JS_MODULE, "npm:extensions.bzl", "npm", "npm_translate_lock")
            .chain(self.dx_tags("javascript", "npm", "npm_translate_lock"))
            .map(|call| {
                Ok(NpmLock {
                    line: call.line,
                    name: required(call, TAG, "name")?,
                    pnpm_lock: literal(call, TAG, "pnpm_lock")?,
                })
            })
            .collect()
    }

    /// The `nuget_locks` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn nuget_locks(&self) -> Result<Vec<NugetLock<'_>>, ModuleError> {
        const TAG: &str = "nuget.lock";
        let own = self.tags_of("//csharp:extensions.bzl", "nuget", "lock");
        self.tags(RUBY_MODULE, "csharp:extensions.bzl", "nuget", "lock")
            .chain(own)
            .map(|call| {
                Ok(NugetLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    /// The `opam_packages` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn opam_packages(&self) -> Result<Vec<OpamPackages<'_>>, ModuleError> {
        const TAG: &str = "opam.lock";
        let own = self.tags_of("//ocaml:extensions.bzl", "opam", "lock");
        self.tags(RUBY_MODULE, "ocaml:extensions.bzl", "opam", "lock")
            .chain(own)
            .map(|call| {
                Ok(OpamPackages {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    /// The `override_version` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn override_version(&self, name: &str) -> Result<&Str, ModuleError> {
        let call = self.single_version_override(name)?;
        match call.arg("version").map(Value::as_str_literal) {
            Some(Some(literal)) => Ok(literal),
            Some(None) => Err(ModuleError::OverrideComputedVersion {
                line: call.line,
                name: name.to_owned(),
            }),
            None if call.unpacked => Err(ModuleError::OverrideComputedVersion {
                line: call.line,
                name: name.to_owned(),
            }),
            None => Err(ModuleError::OverrideMissingVersion {
                line: call.line,
                name: name.to_owned(),
            }),
        }
    }

    /// The `parse` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn parse(source: &str) -> Result<Self, ModuleError> {
        Self::parse_with(source, &dialect(), &Dicts::new())
    }

    /// The `parse_build` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn parse_build(source: &str) -> Result<Self, ModuleError> {
        Self::parse_build_resolving(source, &|_| None)
    }

    /// Like `parse_build`, but `NAME["key"]` reads as the string it holds when `NAME` is loaded from a `.bzl` whose top level assigns a dict literal of string keys and values.
    ///
    /// `read_bzl` returns the text of the file a load label names.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn parse_build_resolving(
        source: &str,
        read_bzl: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self, ModuleError> {
        let build = Dialect {
            enable_load: true,
            ..dialect()
        };
        let mut dicts = Dicts::new();
        if let Ok(ast) = AstModule::parse("BUILD.bazel", source.to_owned(), &build) {
            for load in ast.loads() {
                let Some(text) = read_bzl(load.module_id) else {
                    continue;
                };
                for (local, symbol) in load.symbols {
                    if let Some(entries) = string_dict(&text, symbol) {
                        let _prior: Option<Vec<(String, String)>> =
                            dicts.insert(local.to_owned(), entries);
                    }
                }
            }
        }
        Self::parse_with(source, &build, &dicts)
    }

    fn parse_with(source: &str, dialect: &Dialect, dicts: &Dicts) -> Result<Self, ModuleError> {
        let ast =
            AstModule::parse("MODULE.bazel", source.to_owned(), dialect).map_err(|error| {
                ModuleError::Syntax {
                    line: error
                        .span()
                        .map_or(1, |span| span.resolve_span().begin.line + 1),
                    message: error.without_diagnostic().to_string(),
                }
            })?;
        let mut calls = Vec::new();
        collect_calls(&ast, ast.statement(), dicts, &mut calls);
        Ok(Self {
            calls,
            source: source.to_owned(),
        })
    }

    /// The `pub_locks` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn pub_locks(&self) -> Result<Vec<PubLock<'_>>, ModuleError> {
        let dart = self
            .tags(DART_MODULE, "dart/pub:extensions.bzl", "pub", "from_lock")
            .map(|call| ("pub.from_lock", call));
        let flutter_pub = self
            .tags(
                FLUTTER_MODULE,
                "flutter/pub:extensions.bzl",
                "pub",
                "from_lock",
            )
            .map(|call| ("pub.from_lock", call));
        let own = self
            .dx_tags("dart", "pub", "from_lock")
            .chain(self.dx_tags("flutter", "pub", "from_lock"))
            .map(|call| ("pub.from_lock", call));
        dart.chain(flutter_pub)
            .chain(own)
            .map(|(tag, call)| {
                Ok(PubLock {
                    line: call.line,
                    lock: required(call, tag, "lock")?,
                    name: required(call, tag, "name")?,
                })
            })
            .collect()
    }

    /// The `replace` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn replace(&self, literal: &Str, value: &str) -> Result<String, ModuleError> {
        if literal.value == value {
            return Ok(self.source.clone());
        }
        if value
            .chars()
            .any(|ch| ch == '"' || ch == '\'' || ch == '\\' || ch.is_control())
        {
            return Err(ModuleError::UnsafeString {
                value: value.to_owned(),
            });
        }
        let token = text_at(&self.source, literal.span.clone())?;
        let open = token.find(['"', '\'']).unwrap_or(0);
        let (prefix, body) = token.split_at_checked(open).unwrap_or(("", token));
        let quote = ["\"\"\"", "'''", "\"", "'"]
            .into_iter()
            .find(|quote| body.starts_with(quote))
            .unwrap_or_default();
        let mut out = String::with_capacity(self.source.len() + value.len());
        out.push_str(text_at(&self.source, ..literal.span.start)?);
        out.push_str(prefix);
        out.push_str(quote);
        out.push_str(value);
        out.push_str(quote);
        out.push_str(text_at(&self.source, literal.span.end..)?);
        Ok(out)
    }

    /// The `repo_name` function.
    #[must_use]
    #[inline]
    pub fn repo_name(&self, name: &str) -> Option<&str> {
        self.calls_named("bazel_dep")
            .find(|call| call.str("name") == Some(name))
            .and_then(|call| call.str("repo_name").or_else(|| call.str("name")))
    }

    /// The `ruby_locks` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn ruby_locks(&self) -> Result<Vec<RubyLock<'_>>, ModuleError> {
        const TAG: &str = "ruby.lock";
        self.tags(RUBY_MODULE, "ruby:extensions.bzl", "ruby", "lock")
            .map(|call| {
                Ok(RubyLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    /// The `set_bazel_dep_version` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn set_bazel_dep_version(&self, name: &str, version: &str) -> Result<String, ModuleError> {
        let literal = self.bazel_dep_version(name)?;
        self.replace(literal, version)
    }

    /// The `set_override_version` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn set_override_version(&self, name: &str, version: &str) -> Result<String, ModuleError> {
        let literal = self.override_version(name)?;
        self.replace(literal, version)
    }

    /// The `single_version_override` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn single_version_override(&self, name: &str) -> Result<&Call, ModuleError> {
        let mut found = Vec::new();
        for call in self.calls_named("single_version_override") {
            match call.arg("module_name").and_then(Value::as_str_literal) {
                Some(literal) => {
                    if literal.value == name {
                        found.push(call);
                    }
                }
                None => return Err(ModuleError::OverrideComputedName { line: call.line }),
            }
        }
        match found.as_slice() {
            &[] => Err(ModuleError::OverrideNotFound {
                name: name.to_owned(),
            }),
            &[call] => Ok(call),
            many => Err(ModuleError::OverrideAmbiguous {
                count: many.len(),
                name: name.to_owned(),
            }),
        }
    }

    /// The `source` function.
    #[must_use]
    #[inline]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The `swiftpm_locks` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn swiftpm_locks(&self) -> Result<Vec<SwiftPmLock<'_>>, ModuleError> {
        const TAG: &str = "swiftpm.lock";
        self.dx_tags("swift", "swiftpm", "lock")
            .map(|call| {
                Ok(SwiftPmLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }

    fn tags<'life_a>(
        &'life_a self,
        module: &str,
        file: &str,
        name: &str,
        tag: &'life_a str,
    ) -> impl Iterator<Item = &'life_a Call> + 'life_a {
        let repo = self.repo_name(module).unwrap_or(module);
        self.tags_of(&format!("@{repo}//{file}"), name, tag)
    }

    fn tags_of<'life_a>(
        &'life_a self,
        label: &str,
        name: &str,
        tag: &'life_a str,
    ) -> impl Iterator<Item = &'life_a Call> + use<'life_a> {
        let proxies: Vec<&str> = self
            .calls_named("use_extension")
            .filter(|call| {
                extension_arg(call, 0, "extension_bzl_file") == Some(label)
                    && extension_arg(call, 1, "extension_name") == Some(name)
            })
            .filter_map(|call| call.binding.as_deref())
            .collect();
        self.calls.iter().filter(move |call| {
            matches!(call.name.rsplit_once('.'), Some((proxy, item_value)) if item_value == tag && proxies.contains(&proxy))
        })
    }

    /// The `use_repos` function.
    #[must_use]
    #[inline]
    pub fn use_repos(&self, binding: &str) -> Vec<(&str, usize)> {
        let mut out = Vec::new();
        for call in self.calls_named("use_repo") {
            if call.positional.first().and_then(Value::as_ident) != Some(binding) {
                continue;
            }
            for value in call.positional.iter().skip(1) {
                if let Some(repo) = value.as_str_literal() {
                    out.push((repo.value.as_str(), call.line));
                }
            }
        }
        out
    }

    /// The `uv_projects` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn uv_projects(&self) -> Result<Vec<UvProject<'_>>, ModuleError> {
        const TAG: &str = "uv.project";
        self.tags(PY_MODULE, "uv:extensions.bzl", "uv", "project")
            .chain(
                DX_UV_EXTENSIONS
                    .into_iter()
                    .flat_map(|name| self.dx_tags("python", name, "project")),
            )
            .map(|call| {
                Ok(UvProject {
                    hub_name: required(call, TAG, "hub_name")?,
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    pyproject: required(call, TAG, "pyproject")?,
                })
            })
            .collect()
    }

    /// The `without_exported_file` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn without_exported_file(&self, file: &str) -> Result<String, ModuleError> {
        let found = self.calls_named("exports_files").find_map(|call| {
            let items = call.positional.first().and_then(Value::as_list)?;
            listed(items, file).map(|item| (call, items.len(), item))
        });
        match found {
            Some((_, count, item)) if count > 1 => self.cut(slice::from_ref(&item.span)),
            Some((call, _, _)) => self.cut(slice::from_ref(&call.span)),
            None => Err(ModuleError::ItemNotListed {
                call: "exports_files".to_owned(),
                item: file.to_owned(),
            }),
        }
    }

    /// The `without_override_patch` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn without_override_patch(&self, name: &str, label: &str) -> Result<String, ModuleError> {
        let call = self.single_version_override(name)?;
        let items = call
            .arg("patches")
            .and_then(Value::as_list)
            .unwrap_or_default();
        let item = listed(items, label).ok_or_else(|| ModuleError::ItemNotListed {
            call: format!("single_version_override {name:?} patches"),
            item: label.to_owned(),
        })?;
        if items.len() > 1 {
            return self.cut(slice::from_ref(&item.span));
        }
        let spans: Vec<Range<usize>> = call
            .named
            .iter()
            .zip(&call.named_spans)
            .filter(|&(entry, _)| entry.0 == "patches" || entry.0 == "patch_strip")
            .map(|(_, span)| span.clone())
            .collect();
        self.cut(&spans)
    }

    /// The `zig_locks` function.
    ///
    /// # Errors
    /// Returns an error when the operation fails.
    #[inline]
    pub fn zig_locks(&self) -> Result<Vec<ZigLock<'_>>, ModuleError> {
        const TAG: &str = "zig.lock";
        let own = self.tags_of("//zig:extensions.bzl", "zig", "lock");
        self.tags(RUBY_MODULE, "zig:extensions.bzl", "zig", "lock")
            .chain(own)
            .map(|call| {
                Ok(ZigLock {
                    line: call.line,
                    lock: required(call, TAG, "lock")?,
                    name: required(call, TAG, "name")?,
                })
            })
            .collect()
    }
}

/// The `Globals` struct.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Globals {
    /// The `loads` field.
    pub loads: BTreeMap<String, (String, String)>,
    /// The `reads` field.
    pub reads: BTreeMap<String, BTreeSet<String>>,
}

impl Globals {
    /// The `needs` function.
    #[inline]
    #[must_use]
    pub fn needs(&self, name: &str) -> BTreeSet<(&str, &str)> {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut pending = vec![name];
        while let Some(current) = pending.pop() {
            if !seen.insert(current) {
                continue;
            }
            if let Some(reads) = self.reads.get(current) {
                pending.extend(reads.iter().map(String::as_str));
            }
        }
        seen.into_iter()
            .filter_map(|entry| self.loads.get(entry))
            .map(|pair| (pair.0.as_str(), pair.1.as_str()))
            .collect()
    }

    fn reached(&self, names: &BTreeSet<String>) -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut pending: Vec<&String> = names.iter().collect();
        while let Some(name) = pending.pop() {
            let Some(reads) = self.reads.get(name) else {
                continue;
            };
            if seen.insert(name.clone()) {
                pending.extend(reads);
            }
        }
        seen
    }
}

#[derive(Default)]
struct Calls {
    builtins: BTreeSet<String>,
    other: bool,
}

/// The `LoadError` enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError<E> {
    /// The `Parse` variant.
    Parse(String),
    /// The `Read` variant.
    Read(E),
}

impl<E> LoadError<E> {
    /// The `into_error` function.
    #[inline]
    #[must_use]
    pub fn into_error<F: FnOnce(String) -> E>(self, parse: F) -> E {
        match self {
            Self::Read(error) => error,
            Self::Parse(message) => parse(message),
        }
    }
}

impl<E: Display> Display for LoadError<E> {
    #[inline]
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match *self {
            Self::Read(ref error) => error.fmt(f),
            Self::Parse(ref message) => f.write_str(message),
        }
    }
}

impl<E: Debug + Display> error::Error for LoadError<E> {
    #[inline]
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        None
    }
}

const fn dialect() -> Dialect {
    Dialect {
        enable_def: false,
        enable_lambda: false,
        enable_load: false,
        ..Dialect::Standard
    }
}

/// The `compare_module_versions` function.
#[must_use]
#[inline]
pub fn compare_module_versions(left_value: &str, second: &str) -> Ordering {
    use core::cmp::Ordering;
    fn split(version: &str) -> (Vec<&str>, Option<Vec<&str>>) {
        let core = version.split_once('+').map_or(version, |(head, _)| head);
        let (release, pre) = match core.split_once('-') {
            Some((release, pre)) => (release, Some(pre.split('.').collect())),
            None => (core, None),
        };
        (release.split('.').collect(), pre)
    }
    fn identifier(left_value: &str, second: &str) -> Ordering {
        let digits = |text_value: &str| {
            !text_value.is_empty() && text_value.bytes().all(|ch| ch.is_ascii_digit())
        };
        match (digits(left_value), digits(second)) {
            (true, true) => {
                let (left_digits, right_digits) = (
                    left_value.trim_start_matches('0'),
                    second.trim_start_matches('0'),
                );
                left_digits
                    .len()
                    .cmp(&right_digits.len())
                    .then_with(|| left_digits.cmp(right_digits))
            }
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (false, false) => left_value.cmp(second),
        }
    }
    fn identifiers(left_value: &[&str], second: &[&str]) -> Ordering {
        for (x, y) in left_value.iter().zip(second) {
            let order = identifier(x, y);
            if order != Ordering::Equal {
                return order;
            }
        }
        left_value.len().cmp(&second.len())
    }
    match (left_value.is_empty(), second.is_empty()) {
        (true, true) => return Ordering::Equal,
        (true, false) => return Ordering::Greater,
        (false, true) => return Ordering::Less,
        (false, false) => {}
    }
    let (release_a, pre_a) = split(left_value);
    let (release_b, pre_b) = split(second);
    identifiers(&release_a, &release_b).then_with(|| match (pre_a, pre_b) {
        (None, None) => Ordering::Equal,
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(x), Some(y)) => identifiers(&x, &y),
    })
}

fn check_safe(value: &str) -> Result<(), ModuleError> {
    if value
        .chars()
        .any(|ch| ch == '"' || ch == '\'' || ch == '\\' || ch.is_control())
    {
        return Err(ModuleError::UnsafeString {
            value: value.to_owned(),
        });
    }
    Ok(())
}

fn line_ending(source: &str) -> &'static str {
    if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn line_end(source: &str, at: usize) -> usize {
    source
        .get(at..)
        .and_then(|rest| rest.find('\n'))
        .map_or(source.len(), |off| at + off + 1)
}

fn splice(source: &str, at: usize, text: &str) -> Result<String, ModuleError> {
    let (head, tail) = source
        .split_at_checked(at)
        .ok_or_else(|| ModuleError::NoInsertPoint {
            reason: format!("byte {at} is not a character boundary of the source"),
        })?;
    let mut out = String::with_capacity(source.len() + text.len());
    out.push_str(head);
    out.push_str(text);
    out.push_str(tail);
    Ok(out)
}

fn listed<'life_a>(items: &'life_a [Value], value: &str) -> Option<&'life_a Str> {
    items
        .iter()
        .filter_map(Value::as_str_literal)
        .find(|literal| literal.value == value)
}

fn text_at<R>(source: &str, range: R) -> Result<&str, ModuleError>
where
    R: SliceIndex<str, Output = str> + Debug + Clone,
{
    source
        .get(range.clone())
        .ok_or_else(move || ModuleError::NoInsertPoint {
            reason: format!("byte range {range:?} is not inside the source"),
        })
}

fn parse_starlark(source: &str) -> Result<AstModule, ModuleError> {
    AstModule::parse("file.bzl", source.to_owned(), &Dialect::Extended).map_err(|error| {
        ModuleError::StarlarkSyntax {
            line: error
                .span()
                .map_or(1, |span| span.resolve_span().begin.line + 1),
            message: error.without_diagnostic().to_string(),
        }
    })
}

/// The `loaded_calls` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn loaded_calls(source: &str) -> Result<Vec<(String, String)>, ModuleError> {
    fn walk(expr: &AstExpr, bound: &HashMap<&str, (&str, &str)>, out: &mut Vec<(String, String)>) {
        if let ExprP::Call(ref callee, _) = expr.node
            && let ExprP::Identifier(ref ident) = callee.node
            && let Some(&(module, their)) = bound.get(ident.node.ident.as_str())
        {
            out.push((module.to_owned(), their.to_owned()));
        }
        expr.visit_expr(|child| walk(child, bound, out));
    }
    let ast = parse_starlark(source)?;
    let loads = ast.loads();
    let bound = loads
        .iter()
        .flat_map(|load| {
            load.symbols
                .iter()
                .map(|(&local, &their)| (local, (load.module_id, their)))
        })
        .collect();
    let mut out = Vec::new();
    ast.statement()
        .visit_expr(|expr| walk(expr, &bound, &mut out));
    Ok(out)
}

/// The `globals` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn globals(source: &str) -> Result<Globals, ModuleError> {
    let ast = parse_starlark(source)?;
    let mut globals = Globals::default();
    for load in ast.loads() {
        for (local, symbol) in load.symbols {
            let _unused1 = globals.loads.insert(
                local.to_owned(),
                (load.module_id.to_owned(), symbol.to_owned()),
            );
        }
    }
    let statements = match ast.statement().node {
        StmtP::Statements(ref statements) => statements.iter().collect(),
        _ => vec![ast.statement()],
    };
    let mut calling = Vec::new();
    for statement in statements {
        let mut reads = BTreeSet::new();
        let mut calls = Calls::default();
        let defines = match statement.node {
            StmtP::Load(_) => continue,
            StmtP::Def(ref def) => {
                statement_names(statement, &mut reads, &mut Calls::default());
                for param in &def.params {
                    param.visit_expr(|expr| expr_names(expr, &mut reads, &mut calls));
                }
                BTreeSet::from([def.name.node.ident.clone()])
            }
            StmtP::Assign(ref assign) if plain_target(&assign.lhs) => {
                let mut defines = BTreeSet::new();
                target_names(&assign.lhs, &mut defines, &mut calls);
                statement.visit_expr(|expr| expr_names(expr, &mut reads, &mut calls));
                defines
            }
            _ => {
                statement_names(statement, &mut reads, &mut calls);
                reads.clone()
            }
        };
        for name in &defines {
            globals
                .reads
                .entry(name.clone())
                .or_default()
                .extend(reads.iter().cloned());
        }
        if calls.other || !calls.builtins.is_empty() {
            reads.extend(defines);
            calling.push((reads, calls));
        }
    }
    let mutations: Vec<BTreeSet<String>> = calling
        .into_iter()
        .filter(|entry| {
            let calls = &entry.1;
            calls.other
                || calls.builtins.iter().any(|name| {
                    globals.loads.contains_key(name) || globals.reads.contains_key(name)
                })
        })
        .map(|(reads, _)| reads)
        .collect();
    loop {
        let mut grew = false;
        for names in &mutations {
            for global in globals.reached(names) {
                let reads = globals.reads.entry(global).or_default();
                let before = reads.len();
                reads.extend(names.iter().cloned());
                grew |= reads.len() > before;
            }
        }
        if !grew {
            return Ok(globals);
        }
    }
}

fn plain_target(target: &AstAssignTarget) -> bool {
    match target.node {
        AssignTargetP::Identifier(_) => true,
        AssignTargetP::Tuple(ref targets) => targets.iter().all(plain_target),
        AssignTargetP::Index(_) | AssignTargetP::Dot(..) => false,
    }
}

fn target_names(target: &AstAssignTarget, names: &mut BTreeSet<String>, calls: &mut Calls) {
    match target.node {
        AssignTargetP::Identifier(ref ident) => {
            let _unused2 = names.insert(ident.node.ident.clone());
        }
        AssignTargetP::Tuple(ref targets) => {
            for child in targets {
                target_names(child, names, calls);
            }
        }
        AssignTargetP::Index(_) | AssignTargetP::Dot(..) => {
            target.visit_expr(|expr| expr_names(expr, names, calls));
        }
    }
}

fn statement_names(statement: &AstStmt, names: &mut BTreeSet<String>, calls: &mut Calls) {
    match statement.node {
        StmtP::Assign(ref assign) => target_names(&assign.lhs, names, calls),
        StmtP::AssignModify(ref target, _, _) => target_names(target, names, calls),
        StmtP::For(ref each) => target_names(&each.var, names, calls),
        StmtP::Def(ref def) => {
            let _unused3 = names.insert(def.name.node.ident.clone());
        }
        StmtP::Statements(_)
        | StmtP::Expression(_)
        | StmtP::If(..)
        | StmtP::IfElse(..)
        | StmtP::Return(_)
        | StmtP::Break
        | StmtP::Continue
        | StmtP::Pass
        | StmtP::Load(_) => {}
    }
    statement.visit_children(|child| match child {
        Visit::Stmt(nested) => statement_names(nested, names, calls),
        Visit::Expr(expr) => expr_names(expr, names, calls),
    });
}

fn pure_builtin(callee: &AstExpr) -> Option<&str> {
    let (name, known) = match callee.node {
        ExprP::Identifier(ref ident) => (ident.node.ident.as_str(), PURE_BUILTINS),
        ExprP::Dot(ref base, _) => match base.node {
            ExprP::Identifier(ref ident) => (ident.node.ident.as_str(), PURE_MODULES),
            _ => return None,
        },
        _ => return None,
    };
    known.contains(&name).then_some(name)
}

fn string_method(callee: &AstExpr) -> bool {
    matches!(&callee.node, ExprP::Dot(base, _) if matches!(base.node, ExprP::Literal(AstLiteral::String(_))))
}

fn expr_names(expr: &AstExpr, names: &mut BTreeSet<String>, calls: &mut Calls) {
    match expr.node {
        ExprP::Identifier(ref ident) => {
            let _unused4 = names.insert(ident.node.ident.clone());
        }
        ExprP::Call(ref callee, _) if string_method(callee) => {}
        ExprP::Call(ref callee, _) => match pure_builtin(callee) {
            Some(name) => {
                let _unused5 = calls.builtins.insert(name.to_owned());
            }
            None => calls.other = true,
        },
        _ => {}
    }
    expr.visit_expr(|child| expr_names(child, names, calls));
}

/// The `string_literals` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn string_literals(source: &str) -> Result<Vec<String>, ModuleError> {
    fn walk(expr: &AstExpr, out: &mut Vec<String>) {
        if let &ExprP::Literal(AstLiteral::String(ref literal)) = &expr.node {
            out.push(literal.node.clone());
        }
        expr.visit_expr(|child| walk(child, out));
    }
    let ast = parse_starlark(source)?;
    let mut out = Vec::new();
    ast.statement().visit_expr(|expr| walk(expr, &mut out));
    Ok(out)
}

/// The `load_labels` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn load_labels(source: &str) -> Result<Vec<String>, ModuleError> {
    let ast = parse_starlark(source)?;
    Ok(ast
        .loads()
        .into_iter()
        .map(|load| load.module_id.to_owned())
        .collect())
}

fn literal<'life_a>(
    call: &'life_a Call,
    tag: &'static str,
    key: &str,
) -> Result<Option<&'life_a str>, ModuleError> {
    match call.arg(key).map(Value::as_str_literal) {
        None if !call.unpacked => Ok(None),
        Some(Some(literal)) => Ok(Some(literal.value.as_str())),
        _ => Err(ModuleError::ComputedHub {
            line: call.line,
            tag,
        }),
    }
}

fn required<'life_a>(
    call: &'life_a Call,
    tag: &'static str,
    key: &str,
) -> Result<&'life_a str, ModuleError> {
    literal(call, tag, key)?.ok_or(ModuleError::ComputedHub {
        line: call.line,
        tag,
    })
}

fn extension_arg<'life_a>(call: &'life_a Call, index: usize, key: &str) -> Option<&'life_a str> {
    call.positional
        .get(index)
        .or_else(|| call.arg(key))
        .and_then(Value::as_str_literal)
        .map(|literal| literal.value.as_str())
}

fn string_dict(source: &str, name: &str) -> Option<Vec<(String, String)>> {
    let ast = parse_starlark(source).ok()?;
    let statements = match ast.statement().node {
        StmtP::Statements(ref statements) => statements.iter().collect(),
        _ => vec![ast.statement()],
    };
    let mut found = None;
    for statement in statements {
        let StmtP::Assign(ref assign) = statement.node else {
            continue;
        };
        let AssignTargetP::Identifier(ref ident) = assign.lhs.node else {
            continue;
        };
        if ident.node.ident != name {
            continue;
        }
        if found.is_some() {
            return None;
        }
        let ExprP::Dict(ref entries) = assign.rhs.node else {
            return None;
        };
        found = Some(
            entries
                .iter()
                .map(|entry| Some((string_of(&entry.0)?, string_of(&entry.1)?)))
                .collect::<Option<Vec<_>>>()?,
        );
    }
    found
}

fn string_of(expr: &AstExpr) -> Option<String> {
    match expr.node {
        ExprP::Literal(AstLiteral::String(ref literal)) => Some(literal.node.clone()),
        _ => None,
    }
}

fn collect_calls(ast: &AstModule, stmt: &AstStmt, dicts: &Dicts, calls: &mut Vec<Call>) {
    match stmt.node {
        StmtP::Statements(ref stmts) => {
            for child in stmts {
                collect_calls(ast, child, dicts, calls);
            }
        }
        StmtP::Expression(ref expr) => {
            if let Some(call) = read_call(ast, expr, dicts, None) {
                calls.push(call);
            }
        }
        StmtP::Assign(ref assign) => {
            let binding = match assign.lhs.node {
                AssignTargetP::Identifier(ref ident) => Some(ident.node.ident.clone()),
                AssignTargetP::Tuple(_) | AssignTargetP::Index(_) | AssignTargetP::Dot(..) => None,
            };
            if let Some(call) = read_call(ast, &assign.rhs, dicts, binding) {
                calls.push(call);
            }
        }
        StmtP::Break
        | StmtP::Continue
        | StmtP::Pass
        | StmtP::Return(_)
        | StmtP::AssignModify(..)
        | StmtP::If(..)
        | StmtP::IfElse(..)
        | StmtP::For(_)
        | StmtP::Def(_)
        | StmtP::Load(_) => {}
    }
}

fn read_call(
    ast: &AstModule,
    expr: &AstExpr,
    dicts: &Dicts,
    binding: Option<String>,
) -> Option<Call> {
    let ExprP::Call(ref callee, ref args) = expr.node else {
        return None;
    };
    let name = callee_name(callee)?;
    let mut call = Call {
        binding,
        line: line_of(ast, expr.span),
        name,
        named: Vec::new(),
        named_spans: Vec::new(),
        positional: Vec::new(),
        span: offset(expr.span.begin().get())..offset(expr.span.end().get()),
        unpacked: false,
    };
    for arg in &args.args {
        match arg.node {
            ArgumentP::Positional(ref value) => call.positional.push(read_value(ast, dicts, value)),
            ArgumentP::Named(ref key, ref value) => {
                call.named
                    .push((key.node.clone(), read_value(ast, dicts, value)));
                call.named_spans
                    .push(offset(arg.span.begin().get())..offset(arg.span.end().get()));
            }
            ArgumentP::Args(_) | ArgumentP::KwArgs(_) => call.unpacked = true,
        }
    }
    Some(call)
}

fn offset<T: TryInto<usize>>(value: T) -> usize {
    value.try_into().unwrap_or(usize::MAX)
}

fn callee_name(expr: &AstExpr) -> Option<String> {
    match expr.node {
        ExprP::Identifier(ref ident) => Some(ident.node.ident.clone()),
        ExprP::Dot(ref object, ref attr) => Some(format!("{}.{}", callee_name(object)?, attr.node)),
        ExprP::Tuple(_)
        | ExprP::Call(..)
        | ExprP::Index(_)
        | ExprP::Index2(_)
        | ExprP::Slice(..)
        | ExprP::Lambda(_)
        | ExprP::Literal(_)
        | ExprP::Not(_)
        | ExprP::Minus(_)
        | ExprP::Plus(_)
        | ExprP::BitNot(_)
        | ExprP::Op(..)
        | ExprP::If(_)
        | ExprP::List(_)
        | ExprP::Dict(_)
        | ExprP::ListComprehension(..)
        | ExprP::DictComprehension(..)
        | ExprP::FString(_) => None,
    }
}

fn read_value(ast: &AstModule, dicts: &Dicts, expr: &AstExpr) -> Value {
    match expr.node {
        ExprP::Literal(AstLiteral::String(ref literal)) => Value::Str(Str {
            span: offset(literal.span.begin().get())..offset(literal.span.end().get()),
            value: literal.node.clone(),
        }),
        ExprP::List(ref items) => Value::List(
            items
                .iter()
                .map(|item| read_value(ast, dicts, item))
                .collect(),
        ),
        ExprP::Dict(ref entries) => Value::Dict(
            entries
                .iter()
                .map(|entry| {
                    let (key, value) = (&entry.0, &entry.1);
                    (read_value(ast, dicts, key), read_value(ast, dicts, value))
                })
                .collect(),
        ),
        ExprP::Identifier(ref ident) => Value::Ident(ident.node.ident.clone()),
        ExprP::Index(ref pair) => resolve_index(dicts, &pair.0, &pair.1).map_or_else(
            || Value::Computed {
                line: line_of(ast, expr.span),
            },
            |value| {
                Value::Str(Str {
                    span: offset(expr.span.begin().get())..offset(expr.span.end().get()),
                    value,
                })
            },
        ),
        ExprP::Tuple(_)
        | ExprP::Dot(..)
        | ExprP::Call(..)
        | ExprP::Index2(_)
        | ExprP::Slice(..)
        | ExprP::Lambda(_)
        | ExprP::Literal(_)
        | ExprP::Not(_)
        | ExprP::Minus(_)
        | ExprP::Plus(_)
        | ExprP::BitNot(_)
        | ExprP::Op(..)
        | ExprP::If(_)
        | ExprP::ListComprehension(..)
        | ExprP::DictComprehension(..)
        | ExprP::FString(_) => Value::Computed {
            line: line_of(ast, expr.span),
        },
    }
}

fn resolve_index(dicts: &Dicts, base: &AstExpr, key: &AstExpr) -> Option<String> {
    let ExprP::Identifier(ref ident) = base.node else {
        return None;
    };
    let wanted = string_of(key)?;
    dicts
        .get(&ident.node.ident)?
        .iter()
        .find_map(|entry| (entry.0 == wanted).then(|| entry.1.clone()))
}

fn line_of(ast: &AstModule, span: Span) -> usize {
    ast.file_span(span).resolve_span().begin.line + 1
}

/// The `load_with_includes` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn load_with_includes<E>(
    root_text: &str,
    read_include: &dyn Fn(&str) -> Result<String, E>,
) -> Result<Vec<ModuleFile>, LoadError<E>> {
    Ok(load_with_includes_labeled(root_text, read_include)?
        .into_iter()
        .map(|(_, file)| file)
        .collect())
}

/// The `load_with_includes_labeled` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn load_with_includes_labeled<E>(
    root_text: &str,
    read_include: &dyn Fn(&str) -> Result<String, E>,
) -> Result<Vec<(Option<String>, ModuleFile)>, LoadError<E>> {
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    collect_module(root_text, None, read_include, &mut seen, &mut files)?;
    Ok(files)
}

fn workspace_label_parts(label: &str) -> Option<Result<(&str, &str), ()>> {
    let (package, file) = label.strip_prefix("//")?.split_once(':')?;
    let bad =
        |part: &str| part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':']);
    let package_bad = !package.is_empty() && package.split('/').any(bad);
    if package_bad || file.split('/').any(bad) {
        return Some(Err(()));
    }
    Some(Ok((package, file)))
}

/// The `label_path` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn label_path(label: &str) -> Result<String, String> {
    if label.starts_with('@') {
        return Err(format!(
            "{label} is not a //package:file label in the main repository"
        ));
    }
    match workspace_label_parts(label) {
        None => Err(format!("{label} is not //package:file")),
        Some(Err(())) => Err(format!("{label} leaves the workspace")),
        Some(Ok(("", file))) => Ok(file.to_owned()),
        Some(Ok((package, file))) => Ok(format!("{package}/{file}")),
    }
}

fn include_parts(label: &str) -> Result<(&str, &str), String> {
    if label.starts_with('@') {
        return Err(format!(
            "include {label} is not a //package:file label; Bazel accepts only // labels in include"
        ));
    }
    let (package, file) = match workspace_label_parts(label) {
        None => return Err(format!("include {label} is not //package:file")),
        Some(Err(())) => return Err(format!("include {label} leaves the workspace")),
        Some(Ok(parts)) => parts,
    };
    let name = file.rsplit('/').next().unwrap_or(file);
    if !name.ends_with(".MODULE.bazel") || name.starts_with('.') {
        return Err(format!("include {label} must name a .MODULE.bazel file"));
    }
    Ok((package, file))
}

/// The `include_rel` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn include_rel(module_dir: &str, label: &str) -> Result<String, String> {
    let (package, file) = include_parts(label)?;
    let mut rel = module_dir.to_owned();
    let parts: [&str; 2] = (package, file).into();
    for part in parts {
        if !part.is_empty() {
            if !rel.is_empty() {
                rel.push('/');
            }
            rel.push_str(part);
        }
    }
    Ok(rel)
}

fn collect_module<E>(
    text: &str,
    label: Option<&str>,
    read_include: &dyn Fn(&str) -> Result<String, E>,
    seen: &mut BTreeSet<String>,
    files: &mut Vec<(Option<String>, ModuleFile)>,
) -> Result<(), LoadError<E>> {
    let module = ModuleFile::parse(text).map_err(|error| {
        LoadError::Parse(match label {
            Some(parent) => format!("{parent}: {error}"),
            None => error.to_string(),
        })
    })?;
    let mut labels = Vec::new();
    for call in module.calls_named("include") {
        match call
            .positional
            .first()
            .or_else(|| call.arg("label"))
            .and_then(Value::as_str_literal)
        {
            Some(include) => {
                let _unused6 = include_parts(&include.value).map_err(|error| {
                    LoadError::Parse(format!("{error} at MODULE.bazel line {}", call.line))
                })?;
                labels.push(include.value.clone());
            }
            None => {
                return Err(LoadError::Parse(format!(
                    "include at MODULE.bazel line {} needs a string literal label",
                    call.line
                )));
            }
        }
    }
    files.push((label.map(str::to_owned), module));
    for include in labels {
        if !seen.insert(include.clone()) {
            return Err(LoadError::Parse(format!(
                "MODULE.bazel includes {include} more than once"
            )));
        }
        let included = read_include(&include).map_err(LoadError::Read)?;
        collect_module(&included, Some(&include), read_include, seen, files)?;
    }
    Ok(())
}

/// The `rules_dx_repo` function.
#[must_use]
#[inline]
pub fn rules_dx_repo(workspace: &Path) -> String {
    let read_include = |label: &str| {
        label_path(label)
            .and_then(|rel| {
                fs::read_to_string(workspace.join(&rel)).map_err(|error| format!("{rel}: {error}"))
            })
            .map_err(|error| format!("workspace input {label}: {error}"))
    };
    fs::read_to_string(workspace.join("MODULE.bazel")).map_or_else(
        |_| RULES_DX.to_owned(),
        |text| rules_dx_repo_with(&text, &read_include),
    )
}

/// The `rules_dx_repo_of` function.
#[must_use]
#[inline]
pub fn rules_dx_repo_of(module_text: &str) -> String {
    rules_dx_repo_with(module_text, &|_| Err("no includes".to_owned()))
}

fn rules_dx_repo_with(
    module_text: &str,
    read_include: &dyn Fn(&str) -> Result<String, String>,
) -> String {
    let repo = match load_with_includes(module_text, read_include) {
        Ok(files) => files.iter().find_map(repo_in_file).map(str::to_owned),
        Err(_) => ModuleFile::parse(module_text)
            .ok()
            .and_then(|file| repo_in_file(&file).map(str::to_owned)),
    };
    match repo {
        Some(repo) if valid_repo_name(&repo) => repo,
        _ => RULES_DX.to_owned(),
    }
}

fn repo_in_file(file: &ModuleFile) -> Option<&str> {
    match file
        .calls_named("module")
        .find(|call| call.str("name") == Some(RULES_DX))
    {
        Some(call) => Some(call.str("repo_name").unwrap_or(RULES_DX)),
        None => file.repo_name(RULES_DX),
    }
}

fn valid_repo_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}
