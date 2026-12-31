use crate::spawn::{Output, shell_signal};
use alloc::collections::{BTreeMap, BTreeSet};
use core::{fmt, str};
use serde_json::{Map, Value};
use std::path::Path;

pub const SCHEMA_VERSION: u64 = 37;
pub const SCRATCH: &str = "${scratch}";
pub const EXECROOT: &str = "${execroot}";
pub const SCRATCH_JSON: &str = "${scratch_json}";
pub const SCRATCH_PARENT: &str = "${scratch_parent}";
pub const SCRATCH_URL: &str = "${scratch_url}";
pub const FILES: &str = "${files}";
pub const FILES_JOINED: &str = "${files_joined:";
pub const FILES_COMMA_JOINED: &str = "${files_joined:,}";
pub const FILE_DIRS: &str = "${file_dirs}";
pub const IF_CHANGED: &str = "${if_changed}";

#[must_use]
pub fn literal_glob(path: &str) -> String {
    path.chars()
        .map(|c| match c {
            '*' | '?' | '[' | '{' | '}' => format!("[{c}]"),
            _ => c.to_string(),
        })
        .collect()
}

const JVM_START_FAILURES: &[&[u8]] = &[
    b"Error occurred during initialization of VM",
    b"Error: A JNI error has occurred",
    b"Error: Could not create the Java Virtual Machine",
    b"Error: Could not find or load main class",
    b"Error: Unable to access jarfile",
];
const LAST_NTSTATUS: i32 = -0x1_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Malformed(pub String);

impl fmt::Display for Malformed {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PathTool {
    pub args: Vec<String>,
    pub binary: String,
    pub name: String,
    pub runfiles: Runfiles,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Command {
    pub argv: Vec<String>,
    pub argv_limit: Option<u64>,
    pub cwd: String,
    pub dll_dirs: Vec<String>,
    pub env: Vec<(String, String)>,
    pub globs: Globs,
    pub inherit: Vec<String>,
    pub lock: String,
    pub make_archives: Vec<(String, String)>,
    pub make_copies: Vec<(String, String)>,
    pub make_dirs: Vec<String>,
    pub make_extracts: Vec<(String, String)>,
    pub make_files: Vec<(String, String)>,
    pub outputs: Vec<String>,
    pub path_tools: Vec<PathTool>,
    pub resolve_args: Vec<String>,
    pub resolve_program: bool,
    pub runfiles: Runfiles,
    pub scrub: Vec<String>,
    pub serve: Option<Vec<String>>,
    pub short_tmp: bool,
    pub sort_json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Runfiles {
    #[default]
    None,
    Own,
    OwnIfPresent,
}

impl Runfiles {
    #[inline]
    pub fn from_name(name: &str) -> Result<Self, Malformed> {
        [Self::None, Self::Own, Self::OwnIfPresent]
            .into_iter()
            .find(|known| known.name() == name)
            .ok_or_else(|| bad(format!("unknown runfiles mode {name:?}")))
    }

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Globs {
    #[default]
    Literal,
    Paths,
    CwdPaths,
    Relative,
}

impl Globs {
    #[inline]
    pub fn from_name(name: &str) -> Result<Self, Malformed> {
        [Self::Literal, Self::Paths, Self::CwdPaths, Self::Relative]
            .into_iter()
            .find(|known| known.name() == name)
            .ok_or_else(|| bad(format!("unknown globs mode {name:?}")))
    }

    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Literal => "literal",
            Self::Paths => "paths",
            Self::CwdPaths => "cwd_paths",
            Self::Relative => "relative",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum CleanReport {
    Blank,
    Exit,
    FileStates,
    Listed,
    MessageList,
    #[default]
    None,
    Rewrite,
}

impl CleanReport {
    #[inline]
    pub fn from_name(name: &str) -> Result<Self, Malformed> {
        [
            Self::Blank,
            Self::Exit,
            Self::FileStates,
            Self::Listed,
            Self::MessageList,
            Self::None,
            Self::Rewrite,
        ]
        .into_iter()
        .find(|known| known.name() == name)
        .ok_or_else(|| bad(format!("unknown clean report {name:?}")))
    }

    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Blank => "blank",
            Self::Exit => "exit",
            Self::FileStates => "file_states",
            Self::Listed => "listed",
            Self::MessageList => "message_list",
            Self::None => "none",
            Self::Rewrite => "rewrite",
        }
    }

    #[inline]
    #[must_use]
    pub fn clean_files<'run>(
        self,
        run: &'run Run,
        texts: &BTreeMap<String, String>,
    ) -> BTreeSet<&'run str> {
        if self == Self::MessageList {
            return unfixable_files(run);
        }
        let mut clean: BTreeSet<&str> = run.batch.iter().map(String::as_str).collect();
        if self == Self::Listed && !run.stdout.iter().all(u8::is_ascii_whitespace) {
            let Some(listed) = listed_files(run) else {
                return BTreeSet::new();
            };
            clean.retain(|path| !listed.contains(path));
        } else if !self.proves_clean(run, texts) {
            clean.clear();
        }
        clean
    }

