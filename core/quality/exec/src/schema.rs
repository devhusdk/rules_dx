//! The plan exec runs and the capture it writes, as canonical JSON.

use alloc::collections::BTreeMap;
use core::fmt;
use serde_json::{Map, Value};

/// The plan and capture schema version.
pub const SCHEMA_VERSION: u64 = 19;
/// Stands for the scratch root in argv, cwd and env templates and in captured output.
pub const SCRATCH: &str = "${scratch}";
/// Stands for the exec root, the directory exec runs in, in argv and env templates and in captured output.
pub const EXECROOT: &str = "${execroot}";
/// Stands for the scratch root inside JSON text, in templates and captured output, where a Windows root has its backslashes doubled.
pub const SCRATCH_JSON: &str = "${scratch_json}";
/// Stands for the directory that holds the scratch root, in templates.
pub const SCRATCH_PARENT: &str = "${scratch_parent}";
/// An argv element that expands to the scratch paths of the files one spawn reads.
pub const FILES: &str = "${files}";
/// Starts a token that expands inside an argv element to the scratch paths of the files one spawn reads, joined by the text up to the closing brace.
pub const FILES_JOINED: &str = "${files_joined:";
/// The `FILES_JOINED` token for files joined by commas.
pub const FILES_COMMA_JOINED: &str = "${files_joined:,}";
/// Expands inside an argv element to the quoted parent directories of the files one spawn reads.
pub const FILE_DIRS: &str = "${file_dirs}";

/// A malformed plan or capture.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Malformed(pub String);

impl fmt::Display for Malformed {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One tool a command finds on `PATH` under `name`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct PathTool {
    /// Arguments placed before the caller's.
    pub args: Vec<String>,
    /// The program, relative to the exec root.
    pub binary: String,
    /// The name the wrapper answers to.
    pub name: String,
    /// The runfiles the wrapper hands the program.
    pub runfiles: Runfiles,
}

/// One spawn template.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Command {
    /// Program and arguments; the program is relative to the exec root.
    pub argv: Vec<String>,
    /// The longest command line the host takes, in UTF-16 units, when it has a limit.
    pub argv_limit: Option<u64>,
    /// Working directory relative to the scratch root.
    pub cwd: String,
    /// Environment, in order.
    pub env: Vec<(String, String)>,
    /// Ambient variables passed through when the env does not set them.
    pub inherit: Vec<String>,
    /// OCI image layout directory and docker archive path templates; the archive is written, with its parents, before every spawn.
    pub make_archives: Vec<(String, String)>,
    /// Source and destination path templates of the files or directory trees copied, with their parents, before every spawn; a source is usually under `${execroot}`.
    pub make_copies: Vec<(String, String)>,
    /// Directory templates created, with their parents, before every spawn.
    pub make_dirs: Vec<String>,
    /// Zip archive and directory path templates; before every spawn the directory is cleared and the archive's `META-INF/semanticdb/` members are extracted into it.
    pub make_extracts: Vec<(String, String)>,
    /// Path and content templates of the files written, with their parent directories, before every spawn.
    pub make_files: Vec<(String, String)>,
    /// Path templates of the files the spawn writes that the parser reads, captured after every spawn when they exist.
    pub outputs: Vec<String>,
    /// Tools put on `PATH` by name as wrapper scripts in the scratch root; empty leaves `PATH` unset.
    pub path_tools: Vec<PathTool>,
    /// Argument templates exec replaces with their canonical path before the spawn, for a launcher the program runs and locates its payload from.
    pub resolve_args: Vec<String>,
    /// Whether exec spawns the program's canonical path, so a launcher symlink that finds its payload from its own location runs the real file.
    pub resolve_program: bool,
    /// Which runfiles the spawn points the program at.
    pub runfiles: Runfiles,
    /// The patterns [`crate::scrubbed`] fixes in the spawn's captured output.
    pub scrub: Vec<String>,
    /// Whether exec points `TMPDIR`, `TEMP` and `TMP` at a fresh short private directory for the spawn, so a socket the tool binds there fits the host's path limit; Windows ignores it.
    pub short_tmp: bool,
}

