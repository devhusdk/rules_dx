use core::mem;
use std::collections::HashSet;
use std::env;
use std::path::{Path, PathBuf};

use dx_process_core::shell::quote as shell_quote;
use serde_json::Value;

use super::WorktreeError;
use super::git;
use super::host::Host;
use super::ops::{self, AddRequest, Added, Released};
use super::pool::{HOLDER_ENV, Pool, Record, SESSION_ENV, Who};

const KEYWORDS: &[&str] = &[
    "do", "then", "else", "elif", "if", "while", "until", "!", "{",
];

const GIT_VALUES: &[&str] = &[
    "-C",
    "-c",
    "--git-dir",
    "--work-tree",
    "--namespace",
    "--exec-path",
    "--config-env",
    "--super-prefix",
];

const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh"];

const MAX_SHELL_DEPTH: usize = 4;

const DEPLOY_APPLY_ASK: &str = "dx deploy --apply publishes for real. Confirm with the user first.";

const SLOT_SWITCHING: &[&str] = &[
    "checkout", "switch", "reset", "rebase", "fetch", "pull", "stash", "commit",
];

const DX_MUTATING: &[&str] = &["build", "test", "check"];

/// The `MAIN_CHECKOUT_TIP` constant.
pub const MAIN_CHECKOUT_TIP: &str =
    "tip: tools/dx worktree add <branch> gives you an isolated slot";

/// The `Dialect` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Dialect {
    /// The `Claude` variant.
    Claude,
    /// The `Cursor` variant.
    Cursor,
    /// The `Gemini` variant.
    Gemini,
}

impl Dialect {
    const fn event(self) -> &'static str {
        match self {
            Self::Claude | Self::Cursor => "PreToolUse",
            Self::Gemini => "BeforeTool",
        }
    }

    /// The `of` function.
    #[inline]
    pub fn of(input: &Value) -> Self {
        if input.get("hook_event_name").and_then(Value::as_str) == Some("BeforeTool") {
            Self::Gemini
        } else if input.get("cursor_version").is_some() || input.get("conversation_id").is_some() {
            Self::Cursor
        } else {
            Self::Claude
        }
    }

    fn rewrite(self, updated: &Value) -> Value {
        let field = match self {
            Self::Claude | Self::Cursor => "updatedInput",
            Self::Gemini => "tool_input",
        };
        serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": self.event(),
                field: updated,
            }
        })
    }

    fn session(self, input: &Value) -> Option<String> {
        match self {
            Self::Claude => None,
            Self::Cursor | Self::Gemini => {
                field(input, "session_id").or_else(|| field(input, "conversation_id"))
            }
        }
    }
}

/// The `Kind` enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Kind {
    /// The `Bazel` variant.
    Bazel,
    /// The `Create` variant.
    Create,
    /// The `Guard` variant.
    Guard,
    /// The `Remove` variant.
    Remove,
    /// The `Stop` variant.
    Stop,
}

impl Kind {
    /// The `ALL` constant.
    pub const ALL: [Self; 5] = [
        Self::Create,
        Self::Remove,
        Self::Stop,
        Self::Guard,
        Self::Bazel,
    ];

    /// The `event` function.
    #[must_use]
    #[inline]
    pub const fn event(self) -> Option<&'static str> {
        match self {
            Self::Create => Some("WorktreeCreate"),
            Self::Remove => Some("WorktreeRemove"),
            Self::Stop => Some("SubagentStop"),
            Self::Guard => Some("PreToolUse"),
            Self::Bazel => None,
        }
    }

    /// The `from_word` function.
    #[must_use]
    #[inline]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }

    /// The `names` function.
    #[inline]
    pub fn names() -> String {
        Self::ALL.map(Self::word).join(", ")
    }

    /// The `word` function.
    #[must_use]
    #[inline]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Remove => "remove",
            Self::Stop => "stop",
            Self::Guard => "guard",
            Self::Bazel => "bazel",
        }
    }
}

struct Wrapper {
    positionals: usize,
    values: &'static [&'static str],
}

#[derive(Default)]
struct Commands {
    done: Vec<Vec<String>>,
    word: Option<String>,
    words: Vec<String>,
}

impl Commands {
    fn end_command(&mut self) {
        self.end_word();
        if !self.words.is_empty() {
            self.done.push(mem::take(&mut self.words));
        }
    }

