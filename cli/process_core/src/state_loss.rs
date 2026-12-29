#[cfg(test)]
#[path = "state_loss_tests.rs"]
mod state_loss_tests;
use crate::lifecycle::{StreamOutput, StreamSpec};
use core::mem;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use dx_error::stdio;
use dx_tool_sys::text::strip_ansi;
use std::borrow::Cow;
use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

const RESTART: &str = "server needs to be killed, because";
const RESTART_OPTIONS: &str = "following startup options are different";
const ONLY_IN: &str = "- Only in ";
const OPTIONS_DIFFER: &str = "the startup options differ";
const OTHER_BAZEL: &str = "the running server was another Bazel version";
const OTHER_VERSION: &str = "Killing running server because it is using another version";
const UNRESPONSIVE: &str = "Killed non-responsive server process";
const DISCARDING: &str = ", discarding analysis cache";
const WOULD_DISCARD: &str = ", analysis cache would have been discarded";
const DISCARD: &str = "discarding analysis cache";
const CONFLICT: &str = "conflicting actions";
const PREFIX_CONFLICT: &str = "These actions cannot be simultaneously present";
const MARKERS: [&str; 8] = [
    RESTART,
    ONLY_IN,
    OTHER_VERSION,
    UNRESPONSIVE,
    DISCARD,
    WOULD_DISCARD,
    CONFLICT,
    PREFIX_CONFLICT,
];
const LEVELS: [&str; 4] = ["WARNING: ", "INFO: ", "ERROR: ", "DEBUG: "];

static LOSSES: Mutex<Vec<Loss>> = Mutex::new(Vec::new());
static CALLS: AtomicUsize = AtomicUsize::new(0);
static ANALYSES: AtomicUsize = AtomicUsize::new(0);
const ANALYZING_VERBS: [&str; 6] = ["build", "test", "coverage", "run", "cquery", "aquery"];
static BAZEL_MOVED: AtomicBool = AtomicBool::new(false);
static SHIM_LAUNCHED: AtomicBool = AtomicBool::new(false);
static MODES_SWITCH: AtomicBool = AtomicBool::new(false);
static OPTIONS_ASKED: AtomicBool = AtomicBool::new(false);
const MODE_OPTIONS: [&str; 2] = ["--compilation_mode", "--host_compilation_mode"];
static SWITCHED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static RC_CHANGED: Mutex<Vec<String>> = Mutex::new(Vec::new());
const CHANGED_ONE: (&str, &str) = ("Build option ", " has changed");
const CHANGED_MANY: (&str, &str) = ("Build options ", " have changed");
const OPTION_SEPARATORS: [&str; 3] = [", and ", " and ", ", "];
const VALUES_START: &str = " (";
const VALUES_END: char = ')';
const VALUES_LAST: [&str; 2] = ["'", "<default>"];
const HIDDEN: &str = " more have changed";
const ALIAS_PACKAGE: &str = "//config:";
const COVERAGE_MODE: &str = "--collect_code_coverage";
const COVERAGE_SWITCH: [&str; 4] = [
    COVERAGE_MODE,
    "--generate_llvm_lcov",
    "--instrument_test_targets",
    "--instrumentation_filter",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    ActionConflict,
    AnalysisDiscarded,
    ServerRestarted,
}

impl Kind {
    #[inline]
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::ServerRestarted => "bazel_server_restarted",
            Self::AnalysisDiscarded => "bazel_analysis_discarded",
            Self::ActionConflict => "bazel_action_conflict",
        }
    }

    const fn what(self) -> &'static str {
        match self {
            Self::ServerRestarted => "restarted the Bazel server and lost its state",
            Self::AnalysisDiscarded => "discarded the Bazel analysis cache",
            Self::ActionConflict => "found conflicting actions",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    names: Vec<String>,
    shortened: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub changed: Option<Changed>,
    pub detail: String,
    pub kind: Kind,
}

impl Event {
    #[inline]
    #[must_use]
    pub const fn new(kind: Kind, detail: String) -> Self {
        Self {
            changed: None,
            detail,
            kind,
        }
    }

