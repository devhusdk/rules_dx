//! Compile database and clang-tidy context.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;

use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use std::io;
/// Item.
use std::io::Read;
use std::iter;
use std::mem;

pub const COMPILE_MNEMONIC: &str = "CppCompile";

/// File name clang-tidy and clangd read a compilation database from.
pub const DATABASE_FILE: &str = "compile_commands.json";

/// File name of the checked-in clang-tidy policy a consumer bundle carries.
pub const POLICY_FILE: &str = ".clang-tidy";

/// Item.
/// Config file extension a clang-tidy policy must use.
pub const POLICY_EXTENSION: &str = ".clang-tidy";
/// Item.
#[inline]

const MSVC_ARGV_INCLUDE_FLAGS: [&str; 4] = ["/imsvc", "-imsvc", "/winsysroot", "-winsysroot"];
/// Item.

/// Error.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    /// Conflicting identity.
    #[error("compilation_db: configuration '{configuration}' has conflicting compiler identities")]
    ConflictingIdentity { configuration: String },
    /// Conflicting source.
    #[error("compilation_db: source '{input}' has {count} conflicting compile commands")]
    ConflictingSource { count: usize  input: String,},
    /// Empty policy.
    #[error("compilation_db: policy '{path}' is empty")]
    EmptyPolicy { path: String },
    /// Malformed.
    #[error("compilation_db: malformed aquery record: {0}")]
    Malformed(String),
    #[error("compilation_db: identity '{path}' is malformed: {reason}")]
    MalformedIdentity { path: String, reason: String },
    /// Missing msvc context.
    #[error("compilation_db: msvc action for '{target}' has no {missing} to project")]
    MissingMsvcContext { missing: String  target: String,},
    /// Missing source.
    #[error("compilation_db: required source '{input}' has no compile command")]
    MissingSource { input: String },
    /// Missing source flag.
    #[error("compilation_db: compile action for '{target}' has no source flag before '{flag}'")]
    MissingSourceFlag { flag: String  target: String,},
    /// No compile action.
    #[error("compilation_db: no {mnemonic} action for label '{label}'")]
    NoCompileAction { label: String  mnemonic: String,},
    /// Relative execroot.
    #[error("compilation_db: execroot '{path}' must be absolute")]
    RelativeExecroot { path: String },
    /// Response file.
    #[error("compilation_db: response file '{path}' cannot be read: {reason}")]
    ResponseFile { path: String, reason: String },
    /// Response file cycle.
    #[error("compilation_db: response file '{path}' includes itself")]
    ResponseFileCycle { path: String },
    /// Response file encoding.
    #[error("compilation_db: response file '{path}' is not valid UTF-8 or UTF-16LE: {reason}")]
    ResponseFileEncoding { path: String, reason: String },
    #[error("compilation_db: '{target}' is not qualified: {reason}")]
    Unqualified { reason: String  target: String,},
    /// Unreadable policy.
    #[error("compilation_db: policy '{path}' cannot be read: {reason}")]
    UnreadablePolicy { path: String, reason: String },
    /// Unserializable database.
    #[error("compilation_db: database cannot be serialized: {reason}")]
    UnserializableDatabase { reason: String },
    /// Item.
        /// Item.
    #[error(
        "compilation_db: {tool} cannot run '{target}': compiler '{compiler}' has no known driver"
    /// Item.
    )]
    UnsupportedProjection {
        tool: String,
        /// Target.
        target: String,
        compiler: String,
    /// Item.
    },
    /// Unterminated quote.
    #[error("compilation_db: response file '{path}' ends inside a quoted argument")]
    UnterminatedQuote { path: String },
    /// Unwritable output.
    #[error("compilation_db: output directory '{path}' cannot be created: {reason}")]
    UnwritableOutput { path: String, reason: String },
    /// Usage.
    #[error("compilation_db: {0}")]
    Usage(String),
    /// Wrong policy extension.
    #[error("compilation_db: policy '{path}' must end in '{want}'")]
    WrongPolicyExtension { path: String, want: String },
}
/// Item.