/// Which runfiles a spawned program reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Runfiles {
    /// The spawn sets no runfiles variable.
    #[default]
    None,
    /// The runfiles beside the program: its tree when it has no manifest, else its manifest, so a manifest-only host works.
    Own,
    /// The manifest beside the program, only when one exists.
    OwnIfPresent,
}

impl Runfiles {
    /// Reads the name the plan and the request use.
    ///
    /// # Errors
    ///
    /// Returns an error for a name that is no runfiles mode.
    #[inline]
    pub fn from_name(name: &str) -> Result<Self, Malformed> {
        [Self::None, Self::Own, Self::OwnIfPresent]
            .into_iter()
            .find(|known| known.name() == name)
            .ok_or_else(|| bad(format!("unknown runfiles mode {name:?}")))
    }

    /// The name the plan and the request use.
    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Own => "own",
            Self::OwnIfPresent => "own_if_present",
        }
    }
}

/// How one stage rewrites files.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Fix {
    /// Exit codes that mean the files were rewritten.
    pub accept: Vec<i32>,
    /// Command-line budget of one fix spawn.
    pub batch_budget: u64,
    /// Whether a rewritten notebook keeps its original JSON and takes only the rewritten cell sources.
    pub cell_sources: bool,
    /// The fix spawn.
    pub command: Command,
    /// Line patterns that mean the fixer crashed, so the stage fails; `*` matches any text and `#` a run of digits, and the first pattern some stderr line matches (ANSI escapes removed, trimmed) names the crash.
    pub crash: Vec<String>,
    /// The fix spawns that each take only some of the files, run in order over a batch instead of `command`; empty when `command` takes the whole batch.
    pub groups: Vec<FixGroup>,
    /// Whether a rewrite of a file without carriage returns has its `\r\n` line ends turned back into `\n`.
    pub match_newlines: bool,
    /// Whether the fixer may only strip notebook outputs and execution counts, so any other rewrite or a rejected exit fails the stage.
    pub outputs_only: bool,
    /// Whether any stderr output makes an accepted exit a refusal that keeps the files.
    pub quiet_stderr: bool,
}

/// A fix spawn that takes only the batch files named here, as when each file needs its own config or dialect.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct FixGroup {
    /// The spawn; `${files}` stands for the batch files this group names.
    pub command: Command,
    /// The stage files this group's spawn takes, by workspace path.
    pub files: Vec<String>,
}

/// One spawn of a stage's check, run once per batch after the steps before it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Step {
    /// The spawn.
    pub command: Command,
    /// Whether the step runs only when the step before it in the batch ran and exited 0.
    pub if_ok: bool,
    /// Whether the parse may find no spawn of this step in the capture, as when the parse skips a spawn whose precondition it sees fail.
    pub optional: bool,
    /// Makes the step run once per batch of the manifest documents in an earlier step's output instead of once, or none when it runs once.
    pub rendered: Option<Rendered>,
    /// Path template the step's standard output is written to when it exits 0, for the steps after it to read.
    pub stdout_to: Option<String>,
}

/// Where a step finds rendered manifests and where it writes their documents, for a step that checks documents only the run itself produces.
///
/// The step reads the file an earlier step wrote with `stdout_to`, splits it at its `# Source:` comments, and spawns its command once for the documents of the files the stage checks and once for each other file's documents, with `${files}` standing for the document files. The step is skipped when the file is missing, when it does not split, or when a batch has no document.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Rendered {
    /// The workspace directory the rendered paths are below, `""` for the root; a rendered file belongs to the stage when this joined with its path is a stage file.
    pub chart_root: String,
    /// Path template of the directory the document files `0.yaml`, `1.yaml`, and so on are written to before each spawn.
    pub docs: String,
    /// Path template of the file that holds the rendered manifests.
    pub from: String,
}

impl Rendered {
    fn from_value(value: &Value) -> Result<Self, Malformed> {
        let doc = object(value, "rendered")?;
        Ok(Self {
            chart_root: text(field(doc, "chart_root")?, "chart_root")?,
            docs: text(field(doc, "docs")?, "docs")?,
            from: text(field(doc, "from")?, "from")?,
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("chart_root", Value::String(self.chart_root.clone())),
            ("docs", Value::String(self.docs.clone())),
            ("from", Value::String(self.from.clone())),
        ])
    }
}