    #[inline]
    #[must_use]
    pub fn options_changed(names: &[String]) -> Self {
        let names = dashed(names);
        let ((head, tail), listed) = match names.as_slice() {
            [one] => (CHANGED_ONE, one.clone()),
            many => (CHANGED_MANY, many.join(", ")),
        };
        Self {
            changed: Some(Changed {
                names,
                shortened: false,
            }),
            detail: format!("{head}{listed}{tail}"),
            kind: Kind::AnalysisDiscarded,
        }
    }

    #[inline]
    #[must_use]
    pub fn other_bazel() -> Self {
        Self::new(Kind::ServerRestarted, OTHER_BAZEL.to_owned())
    }

    #[inline]
    #[must_use]
    pub fn startup_options_changed(names: &[String]) -> Self {
        let detail = if names.is_empty() {
            OPTIONS_DIFFER.to_owned()
        } else {
            format!("{OPTIONS_DIFFER}: {}", dashed(names).join(", "))
        };
        Self::new(Kind::ServerRestarted, detail)
    }

    fn all_changed(&self, expected: impl Fn(&str) -> bool) -> bool {
        self.changed.as_ref().is_some_and(|changed| {
            !changed.shortened && changed.names.iter().all(|name| expected(name))
        })
    }
}

fn dashed(names: &[String]) -> Vec<String> {
    names.iter().map(|name| format!("--{name}")).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loss {
    pub command: String,
    pub event: Event,
    pub fails: bool,
}

#[derive(Debug, Clone, Copy)]
struct Owned {
    analysis: bool,
    any: bool,
    first_after_shim: bool,
}

impl Owned {
    const fn fails(self, kind: Kind) -> bool {
        match kind {
            Kind::AnalysisDiscarded => self.analysis,
            Kind::ActionConflict | Kind::ServerRestarted => self.any,
        }
    }
}

impl Loss {
    #[inline]
    #[must_use]
    pub fn message(&self) -> String {
        format!(
            "`{}` {}: {}",
            self.command,
            self.event.kind.what(),
            self.event.detail
        )
    }

    #[inline]
    #[must_use]
    pub fn line(&self) -> String {
        let (level, reported) = if self.fails {
            ("error", "")
        } else {
            (
                "warning",
                " (reported, not failing: the lost state came from Bazel use outside this dx run)",
            )
        };
        format!(
            "dx: {level}: {}: {}{reported}",
            self.event.kind.code(),
            self.message()
        )
    }
}

#[inline]
#[must_use]
pub fn detect(text: &str) -> Vec<Event> {
    let plain = strip_ansi(text);
    let lines: Vec<&str> = plain
        .split(['\n', '\r'])
        .map(message)
        .filter(|line| !line.is_empty())
        .collect();
    let mut found: Vec<Event> = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let following = lines.get(at.saturating_add(1)..).unwrap_or_default();
        if let Some(event) = classify(line, following)
            && !found.contains(&event)
        {
            found.push(event);
        }
    }
    found
}

fn classify(line: &str, following: &[&str]) -> Option<Event> {
    let (kind, detail) = if line.contains(RESTART) {
        (Kind::ServerRestarted, restart_detail(line, following))
    } else if line.contains(OTHER_VERSION) {
        (Kind::ServerRestarted, OTHER_BAZEL.to_owned())
    } else if line.contains(UNRESPONSIVE) {
        (Kind::ServerRestarted, line.to_owned())
    } else if let Some(cause) = discard_cause(line) {
        (Kind::AnalysisDiscarded, cause.to_owned())
    } else if line.contains(CONFLICT) || line.contains(PREFIX_CONFLICT) {
        (Kind::ActionConflict, line.trim_end_matches(':').to_owned())
    } else {
        return None;
    };
    Some(Event {
        changed: changed(&detail),
        detail,
        kind,
    })
}