/// The action.
#[derive(Debug, Deserialize)]
pub struct Action {
    /// The action key.
    #[serde(rename = "actionKey", default)]
    pub action_key: String,
    /// The arguments.
    #[serde(default)]
    pub arguments: Vec<String>,
    /// The configuration id.
    #[serde(rename = "configurationId", default)]
    pub configuration_id: i64,
    #[serde(default, rename = "environmentVariables")]
    pub environment_variables: Vec<EnvironmentVariable>,
    /// The execution platform.
    #[serde(default, rename = "executionPlatform")]
    pub execution_platform: String,
    /// The input dep set ids.
    #[serde(default, rename = "inputDepSetIds")]
    pub input_dep_set_ids: Vec<i64>,
    /// The mnemonic.
    #[serde(default)]
    pub mnemonic: String,
    /// The output ids.
    #[serde(default, rename = "outputIds")]
    pub output_ids: Vec<i64>,
    /// Param files.
    #[serde(default, rename = "paramFiles")]
    pub param_files: Vec<ParamFile>,
    /// The target id.
    #[serde(rename = "targetId", default)]
    pub target_id: i64,
}
/// Item.

/// The param file.
#[derive(Debug, Deserialize)]
pub struct ParamFile {
    #[serde(default, rename = "execPath")]
    pub exec_path: String,
    /// Arguments.
    #[serde(default)]
    pub arguments: Vec<String>,
/// Item.
}

/// Item.
#[derive(Debug, Deserialize)]
pub struct EnvironmentVariable {
    pub key: String,
    /// Value.
    #[serde(default)]
    pub value: String,
/// Item.
}

/// Item.
#[derive(Debug, Deserialize)]
pub struct Artifact {
    /// The id.
    pub id: i64,
    #[serde(default)]
    pub path: String,
    /// Path fragment id.
    #[serde(rename = "pathFragmentId", default)]
    pub path_fragment_id: i64,
/// Item.
}

/// Item.
#[derive(Debug, Deserialize)]
pub struct PathFragment {
    /// The id.
    pub id: i64,
    #[serde(default)]
    pub label: String,
    /// Parent id.
    #[serde(rename = "parentId", default)]
    pub parent_id: i64,
/// Item.
}

/// Item.
#[derive(Debug, Deserialize)]
pub struct DepSet {
    /// The id.
    pub id: i64,
    #[serde(default, rename = "directArtifactIds")]
    pub direct_artifact_ids: Vec<i64>,
    /// Transitive dep set ids.
    #[serde(default, rename = "transitiveDepSetIds")]
    pub transitive_dep_set_ids: Vec<i64>,
/// Item.
}
/// Item.

#[derive(Debug, Deserialize)]
pub struct Target {
    pub id: i64,
    /// Label.
    pub label: String,
/// Item.
}

/// Item.
#[derive(Debug, Deserialize)]
pub struct Configuration {
    /// Checksum.
    #[serde(default)]
    pub checksum: String,
    /// The id.
    pub id: i64,
    #[serde(default)]
    pub mnemonic: String,
}
/// Item.

/// The aquery graph.
#[derive(Debug, Default, Deserialize)]
pub struct AqueryGraph {
    /// The actions.
    #[serde(default)]
    pub actions: Vec<Action>,
    /// The artifacts.
    #[serde(default)]
    pub artifacts: Vec<Artifact>,
    /// The dep sets.
    #[serde(default, rename = "depSetOfFiles")]
    pub dep_sets: Vec<DepSet>,
    /// The targets.
    #[serde(default)]
    pub targets: Vec<Target>,
    #[serde(default)]
    pub configuration: Vec<Configuration>,
    #[serde(default, rename = "pathFragments")]
    pub path_fragments: Vec<PathFragment>,
/// Item.
}
/// Item.

/// Item.
/// Driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Driver {
    Gnu,
    Msvc,
    /// Unknown.
    #[serde(other)]
    Unknown,
/// Item.
}

/// Item.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CompilerIdentity {
    /// The configuration.
    pub configuration: String,
    /// Item.
    #[serde(default)]
    pub compiler: String,
    /// Item.
    #[serde(default)]
    pub family: String,
    /// The driver.
    pub driver: Driver,
    #[serde(default)]
    pub abi: String,
    /// Target.
    #[serde(default)]
    pub target: String,