/// One tool stage.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Stage {
    /// Command-line budget of one batch of the first check step, or none when one batch checks every file.
    pub check_budget: Option<u64>,
    /// The check steps in run order, empty when the stage reads only outputs of earlier actions.
    pub checks: Vec<Step>,
    /// Workspace paths the stage checks, in request order.
    pub files: Vec<String>,
    /// The fix, when the stage rewrites files.
    pub fix: Option<Fix>,
    /// Whether a failed check over several files is also run once per file.
    pub per_file_on_failure: bool,
    /// Workspace paths a fix scratch holds as empty files whenever they are not being fixed.
    pub placeholders: Vec<String>,
    /// The tool.
    pub tool: String,
    /// Tool files as scratch path and exec path, staged in order.
    pub tool_files: Vec<(String, String)>,
}

/// What one exec action runs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Plan {
    /// Read-only files staged beside the checked sources, as workspace path to exec path.
    pub context: BTreeMap<String, String>,
    /// Fix rounds before the run stops.
    pub max_rounds: u32,
    /// Checked sources as workspace path to exec path.
    pub sources: BTreeMap<String, String>,
    /// Stages in run order.
    pub stages: Vec<Stage>,
}

/// One captured spawn.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Run {
    /// Arguments after the program, with the scratch root as `${scratch}`.
    pub args: Vec<String>,
    /// Exit code, or none when a signal ended it.
    pub code: Option<i32>,
    /// The files the command's outputs named that the spawn left behind, by tokenized path, with their contents tokenized and scrubbed like the output.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Whether a reader may skip this run.
    pub optional: bool,
    /// Standard error with each root as its [`crate::Root`] token and the command's scrub patterns fixed.
    pub stderr: Vec<u8>,
    /// Standard output with each root as its [`crate::Root`] token and the command's scrub patterns fixed.
    pub stdout: Vec<u8>,
}

/// How the fix rounds ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Convergence {
    /// The round limit was reached.
    IterationLimit,
    /// A round came back to an earlier state.
    Oscillation,
    /// A round changed nothing.
    #[default]
    Stable,
}

/// What one exec action saw.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Capture {
    /// Rewritten files as workspace path to final text.
    pub changed: BTreeMap<String, String>,
    /// How the rounds ended.
    pub convergence: Convergence,
    /// Fix rounds run.
    pub rounds: u32,
    /// Check spawns in run order, one per step that ran in each batch: the initial checks of every stage, then the final ones when a fix changed a file.
    pub runs: Vec<Run>,
}