fn restart_detail(line: &str, following: &[&str]) -> String {
    if !line.contains(RESTART_OPTIONS) {
        return OPTIONS_DIFFER.to_owned();
    }
    let sides: Vec<String> = following
        .iter()
        .map_while(|next| next.strip_prefix(ONLY_IN))
        .map(|side| match side.split_once(':') {
            Some((name, options)) if options.trim().is_empty() => format!("only in {name}: none"),
            Some((name, options)) => format!("only in {name}: {}", options.trim()),
            None => format!("only in {side}"),
        })
        .collect();
    if sides.is_empty() {
        OPTIONS_DIFFER.to_owned()
    } else {
        format!("{OPTIONS_DIFFER}, {}", sides.join("; "))
    }
}

fn discard_cause(line: &str) -> Option<&str> {
    [DISCARDING, WOULD_DISCARD]
        .iter()
        .find_map(|marker| line.split_once(marker).map(|(cause, _)| cause))
        .filter(|cause| !cause.is_empty())
        .or_else(|| line.to_ascii_lowercase().contains(DISCARD).then_some(line))
}

fn message(line: &str) -> &str {
    let trimmed = line.trim();
    LEVELS
        .iter()
        .find_map(|level| trimmed.strip_prefix(level))
        .unwrap_or(trimmed)
        .trim()
}

fn relevant(line: &str) -> bool {
    MARKERS.iter().any(|marker| line.contains(marker))
        || line
            .as_bytes()
            .windows(DISCARD.len())
            .any(|window| window.eq_ignore_ascii_case(DISCARD.as_bytes()))
}

const fn ends_line(byte: u8) -> bool {
    matches!(byte, b'\n' | b'\r')
}

fn keep(kept: &mut String, line: &[u8]) {
    let text = String::from_utf8_lossy(line);
    if relevant(&text) {
        kept.push_str(text.trim_end());
        kept.push('\n');
    }
}

#[derive(Debug, Default)]
struct Seen {
    kept: String,
    partial: Vec<u8>,
}

impl Seen {
    fn take(&mut self, bytes: &[u8]) {
        for piece in bytes.split_inclusive(|&byte| ends_line(byte)) {
            if !piece.last().is_some_and(|&byte| ends_line(byte)) {
                self.partial.extend_from_slice(piece);
            } else if self.partial.is_empty() {
                keep(&mut self.kept, piece);
            } else {
                self.partial.extend_from_slice(piece);
                keep(&mut self.kept, &self.partial);
                self.partial.clear();
            }
        }
    }

    fn finish(&mut self) -> String {
        keep(&mut self.kept, &self.partial);
        self.partial.clear();
        mem::take(&mut self.kept)
    }
}

struct Scanner {
    inner: Box<dyn Write + Send>,
    seen: Arc<Mutex<Seen>>,
}

impl Write for Scanner {
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take(buf.get(..written).unwrap_or(buf));
        Ok(written)
    }
}

#[derive(Debug)]
pub struct Watch {
    argv: Vec<String>,
    owned: Owned,
    seen: Option<Arc<Mutex<Seen>>>,
}

impl Watch {
    #[inline]
    pub fn finish(self, reported: Vec<Event>, unwatched: impl FnOnce(&[String]) -> Option<String>) {
        let text = match self.seen.as_ref() {
            Some(seen) => seen.lock().unwrap_or_else(PoisonError::into_inner).finish(),
            None => unwatched(&self.argv).unwrap_or_default(),
        };
        record(&self.argv, self.owned, reported, &text);
    }
}

#[inline]
#[must_use]
pub fn is_bazel(program: &OsStr) -> bool {
    Path::new(program)
        .file_stem()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("bazel"))
}

#[inline]
pub fn watch(spec: &mut StreamSpec) -> Option<Watch> {
    let argv = strings(spec.argv.iter().map(AsRef::as_ref))?;
    let owned = owned(&argv);
    let seen = match mem::replace(&mut spec.stderr, StreamOutput::Inherit) {
        StreamOutput::Forward(inner) => {
            let seen = Arc::new(Mutex::new(Seen::default()));
            spec.stderr = StreamOutput::Forward(Box::new(Scanner {
                inner,
                seen: Arc::clone(&seen),
            }));
            Some(seen)
        }
        other => {
            spec.stderr = other;
            None
        }
    };
    Some(Watch { argv, owned, seen })
}