    fn end_word(&mut self) {
        if let Some(word) = self.word.take() {
            self.words.push(word);
        }
    }

    fn mark(&mut self) {
        let _unused3 = self.word.get_or_insert_with(String::new);
    }

    fn push(&mut self, ch: char) {
        self.word.get_or_insert_with(String::new).push(ch);
    }
}

/// The `Guard` enum.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Guard {
    /// The `Allow` variant.
    Allow,
    /// The `Ask` variant.
    Ask(Value),
    /// The `Block` variant.
    Block(String),
    /// The `Rewrite` variant.
    Rewrite(Value),
}

/// The `LeaseLookup` type.
pub type LeaseLookup<'life_a> = &'life_a dyn Fn(&Path) -> Option<(PathBuf, Record)>;

impl Guard {
    fn with_context(self, dialect: Dialect, context: &str) -> Self {
        let (mut output, ask) = match self {
            Self::Block(_) => return self,
            Self::Allow => (
                serde_json::json!({ "hookSpecificOutput": { "hookEventName": dialect.event() } }),
                false,
            ),
            Self::Rewrite(output) => (output, false),
            Self::Ask(output) => (output, true),
        };
        if let Some(specific) = output
            .get_mut("hookSpecificOutput")
            .and_then(Value::as_object_mut)
        {
            let _unused6 = specific.insert(
                "additionalContext".to_owned(),
                Value::String(context.to_owned()),
            );
        }
        if ask {
            Self::Ask(output)
        } else {
            Self::Rewrite(output)
        }
    }
}

fn field(input: &Value, name: &str) -> Option<String> {
    input
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn missing(kind: Kind, field: &str) -> WorktreeError {
    WorktreeError::usage(
        "bad_hook_input",
        &format!(
            "hook input has no {field}; run dx worktree hook {} from the {} hook",
            kind.word(),
            kind.event().unwrap_or("agent")
        ),
    )
}

/// The `parse` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn parse(stdin: &str) -> Result<Value, WorktreeError> {
    serde_json::from_str(stdin).map_err(|error| {
        WorktreeError::usage(
            "bad_hook_input",
            &format!("hook input: {error}; pass the agent's hook JSON on stdin"),
        )
    })
}

/// The `cwd` function.
#[inline]
pub fn cwd(input: &Value) -> Option<PathBuf> {
    field(input, "cwd").map(PathBuf::from)
}

/// The `branch_for` function.
#[must_use]
#[inline]
pub fn branch_for(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    format!(
        "worktree-{}",
        cleaned.trim_matches(|ch| ch == '-' || ch == '.')
    )
}

fn free_branch(
    main: &Path,
    stem: &str,
    records: &[Record],
    checkouts: &[git::Checkout],
    remote: Option<&HashSet<String>>,
) -> String {
    let base = git::default_base(main).ok();
    (1usize..=usize::MAX)
        .map(|n| {
            if n == 1 {
                stem.to_owned()
            } else {
                format!("{stem}-{n}")
            }
        })
        .find(|candidate| {
            if ops::held_on(records, candidate).is_some()
                || checkouts
                    .iter()
                    .any(|checkout| checkout.branch.as_deref() == Some(candidate.as_str()))
            {
                return false;
            }
            if git::branch_exists(main, candidate) {
                return base
                    .as_deref()
                    .is_none_or(|parent| !git::branch_behind(main, candidate, parent));
            }
            let on_origin = remote.map_or_else(
                || git::ref_exists(main, &format!("origin/{candidate}")),
                |set| set.contains(candidate),
            );
            !on_origin
        })
        .unwrap_or_else(|| stem.to_owned())
}

fn recycle_gone(pool: &Pool, host: &dyn Host, who: &Who) -> Vec<u32> {
    let Some(session) = who.session.as_deref() else {
        return Vec::new();
    };
    let mut freed = Vec::new();
    for record in pool.records() {
        let agent = record
            .branch
            .as_deref()
            .is_some_and(|branch| branch.starts_with("worktree-"));
        if record.held
            && agent
            && record.session.as_deref() == Some(session)
            && !ops::holder_alive(host, &record)
            && ops::release_lease(
                pool,
                host,
                &Who {
                    agent: record.agent.clone(),
                    ..who.clone()
                },
                &record,
            )
            .is_ok()
        {
            freed.push(record.slot);
        }
    }
    freed
}