impl Command {
    fn from_value(value: &Value) -> Result<Self, Malformed> {
        let doc = object(value, "command")?;
        let limit = field(doc, "argv_limit")?;
        Ok(Self {
            argv: texts(field(doc, "argv")?, "argv")?,
            argv_limit: if limit.is_null() {
                None
            } else {
                Some(unsigned(limit, "argv_limit")?)
            },
            cwd: text(field(doc, "cwd")?, "cwd")?,
            env: pairs(field(doc, "env")?, "env")?,
            inherit: texts(field(doc, "inherit")?, "inherit")?,
            make_archives: pairs(field(doc, "make_archives")?, "make_archives")?,
            make_copies: pairs(field(doc, "make_copies")?, "make_copies")?,
            make_dirs: texts(field(doc, "make_dirs")?, "make_dirs")?,
            make_extracts: pairs(field(doc, "make_extracts")?, "make_extracts")?,
            make_files: pairs(field(doc, "make_files")?, "make_files")?,
            outputs: texts(field(doc, "outputs")?, "outputs")?,
            path_tools: field(doc, "path_tools")?
                .as_array()
                .ok_or_else(|| bad("path_tools is not an array"))?
                .iter()
                .map(PathTool::from_value)
                .collect::<Result<_, _>>()?,
            runfiles: Runfiles::from_name(&text(field(doc, "runfiles")?, "runfiles")?)?,
            short_tmp: flag(field(doc, "short_tmp")?, "short_tmp")?,
            scrub: texts(field(doc, "scrub")?, "scrub")?,
            resolve_args: texts(field(doc, "resolve_args")?, "resolve_args")?,
            resolve_program: flag(field(doc, "resolve_program")?, "resolve_program")?,
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("argv", string_array(&self.argv)),
            (
                "argv_limit",
                self.argv_limit.map_or(Value::Null, Value::from),
            ),
            ("cwd", Value::String(self.cwd.clone())),
            ("env", pair_array(&self.env)),
            ("inherit", string_array(&self.inherit)),
            ("make_archives", pair_array(&self.make_archives)),
            ("make_copies", pair_array(&self.make_copies)),
            ("make_dirs", string_array(&self.make_dirs)),
            ("make_extracts", pair_array(&self.make_extracts)),
            ("make_files", pair_array(&self.make_files)),
            ("outputs", string_array(&self.outputs)),
            (
                "path_tools",
                Value::Array(self.path_tools.iter().map(PathTool::to_value).collect()),
            ),
            ("runfiles", Value::String(self.runfiles.name().to_owned())),
            ("scrub", string_array(&self.scrub)),
            ("short_tmp", Value::Bool(self.short_tmp)),
            ("resolve_args", string_array(&self.resolve_args)),
            ("resolve_program", Value::Bool(self.resolve_program)),
        ])
    }
}

impl PathTool {
    fn from_value(value: &Value) -> Result<Self, Malformed> {
        let doc = object(value, "path tool")?;
        Ok(Self {
            args: texts(field(doc, "args")?, "args")?,
            binary: text(field(doc, "binary")?, "binary")?,
            name: text(field(doc, "name")?, "name")?,
            runfiles: Runfiles::from_name(&text(field(doc, "runfiles")?, "runfiles")?)?,
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("args", string_array(&self.args)),
            ("binary", Value::String(self.binary.clone())),
            ("name", Value::String(self.name.clone())),
            ("runfiles", Value::String(self.runfiles.name().to_owned())),
        ])
    }
}

impl Fix {
    fn from_value(value: &Value) -> Result<Self, Malformed> {
        let doc = object(value, "fix")?;
        Ok(Self {
            accept: field(doc, "accept")?
                .as_array()
                .ok_or_else(|| bad("accept is not an array"))?
                .iter()
                .map(|item| code(item, "accept"))
                .collect::<Result<_, _>>()?,
            batch_budget: unsigned(field(doc, "batch_budget")?, "batch_budget")?,
            cell_sources: flag(field(doc, "cell_sources")?, "cell_sources")?,
            command: Command::from_value(field(doc, "command")?)?,
            crash: texts(field(doc, "crash")?, "crash")?,
            match_newlines: flag(field(doc, "match_newlines")?, "match_newlines")?,
            groups: field(doc, "groups")?
                .as_array()
                .ok_or_else(|| bad("groups is not an array"))?
                .iter()
                .map(FixGroup::from_value)
                .collect::<Result<_, _>>()?,
            outputs_only: flag(field(doc, "outputs_only")?, "outputs_only")?,
            quiet_stderr: flag(field(doc, "quiet_stderr")?, "quiet_stderr")?,
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            (
                "accept",
                Value::Array(self.accept.iter().map(|item| Value::from(*item)).collect()),
            ),
            ("batch_budget", Value::from(self.batch_budget)),
            ("cell_sources", Value::Bool(self.cell_sources)),
            ("command", self.command.to_value()),
            ("crash", string_array(&self.crash)),
            (
                "groups",
                Value::Array(self.groups.iter().map(FixGroup::to_value).collect()),
            ),
            ("match_newlines", Value::Bool(self.match_newlines)),
            ("outputs_only", Value::Bool(self.outputs_only)),
            ("quiet_stderr", Value::Bool(self.quiet_stderr)),
        ])
    }
}

