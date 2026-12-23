#![forbid(unsafe_code)]

extern crate alloc;

use alloc::collections::BTreeSet;
use core::mem;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use dx_path::host::Os;
use dx_path::state::{PRESET, USER_BAZELRC};

pub const MAX_IMPORT_DEPTH: usize = 16;

pub const REGISTRY_FLAG: &str = "--registry";

pub const CENTRAL_REGISTRY_LINE: &str = "common --registry=https://bcr.bazel.build";

const MAX_CONFIG_DEPTH: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    command: String,
    config: Option<String>,
    number: usize,
    preset: bool,
    source: PathBuf,
    tokens: Vec<String>,
}

impl Line {
    #[must_use]
    #[inline]
    pub fn is_user_startup(&self) -> bool {
        self.command == "startup" && self.config.is_none() && !self.preset
    }

    #[must_use]
    #[inline]
    pub fn is_startup_any(&self) -> bool {
        self.command == "startup"
    }

    #[must_use]
    #[inline]
    pub fn command(&self) -> &str {
        &self.command
    }

    #[must_use]
    #[inline]
    pub fn config(&self) -> Option<&str> {
        self.config.as_deref()
    }

    #[must_use]
    #[inline]
    pub fn tokens(&self) -> &[String] {
        &self.tokens
    }

    #[must_use]
    #[inline]
    pub fn is_user_test(&self) -> bool {
        self.command == "test"
            && !self.preset
            && self
                .config
                .as_deref()
                .is_none_or(|config| config == Os::host().as_str())
    }

    #[must_use]
    #[inline]
    pub fn source(&self) -> &Path {
        &self.source
    }

    #[must_use]
    #[inline]
    pub const fn number(&self) -> usize {
        self.number
    }
}

fn levels(command: &str) -> &'static [&'static [&'static str]] {
    match command {
        "test" => &[&["common", "always"], &["build"], &["test"]],
        "coverage" => &[&["common", "always"], &["build"], &["test"], &["coverage"]],
        "run" => &[&["common", "always"], &["build"], &["run"]],
        "mod" => &[&["common", "always"], &["mod"]],
        _ => &[&["common", "always"], &["build"]],
    }
}

fn logical_lines(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut joined = String::new();
    let mut start = None;
    for (index, chunk) in text.split_inclusive('\n').enumerate() {
        let first = *start.get_or_insert_with(|| index.saturating_add(1));
        if let Some(head) = chunk
            .strip_suffix("\\\n")
            .or_else(|| chunk.strip_suffix("\\\r\n"))
        {
            joined.push_str(head);
            continue;
        }
        let body = chunk
            .strip_suffix('\n')
            .map_or(chunk, |line| line.strip_suffix('\r').unwrap_or(line));
        joined.push_str(body);
        let line = strip_comment(&mem::take(&mut joined));
        start = None;
        if !line.is_empty() {
            out.push((first, line));
        }
    }
    let line = strip_comment(&joined);
    if let Some(first) = start.filter(|_| !line.is_empty()) {
        out.push((first, line));
    }
    out
}

fn strip_comment(line: &str) -> String {
    let mut quote: Option<char> = None;
    let mut end = line.len();
    for (at, ch) in line.char_indices() {
        match quote {
            Some(open) if ch == open => quote = None,
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch == '#' => {
                end = at;
                break;
            }
            Some(_) | None => {}
        }
    }
    line.get(..end).unwrap_or(line).trim().to_owned()
}

#[must_use]
#[inline]
pub fn load_rc(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    read_user_rc: bool,
    startup: &[String],
) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut seen = HashSet::new();
    for path in rc_files(env_get, workspace, read_user_rc, startup) {
        load(&path, workspace, read_file, false, &mut seen, 0, &mut lines);
    }
    lines
}

#[must_use]
#[inline]
pub fn own_rc(
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    git_ignores: &dyn Fn(&Path) -> bool,
) -> Vec<Line> {
    let root_rc = workspace.join(".bazelrc");
    let read_own = |path: &Path| {
        let own = path == root_rc
            || (path.starts_with(workspace)
                && path.file_name() != Some(OsStr::new(USER_BAZELRC))
                && !git_ignores(path));
        own.then(|| read_file(path)).flatten()
    };
    load_rc(&|_| None, workspace, &read_own, false, &[])
}