    fn proves_clean(self, run: &Run, texts: &BTreeMap<String, String>) -> bool {
        if run.code != Some(0i32) {
            return false;
        }
        let report = || serde_json::from_slice::<Value>(&run.stdout).ok();
        match self {
            Self::Exit => true,
            Self::Rewrite => match *run.batch.as_slice() {
                [ref path] => texts
                    .get(path)
                    .is_some_and(|text| text.as_bytes() == run.stdout),
                _ => false,
            },
            Self::Blank | Self::Listed => {
                run.stdout.iter().all(u8::is_ascii_whitespace)
                    || report()
                        .as_ref()
                        .and_then(Value::as_array)
                        .is_some_and(Vec::is_empty)
            }
            Self::FileStates => report().is_some_and(|document| {
                document
                    .get("files")
                    .and_then(Value::as_array)
                    .is_some_and(|files| {
                        files.iter().all(|file| {
                            file.get("formatted") == Some(&Value::Bool(true))
                                && file
                                    .get("valid")
                                    .is_none_or(|valid| valid == &Value::Bool(true))
                                && file.get("warnings").is_none_or(|warnings| {
                                    warnings.as_array().is_some_and(Vec::is_empty)
                                })
                        })
                    })
            }),
            Self::MessageList | Self::None => false,
        }
    }
}

fn unfixable_files(run: &Run) -> BTreeSet<&str> {
    let (Some(0i32 | 1i32), Ok(Value::Array(report))) =
        (run.code, serde_json::from_slice::<Value>(&run.stdout))
    else {
        return BTreeSet::new();
    };
    report
        .iter()
        .filter(|file| {
            file.get("messages")
                .and_then(Value::as_array)
                .is_some_and(|messages| messages.iter().all(|found| found.get("fix").is_none()))
        })
        .filter_map(|file| {
            let named = file.get("filePath")?.as_str()?.replace('\\', "/");
            run.batch
                .iter()
                .map(String::as_str)
                .filter(|path| {
                    named
                        .strip_suffix(path)
                        .is_some_and(|rest| rest.is_empty() || rest.ends_with('/'))
                })
                .max_by_key(|path| path.len())
        })
        .collect()
}

fn listed_files(run: &Run) -> Option<BTreeSet<&str>> {
    if run.code.is_none() || !run.stderr.iter().all(u8::is_ascii_whitespace) {
        return None;
    }
    str::from_utf8(&run.stdout)
        .ok()?
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let named = line.replace('\\', "/");
            let rel = named
                .strip_prefix(SCRATCH)
                .map_or(named.as_str(), |rest| rest.trim_start_matches('/'));
            let wanted = rel.strip_prefix("./").unwrap_or(rel);
            run.batch
                .iter()
                .map(String::as_str)
                .find(|path| *path == wanted)
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Report {
    Dirs,
    Files,
    Json,
    Located,
    #[default]
    None,
}

impl Report {
    #[inline]
    pub fn from_name(name: &str) -> Result<Self, Malformed> {
        [
            Self::Dirs,
            Self::Files,
            Self::Json,
            Self::Located,
            Self::None,
        ]
        .into_iter()
        .find(|known| known.name() == name)
        .ok_or_else(|| bad(format!("unknown report {name:?}")))
    }

    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Dirs => "dirs",
            Self::Files => "files",
            Self::Json => "json",
            Self::Located => "located",
            Self::None => "none",
        }
    }