/// Item.
}
/// Item.

/// Item.
/// The compile command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileCommand {
    /// The target.
    pub target: String,
    /// The configuration.
    pub configuration: String,
    /// The execution platform.
    pub execution_platform: String,
    /// The action key.
    pub action_key: String,
    /// The source.
    pub source: String,
    pub arguments: Vec<String>,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    /// Identity.
    pub identity: Option<CompilerIdentity>,
/// Item.
}
/// Item.

/// Item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub directory: String,
    pub file: String,
    /// Arguments.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub arguments: Vec<String>,
}

impl AqueryGraph {
    /// Parse.
    #[inline]
    pub fn parse(text: &str) -> Result<Self, Error> {
        serde_json::from_str(text).map_err(|err| Error::Malformed(err.to_string()))
    }

    pub fn retain_owned(&mut self, labels: &[String]) {
        let targets: BTreeMap<i64, &str> = self
            .targets
            .iter()
            .map(|target| (target.id, target.label.as_str()))
            .collect();
        let owned: BTreeSet<i64> = targets
            .iter()
            .filter(|(_, target)| labels.iter().any(|label| owns_label(target, label)))
            .map(|(id, _)| *id)
            .collect();
        /// Item.
        ///
        /// # Errors
        ///
        /// Returns an error when the operation fails.
        #[inline]
        self.actions
            .retain(|a| a.mnemonic != COMPILE_MNEMONIC || owned.contains(&a.target_id));
    }

    pub fn compile_commands(
        &self,
        execroot: &Path,
        identities: &[CompilerIdentity],
    ) -> Result<Vec<CompileCommand>, Error> {
        let fragments: BTreeMap<i64, &PathFragment> = self
            .path_fragments
            .iter()
            .map(|fragment| (fragment.id, fragment))
            .collect();
        let artifact_paths: BTreeMap<i64, String> = self
            .artifacts
            .iter()
            .map(|artifact| {
                let path = if artifact.path.is_empty() {
                    fragment_path(&fragments, artifact.path_fragment_id)
                } else {
                    artifact.path.clone()
                };
                (artifact.id, path)
            })
            .collect();
        let artifacts: BTreeMap<i64, &str> = artifact_paths
            .iter()
            .map(|(id, path)| (*id, path.as_str()))
            .collect();
        let targets: BTreeMap<i64, &str> = self
            .targets
            .iter()
            .map(|target| (target.id, target.label.as_str()))
            .collect();
        let configurations: BTreeMap<i64, String> = self
            .configuration
            .iter()
            .map(|config| {
                (
                    config.id,
                    format!("{} ({})", config.mnemonic, config.checksum),
                )
            })
            .collect();
        let mnemonics: BTreeMap<i64, &str> = self
            .configuration
            .iter()
            .map(|config| (config.id, config.mnemonic.as_str()))
            .collect();
        let dep_sets: BTreeMap<i64, &DepSet> = self
            .dep_sets
            .iter()
            .map(|dep_set| (dep_set.id, dep_set))
            .collect();
        let mut commands = Vec::new();
        for action in self
            .actions
            .iter()
            .filter(|a| a.mnemonic == COMPILE_MNEMONIC)
        {
            let target = targets
                .get(&action.target_id)
                .copied()
                .unwrap_or("")
                .to_owned();
            let identity = mnemonics
                .get(&action.configuration_id)
                .and_then(|mnemonic| {
                    identities
                        .iter()
                        .find(|identity| identity.configuration == *mnemonic)
                });
            let driver = identity.map_or(Driver::Unknown, |identity| identity.driver);
            let arguments = match rsp_quoting(&action.arguments, driver) {
                Some(quoting) => expand_response_files(&action.arguments, execroot, quoting)?,
                None => action.arguments.clone(),
            };
            let arguments = match identity {
                Some(identity) if identity.driver == Driver::Msvc => {
                    msvc_context_arguments(&target, action, identity, arguments)?
                }
                _ => arguments,
            };
            let source = source_argument(&target, &arguments)?.to_owned();
            commands.push(CompileCommand {
                configuration: configurations
                    .get(&action.configuration_id)
                    .cloned()
                    .unwrap_or_default(),
                execution_platform: action.execution_platform.clone(),
                action_key: action.action_key.clone(),
                source,
                arguments,
                inputs: resolve_inputs(action, &dep_sets, &artifacts),
                outputs: sorted_paths(action.output_ids.as_slice(), &artifacts),
                identity: identity.cloned(),
                target,
            });
        }
        Ok(commands)
    /// Item.
    #[inline]
    }
}
/// Item.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quoting {
    Gnu,
    /// Windows.
    #[inline]
    Windows,
}
/// Item.

