use alloc::collections::{BTreeMap, BTreeSet};
use core::mem;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{MAX_IMPORT_DEPTH, flag_value, import_path, sets_flag, tokenize, unquote};
use dx_path::host::Os;

const MAX_CONFIG_DEPTH: usize = 32;

const NESTED_BAZEL_TAG: &str = "resources:nested_bazel";

const PRESET_RC: &str = ".dx/bazelrc";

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
    pub(super) fn is_user_startup(&self) -> bool {
        self.command == "startup" && self.config.is_none() && !self.preset
    }

    pub(super) fn is_startup_any(&self) -> bool {
        self.command == "startup"
    }
    pub(super) fn tokens(&self) -> &[String] {
        &self.tokens
    }

    pub(super) fn command(&self) -> &str {
        &self.command
    }

    pub(super) fn config(&self) -> Option<&str> {
        self.config.as_deref()
    }

    pub(super) fn is_user_test(&self) -> bool {
        self.command == "test"
            && !self.preset
            && self
                .config
                .as_deref()
                .is_none_or(|config| config == Os::host().as_str())
    }

    pub(super) fn source(&self) -> &Path {
        &self.source
    }

    pub(super) const fn number(&self) -> usize {
        self.number
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct StartupPaths {
    pub output_base: Option<PathBuf>,
    pub output_user_root: Option<PathBuf>,
}

impl StartupPaths {
    #[must_use]
    #[inline]
    pub const fn new(output_base: Option<PathBuf>, output_user_root: Option<PathBuf>) -> Self {
        Self {
            output_base,
            output_user_root,
        }
    }
}

fn levels(command: &str) -> &'static [&'static [&'static str]] {
    match command {
        "test" => &[&["common", "always"], &["build"], &["test"]],
        "coverage" => &[&["common", "always"], &["build"], &["test"], &["coverage"]],
        "run" => &[&["common", "always"], &["build"], &["run"]],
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
pub fn startup_output_paths(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    read_user_rc: bool,
    startup: &[String],
) -> StartupPaths {
    startup_output_paths_for_os(
        env_get,
        workspace,
        read_file,
        read_user_rc,
        startup,
        Os::host().as_str(),
    )
}

fn startup_output_paths_for_os(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    read_user_rc: bool,
    startup: &[String],
    host_os: &str,
) -> StartupPaths {
    let lines = load_rc(env_get, workspace, read_file, read_user_rc, startup);
    let mut tokens: Vec<&str> = Vec::new();
    for line in &lines {
        if line.command == "startup"
            && line
                .config
                .as_deref()
                .is_none_or(|config| config == host_os)
        {
            tokens.extend(line.tokens.iter().map(String::as_str));
        }
    }
    tokens.extend(startup.iter().map(String::as_str));
    let last = |name: &str| {
        let mut found: Option<&str> = None;
        for (index, token) in tokens.iter().enumerate() {
            if let Some(value) =
                flag_value(token, tokens.get(index.saturating_add(1)).copied(), name)
            {
                found = Some(value);
            }
        }
        found
            .filter(|value| !value.is_empty())
            .map(|value| workspace.join(value))
    };
    StartupPaths {
        output_base: last("--output_base"),
        output_user_root: last("--output_user_root"),
    }
}

#[must_use]
#[inline]
pub fn nested_bazel_selected(
    env_get: &dyn Fn(&str) -> Option<String>,
    workspace: &Path,
    read_file: &dyn Fn(&Path) -> Option<String>,
    read_user_rc: bool,
    startup: &[String],
    flags: &[String],
) -> bool {
    let lines = load_rc(env_get, workspace, read_file, read_user_rc, startup);
    let options = effective_options(&lines, "test", flags);
    let Some(filters) = last_value(&options, "--test_tag_filters") else {
        return true;
    };
    let nested = |tag: &str| tag == NESTED_BAZEL_TAG || tag.starts_with("resources:nested_bazel:");
    let tags = filters
        .split(',')
        .map(str::trim)
        .filter(|tag| !tag.is_empty());
    let (mut included, mut any_included) = (false, false);
    for tag in tags {
        if let Some(excluded) = tag.strip_prefix('-') {
            if nested(excluded) {
                return false;
            }
        } else {
            any_included = true;
            included |= nested(tag);
        }
    }
    included || !any_included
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

pub(super) fn effective_options(lines: &[Line], command: &str, flags: &[String]) -> Vec<String> {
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

pub(super) fn grouped(lines: &[Line]) -> BTreeMap<String, Vec<String>> {
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in lines {
        let class = if line.command == "always" {
            "common"
        } else {
            line.command.as_str()
        };
        let config = line
            .config
            .as_deref()
            .map_or_else(|| "-".to_owned(), |config| format!("+{config}"));
        let preset = (line.command == "startup").then(|| line.preset.to_string());
        let mut entry = String::new();
        for field in [&line.command, &config]
            .into_iter()
            .chain(preset.as_ref())
            .chain(&line.tokens)
        {
            entry.push_str(&field.len().to_string());
            entry.push(':');
            entry.push_str(field);
        }
        groups.entry(class.to_owned()).or_default().push(entry);
    }
    groups
}

pub(super) fn config_names(lines: &[Line]) -> Vec<String> {
    let names: BTreeSet<&str> = lines
        .iter()
        .filter_map(|line| line.config.as_deref())
        .collect();
    names.into_iter().map(str::to_owned).collect()
}

pub(super) fn config_options(lines: &[Line], command: &str, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    expand_config(lines, levels(command), name, &mut Vec::new(), &mut out);
    out
}

pub(super) fn any_line_sets(lines: &[Line], names: &[&str]) -> bool {
    lines.iter().any(|line| {
        line.tokens
            .iter()
            .any(|token| names.iter().any(|name| sets_flag(token, name)))
    })
}

pub(super) fn any_user_line_sets(lines: &[Line], names: &[&str]) -> bool {
    any_line_sets(
        &lines
            .iter()
            .filter(|line| !line.preset)
            .cloned()
            .collect::<Vec<_>>(),
        names,
    )
}

pub(super) fn any_unscoped_line_sets(lines: &[Line], names: &[&str]) -> bool {
    any_line_sets(
        &lines
            .iter()
            .filter(|line| line.config.is_none())
            .cloned()
            .collect::<Vec<_>>(),
        names,
    )
}

pub(super) fn last_disk_cache(options: &[String]) -> Option<&str> {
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
        files.extend(super::system_rc(env_get, Os::host()));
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
    let preset = in_preset || path == workspace.join(PRESET_RC);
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

pub(super) fn last_value<'opts>(options: &'opts [String], flag: &str) -> Option<&'opts str> {
    let mut value = None;
    for (index, option) in options.iter().enumerate() {
        let next = options.get(index.saturating_add(1)).map(String::as_str);
        if let Some(found) = flag_value(option, next, flag) {
            value = Some(found);
        }
    }
    value
}

#[cfg(test)]
#[path = "rc_sections_tests.rs"]
mod rc_sections_tests;