#[inline]
pub fn observe<'arg>(argv: impl Iterator<Item = &'arg OsStr>, stderr: &[u8]) {
    if let Some(argv) = strings(argv) {
        record(
            &argv,
            owned(&argv),
            Vec::new(),
            &String::from_utf8_lossy(stderr),
        );
    }
}

fn strings<'arg>(mut argv: impl Iterator<Item = &'arg OsStr>) -> Option<Vec<String>> {
    let program = argv.next().filter(|program| is_bazel(program))?;
    Some(
        core::iter::once(program)
            .chain(argv)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect(),
    )
}

fn owned(argv: &[String]) -> Owned {
    let shim = SHIM_LAUNCHED.load(Ordering::Relaxed);
    let earlier = verb(argv).is_some() && CALLS.fetch_add(1, Ordering::Relaxed) > 0;
    let analyzes = verb(argv).is_some_and(|verb| ANALYZING_VERBS.contains(&verb));
    let earlier_analysis = if analyzes {
        ANALYSES.fetch_add(1, Ordering::Relaxed) > 0
    } else {
        ANALYSES.load(Ordering::Relaxed) > 0
    };
    Owned {
        analysis: earlier_analysis || shim,
        any: earlier || shim,
        first_after_shim: shim && !earlier_analysis,
    }
}

#[inline]
#[must_use]
pub fn verb(argv: &[String]) -> Option<&str> {
    argv.iter()
        .skip(1)
        .map(String::as_str)
        .find(|arg| !arg.starts_with('-'))
}

fn record(argv: &[String], owned: Owned, reported: Vec<Event>, text: &str) {
    let command = command_of(argv);
    let mut losses = LOSSES.lock().unwrap_or_else(PoisonError::into_inner);
    let mut printed = detect(text);
    printed.retain(|event| reported.iter().all(|known| known.kind != event.kind));
    for event in reported.into_iter().chain(printed) {
        if event.kind == Kind::AnalysisDiscarded
            && (switched_only(&event, argv)
                || coverage_switch(&event)
                || rc_change(&event)
                || mode_switch(&event)
                || (owned.first_after_shim && asked_change(&event)))
        {
            continue;
        }
        if event.detail == OTHER_BAZEL && BAZEL_MOVED.load(Ordering::Relaxed) {
            continue;
        }
        let loss = Loss {
            command: command.clone(),
            fails: owned.fails(event.kind),
            event,
        };
        stdio::eprint_line(format_args!("{}", loss.line()));
        losses.push(loss);
    }
}

#[inline]
pub fn expect_other_bazel() {
    BAZEL_MOVED.store(true, Ordering::Relaxed);
}

#[inline]
pub fn expect_mode_switch() {
    MODES_SWITCH.store(true, Ordering::Relaxed);
}

#[inline]
pub fn expect_asked_options() {
    OPTIONS_ASKED.store(true, Ordering::Relaxed);
}

#[inline]
pub fn expect_switch(option: &str) {
    let mut switched = SWITCHED.lock().unwrap_or_else(PoisonError::into_inner);
    if !switched.iter().any(|known| known == option) {
        switched.push(option.to_owned());
    }
}

#[inline]
pub fn expect_rc_change(before: &str, after: &str) {
    let mut changed = RC_CHANGED.lock().unwrap_or_else(PoisonError::into_inner);
    let only = |these: &str, those: &str| {
        these
            .lines()
            .filter(|line| !those.lines().any(|other| other == *line))
            .flat_map(str::split_whitespace)
            .filter(|word| word.starts_with("--"))
            .map(|word| flag(word.split_once('=').map_or(word, |(name, _)| name)))
            .collect::<Vec<String>>()
    };
    changed.extend(only(before, after));
    changed.extend(only(after, before));
}

fn flag(name: &str) -> String {
    match name.rsplit_once("//") {
        Some((_, label)) => format!("//{label}"),
        None => name.to_owned(),
    }
}

fn rc_change(event: &Event) -> bool {
    let known = RC_CHANGED.lock().unwrap_or_else(PoisonError::into_inner);
    let aliased = known.iter().any(|name| name.starts_with(ALIAS_PACKAGE));
    event.changed.as_ref().is_some_and(|changed| {
        changed
            .names
            .iter()
            .all(|option| known.contains(&flag(option)) || (aliased && option.contains("//")))
    })
}