/// Item.
/// The qualified.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Qualified {
    /// The target.
    pub target: String,
    /// The configuration.
    pub configuration: String,
    pub compiler: String,
    pub driver: String,
    /// Expected.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    pub expected: Vec<String>,
    pub exported: Vec<String>,
}

#[must_use]
pub fn owns_label(action_target: &str, label: &str) -> bool {
    action_target == label || action_target == format!("{label}_upstream")
}

fn source_argument<'a>(target: &str, arguments: &'a [String]) -> Result<&'a str, Error> {
    let missing = |flag: &str| Error::MissingSourceFlag {
        target: target.to_owned(),
        flag: flag.to_owned(),
    };
    for (index, argument) in arguments.iter().enumerate() {
        let flag = argument.as_str();
        if matches!(flag, "-c" | "/c" | "/Tc" | "/Tp") {
            let source = arguments.get(index + 1).ok_or_else(|| missing(flag))?;
            if source.starts_with('-') || source.starts_with('/') || source.starts_with('@') {
                return Err(missing(flag));
            }
            return Ok(source);
        }
        for prefix in ["/Tc", "/Tp"] {
            if let Some(source) = flag.strip_prefix(prefix)
                && !source.is_empty()
            {
                return Ok(source);
            }
        }
    }
    /// Err.
    Err(missing(""))
/// Item.
}

#[must_use]
pub fn rsp_quoting(arguments: &[String], driver: Driver) -> Option<Quoting> {
    for argument in arguments {
        match argument.strip_prefix("--rsp-quoting=") {
            Some("windows") => return Some(Quoting::Windows),
            Some("posix") => return Some(Quoting::Gnu),
            _ => {}
        }
    }
    if arguments.iter().any(|a| a == "--driver-mode=cl") {
        return Some(Quoting::Windows);
    }
    match driver {
        Driver::Gnu => Some(Quoting::Gnu),
        Driver::Msvc => Some(Quoting::Windows),
        /// Driver.
        ///
        /// # Errors
        ///
        /// Returns an error when the operation fails.
        #[inline]
        Driver::Unknown => None,
    }
}

pub fn read_identities(paths: &[PathBuf]) -> Result<Vec<CompilerIdentity>, Error> {
    let mut identities: Vec<CompilerIdentity> = Vec::new();
    for path in paths {
        let malformed = |reason: String| Error::MalformedIdentity {
            path: path.to_string_lossy().into_owned(),
            reason,
        };
        let text = fs::read_to_string(path).map_err(|err| malformed(err.to_string()))?;
        let identity: CompilerIdentity =
            serde_json::from_str(&text).map_err(|err| malformed(err.to_string()))?;
        match identities
            .iter()
            .find(|known| known.configuration == identity.configuration)
        {
            Some(known) if *known != identity => {
                return Err(Error::ConflictingIdentity {
                    configuration: identity.configuration,
                });
            }
            Some(_) => {}
            None => identities.push(identity),
        }
    }
    Ok(identities)
}

#[must_use]
pub fn version_probe(execroot: &Path, output_base: &Path, argv0: &str) -> (PathBuf, Vec<String>) {
    let in_output_base = output_base.join(argv0);
    let path = if argv0.starts_with("external/") && in_output_base.exists() {
        in_output_base
    } else {
        execroot.join(argv0)
    };
    let is_cl = path
        .file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("cl"));
    let args = if is_cl {
        Vec::new()
    } else {
        vec!["--version".to_owned()]
    };
    (path, args)
}