impl FixGroup {
    fn from_value(value: &Value) -> Result<Self, Malformed> {
        let doc = object(value, "fix group")?;
        Ok(Self {
            command: Command::from_value(field(doc, "command")?)?,
            files: texts(field(doc, "files")?, "files")?,
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("command", self.command.to_value()),
            ("files", string_array(&self.files)),
        ])
    }
}

impl Step {
    fn from_value(value: &Value) -> Result<Self, Malformed> {
        let doc = object(value, "step")?;
        let stdout_to = field(doc, "stdout_to")?;
        let rendered = field(doc, "rendered")?;
        Ok(Self {
            command: Command::from_value(field(doc, "command")?)?,
            if_ok: flag(field(doc, "if_ok")?, "if_ok")?,
            optional: flag(field(doc, "optional")?, "optional")?,
            rendered: if rendered.is_null() {
                None
            } else {
                Some(Rendered::from_value(rendered)?)
            },
            stdout_to: if stdout_to.is_null() {
                None
            } else {
                Some(text(stdout_to, "stdout_to")?)
            },
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("command", self.command.to_value()),
            ("if_ok", Value::Bool(self.if_ok)),
            ("optional", Value::Bool(self.optional)),
            (
                "rendered",
                self.rendered
                    .as_ref()
                    .map_or(Value::Null, Rendered::to_value),
            ),
            (
                "stdout_to",
                self.stdout_to.clone().map_or(Value::Null, Value::String),
            ),
        ])
    }
}

impl Stage {
    fn from_value(value: &Value) -> Result<Self, Malformed> {
        let doc = object(value, "stage")?;
        let fix = field(doc, "fix")?;
        let budget = field(doc, "check_budget")?;
        Ok(Self {
            checks: field(doc, "checks")?
                .as_array()
                .ok_or_else(|| bad("checks is not an array"))?
                .iter()
                .map(Step::from_value)
                .collect::<Result<_, _>>()?,
            check_budget: if budget.is_null() {
                None
            } else {
                Some(unsigned(budget, "check_budget")?)
            },
            files: texts(field(doc, "files")?, "files")?,
            fix: if fix.is_null() {
                None
            } else {
                Some(Fix::from_value(fix)?)
            },
            per_file_on_failure: flag(field(doc, "per_file_on_failure")?, "per_file_on_failure")?,
            placeholders: texts(field(doc, "placeholders")?, "placeholders")?,
            tool: text(field(doc, "tool")?, "tool")?,
            tool_files: pairs(field(doc, "tool_files")?, "tool_files")?,
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            (
                "checks",
                Value::Array(self.checks.iter().map(Step::to_value).collect()),
            ),
            (
                "check_budget",
                self.check_budget.map_or(Value::Null, Value::from),
            ),
            ("files", string_array(&self.files)),
            ("fix", self.fix.as_ref().map_or(Value::Null, Fix::to_value)),
            ("per_file_on_failure", Value::Bool(self.per_file_on_failure)),
            ("placeholders", string_array(&self.placeholders)),
            ("tool", Value::String(self.tool.clone())),
            ("tool_files", pair_array(&self.tool_files)),
        ])
    }
}

impl Plan {
    /// Decodes a plan.
    ///
    /// # Errors
    ///
    /// Returns an error when the JSON does not hold a plan of this schema version.
    #[inline]
    pub fn from_json(bytes: &[u8]) -> Result<Self, Malformed> {
        let value: Value =
            serde_json::from_slice(bytes).map_err(|err| bad(format!("plan: {err}")))?;
        let doc = object(&value, "plan")?;
        version(doc)?;
        Ok(Self {
            context: text_map(field(doc, "context")?, "context")?,
            max_rounds: small(field(doc, "max_rounds")?, "max_rounds")?,
            sources: text_map(field(doc, "sources")?, "sources")?,
            stages: field(doc, "stages")?
                .as_array()
                .ok_or_else(|| bad("stages is not an array"))?
                .iter()
                .map(Stage::from_value)
                .collect::<Result<_, _>>()?,
        })
    }