/// The `create` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn create(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    input: &Value,
) -> Result<Added, WorktreeError> {
    let name = field(input, "name").ok_or_else(|| missing(Kind::Create, "name"))?;
    let freed = recycle_gone(pool, host, who);
    let warnings = ops::refresh(pool, host)?;
    let stem = branch_for(&name);
    ops::check_branch(pool, &stem)?;
    let has_origin = git::succeeds(&pool.main, &["remote", "get-url", "origin"]);
    let fetched = !warnings.iter().any(|w| w.code == "fetch_failed");
    let remote = if has_origin && fetched {
        let heads = git::remote_heads(&pool.main, &stem, &|| host.interrupted()).ok();
        if heads.is_none()
            && let Some(signo) = host.interrupted()
        {
            return Err(WorktreeError::stopped(signo));
        }
        heads
    } else {
        None
    };
    let lock = pool.lock()?;
    let _unused1 = pool.forget_missing();
    let records = pool.records();
    let checkouts = pool.checkouts()?;
    let branch = free_branch(&pool.main, &stem, &records, &checkouts, remote.as_ref());
    let owner = Who {
        agent: Some(branch.clone()),
        ..who.clone()
    };
    let request = AddRequest {
        branch,
        create: None,
        force: false,
        unclaimed: true,
    };
    ops::lease_locked(pool, host, &owner, &request, &freed, warnings, lock)
}

/// The `remove` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn remove(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    input: &Value,
) -> Result<Option<Released>, WorktreeError> {
    let path = field(input, "worktree_path")
        .map(PathBuf::from)
        .ok_or_else(|| missing(Kind::Remove, "worktree_path"))?;
    let Some(slot) = pool.slot_of(&path) else {
        return Ok(None);
    };
    let owner = Who {
        agent: pool.record(slot).and_then(|record| record.agent),
        ..who.clone()
    };
    let released = ops::release(pool, host, &owner, &path, false)?;
    Ok(Some(released))
}

/// The `ignored` function.
#[must_use]
#[inline]
pub fn ignored(kind: Kind, input: &Value) -> bool {
    kind == Kind::Stop
        && field(input, "agent_id").is_none()
        && Dialect::of(input) != Dialect::Claude
}

/// The `stop` function.
///
/// # Errors
/// Returns an error when the operation fails.
#[inline]
pub fn stop(
    pool: &Pool,
    host: &dyn Host,
    who: &Who,
    input: &Value,
) -> Result<Vec<u32>, WorktreeError> {
    if ignored(Kind::Stop, input) {
        return Ok(Vec::new());
    }
    let agent = field(input, "agent_id").ok_or_else(|| missing(Kind::Stop, "agent_id"))?;
    let session = who.session.clone().or_else(|| field(input, "session_id"));
    let lock = pool.lock()?;
    let mut marked = Vec::new();
    for mut record in pool.records() {
        if record.held
            && !record.health.gone
            && record.session == session
            && record.agent.as_deref() == Some(agent.as_str())
        {
            record.health.gone = true;
            record.stopped_at = Some(host.now());
            pool.write(&record)?;
            marked.push(record.slot);
        }
    }
    drop(lock);
    for slot in &marked {
        let _unused2 = ops::stop_server(host, &pool.slot_path(*slot));
    }
    Ok(marked)
}

fn base(word: &str) -> &str {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    name.strip_suffix(".exe").unwrap_or(name)
}

fn is_git(word: &str) -> bool {
    base(word) == "git"
}

fn wrapper_values(word: &str) -> Option<Wrapper> {
    let plain = |values: &'static [&'static str]| {
        Some(Wrapper {
            positionals: 0,
            values,
        })
    };
    match base(word) {
        "timeout" => Some(Wrapper {
            positionals: 1,
            values: &["-s", "-k", "--signal", "--kill-after"],
        }),
        "nice" => plain(&["-n", "--adjustment"]),
        "stdbuf" => plain(&["-i", "-o", "-e", "--input", "--output", "--error"]),
        "setsid" => plain(&[]),
        "ionice" => plain(&["-c", "-n", "-p", "-P", "-u", "--class", "--classdata"]),
        other => prefix_command_values(other).and_then(plain),
    }
}