fn msvc_context_arguments(
    target: &str,
    action: &Action,
    identity: &CompilerIdentity,
    arguments: Vec<String>,
) -> Result<Vec<String>, Error> {
    let env = |key: &str| {
        action
            .environment_variables
            .iter()
            .find(|variable| variable.key == key)
            .map_or("", |variable| variable.value.as_str())
    };
    let missing = |what: &str| Error::MissingMsvcContext {
        target: target.to_owned(),
        missing: what.to_owned(),
    };
    let mut flags: Vec<String> = ["INCLUDE", "EXTERNAL_INCLUDE"]
        .iter()
        .flat_map(|key| env(key).split(';'))
        .filter(|dir| !dir.is_empty())
        .map(|dir| format!("/imsvc{}", dir.replace('\\', "/")))
        .collect();
    if flags.is_empty() {
        let in_argv = arguments.iter().any(|argument| {
            MSVC_ARGV_INCLUDE_FLAGS
                .iter()
                .any(|flag| argument.starts_with(flag))
        });
        if in_argv {
            return Ok(arguments);
        }
        return Err(missing("INCLUDE in the action env or /imsvc in argv"));
    }
    flags.push("/X".to_owned());
    let has_target = arguments
        .iter()
        .any(|argument| argument == "-target" || argument.starts_with("--target"));
    if !has_target {
        if identity.target.is_empty() {
            return Err(missing("target in the compiler identity"));
        }
        flags.push(format!("--target={}", identity.target));
    }
    let mut projected = arguments;
    let tail = projected.split_off(1.min(projected.len()));
    projected.extend(flags);
    projected.extend(tail);
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    Ok(projected)
}

/// Fails when clang-tidy would run on an action whose driver Bazel did not identify.
pub fn clang_tidy_projection(commands: &[CompileCommand]) -> Result<(), Error> {
    for command in commands {
        if !matches!(&command.identity, Some(i) if i.driver != Driver::Unknown) {
            return Err(Error::UnsupportedProjection {
                tool: "clang-tidy".to_owned(),
                target: command.target.clone(),
                compiler: command
                    .identity
                    .as_ref()
                    .map(|i| i.compiler.clone())
                    .or_else(|| command.arguments.first().cloned())
                    .unwrap_or_default(),
            });
        }
    }
    /// Ok.
    Ok(())
/// Item.
}

pub fn qualify(
    graph: &AqueryGraph,
    commands: &[CompileCommand],
    execroot: &Path,
) -> Result<Vec<Qualified>, Error> {
    let mut qualified = Vec::new();
    for command in commands {
        let fail = |reason: String| Error::Unqualified {
            target: command.target.clone(),
            reason,
        };
        let action = graph
            .actions
            .iter()
            .find(|action| {
                action.mnemonic == COMPILE_MNEMONIC && action.action_key == command.action_key
            })
            .ok_or_else(|| fail(format!("no action with key '{}'", command.action_key)))?;
        let identity = match &command.identity {
            Some(identity) if identity.driver != Driver::Unknown => identity,
            _ => return Err(fail("no compiler identity with a known driver".to_owned())),
        };
        let mut expected = Vec::new();
        for argument in &action.arguments {
            match argument.strip_prefix('@') {
                Some(path) => {
                    let listed = action
                        .param_files
                        .iter()
                        .find(|file| file.exec_path.replace('\\', "/") == path.replace('\\', "/"));
                    if let Some(file) = listed {
                        expected.extend(file.arguments.iter().cloned())
                    } else {
                        let text = read_response_file(execroot, path)
                            .map_err(|err| fail(format!("param file '{path}': {err}")))?;
                        expected.extend(text.lines().map(unquote_line));
                    }
                }
                None => expected.push(argument.clone()),
            }
        }
        let exported = &command.arguments;
        if exported.first() != expected.first() {
            return Err(fail(format!(
                "argv0 {:?} differs from {:?}",
                exported.first(),
                expected.first()
            )));
        }
        match identity.driver {
            Driver::Msvc => {
                let tail = expected.get(1..).unwrap_or(&[]);
                let middle_len = exported.len().checked_sub(1 + tail.len());
                let middle = middle_len.and_then(|len| exported.get(1..1 + len));
                let ok = match middle {
                    Some(middle) => {
                        exported.ends_with(tail)
                            && middle.iter().all(|flag| {
                                flag.starts_with("/imsvc")
                                    || flag == "/X"
                                    || flag.starts_with("--target=")
                            })
                    }
                    None => false,
                };
                if !ok {
                    return Err(fail(format!(
                        "msvc argv differs from the action beyond the projected prefix: {}",
                        describe_mismatch(exported, &expected)
                    )));
                }
            }
            Driver::Gnu | Driver::Unknown => {
                if *exported != expected {
                    return Err(fail(format!(
                        "argv differs from the action argv: {}",
                        describe_mismatch(exported, &expected)
                    )));
                }
            }
        }
        qualified.push(Qualified {
            target: command.target.clone(),
            configuration: command.configuration.clone(),
            compiler: identity.compiler.clone(),
            driver: format!("{:?}", identity.driver),
            expected,
            exported: exported.clone(),
        });
    }
    Ok(qualified)
}