#[must_use]
#[inline]
pub fn effective_options(lines: &[Line], command: &str, flags: &[String]) -> Vec<String> {
    let levels = levels(command);
    let mut out = Vec::new();
    let mut stack = Vec::new();
    expand(lines, levels, None, &mut stack, &mut out);
    if platform_config_enabled(&out) {
        expand_config(lines, levels, Os::host().as_str(), &mut stack, &mut out);
    }
    expand_tokens(lines, levels, flags, &mut stack, &mut out);
    out
}

#[must_use]
#[inline]
pub fn config_names(lines: &[Line]) -> Vec<String> {
    let names: BTreeSet<&str> = lines
        .iter()
        .filter_map(|line| line.config.as_deref())
        .collect();
    names.into_iter().map(str::to_owned).collect()
}

#[must_use]
#[inline]
pub fn config_options(lines: &[Line], command: &str, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    expand_config(lines, levels(command), name, &mut Vec::new(), &mut out);
    out
}

#[must_use]
#[inline]
pub fn any_line_sets(lines: &[Line], names: &[&str]) -> bool {
    lines.iter().any(|line| {
        line.tokens
            .iter()
            .any(|token| names.iter().any(|name| sets_flag(token, name)))
    })
}

#[must_use]
#[inline]
pub fn any_user_line_sets(lines: &[Line], names: &[&str]) -> bool {
    any_line_sets(
        &lines
            .iter()
            .filter(|line| !line.preset)
            .cloned()
            .collect::<Vec<_>>(),
        names,
    )
}

#[must_use]
#[inline]
pub fn any_unscoped_line_sets(lines: &[Line], names: &[&str]) -> bool {
    any_line_sets(
        &lines
            .iter()
            .filter(|line| line.config.is_none())
            .cloned()
            .collect::<Vec<_>>(),
        names,
    )
}

#[must_use]
#[inline]
pub fn last_disk_cache(options: &[String]) -> Option<&str> {
    let mut winner = None;
    for (index, option) in options.iter().enumerate() {
        let next = options.get(index.saturating_add(1)).map(String::as_str);
        match (
            sets_flag(option, "--nodisk_cache"),
            sets_flag(option, "--disk_cache"),
        ) {
            (true, _) => winner = None,
            (false, true) => {
                winner = flag_value(option, next, "--disk_cache").filter(|value| !value.is_empty());
            }
            (false, false) => {}
        }
    }
    winner
}

fn rc_files(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_user_rc: bool,
    startup: &[String],
) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if read_user_rc {
        files.extend(system_rc(env_get, Os::host()));
    }
    files.push(workspace.join(".bazelrc"));
    if read_user_rc {
        if let Some(home) = dx_host_env::home_path_with(env_get) {
            files.push(home.join(".bazelrc"));
        }
        files.extend(explicit_rc_files(env_get, startup));
    }
    files
}

#[must_use]
#[inline]
pub fn explicit_rc_files(
    env_get: &dyn Fn(&str) -> Option<String>,
    startup: &[String],
) -> Vec<PathBuf> {
    let env_paths = env_get("BAZELRC")
        .unwrap_or_default()
        .split(',')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut flag_paths = Vec::new();
    let mut index = 0;
    while index < startup.len() {
        let Some(option) = startup.get(index).map(String::as_str) else {
            break;
        };
        if let Some(path) = option.strip_prefix("--bazelrc=") {
            flag_paths.push(path.to_owned());
        } else {
            let separate = if option == "--bazelrc" {
                startup.get(index.saturating_add(1))
            } else {
                None
            };
            if let Some(path) = separate {
                flag_paths.push(path.clone());
                index = index.saturating_add(1);
            }
        }
        index = index.saturating_add(1);
    }
    env_paths
        .iter()
        .chain(flag_paths.iter())
        .map(String::as_str)
        .take_while(|path| *path != "/dev/null")
        .map(PathBuf::from)
        .collect()
}

fn load(
    path: &Path,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    in_preset: bool,
    seen: &mut HashSet<PathBuf>,
    depth: usize,
    lines: &mut Vec<Line>,
) {
    if depth > MAX_IMPORT_DEPTH || !seen.insert(path.to_path_buf()) {
        return;
    }
    let preset = in_preset || path == workspace.join(PRESET);
    let Some(text) = read_file(path) else {
        return;
    };
    for (number, logical) in logical_lines(&text) {
        let line = logical.as_str();
        let words = tokenize(line);
        let Some((head, tail)) = words.split_first() else {
            continue;
        };
        let first = head.as_str();
        if matches!(first, "import" | "try-import") {
            let rest = line.get(first.len()..).unwrap_or_default().trim();
            let target = import_path(unquote(rest), workspace);
            load(
                &target,
                workspace,
                read_file,
                preset,
                seen,
                depth.saturating_add(1),
                lines,
            );
            continue;
        }
        let (command, config) = match first.split_once(':') {
            Some((command, config)) => (command, Some(config.to_owned())),
            None => (first, None),
        };
        lines.push(Line {
            command: command.to_owned(),
            config,
            number,
            preset,
            source: path.to_path_buf(),
            tokens: tail.to_vec(),
        });
    }
}