fn prefix_command_values(word: &str) -> Option<&'static [&'static str]> {
    match word {
        "env" => Some(&["-u", "-C", "-S", "--unset", "--chdir", "--split-string"]),
        "command" | "nohup" | "time" => Some(&[]),
        "exec" => Some(&["-a"]),
        "sudo" => Some(&[
            "-u",
            "-g",
            "-h",
            "-p",
            "-C",
            "-D",
            "-r",
            "-t",
            "-U",
            "-T",
            "--user",
            "--group",
            "--host",
            "--prompt",
            "--close-from",
            "--chdir",
            "--role",
            "--type",
            "--other-user",
            "--command-timeout",
        ]),
        "xargs" => Some(&[
            "-a",
            "-d",
            "-E",
            "-I",
            "-L",
            "-n",
            "-P",
            "-s",
            "--arg-file",
            "--delimiter",
            "--max-args",
            "--max-procs",
            "--max-chars",
        ]),
        _ => None,
    }
}

fn program<'life_a>(words: &'life_a [&'life_a str]) -> &'life_a [&'life_a str] {
    let mut i = 0;
    while let Some(word) = words.get(i) {
        if KEYWORDS.contains(word) || (word.contains('=') && !word.starts_with('-')) {
            i = i.saturating_add(1);
            continue;
        }
        let Some(Wrapper {
            values,
            positionals,
        }) = wrapper_values(word)
        else {
            break;
        };
        i = i.saturating_add(1);
        while let Some(option) = words.get(i) {
            if *option == "--" {
                i = i.saturating_add(1);
                break;
            }
            if option.starts_with('-') && option.len() > 1 {
                i = i.saturating_add(if values.contains(option) { 2 } else { 1 });
            } else if option.contains('=') {
                i = i.saturating_add(1);
            } else {
                break;
            }
        }
        for _ in 0..positionals {
            if words.get(i).is_some_and(|arg| !arg.starts_with('-')) {
                i = i.saturating_add(1);
            }
        }
    }
    words.get(i..).unwrap_or_default()
}

fn skip_heredoc(chars: &[char], mut i: usize, tag: &str, strip: bool) -> usize {
    while i < chars.len() {
        let start = i;
        while chars.get(i).is_some_and(|ch| *ch != '\n') {
            i = i.saturating_add(1);
        }
        let line: String = chars.get(start..i).unwrap_or_default().iter().collect();
        i = i.saturating_add(1).min(chars.len());
        let text = if strip {
            line.trim_start_matches('\t')
        } else {
            &line
        };
        if text == tag {
            break;
        }
    }
    i
}

fn closing_paren(chars: &[char], open: usize) -> usize {
    let mut depth = 0usize;
    for (i, ch) in chars.iter().enumerate().skip(open) {
        match *ch {
            '(' => depth = depth.saturating_add(1),
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    chars.len()
}

fn substitution(chars: &[char], i: usize, cmds: &mut Commands) -> Option<usize> {
    match *chars.get(i)? {
        '$' if chars.get(i.saturating_add(1)) == Some(&'(')
            && chars.get(i.saturating_add(2)) == Some(&'(') =>
        {
            Some(closing_paren(chars, i.saturating_add(1)).saturating_add(1))
        }
        '$' if chars.get(i.saturating_add(1)) == Some(&'(') => {
            let close = closing_paren(chars, i.saturating_add(1));
            let inner: String = chars
                .get(i.saturating_add(2)..close.max(i.saturating_add(2)))
                .unwrap_or_default()
                .iter()
                .collect();
            cmds.done.extend(commands(&inner));
            Some(close.saturating_add(1))
        }
        '`' => {
            let mut close = i.saturating_add(1);
            while let Some(&ch) = chars.get(close)
                && ch != '`'
            {
                if ch == '\\' {
                    close = close.saturating_add(1);
                }
                close = close.saturating_add(1);
            }
            let end = close.min(chars.len());
            let inner: String = chars
                .get(i.saturating_add(1)..end)
                .unwrap_or_default()
                .iter()
                .collect();
            cmds.done.extend(commands(&inner));
            Some(end.saturating_add(1))
        }
        _ => None,
    }
}

fn single_quoted(chars: &[char], mut i: usize, cmds: &mut Commands) -> usize {
    cmds.mark();
    i = i.saturating_add(1);
    while let Some(&query) = chars.get(i)
        && query != '\''
    {
        cmds.push(query);
        i = i.saturating_add(1);
    }
    i
}

fn double_quoted(chars: &[char], mut i: usize, cmds: &mut Commands) -> usize {
    cmds.mark();
    i = i.saturating_add(1);
    while let Some(&query) = chars.get(i)
        && query != '"'
    {
        if let Some(next) = substitution(chars, i, cmds) {
            i = next;
            continue;
        }
        let pushed = if query == '\\'
            && let Some(&escaped) = chars.get(i.saturating_add(1))
        {
            i = i.saturating_add(1);
            escaped
        } else {
            query
        };
        cmds.push(pushed);
        i = i.saturating_add(1);
    }
    i
}

fn heredoc(chars: &[char], mut i: usize) -> (usize, Option<(String, bool)>) {
    i = i.saturating_add(2);
    let strip = chars.get(i) == Some(&'-');
    if strip {
        i = i.saturating_add(1);
    }
    while chars.get(i).is_some_and(|ch| *ch == ' ' || *ch == '\t') {
        i = i.saturating_add(1);
    }
    let mut tag = String::new();
    while let Some(&item) = chars.get(i) {
        match item {
            '\'' | '"' | '\\' => {}
            _ if item.is_whitespace() || ";&|()<>".contains(item) => break,
            _ => tag.push(item),
        }
        i = i.saturating_add(1);
    }
    let pending = (!tag.is_empty()).then_some((tag, strip));
    (i, pending)
}

fn commands(script: &str) -> Vec<Vec<String>> {
    let chars: Vec<char> = script.chars().collect();
    let mut cmds = Commands::default();
    let mut pending: Vec<(String, bool)> = Vec::new();
    let mut i = 0;
    while let Some(&ch) = chars.get(i) {
        if let Some(next) = substitution(&chars, i, &mut cmds) {
            i = next;
            continue;
        }
        match ch {
            '\'' => i = single_quoted(&chars, i, &mut cmds),
            '"' => i = double_quoted(&chars, i, &mut cmds),
            '\\' => {
                if let Some(&escaped) = chars.get(i.saturating_add(1)) {
                    i = i.saturating_add(1);
                    if escaped != '\n' {
                        cmds.push(escaped);
                    }
                }
            }
            '#' if cmds.word.is_none() => {
                while chars.get(i).is_some_and(|query| *query != '\n') {
                    i = i.saturating_add(1);
                }
                continue;
            }
            '<' if chars.get(i.saturating_add(1)) == Some(&'<')
                && chars.get(i.saturating_add(2)) == Some(&'<') =>
            {
                cmds.end_word();
                i = i.saturating_add(3);
                continue;
            }
            '<' if chars.get(i.saturating_add(1)) == Some(&'<') => {
                cmds.end_word();
                let (next, tag) = heredoc(&chars, i);
                i = next;
                pending.extend(tag);
                continue;
            }
            '\n' => {
                cmds.end_command();
                i = i.saturating_add(1);
                for (tag, strip) in mem::take(&mut pending) {
                    i = skip_heredoc(&chars, i, &tag, strip);
                }
                continue;
            }
            ';' | '&' | '|' | '(' | ')' => cmds.end_command(),
            _ if ch.is_whitespace() => cmds.end_word(),
            _ => cmds.push(ch),
        }
        i = i.saturating_add(1);
    }
    cmds.end_command();
    cmds.done
}

fn segments(script: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    collect_segments(script, 0, &mut out);
    out
}

fn collect_segments(script: &str, depth: usize, out: &mut Vec<Vec<String>>) {
    for segment in commands(script) {
        let words: Vec<&str> = segment.iter().map(String::as_str).collect();
        let tail = program(&words);
        let Some(first) = tail.first() else {
            continue;
        };
        out.push(tail.iter().map(|word| (*word).to_owned()).collect());
        if depth < MAX_SHELL_DEPTH
            && SHELLS.contains(&base(first))
            && let Some(inner) = tail.get(1..).and_then(shell_script)
        {
            collect_segments(inner, depth.saturating_add(1), out);
        }
    }
}

fn shell_script<'life_a>(args: &[&'life_a str]) -> Option<&'life_a str> {
    let mut command = false;
    let mut rest = args.iter();
    while let Some(&word) = rest.next() {
        if word == "--" || word == "-" {
            return rest.next().copied().filter(|_| command);
        }
        match word {
            "--rcfile" | "--init-file" => {
                let _unused4 = rest.next();
            }
            _ if word.starts_with("--") => {}
            _ if word.starts_with(['-', '+']) => {
                command |= word.contains('c');
                for _ in word.matches(['o', 'O']) {
                    let _unused5 = rest.next();
                }
            }
            _ => return command.then_some(word),
        }
    }
    None
}