fn unquote_line(line: &str) -> String {
    let line = line.trim_end_matches('\r');
    let inner = line
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        /// Item.
        ///
        /// # Errors
        ///
        /// Returns an error when the operation fails.
        #[inline]
        .unwrap_or(line);
    inner.replace("\\\"", "\"")
}

pub fn expand_response_files(
    arguments: &[String],
    execroot: &Path,
    quoting: Quoting,
) -> Result<Vec<String>, Error> {
    let mut expanded = Vec::with_capacity(arguments.len());
    let mut chain = Vec::new();
    expand_into(arguments, execroot, quoting, &mut chain, &mut expanded)?;
    Ok(expanded)
}

fn expand_into(
    arguments: &[String],
    execroot: &Path,
    quoting: Quoting,
    chain: &mut Vec<String>,
    expanded: &mut Vec<String>,
) -> Result<(), Error> {
    for argument in arguments {
        let path = match argument.strip_prefix('@') {
            None | Some("") => {
                expanded.push(argument.clone());
                continue;
            }
            Some(path) => path,
        };
        if chain.iter().any(|open| open == path) {
            return Err(Error::ResponseFileCycle {
                path: path.to_owned(),
            });
        }
        let response = read_response_file(execroot, path)?;
        let tokens = tokenize_response(path, &response, quoting)?;
        chain.push(path.to_owned());
        expand_into(&tokens, execroot, quoting, chain, expanded)?;
        chain.pop();
    }
    Ok(())
}

fn read_response_file(execroot: &Path, path: &str) -> Result<String, Error> {
    let full = execroot.join(path);
    let full_text = full.to_string_lossy().into_owned();
    let bytes = fs::read(&full).map_err(|err| Error::ResponseFile {
        path: full_text.clone(),
        reason: err.to_string(),
    })?;
    let encoding = |reason: String| Error::ResponseFileEncoding {
        path: full_text.clone(),
        reason,
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        if rest.len() % 2 != 0 {
            return Err(encoding("odd byte count".to_owned()));
        }
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        return String::from_utf16(&units).map_err(|err| encoding(err.to_string()));
    }
    /// Item.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    String::from_utf8(bytes.to_vec()).map_err(|err| encoding(err.to_string()))
}

pub fn tokenize_response(path: &str, text: &str, quoting: Quoting) -> Result<Vec<String>, Error> {
    match quoting {
        Quoting::Gnu => tokenize_gnu(path, text),
        Quoting::Windows => tokenize_windows(path, text),
    }
}

fn tokenize_gnu(path: &str, text: &str) -> Result<Vec<String>, Error> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in text.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
        } else if ch == '\\' && quote != Some('\'') {
            escaped = true;
            in_token = true;
        } else if let Some(open) = quote {
            if ch == open {
                quote = None;
            } else {
                current.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            in_token = true;
        } else if ch.is_whitespace() {
            if in_token {
                tokens.push(mem::take(&mut current));
                in_token = false;
            }
        } else {
            current.push(ch);
            in_token = true;
        }
    }
    if quote.is_some() || escaped {
        return Err(Error::UnterminatedQuote {
            path: path.to_owned(),
        });
    }
    if in_token {
        tokens.push(current);
    }
    Ok(tokens)
}