    /// Encodes the plan as canonical JSON.
    #[inline]
    #[must_use]
    pub fn to_json(&self) -> String {
        document(vec![
            ("context", map_object(&self.context)),
            ("max_rounds", Value::from(self.max_rounds)),
            ("schema_version", Value::from(SCHEMA_VERSION)),
            ("sources", map_object(&self.sources)),
            (
                "stages",
                Value::Array(self.stages.iter().map(Stage::to_value).collect()),
            ),
        ])
        .to_string()
    }
}

impl Convergence {
    fn from_name(name: &str) -> Result<Self, Malformed> {
        [Self::IterationLimit, Self::Oscillation, Self::Stable]
            .into_iter()
            .find(|known| known.name() == name)
            .ok_or_else(|| bad(format!("unknown convergence {name:?}")))
    }

    /// The name the capture JSON uses.
    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::IterationLimit => "iteration_limit",
            Self::Oscillation => "oscillation",
            Self::Stable => "stable",
        }
    }
}

impl Run {
    fn from_value(value: &Value) -> Result<Self, Malformed> {
        let doc = object(value, "run")?;
        let exit = field(doc, "code")?;
        Ok(Self {
            args: texts(field(doc, "args")?, "args")?,
            code: if exit.is_null() {
                None
            } else {
                Some(code(exit, "code")?)
            },
            files: byte_map(field(doc, "files")?, "files")?,
            optional: flag(field(doc, "optional")?, "optional")?,
            stderr: bytes_of(field(doc, "stderr")?, "stderr")?,
            stdout: bytes_of(field(doc, "stdout")?, "stdout")?,
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("args", string_array(&self.args)),
            ("code", self.code.map_or(Value::Null, Value::from)),
            (
                "files",
                Value::Object(
                    self.files
                        .iter()
                        .map(|(path, bytes)| (path.clone(), bytes_value(bytes)))
                        .collect(),
                ),
            ),
            ("optional", Value::Bool(self.optional)),
            ("stderr", bytes_value(&self.stderr)),
            ("stdout", bytes_value(&self.stdout)),
        ])
    }
}

impl Capture {
    /// Decodes a capture.
    ///
    /// # Errors
    ///
    /// Returns an error when the JSON does not hold a capture of this schema version.
    #[inline]
    pub fn from_json(bytes: &[u8]) -> Result<Self, Malformed> {
        let value: Value =
            serde_json::from_slice(bytes).map_err(|err| bad(format!("capture: {err}")))?;
        let doc = object(&value, "capture")?;
        version(doc)?;
        Ok(Self {
            changed: text_map(field(doc, "changed")?, "changed")?,
            convergence: Convergence::from_name(&text(field(doc, "convergence")?, "convergence")?)?,
            rounds: small(field(doc, "rounds")?, "rounds")?,
            runs: field(doc, "runs")?
                .as_array()
                .ok_or_else(|| bad("runs is not an array"))?
                .iter()
                .map(Run::from_value)
                .collect::<Result<_, _>>()?,
        })
    }

    /// Encodes the capture as canonical JSON.
    #[inline]
    #[must_use]
    pub fn to_json(&self) -> String {
        document(vec![
            ("changed", map_object(&self.changed)),
            (
                "convergence",
                Value::String(self.convergence.name().to_owned()),
            ),
            ("rounds", Value::from(self.rounds)),
            (
                "runs",
                Value::Array(self.runs.iter().map(Run::to_value).collect()),
            ),
            ("schema_version", Value::from(SCHEMA_VERSION)),
        ])
        .to_string()
    }
}

fn bad(detail: impl Into<String>) -> Malformed {
    Malformed(detail.into())
}

fn field<'doc>(object: &'doc Map<String, Value>, key: &str) -> Result<&'doc Value, Malformed> {
    object
        .get(key)
        .ok_or_else(|| bad(format!("missing field {key:?}")))
}

fn object<'doc>(value: &'doc Value, what: &str) -> Result<&'doc Map<String, Value>, Malformed> {
    value
        .as_object()
        .ok_or_else(|| bad(format!("{what} is not an object")))
}

fn text(value: &Value, what: &str) -> Result<String, Malformed> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| bad(format!("{what} is not a string")))
}