fn runs_dx(command: &str) -> bool {
    segments(command).iter().any(|segment| {
        let Some((first, rest)) = segment.split_first() else {
            return false;
        };
        match base(first) {
            "dx" | "dx.cmd" | "dx.exe" => true,
            "bazel" | "bazelisk" => rest.iter().any(|word| word.ends_with(":dx")),
            _ => false,
        }
    })
}

fn deploys_with_apply(command: &str) -> bool {
    segments(command).iter().any(|segment| {
        let Some((first, rest)) = segment.split_first() else {
            return false;
        };
        if !matches!(base(first), "dx" | "dx.cmd" | "dx.exe") {
            return false;
        }
        let words: Vec<&str> = rest
            .iter()
            .map(String::as_str)
            .take_while(|word| *word != "--")
            .collect();
        words.contains(&"--apply") && words.iter().find(|w| !w.starts_with('-')) == Some(&"deploy")
    })
}

fn deploy_apply_deny(command: &str) -> String {
    let dry_run = command
        .split_whitespace()
        .filter(|word| *word != "--apply")
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "dx: `dx deploy --apply` publishes for real and needs a human or CI. Dry run with `{dry_run}` instead."
    )
}

fn main_checkout_tip(input: &Value) -> Option<&'static str> {
    let command = input
        .get("tool_input")
        .and_then(|tool| tool.get("command"))
        .and_then(Value::as_str)?;
    switching_dirs(command, cwd(input))
        .iter()
        .any(|dir| super::pool::in_main_checkout(dir))
        .then_some(MAIN_CHECKOUT_TIP)
}