fn tokenize_windows(path: &str, text: &str) -> Result<Vec<String>, Error> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quoted = false;
    let mut index = 0;
    while let Some(&ch) = chars.get(index) {
        if ch == '\\' {
            let mut slashes = 0;
            while chars.get(index) == Some(&'\\') {
                slashes += 1;
                index += 1;
            }
            in_token = true;
            if chars.get(index) == Some(&'"') {
                current.extend(iter::repeat_n('\\', slashes / 2));
                if slashes % 2 == 1 {
                    current.push('"');
                    index += 1;
                }
            } else {
                current.extend(iter::repeat_n('\\', slashes));
            }
            continue;
        }
        if ch == '"' {
            in_token = true;
            if quoted && chars.get(index + 1) == Some(&'"') {
                current.push('"');
                index += 1;
            } else {
                quoted = !quoted;
            }
        } else if ch.is_whitespace() && !quoted {
            if in_token {
                tokens.push(mem::take(&mut current));
                in_token = false;
            }
        } else {
            current.push(ch);
            in_token = true;
        }
        index += 1;
    }
    if quoted {
        return Err(Error::UnterminatedQuote {
            path: path.to_owned(),
        });
    }
    if in_token {
        tokens.push(current);
    }
    /// Ok.
    #[inline]
    Ok(tokens)
}

#[must_use]
pub fn fragment_path(fragments: &BTreeMap<i64, &PathFragment>, id: i64) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let mut current = id;
    let mut guard = 0;
    while guard <= fragments.len() {
        let Some(fragment) = fragments.get(&current) else {
            break;
        };
        if !fragment.label.is_empty() {
            parts.push(fragment.label.as_str());
        }
        if fragment.parent_id == 0 {
            break;
        }
        current = fragment.parent_id;
        guard += 1;
    }
    parts.reverse();
    parts.join("/")
}

fn resolve_inputs(
    action: &Action,
    dep_sets: &BTreeMap<i64, &DepSet>,
    artifacts: &BTreeMap<i64, &str>,
) -> Vec<String> {
    let mut seen: BTreeSet<i64> = BTreeSet::new();
    let mut paths: BTreeSet<&str> = BTreeSet::new();
    let mut pending: Vec<i64> = action.input_dep_set_ids.clone();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(dep_set) = dep_sets.get(&id) else {
            continue;
        };
        for artifact_id in &dep_set.direct_artifact_ids {
            if let Some(path) = artifacts.get(artifact_id) {
                paths.insert(path);
            }
        }
        for nested in &dep_set.transitive_dep_set_ids {
            pending.push(*nested);
        }
    }
    paths.into_iter().map(str::to_string).collect()
}

