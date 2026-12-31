extern crate alloc;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const COMPILE_MNEMONIC: &str = "CppCompile";

const HEADER_CHECK_OUTPUT: &str = ".processed";

pub const DATABASE_FILE: &str = "compile_commands.json";

pub const POLICY_FILE: &str = ".clang-tidy";

pub const POLICY_EXTENSION: &str = ".clang-tidy";

const MSVC_ARGV_INCLUDE_FLAGS: [&str; 4] = ["/imsvc", "-imsvc", "/winsysroot", "-winsysroot"];

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("compilation_db: configuration '{configuration}' has conflicting compiler identities")]
    ConflictingIdentity { configuration: String },
    #[error("compilation_db: source '{input}' has {count} conflicting compile commands")]
    ConflictingSource { input: String, count: usize },
    #[error("compilation_db: policy '{path}' is empty")]
    EmptyPolicy { path: String },
    #[error("compilation_db: malformed aquery record: {0}")]
    Malformed(String),
    #[error("compilation_db: identity '{path}' is malformed: {reason}")]
    MalformedIdentity { path: String, reason: String },
    #[error("compilation_db: msvc action for '{target}' has no {missing} to project")]
    MissingMsvcContext { target: String, missing: String },
    #[error("compilation_db: required source '{input}' has no compile command")]
    MissingSource { input: String },
    #[error("compilation_db: compile action for '{target}' has no source flag before '{flag}'")]
    MissingSourceFlag { target: String, flag: String },
    #[error("compilation_db: no {mnemonic} action for label '{label}'")]
    NoCompileAction { mnemonic: String, label: String },
    #[error("compilation_db: execroot '{path}' must be absolute")]
    RelativeExecroot { path: String },
    #[error("compilation_db: response file '{path}' cannot be read: {reason}")]
    ResponseFile { path: String, reason: String },
    #[error("compilation_db: response file '{path}' includes itself")]
    ResponseFileCycle { path: String },
    #[error("compilation_db: response file '{path}' is not valid UTF-8 or UTF-16LE: {reason}")]
    ResponseFileEncoding { path: String, reason: String },
    #[error("compilation_db: '{target}' is not qualified: {reason}")]
    Unqualified { target: String, reason: String },
    #[error("compilation_db: policy '{path}' cannot be read: {reason}")]
    UnreadablePolicy { path: String, reason: String },
    #[error("compilation_db: database cannot be serialized: {reason}")]
    UnserializableDatabase { reason: String },
    #[error("compilation_db: response file '{path}' ends inside a quoted argument")]
    UnterminatedQuote { path: String },
    #[error("compilation_db: output directory '{path}' cannot be created: {reason}")]
    UnwritableOutput { path: String, reason: String },
    #[error("compilation_db: {0}")]
    Usage(String),
    #[error("compilation_db: policy '{path}' must end in '{want}'")]
    WrongPolicyExtension { path: String, want: String },
}

#[derive(Debug, Deserialize)]
pub struct Action {
    #[serde(rename = "actionKey", default)]
    pub action_key: String,
    #[serde(default)]
    pub arguments: Vec<String>,
    #[serde(rename = "configurationId", default)]
    pub configuration_id: i64,
    #[serde(default, rename = "environmentVariables")]
    pub environment_variables: Vec<EnvironmentVariable>,
    #[serde(default, rename = "executionPlatform")]
    pub execution_platform: String,
    #[serde(default, rename = "inputDepSetIds")]
    pub input_dep_set_ids: Vec<i64>,
    #[serde(default)]
    pub mnemonic: String,
    #[serde(default, rename = "outputIds")]
    pub output_ids: Vec<i64>,
    #[serde(default, rename = "paramFiles")]
    pub param_files: Vec<ParamFile>,
    #[serde(rename = "targetId", default)]
    pub target_id: i64,
}

#[derive(Debug, Deserialize)]
pub struct ParamFile {
    #[serde(default)]
    pub arguments: Vec<String>,
    #[serde(default, rename = "execPath")]
    pub exec_path: String,
}

#[derive(Debug, Deserialize)]
pub struct StarlarkCompile {
    pub argv: Vec<String>,
    pub outputs: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct EnvironmentVariable {
    pub key: String,
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Deserialize)]
pub struct Artifact {
    pub id: i64,
    #[serde(default)]
    pub path: String,
    #[serde(rename = "pathFragmentId", default)]
    pub path_fragment_id: i64,
}