fn flag(value: &Value, what: &str) -> Result<bool, Malformed> {
    value
        .as_bool()
        .ok_or_else(|| bad(format!("{what} is not a bool")))
}

fn texts(value: &Value, what: &str) -> Result<Vec<String>, Malformed> {
    value
        .as_array()
        .ok_or_else(|| bad(format!("{what} is not an array")))?
        .iter()
        .map(|item| text(item, what))
        .collect()
}

fn pairs(value: &Value, what: &str) -> Result<Vec<(String, String)>, Malformed> {
    value
        .as_array()
        .ok_or_else(|| bad(format!("{what} is not an array")))?
        .iter()
        .map(|item| {
            let mut items = texts(item, what)?.into_iter();
            match (items.next(), items.next(), items.next()) {
                (Some(first), Some(second), None) => Ok((first, second)),
                _ => Err(bad(format!("{what} entry is not a pair"))),
            }
        })
        .collect()
}

fn text_map(value: &Value, what: &str) -> Result<BTreeMap<String, String>, Malformed> {
    object(value, what)?
        .iter()
        .map(|(key, item)| Ok((key.clone(), text(item, what)?)))
        .collect()
}

fn byte_map(value: &Value, what: &str) -> Result<BTreeMap<String, Vec<u8>>, Malformed> {
    object(value, what)?
        .iter()
        .map(|(key, item)| Ok((key.clone(), bytes_of(item, what)?)))
        .collect()
}

fn unsigned(value: &Value, what: &str) -> Result<u64, Malformed> {
    value
        .as_u64()
        .ok_or_else(|| bad(format!("{what} is not an unsigned integer")))
}

fn small(value: &Value, what: &str) -> Result<u32, Malformed> {
    u32::try_from(unsigned(value, what)?).map_err(|err| bad(format!("{what}: {err}")))
}

fn code(value: &Value, what: &str) -> Result<i32, Malformed> {
    value
        .as_i64()
        .and_then(|number| i32::try_from(number).ok())
        .ok_or_else(|| bad(format!("{what} is not an exit code")))
}

fn version(object: &Map<String, Value>) -> Result<(), Malformed> {
    let found = unsigned(field(object, "schema_version")?, "schema_version")?;
    if found == SCHEMA_VERSION {
        Ok(())
    } else {
        Err(bad(format!(
            "schema_version {found} is not {SCHEMA_VERSION}"
        )))
    }
}

fn string_array(items: &[String]) -> Value {
    Value::Array(items.iter().cloned().map(Value::String).collect())
}

fn pair_array(items: &[(String, String)]) -> Value {
    Value::Array(
        items
            .iter()
            .map(|pair| string_array(&[pair.0.clone(), pair.1.clone()]))
            .collect(),
    )
}

fn map_object(items: &BTreeMap<String, String>) -> Value {
    Value::Object(
        items
            .iter()
            .map(|(key, item)| (key.clone(), Value::String(item.clone())))
            .collect(),
    )
}

fn bytes_value(bytes: &[u8]) -> Value {
    String::from_utf8(bytes.to_vec()).map_or_else(
        |_not_utf8| {
            let mut raw = Map::new();
            let _unused = raw.insert(
                "bytes".to_owned(),
                Value::Array(bytes.iter().map(|byte| Value::from(*byte)).collect()),
            );
            Value::Object(raw)
        },
        Value::String,
    )
}

fn bytes_of(value: &Value, what: &str) -> Result<Vec<u8>, Malformed> {
    if let Some(utf8) = value.as_str() {
        return Ok(utf8.as_bytes().to_vec());
    }
    let raw = field(object(value, what)?, "bytes")?
        .as_array()
        .ok_or_else(|| bad(format!("{what} bytes is not an array")))?;
    raw.iter()
        .map(|byte| {
            byte.as_u64()
                .and_then(|number| u8::try_from(number).ok())
                .ok_or_else(|| bad(format!("{what} holds a non-byte")))
        })
        .collect()
}

fn document(entries: Vec<(&str, Value)>) -> Value {
    Value::Object(
        entries
            .into_iter()
            .map(|(key, item)| (key.to_owned(), item))
            .collect(),
    )
}