fn sorted_paths(ids: &[i64], artifacts: &BTreeMap<i64, &str>) -> Vec<String> {
    let mut paths: BTreeSet<&str> = BTreeSet::new();
    for id in ids {
        if let Some(path) = artifacts.get(id) {
            paths.insert(path);
        }
    /// Item.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    }
    paths.into_iter().map(str::to_string).collect()
}

pub fn database(
    commands: &[CompileCommand],
    execroot: &Path,
    label: &str,
    required_sources: &[String],
) -> Result<Vec<Entry>, Error> {
    if !execroot.is_absolute() {
        return Err(Error::RelativeExecroot {
            path: execroot.to_string_lossy().into_owned(),
        });
    }
    let owned = commands
        .iter()
        .filter(|command| owns_label(&command.target, label))
        .count();
    if owned == 0 {
        return Err(Error::NoCompileAction {
            mnemonic: COMPILE_MNEMONIC.to_owned(),
            label: label.to_owned(),
        });
    }
    let directory = execroot.to_string_lossy().into_owned();
    let mut by_source: BTreeMap<&str, &CompileCommand> = BTreeMap::new();
    let mut conflicts: BTreeMap<&str, usize> = BTreeMap::new();
    for command in commands {
        let previous = by_source.insert(command.source.as_str(), command);
        if let Some(previous) = previous
            && previous.arguments != command.arguments
        {
            let count = conflicts.entry(command.source.as_str()).or_insert(1);
            *count += 1;
        }
    }
    if let Some((source, count)) = conflicts.iter().next() {
        return Err(Error::ConflictingSource {
            input: (*source).to_owned(),
            count: *count,
        });
    }
    let mut entries: Vec<Entry> = by_source
        .values()
        .map(|command| Entry {
            directory: directory.clone(),
            file: execroot
                .join(&command.source)
                .to_string_lossy()
                .into_owned(),
            arguments: command.arguments.clone(),
        })
        .collect();
    entries.sort_by(|left, right| left.file.cmp(&right.file));
    for source in required_sources {
        if !entries
            .iter()
            .any(|entry| same_source(&entry.file, source, execroot))
        {
            return Err(Error::MissingSource {
                input: source.clone(),
            });
        }
    }
    Ok(entries)
}

fn same_source(file: &str, source: &str, execroot: &Path) -> bool {
    let source_path = Path::new(source);
    if source_path.is_absolute() {
        return file == source;
    }
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    Path::new(file) == execroot.join(source_path)
}

/// Reads and validates a checked-in clang-tidy policy.
pub fn read_policy(path: &Path) -> Result<String, Error> {
    let text = path.to_string_lossy().into_owned();
    if !text.ends_with(POLICY_EXTENSION) {
        return Err(Error::WrongPolicyExtension {
            path: text,
            want: POLICY_EXTENSION.to_owned(),
        });
    }
    let body = fs::read_to_string(path).map_err(|err| Error::UnreadablePolicy {
        path: text.clone(),
        reason: err.to_string(),
    })?;
    if body.trim().is_empty() {
        return Err(Error::EmptyPolicy { path: text });
    /// Item.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    }
    Ok(body)
}

pub fn write_bundle(directory: &Path, entries: &[Entry], policy: &str) -> Result<(), Error> {
    fs::create_dir_all(directory).map_err(|err| Error::UnwritableOutput {
        path: directory.to_string_lossy().into_owned(),
        reason: err.to_string(),
    })?;
    let rendered =
        serde_json::to_string_pretty(entries).map_err(|err| Error::UnserializableDatabase {
            reason: err.to_string(),
        })?;
    let database = directory.join(DATABASE_FILE);
    fs::write(&database, format!("{rendered}\n")).map_err(|err| Error::UnwritableOutput {
        path: database.to_string_lossy().into_owned(),
        reason: err.to_string(),
    })?;
    let policy_path = directory.join(POLICY_FILE);
    fs::write(&policy_path, policy).map_err(|err| Error::UnwritableOutput {
        path: policy_path.to_string_lossy().into_owned(),
        reason: err.to_string(),
    /// Item.
    ///
    /// # Errors
    ///
    /// Returns an error when the operation fails.
    #[inline]
    })?;
    Ok(())
}

pub fn read_input(path: &str) -> Result<String, Error> {
    if path == "-" {
        let mut text = String::new();
        Read::read_to_string(&mut io::stdin(), &mut text).map_err(|err| {
            Error::UnreadablePolicy {
                path: "stdin".to_owned(),
                reason: err.to_string(),
            }
        })?;
        return Ok(text);
    }
    fs::read_to_string(PathBuf::from(path)).map_err(|err| Error::ResponseFile {
        path: path.to_owned(),
        reason: err.to_string(),
    })
}
fn describe_mismatch(exported: &[String], expected: &[String]) -> String {
    let at = exported
        .iter()
        .zip(expected)
        .position(|(left, right)| left != right)
        .unwrap_or(exported.len().min(expected.len()));
    format!(
        "exported has {} arguments, action has {}; first difference at {at}: exported {:?}, action {:?}",
        exported.len(),
        expected.len(),
        exported.get(at),
        expected.get(at)
    )
}