#[derive(Debug, Deserialize)]
pub struct PathFragment {
    pub id: i64,
    #[serde(default)]
    pub label: String,
    #[serde(rename = "parentId", default)]
    pub parent_id: i64,
}

#[derive(Debug, Deserialize)]
pub struct DepSet {
    #[serde(default, rename = "directArtifactIds")]
    pub direct_artifact_ids: Vec<i64>,
    pub id: i64,
    #[serde(default, rename = "transitiveDepSetIds")]
    pub transitive_dep_set_ids: Vec<i64>,
}

#[derive(Debug, Deserialize)]
pub struct Target {
    pub id: i64,
    pub label: String,
}

#[derive(Debug, Deserialize)]
pub struct Configuration {
    #[serde(default)]
    pub checksum: String,
    pub id: i64,
    #[serde(default)]
    pub mnemonic: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct AqueryGraph {
    #[serde(default)]
    pub actions: Vec<Action>,
    #[serde(default)]
    pub artifacts: Vec<Artifact>,
    #[serde(default)]
    pub configuration: Vec<Configuration>,
    #[serde(default, rename = "depSetOfFiles")]
    pub dep_sets: Vec<DepSet>,
    #[serde(default, rename = "pathFragments")]
    pub path_fragments: Vec<PathFragment>,
    #[serde(default)]
    pub targets: Vec<Target>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Driver {
    Gnu,
    Msvc,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompilerBanner {
    pub banner: String,
    pub compiler: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CompilerIdentity {
    #[serde(default)]
    pub abi: String,
    #[serde(default)]
    pub compiler: String,
    pub configuration: String,
    pub driver: Driver,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileCommand {
    pub action_key: String,
    pub arguments: Vec<String>,
    pub configuration: String,
    pub execution_platform: String,
    pub identity: Option<CompilerIdentity>,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub source: String,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub arguments: Vec<String>,
    pub directory: String,
    pub file: String,
}

impl AqueryGraph {
    fn artifact_paths(&self) -> BTreeMap<i64, String> {
        let fragments: BTreeMap<i64, &PathFragment> = self
            .path_fragments
            .iter()
            .map(|fragment| (fragment.id, fragment))
            .collect();
        self.artifacts
            .iter()
            .map(|artifact| {
                let path = if artifact.path.is_empty() {
                    fragment_path(&fragments, artifact.path_fragment_id)
                } else {
                    artifact.path.clone()
                };
                (artifact.id, path)
            })
            .collect()
    }

    fn compiles<'a>(
        &'a self,
        paths: &'a BTreeMap<i64, String>,
    ) -> impl Iterator<Item = &'a Action> {
        self.actions.iter().filter(move |action| {
            action.mnemonic == COMPILE_MNEMONIC
                && !action
                    .output_ids
                    .iter()
                    .filter_map(|id| paths.get(id))
                    .any(|path| path.ends_with(HEADER_CHECK_OUTPUT))
        })
    }

    #[inline]
    pub fn compile_commands(
        &self,
        execroot: &Path,
        identities: &[CompilerIdentity],
    ) -> Result<Vec<CompileCommand>, Error> {
        let artifact_paths = self.artifact_paths();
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
        for action in self.compiles(&artifact_paths) {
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
            let expanded = match rsp_quoting(&action.arguments, driver) {
                Some(quoting) => expand_response_files(
                    &action.arguments,
                    &action.param_files,
                    execroot,
                    quoting,
                )?,
                None => action.arguments.clone(),
            };
            let arguments = match identity {
                Some(identity) if identity.driver == Driver::Msvc => {
                    msvc_context_arguments(&target, action, identity, expanded)?
                }
                _ => expanded,
            };
            let source = source_argument(&target, &arguments)?.to_owned();
            commands.push(CompileCommand {
                target,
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
            });
        }
        Ok(commands)
    }

    #[inline]
    pub fn parse(text: &str) -> Result<Self, Error> {
        serde_json::from_str(text).map_err(|err| Error::Malformed(err.to_string()))
    }

    #[inline]
    pub fn add_compiler_param_files(&mut self, compiles: &[StarlarkCompile]) {
        let by_param: BTreeMap<String, &[String]> = compiles
            .iter()
            .flat_map(|compile| {
                let options = compile.argv.get(1..).unwrap_or(&[]);
                compile
                    .outputs
                    .iter()
                    .map(move |output| (format!("{}.params", output.replace('\\', "/")), options))
            })
            .collect();
        for action in self
            .actions
            .iter_mut()
            .filter(|item| item.mnemonic == COMPILE_MNEMONIC)
        {
            let missing: Vec<ParamFile> = action
                .arguments
                .iter()
                .filter_map(|argument| argument.strip_prefix('@'))
                .filter(|path| listed_param_file(&action.param_files, path).is_none())
                .filter_map(|path| {
                    by_param
                        .get(&path.replace('\\', "/"))
                        .map(|options| ParamFile {
                            arguments: options.to_vec(),
                            exec_path: path.to_owned(),
                        })
                })
                .collect();
            action.param_files.extend(missing);
        }
    }

    #[inline]
    #[must_use]
    pub fn without_compile<'a>(&self, labels: &'a [String]) -> Vec<&'a str> {
        let compiled: BTreeSet<i64> = self
            .compiles(&self.artifact_paths())
            .map(|item| item.target_id)
            .collect();
        labels
            .iter()
            .filter(|label| {
                !self
                    .targets
                    .iter()
                    .any(|target| compiled.contains(&target.id) && owns_label(&target.label, label))
            })
            .map(String::as_str)
            .collect()
    }

    #[inline]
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
        self.actions
            .retain(|item| item.mnemonic != COMPILE_MNEMONIC || owned.contains(&item.target_id));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quoting {
    Gnu,
    Windows,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Qualified {
    pub compiler: String,
    pub configuration: String,
    pub driver: String,
    pub expected: Vec<String>,
    pub exported: Vec<String>,
    pub target: String,
}

#[must_use]
#[inline]
pub fn without_layering_check(arguments: Vec<String>) -> Vec<String> {
    let mut kept = Vec::with_capacity(arguments.len());
    let mut arguments = arguments.into_iter().peekable();
    while let Some(argument) = arguments.next() {
        let paired = argument == "-Xclang" && arguments.next_if(|next| layering(next)).is_some();
        if !paired && !layering(&argument) {
            kept.push(argument);
        }
    }
    kept
}

fn layering(argument: &str) -> bool {
    matches!(argument, "-fmodules-strict-decluse" | "-fmodules-decluse")
        || argument.starts_with("-fmodule-map-file=")
        || argument.starts_with("-fmodule-name=")
}

#[must_use]
#[inline]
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
    Err(missing(""))
}

#[must_use]
#[inline]
pub fn rsp_quoting(arguments: &[String], driver: Driver) -> Option<Quoting> {
    for argument in arguments {
        match argument.strip_prefix("--rsp-quoting=") {
            Some("windows") => return Some(Quoting::Windows),
            Some("posix") => return Some(Quoting::Gnu),
            _ => {}
        }
    }
    if arguments.iter().any(|arg| arg == "--driver-mode=cl") {
        return Some(Quoting::Windows);
    }
    match driver {
        Driver::Gnu => Some(Quoting::Gnu),
        Driver::Msvc => Some(Quoting::Windows),
        Driver::Unknown => None,
    }
}

#[inline]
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

#[inline]
pub fn parse_starlark_compiles(text: &str) -> Result<Vec<StarlarkCompile>, Error> {
    let mut compiles = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let mut batch: Vec<StarlarkCompile> =
            serde_json::from_str(line).map_err(|err| Error::Malformed(err.to_string()))?;
        compiles.append(&mut batch);
    }
    Ok(compiles)
}

#[must_use]
#[inline]
pub fn normalize_banner(stdout: &str, stderr: &str) -> String {
    let mut lines = stderr.lines().chain(stdout.lines()).map(str::trim_end);
    let version = lines.by_ref().find(|line| !line.trim().is_empty());
    let mut banner = String::new();
    for line in version
        .into_iter()
        .chain(lines.filter(|line| line.starts_with("Target:")))
    {
        banner.push_str(line);
        banner.push('\n');
    }
    banner
}

#[must_use]
#[inline]
pub fn version_probe(argv0: &str) -> Vec<String> {
    let is_cl = Path::new(&argv0.replace('\\', "/"))
        .file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("cl"));
    if is_cl {
        Vec::new()
    } else {
        vec!["--version".to_owned()]
    }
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
    Ok(projected)
}