    fn is_in(self, output: &[u8], files: &[String]) -> bool {
        let text = || String::from_utf8_lossy(output);
        let mut names = files
            .iter()
            .filter_map(|file| Path::new(file).file_name()?.to_str());
        match self {
            Self::Dirs => {
                let slashed = text().replace('\\', "/");
                files
                    .iter()
                    .filter_map(|file| Path::new(file).parent()?.to_str())
                    .any(|dir| !dir.is_empty() && slashed.contains(&dir.replace('\\', "/")))
            }
            Self::Files => {
                let text = text();
                names.any(|name| text.contains(name))
            }
            Self::Json => {
                output
                    .trim_ascii_start()
                    .first()
                    .is_some_and(|first| matches!(first, b'{' | b'['))
                    && serde_json::Deserializer::from_slice(output)
                        .into_iter::<Value>()
                        .all(|document| document.is_ok())
            }
            Self::Located => {
                let text = text();
                names.any(|name| text.split(name).skip(1).any(starts_at_a_line))
            }
            Self::None => true,
        }
    }
}

fn starts_at_a_line(after_name: &str) -> bool {
    after_name
        .split(char::is_whitespace)
        .next()
        .and_then(|word| word.split_once([':', '(']))
        .is_some_and(|(_, place)| place.starts_with(|first: char| first.is_ascii_digit()))
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Results {
    pub codes: Vec<i32>,
    pub phrases: Vec<String>,
    pub report: Report,
}

impl Results {
    #[inline]
    pub fn exit_code(&self, role: &str, out: &Output, files: &[String]) -> Result<i32, String> {
        if jvm_refused(out) {
            return Err("the JVM did not start".to_owned());
        }
        if go_crashed(out) {
            return Err(format!("{role} crashed in the Go runtime"));
        }
        let exit = out
            .exit
            .clone()
            .map_err(|signal| format!("{role} was killed by {signal}"))?;
        self.crash(exit, &[&out.stdout, &out.stderr], files)
            .map_or(Ok(exit), |crash| Err(format!("{role} {crash}")))
    }

    #[inline]
    #[must_use]
    pub fn crash(&self, exit: i32, outputs: &[&[u8]], files: &[String]) -> Option<String> {
        if exit <= LAST_NTSTATUS {
            return Some(format!("crashed with {exit:#X}"));
        }
        if exit != 0i32 && !self.codes.contains(&exit) {
            return Some(format!(
                "exited {}, not a result code {:?}",
                shown(exit),
                self.codes
            ));
        }
        let reported = exit == 0i32
            || outputs
                .iter()
                .any(|output| self.report.is_in(output, files) || self.is_phrased(output));
        (!reported).then(|| format!("exited {exit} without a report"))
    }

    #[inline]
    #[must_use]
    pub fn is_explained(&self, out: &Output) -> bool {
        self.is_phrased(&out.stdout) || self.is_phrased(&out.stderr)
    }

    fn is_phrased(&self, output: &[u8]) -> bool {
        let text = String::from_utf8_lossy(output);
        self.phrases
            .iter()
            .any(|phrase| text.contains(phrase.as_str()))
    }

    fn from_value(value: &Value) -> Result<Self, Malformed> {
        let doc = object(value, "results")?;
        Ok(Self {
            codes: codes(field(doc, "codes")?, "codes")?,
            phrases: texts(field(doc, "phrases")?, "phrases")?,
            report: Report::from_name(&text(field(doc, "report")?, "report")?)?,
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("codes", code_array(&self.codes)),
            ("phrases", string_array(&self.phrases)),
            ("report", Value::String(self.report.name().to_owned())),
        ])
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Fix {
    pub accept: Vec<i32>,
    pub batch_budget: u64,
    pub cell_sources: bool,
    pub clean_report: CleanReport,
    pub command: Command,
    pub crash: Vec<String>,
    pub groups: Vec<FixGroup>,
    pub match_newlines: bool,
    pub outputs_only: bool,
    pub quiet_stderr: bool,
    pub results: Results,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FixGroup {
    pub command: Command,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Step {
    pub command: Command,
    pub files: Option<Vec<String>>,
    pub if_ok: bool,
    pub rendered: Option<Rendered>,
    pub results: Results,
    pub stdout_to: Option<StdoutTo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StdoutTo {
    pub arm_template: bool,
    pub path: String,
}

impl From<String> for StdoutTo {
    #[inline]
    fn from(path: String) -> Self {
        Self {
            arm_template: false,
            path,
        }
    }
}

impl StdoutTo {
    fn from_value(value: &Value) -> Result<Self, Malformed> {
        let doc = object(value, "stdout_to")?;
        Ok(Self {
            arm_template: flag(field(doc, "arm_template")?, "arm_template")?,
            path: text(field(doc, "path")?, "path")?,
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("arm_template", Value::Bool(self.arm_template)),
            ("path", Value::String(self.path.clone())),
        ])
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Rendered {
    pub chart_root: String,
    pub docs: String,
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Stage {
    pub check_budget: Option<u64>,
    pub checks: Vec<Step>,
    pub config: Option<String>,
    pub files: Vec<String>,
    pub fix: Option<Fix>,
    pub per_file_on_failure: bool,
    pub placeholders: Vec<String>,
    pub tool: String,
    pub tool_files: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    pub context: BTreeMap<String, String>,
    pub max_rounds: u32,
    pub sources: BTreeMap<String, String>,
    pub stages: Vec<Stage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpstreamReports {
    pub files: Vec<(String, String)>,
    pub reports: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParseStage {
    pub classes: Vec<String>,
    pub config: Option<String>,
    pub files: Vec<String>,
    pub parsers: Vec<String>,
    pub per_file_on_failure: bool,
    pub subject: Option<String>,
    pub tool: String,
    pub upstream: Option<UpstreamReports>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsePlan {
    pub capability: String,
    pub producer: String,
    pub resolves: BTreeMap<String, String>,
    pub siblings: BTreeMap<String, String>,
    pub sources: BTreeMap<String, String>,
    pub stages: Vec<ParseStage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Run {
    pub args: Vec<String>,
    pub batch: Vec<String>,
    pub code: Option<i32>,
    pub files: BTreeMap<String, Vec<u8>>,
    pub optional: bool,
    pub recheck: bool,
    pub stage: u64,
    pub stderr: Vec<u8>,
    pub step: u64,
    pub stdout: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Convergence {
    IterationLimit,
    Oscillation,
    #[default]
    Stable,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Capture {
    pub changed: BTreeMap<String, String>,
    pub convergence: Convergence,
    pub rounds: u32,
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
            dll_dirs: texts(field(doc, "dll_dirs")?, "dll_dirs")?,
            env: pairs(field(doc, "env")?, "env")?,
            globs: Globs::from_name(&text(field(doc, "globs")?, "globs")?)?,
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
            sort_json: flag(field(doc, "sort_json")?, "sort_json")?,
            scrub: texts(field(doc, "scrub")?, "scrub")?,
            resolve_args: texts(field(doc, "resolve_args")?, "resolve_args")?,
            resolve_program: flag(field(doc, "resolve_program")?, "resolve_program")?,
            serve: doc
                .get("serve")
                .map(|reloads| texts(reloads, "serve"))
                .transpose()?,
            lock: doc
                .get("lock")
                .map_or_else(|| Ok(String::new()), |lock| text(lock, "lock"))?,
        })
    }

    fn to_value(&self) -> Value {
        let served = self
            .serve
            .as_ref()
            .map(|reloads| ("serve", string_array(reloads)));
        let mut fields = vec![
            ("argv", string_array(&self.argv)),
            (
                "argv_limit",
                self.argv_limit.map_or(Value::Null, Value::from),
            ),
            ("cwd", Value::String(self.cwd.clone())),
            ("dll_dirs", string_array(&self.dll_dirs)),
            ("env", pair_array(&self.env)),
            ("globs", Value::String(self.globs.name().to_owned())),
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
            ("sort_json", Value::Bool(self.sort_json)),
            ("resolve_args", string_array(&self.resolve_args)),
            ("resolve_program", Value::Bool(self.resolve_program)),
        ];
        fields.extend(served);
        if !self.lock.is_empty() {
            fields.push(("lock", Value::String(self.lock.clone())));
        }
        document(fields)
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
            accept: codes(field(doc, "accept")?, "accept")?,
            batch_budget: unsigned(field(doc, "batch_budget")?, "batch_budget")?,
            cell_sources: flag(field(doc, "cell_sources")?, "cell_sources")?,
            clean_report: CleanReport::from_name(&text(
                field(doc, "clean_report")?,
                "clean_report",
            )?)?,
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
            results: Results::from_value(field(doc, "results")?)?,
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("accept", code_array(&self.accept)),
            ("batch_budget", Value::from(self.batch_budget)),
            ("cell_sources", Value::Bool(self.cell_sources)),
            (
                "clean_report",
                Value::String(self.clean_report.name().to_owned()),
            ),
            ("command", self.command.to_value()),
            ("crash", string_array(&self.crash)),
            (
                "groups",
                Value::Array(self.groups.iter().map(FixGroup::to_value).collect()),
            ),
            ("match_newlines", Value::Bool(self.match_newlines)),
            ("outputs_only", Value::Bool(self.outputs_only)),
            ("quiet_stderr", Value::Bool(self.quiet_stderr)),
            ("results", self.results.to_value()),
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
        let rendered = field(doc, "rendered")?;
        let files = field(doc, "files")?;
        let stdout_to = field(doc, "stdout_to")?;
        Ok(Self {
            command: Command::from_value(field(doc, "command")?)?,
            files: if files.is_null() {
                None
            } else {
                Some(texts(files, "files")?)
            },
            if_ok: flag(field(doc, "if_ok")?, "if_ok")?,
            rendered: if rendered.is_null() {
                None
            } else {
                Some(Rendered::from_value(rendered)?)
            },
            results: Results::from_value(field(doc, "results")?)?,
            stdout_to: if stdout_to.is_null() {
                None
            } else {
                Some(StdoutTo::from_value(stdout_to)?)
            },
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("command", self.command.to_value()),
            (
                "files",
                self.files.as_deref().map_or(Value::Null, string_array),
            ),
            ("if_ok", Value::Bool(self.if_ok)),
            (
                "rendered",
                self.rendered
                    .as_ref()
                    .map_or(Value::Null, Rendered::to_value),
            ),
            ("results", self.results.to_value()),
            (
                "stdout_to",
                self.stdout_to
                    .as_ref()
                    .map_or(Value::Null, StdoutTo::to_value),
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
            config: optional_text(field(doc, "config")?, "config")?,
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
            (
                "config",
                self.config.clone().map_or(Value::Null, Value::String),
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

impl UpstreamReports {
    fn from_value(value: &Value) -> Result<Self, Malformed> {
        let doc = object(value, "upstream")?;
        Ok(Self {
            files: pairs(field(doc, "files")?, "files")?,
            reports: texts(field(doc, "reports")?, "reports")?,
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("files", pair_array(&self.files)),
            ("reports", string_array(&self.reports)),
        ])
    }
}

impl ParseStage {
    fn from_value(value: &Value) -> Result<Self, Malformed> {
        let doc = object(value, "parse stage")?;
        let subject = field(doc, "subject")?;
        let upstream = field(doc, "upstream")?;
        Ok(Self {
            classes: texts(field(doc, "classes")?, "classes")?,
            config: optional_text(field(doc, "config")?, "config")?,
            files: texts(field(doc, "files")?, "files")?,
            parsers: texts(field(doc, "parsers")?, "parsers")?,
            per_file_on_failure: flag(field(doc, "per_file_on_failure")?, "per_file_on_failure")?,
            subject: if subject.is_null() {
                None
            } else {
                Some(text(subject, "subject")?)
            },
            tool: text(field(doc, "tool")?, "tool")?,
            upstream: if upstream.is_null() {
                None
            } else {
                Some(UpstreamReports::from_value(upstream)?)
            },
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("classes", string_array(&self.classes)),
            (
                "config",
                self.config.clone().map_or(Value::Null, Value::String),
            ),
            ("files", string_array(&self.files)),
            ("parsers", string_array(&self.parsers)),
            ("per_file_on_failure", Value::Bool(self.per_file_on_failure)),
            (
                "subject",
                self.subject.clone().map_or(Value::Null, Value::String),
            ),
            ("tool", Value::String(self.tool.clone())),
            (
                "upstream",
                self.upstream
                    .as_ref()
                    .map_or(Value::Null, UpstreamReports::to_value),
            ),
        ])
    }
}

impl ParsePlan {
    #[inline]
    pub fn from_json(bytes: &[u8]) -> Result<Self, Malformed> {
        let value: Value =
            serde_json::from_slice(bytes).map_err(|err| bad(format!("parse plan: {err}")))?;
        let doc = object(&value, "parse plan")?;
        version(doc)?;
        Ok(Self {
            capability: text(field(doc, "capability")?, "capability")?,
            producer: text(field(doc, "producer")?, "producer")?,
            resolves: text_map(field(doc, "resolves")?, "resolves")?,
            siblings: text_map(field(doc, "siblings")?, "siblings")?,
            sources: text_map(field(doc, "sources")?, "sources")?,
            stages: field(doc, "stages")?
                .as_array()
                .ok_or_else(|| bad("stages is not an array"))?
                .iter()
                .map(ParseStage::from_value)
                .collect::<Result<_, _>>()?,
        })
    }

    #[inline]
    #[must_use]
    pub fn to_json(&self) -> String {
        document(vec![
            ("capability", Value::String(self.capability.clone())),
            ("producer", Value::String(self.producer.clone())),
            ("resolves", map_object(&self.resolves)),
            ("schema_version", Value::from(SCHEMA_VERSION)),
            ("siblings", map_object(&self.siblings)),
            ("sources", map_object(&self.sources)),
            (
                "stages",
                Value::Array(self.stages.iter().map(ParseStage::to_value).collect()),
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
            batch: texts(field(doc, "batch")?, "batch")?,
            code: if exit.is_null() {
                None
            } else {
                Some(code(exit, "code")?)
            },
            files: byte_map(field(doc, "files")?, "files")?,
            optional: flag(field(doc, "optional")?, "optional")?,
            recheck: flag(field(doc, "recheck")?, "recheck")?,
            stage: unsigned(field(doc, "stage")?, "stage")?,
            stderr: bytes_of(field(doc, "stderr")?, "stderr")?,
            step: unsigned(field(doc, "step")?, "step")?,
            stdout: bytes_of(field(doc, "stdout")?, "stdout")?,
        })
    }

    fn to_value(&self) -> Value {
        document(vec![
            ("args", string_array(&self.args)),
            ("batch", string_array(&self.batch)),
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
            ("recheck", Value::Bool(self.recheck)),
            ("stage", Value::from(self.stage)),
            ("stderr", bytes_value(&self.stderr)),
            ("step", Value::from(self.step)),
            ("stdout", bytes_value(&self.stdout)),
        ])
    }
}

impl Capture {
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

fn jvm_refused(out: &Output) -> bool {
    out.exit != Ok(0i32)
        && [&out.stdout, &out.stderr].into_iter().any(|bytes| {
            JVM_START_FAILURES
                .iter()
                .any(|failure| bytes.starts_with(failure))
        })
}

fn go_crashed(out: &Output) -> bool {
    let mut lines = out
        .stderr
        .split(|&byte| byte == b'\n')
        .map(<[u8]>::trim_ascii_end);
    out.exit != Ok(0i32)
        && lines.any(|line| line.starts_with(b"panic: ") || line.starts_with(b"fatal error: "))
        && lines.any(|line| {
            line == b"runtime stack:" || line.starts_with(b"goroutine ") && line.ends_with(b"]:")
        })
}

fn text(value: &Value, what: &str) -> Result<String, Malformed> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| bad(format!("{what} is not a string")))
}

fn shown(exit: i32) -> String {
    shell_signal(exit).map_or_else(|| exit.to_string(), |signal| format!("{exit}, {signal}"))
}

fn optional_text(value: &Value, what: &str) -> Result<Option<String>, Malformed> {
    (!value.is_null()).then(|| text(value, what)).transpose()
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

fn codes(value: &Value, what: &str) -> Result<Vec<i32>, Malformed> {
    value
        .as_array()
        .ok_or_else(|| bad(format!("{what} is not an array")))?
        .iter()
        .map(|item| code(item, what))
        .collect()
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

fn code_array(items: &[i32]) -> Value {
    Value::Array(items.iter().map(|item| Value::from(*item)).collect())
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