fn changed(detail: &str) -> Option<Changed> {
    let listed = shown(detail);
    let names = changed_options(&listed)?
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();
    Some(Changed {
        names,
        shortened: matches!(listed, Cow::Owned(_)),
    })
}

fn shown(detail: &str) -> Cow<'_, str> {
    detail
        .strip_suffix(HIDDEN)
        .and_then(|rest| rest.rsplit_once(", and "))
        .filter(|(_, count)| count.parse::<usize>().is_ok())
        .map_or(Cow::Borrowed(detail), |(listed, _)| {
            Cow::Owned(format!("{listed}{}", CHANGED_MANY.1))
        })
}

fn switched_only(event: &Event, argv: &[String]) -> bool {
    let switched = SWITCHED.lock().unwrap_or_else(PoisonError::into_inner);
    event.all_changed(|option| {
        switched.iter().any(|known| known == option)
            && argv.iter().any(|arg| {
                arg.strip_prefix(option)
                    .is_some_and(|value| value.starts_with('='))
            })
    })
}

fn mode_switch(event: &Event) -> bool {
    MODES_SWITCH.load(Ordering::Relaxed)
        && event.all_changed(|option| MODE_OPTIONS.contains(&option))
}

fn asked_change(event: &Event) -> bool {
    OPTIONS_ASKED.load(Ordering::Relaxed) && event.all_changed(|_| true)
}

fn coverage_switch(event: &Event) -> bool {
    event.changed.as_ref().is_some_and(|changed| {
        changed.names.iter().any(|option| option == COVERAGE_MODE)
            && changed
                .names
                .iter()
                .all(|option| COVERAGE_SWITCH.contains(&option.as_str()))
    })
}

fn changed_options(detail: &str) -> Option<Vec<&str>> {
    let mut list = [CHANGED_ONE, CHANGED_MANY]
        .iter()
        .find_map(|(head, tail)| detail.strip_prefix(head)?.strip_suffix(tail))?;
    let mut names = Vec::new();
    while !list.is_empty() {
        let (name, rest) = list.split_at(list.find([' ', ',']).unwrap_or(list.len()));
        if !name.starts_with("--") {
            return None;
        }
        names.push(name);
        list = match rest.strip_prefix(VALUES_START) {
            Some(values) => values.match_indices(VALUES_END).find_map(|(at, end)| {
                let inside = values.get(..at)?;
                VALUES_LAST
                    .iter()
                    .any(|last| inside.ends_with(last))
                    .then(|| next_option(values.get(at.saturating_add(end.len())..)?))?
            })?,
            None => next_option(rest)?,
        };
    }
    (!names.is_empty()).then_some(names)
}

fn next_option(rest: &str) -> Option<&str> {
    if rest.is_empty() {
        return Some(rest);
    }
    OPTION_SEPARATORS
        .iter()
        .find_map(|separator| rest.strip_prefix(separator))
        .filter(|next| next.starts_with("--"))
}

fn command_of(argv: &[String]) -> String {
    verb(argv).map_or_else(|| "bazel".to_owned(), |verb| format!("bazel {verb}"))
}

#[inline]
pub fn launched_by_shim(env_get: &dyn Fn(&str) -> Option<String>) -> bool {
    ["DX_SHIM", "BUILD_WORKSPACE_DIRECTORY"]
        .iter()
        .all(|name| env_get(name).is_some_and(|value| !value.is_empty()))
}

#[inline]
pub fn set_launched_by_shim(launched: bool) {
    SHIM_LAUNCHED.store(launched, Ordering::Relaxed);
}

#[inline]
#[must_use]
pub fn recorded() -> Vec<Loss> {
    LOSSES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

#[inline]
#[must_use]
pub fn exit_code(code: i32) -> i32 {
    if code == dx_error::EXIT_SUCCESS && recorded().iter().any(|loss| loss.fails) {
        dx_error::EXIT_FAILURE
    } else {
        code
    }
}