/// The `guard` function.
#[inline]
pub fn guard(input: &Value, who: &Who, lease: LeaseLookup<'_>) -> Guard {
    guard_with(input, who, lease, &|name| env::var(name).ok())
}

/// The `guard_with` function.
#[inline]
pub fn guard_with(
    input: &Value,
    who: &Who,
    lease: LeaseLookup<'_>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> Guard {
    let guard = decide(input, who, lease, env_get);
    match main_checkout_tip(input) {
        Some(tip) => guard.with_context(Dialect::of(input), tip),
        None => guard,
    }
}

fn decide(
    input: &Value,
    who: &Who,
    lease: LeaseLookup<'_>,
    env_get: &dyn Fn(&str) -> Option<String>,
) -> Guard {
    if let Some(line) = blocked(input) {
        return Guard::Block(line);
    }
    if let Some(line) = foreign_slot(input, who, lease) {
        return Guard::Block(line);
    }
    let Some(tool) = input.get("tool_input").and_then(Value::as_object) else {
        return Guard::Allow;
    };
    let Some(command) = tool.get("command").and_then(Value::as_str) else {
        return Guard::Allow;
    };
    let dialect = Dialect::of(input);
    let deploy = deploys_with_apply(command);
    if deploy && (dialect != Dialect::Claude || codex_thread(env_get).is_some()) {
        return Guard::Block(deploy_apply_deny(command));
    }
    let mut exports = Vec::new();
    if let Some(session) = dialect.session(input)
        && runs_dx(command)
    {
        exports.push(format!("export {SESSION_ENV}={}", shell_quote(&session)));
    }
    let codex_thread = codex_thread(env_get);
    let subagent_thread = field(input, "session_id").filter(|id| {
        dialect == Dialect::Claude && codex_thread.as_deref().is_some_and(|item| item != id)
    });
    if let Some(agent) = field(input, "agent_id").or(subagent_thread)
        && runs_dx(command)
    {
        exports.push(format!("export {HOLDER_ENV}={}", shell_quote(&agent)));
    }
    if exports.is_empty() && !deploy {
        return Guard::Allow;
    }
    let mut updated = tool.clone();
    let _unused7 = updated.insert(
        "command".to_owned(),
        Value::String(format!("{}\n{command}", exports.join("\n"))),
    );
    if deploy {
        let mut specific = serde_json::json!({
            "hookEventName": "PreToolUse",
            "permissionDecision": "ask",
            "permissionDecisionReason": DEPLOY_APPLY_ASK,
        });
        if !exports.is_empty()
            && let Some(object) = specific.as_object_mut()
        {
            let _unused8 = object.insert("updatedInput".to_owned(), Value::Object(updated));
        }
        return Guard::Ask(serde_json::json!({ "hookSpecificOutput": specific }));
    }
    Guard::Rewrite(dialect.rewrite(&Value::Object(updated)))
}