fn expand(
    lines: &[Line],
    levels: &[&[&str]],
    config: Option<&str>,
    stack: &mut Vec<String>,
    out: &mut Vec<String>,
) {
    for level in levels {
        for line in lines {
            if level.contains(&line.command.as_str()) && line.config.as_deref() == config {
                expand_tokens(lines, levels, &line.tokens, stack, out);
            }
        }
    }
}

fn expand_config(
    lines: &[Line],
    levels: &[&[&str]],
    name: &str,
    stack: &mut Vec<String>,
    out: &mut Vec<String>,
) {
    if stack.len() >= MAX_CONFIG_DEPTH || stack.iter().any(|open| open == name) {
        return;
    }
    stack.push(name.to_owned());
    expand(lines, levels, Some(name), stack, out);
    drop(stack.pop());
}

fn expand_tokens(
    lines: &[Line],
    levels: &[&[&str]],
    tokens: &[String],
    stack: &mut Vec<String>,
    out: &mut Vec<String>,
) {
    let mut index = 0;
    while index < tokens.len() {
        let Some(token) = tokens.get(index).map(String::as_str) else {
            break;
        };
        if let Some(name) = token.strip_prefix("--config=") {
            expand_config(lines, levels, name, stack, out);
        } else if token == "--config" {
            if let Some(name) = tokens.get(index.saturating_add(1)) {
                expand_config(lines, levels, name, stack, out);
                index = index.saturating_add(1);
            }
        } else {
            out.push(token.to_owned());
        }
        index = index.saturating_add(1);
    }
}

fn platform_config_enabled(options: &[String]) -> bool {
    let mut enabled = false;
    for option in options {
        if option == "--enable_platform_specific_config" {
            enabled = true;
        } else if option == "--noenable_platform_specific_config" {
            enabled = false;
        } else {
            enabled = option
                .strip_prefix("--enable_platform_specific_config=")
                .map_or(enabled, |value| match value.to_ascii_lowercase().as_str() {
                    "true" | "yes" | "t" | "y" | "1" => true,
                    "false" | "no" | "f" | "n" | "0" => false,
                    _ => enabled,
                });
        }
    }
    enabled
}

#[must_use]
#[inline]
pub fn flag_value<'text>(
    flag: &'text str,
    next: Option<&'text str>,
    name: &str,
) -> Option<&'text str> {
    match flag.strip_prefix(name)? {
        "" => next,
        rest => rest.strip_prefix('='),
    }
}

#[must_use]
#[inline]
pub fn sets_flag(flag: &str, name: &str) -> bool {
    flag.strip_prefix(name)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
}

#[must_use]
#[inline]
pub fn system_rc(env_get: &dyn Fn(&str) -> Option<String>, os: Os) -> Option<PathBuf> {
    match os {
        Os::Windows => env_get("ProgramData")
            .filter(|value| !value.is_empty())
            .map(|data| PathBuf::from(data).join("bazel.bazelrc")),
        _ => Some(PathBuf::from("/etc/bazel.bazelrc")),
    }
}

#[must_use]
#[inline]
pub fn tokenize(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    for ch in line.chars() {
        match quote {
            Some(open) if ch == open => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                in_token = true;
            }
            None if ch.is_whitespace() => {
                if in_token {
                    tokens.push(mem::take(&mut current));
                    in_token = false;
                }
            }
            None => {
                current.push(ch);
                in_token = true;
            }
        }
    }
    if in_token {
        tokens.push(current);
    }
    tokens
}

#[must_use]
#[inline]
pub fn unquote(token: &str) -> &str {
    token
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .or_else(|| {
            let inner = token.strip_prefix('\'')?;
            inner.strip_suffix('\'')
        })
        .unwrap_or(token)
}

#[must_use]
#[inline]
pub fn import_path(raw: &str, workspace: &Path) -> PathBuf {
    let relative = match raw.strip_prefix("%workspace%") {
        Some(rest) => rest,
        None if Path::new(raw).has_root() => return PathBuf::from(raw),
        None => raw,
    };
    let mut path = workspace.to_path_buf();
    path.extend(relative.split(['/', '\\']).filter(|part| !part.is_empty()));
    path
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod lib_tests;