#[inline]
pub fn qualify(graph: &AqueryGraph, commands: &[CompileCommand]) -> Result<Vec<Qualified>, Error> {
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
        let identity = match command.identity.as_ref() {
            Some(identity) if identity.driver != Driver::Unknown => identity,
            _ => return Err(fail("no compiler identity with a known driver".to_owned())),
        };
        let mut expected = Vec::new();
        for argument in &action.arguments {
            match argument.strip_prefix('@') {
                Some(path) => {
                    let file = listed_param_file(&action.param_files, path).ok_or_else(|| {
                        fail(format!(
                            "param file '{path}' is not in the aquery paramFiles"
                        ))
                    })?;
                    expected.extend(file.arguments.iter().cloned());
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

fn listed_param_file<'files>(
    param_files: &'files [ParamFile],
    path: &str,
) -> Option<&'files ParamFile> {
    let path = path.replace('\\', "/");
    param_files
        .iter()
        .find(|file| file.exec_path.replace('\\', "/") == path)
}

#[inline]
pub fn expand_response_files(
    arguments: &[String],
    param_files: &[ParamFile],
    execroot: &Path,
    quoting: Quoting,
) -> Result<Vec<String>, Error> {
    let mut expanded = Vec::with_capacity(arguments.len());
    let mut chain = Vec::new();
    let source = ResponseSource {
        param_files,
        execroot,
        quoting,
    };
    expand_into(arguments, &source, &mut chain, &mut expanded)?;
    Ok(expanded)
}

struct ResponseSource<'src> {
    param_files: &'src [ParamFile],
    execroot: &'src Path,
    quoting: Quoting,
}

fn expand_into(
    arguments: &[String],
    source: &ResponseSource<'_>,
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
        let tokens = if let Some(file) = listed_param_file(source.param_files, path) {
            file.arguments.clone()
        } else {
            let response = read_response_file(source.execroot, path)?;
            tokenize_response(path, &response, source.quoting)?
        };
        chain.push(path.to_owned());
        expand_into(&tokens, source, chain, expanded)?;
        let _popped = chain.pop();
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
    let text_bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    String::from_utf8(text_bytes.to_vec()).map_err(|err| encoding(err.to_string()))
}

#[inline]
pub fn tokenize_response(path: &str, text: &str, quoting: Quoting) -> Result<Vec<String>, Error> {
    match quoting {
        Quoting::Gnu => tokenize_gnu(path, text),
        Quoting::Windows => tokenize_windows(path, text),
    }
}

fn tokenize_gnu(path: &str, text: &str) -> Result<Vec<String>, Error> {
    use core::mem;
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
    use core::iter;
    use core::mem;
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
    Ok(tokens)
}

#[must_use]
#[inline]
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
                let _inserted = paths.insert(path);
            }
        }
        for nested in &dep_set.transitive_dep_set_ids {
            pending.push(*nested);
        }
    }
    paths.into_iter().map(str::to_owned).collect()
}

fn sorted_paths(ids: &[i64], artifacts: &BTreeMap<i64, &str>) -> Vec<String> {
    let mut paths: BTreeSet<&str> = BTreeSet::new();
    for id in ids {
        if let Some(path) = artifacts.get(id) {
            let _inserted = paths.insert(path);
        }
    }
    paths.into_iter().map(str::to_owned).collect()
}

#[inline]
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
    Path::new(file) == execroot.join(source_path)
}

#[inline]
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
    }
    Ok(body)
}

#[inline]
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
    })?;
    Ok(())
}
#[inline]
pub fn read_input(path: &str) -> Result<String, Error> {
    use std::io;
    use std::io::Read;
    if path == "-" {
        let mut text = String::new();
        let _read = Read::read_to_string(&mut io::stdin(), &mut text).map_err(|err| {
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
        .unwrap_or_else(|| exported.len().min(expected.len()));
    format!(
        "exported has {} arguments, action has {}; first difference at {at}: exported {:?}, action {:?}",
        exported.len(),
        expected.len(),
        exported.get(at),
        expected.get(at)
    )
}