fn codex_thread(env_get: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    env_get("CODEX_THREAD_ID").filter(|id| !id.is_empty())
}

fn foreign_slot(input: &Value, who: &Who, lease: LeaseLookup<'_>) -> Option<String> {
    let command = input
        .get("tool_input")
        .and_then(|tool| tool.get("command"))
        .and_then(Value::as_str)?;
    let dirs = switching_dirs(command, cwd(input));
    if dirs.is_empty() {
        return None;
    }
    let caller = Who {
        agent: field(input, "agent_id"),
        pid: who.pid,
        session: who.session.clone().or_else(|| field(input, "session_id")),
    };
    dirs.iter().find_map(|dir| {
        let (path, record) = lease(dir)?;
        record.refuses(&caller).then(|| {
            format!(
                "{} is leased to {}; run dx worktree add <branch> for your own slot",
                path.display(),
                record.holder(true).unwrap_or_default()
            )
        })
    })
}

fn switching_dirs(command: &str, start: Option<PathBuf>) -> Vec<PathBuf> {
    let mut current = start;
    let mut found = Vec::new();
    for segment in segments(command) {
        let Some((first, tail)) = segment.split_first() else {
            continue;
        };
        let words: Vec<&str> = tail.iter().map(String::as_str).collect();
        if base(first) == "cd" {
            let target = words
                .iter()
                .copied()
                .find(|word| !matches!(*word, "--" | "-L" | "-P" | "-e" | "-@"));
            current = target.and_then(|path| move_to(current.as_deref(), path));
            continue;
        }
        match base(first) {
            "bazel" | "bazelisk" => {
                found.extend(current.clone());
                continue;
            }
            "dx" | "dx.cmd" | "dx.exe" => {
                let sub = words.iter().copied().find(|word| !word.starts_with('-'));
                if sub.is_some_and(|name| DX_MUTATING.contains(&name)) {
                    found.extend(current.clone());
                }
                continue;
            }
            _ => {}
        }
        if !is_git(first) {
            continue;
        }
        let mut dir = current.clone();
        let mut rest = words.iter().copied();
        while let Some(option) = rest.next() {
            if option == "-C" {
                dir = rest.next().and_then(|value| move_to(dir.as_deref(), value));
            } else if option == "--git-dir"
                || option == "--work-tree"
                || option.starts_with("--git-dir=")
                || option.starts_with("--work-tree=")
            {
                dir = None;
                if !option.contains('=') {
                    let _unused9 = rest.next();
                }
            } else if GIT_VALUES.contains(&option) {
                let _unused10 = rest.next();
            } else if option.starts_with('-') {
            } else {
                if SLOT_SWITCHING.contains(&option) {
                    found.extend(dir);
                }
                break;
            }
        }
    }
    found
}

fn move_to(from: Option<&Path>, target: &str) -> Option<PathBuf> {
    if target == "-" || target.starts_with('~') || target.contains(['$', '`']) {
        return None;
    }
    Some(from?.join(target))
}

fn blocked(input: &Value) -> Option<String> {
    let command = input
        .get("tool_input")
        .and_then(|tool| tool.get("command"))
        .and_then(Value::as_str)?;
    for segment in segments(command) {
        let Some((first, tail)) = segment.split_first() else {
            continue;
        };
        let words: Vec<&str> = tail.iter().map(String::as_str).collect();
        if !is_git(first) {
            continue;
        }
        let mut rest = words.iter().copied();
        let mut next = rest.next();
        while let Some(option) = next {
            if GIT_VALUES.contains(&option) {
                let _unused11 = rest.next();
                next = rest.next();
            } else if option.starts_with('-') {
                next = rest.next();
            } else {
                break;
            }
        }
        if next != Some("worktree") {
            continue;
        }
        match rest.next() {
            Some("add") => {
                return Some(
                    "dx: use `dx worktree add <branch>` instead of `git worktree add`".to_owned(),
                );
            }
            Some("remove" | "prune") => {
                return Some(
                    "dx: use `dx worktree release` instead of `git worktree remove|prune`"
                        .to_owned(),
                );
            }
            _ => {}
        }
    }
    None
}
