use crate::session::Outcome;
use core::mem;
use dx_digest::sha256_hex;
use dx_nested::compose;
use dx_path::host::Os;
use dx_testing::CommandExt as _;
use serde_json::Value;
use serde_json::json;
use std::collections::BTreeMap;
use std::env;
use std::env::consts::ARCH;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

fn windows_build() -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let root = env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_owned());
    let cmd = Path::new(&root).join("System32").join("cmd.exe");
    let out = Command::new(cmd).args(["/c", "ver"]).run_output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let start = text.find("[Version ")? + "[Version ".len();
    let rest = text.get(start..)?;
    Some(rest.get(..rest.find(']')?)?.to_owned())
}

pub(crate) fn host() -> Value {
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .filter(|release| !release.trim().is_empty())
        .or_else(|| {
            let out = Command::new("uname").arg("-r").run_output().ok()?;
            String::from_utf8(out.stdout).ok()
        })
        .or_else(windows_build)
        .unwrap_or_default();
    json!({
        "os": Os::host().as_str(),
        "arch": ARCH,
        "kernel": kernel.trim(),
    })
}

#[must_use]
#[inline]
pub fn qualification_root_for(tmp: &Path, windows: bool) -> PathBuf {
    let text = tmp.to_string_lossy();
    let drive = match text.as_bytes() {
        [letter, b':', ..] if windows && letter.is_ascii_alphabetic() => text.get(..2),
        _ => None,
    };
    let digest = sha256_hex(text.as_bytes());
    match (drive, digest.get(..6)) {
        (Some(drive), Some(short)) => PathBuf::from(format!("{drive}\\q\\{short}")),
        _ => tmp.join("qualification"),
    }
}

pub(crate) fn startup_flags_for(output_root: &Path, windows: bool) -> Vec<String> {
    let root = output_root.display().to_string();
    let mut flags = vec![
        "--nosystem_rc".to_owned(),
        format!("--output_user_root={root}"),
    ];
    if windows {
        flags.push(format!(
            "--output_base={}",
            windows_output_base(output_root)
        ));
    }
    flags
}

pub(crate) fn windows_output_base(output_root: &Path) -> String {
    let root = output_root.display().to_string();
    let name = root.rfind(['\\', '/']).map_or(0, |at| at + 1);
    let end = root
        .get(name..)
        .and_then(|rest| rest.chars().next())
        .map_or(name, |ch| name + ch.len_utf8());
    root.get(..end).unwrap_or(&root).to_owned()
}

#[must_use]
#[inline]
pub fn refetch_candidates(contexts: Vec<String>, module: &str) -> Vec<String> {
    let local = compose::local_override_repos(module);
    contexts
        .into_iter()
        .filter(|context| !local.contains(context))
        .collect()
}

#[must_use]
#[inline]
pub fn quoted_len(arg: &str) -> usize {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '"']) {
        return arg.encode_utf16().count();
    }
    arg.encode_utf16().count() * 2 + 2
}

#[must_use]
#[inline]
pub fn command_line_batches(base: usize, args: &[String], limit: usize) -> Vec<Vec<String>> {
    let mut batches: Vec<Vec<String>> = Vec::new();
    let mut length = base;
    for arg in args {
        let extra = quoted_len(arg) + 1;
        match batches.last_mut() {
            Some(batch) if length + extra <= limit => batch.push(arg.clone()),
            _ => {
                batches.push(vec![arg.clone()]);
                length = base;
            }
        }
        length += extra;
    }
    batches
}

#[must_use]
#[inline]
pub fn show_repo_rules(stdout: &str) -> BTreeMap<String, (String, String)> {
    stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter_map(|repo| {
            let field = |key: &str| repo.get(key).and_then(Value::as_str).map(str::to_owned);
            Some((
                field("canonicalName")?,
                (field("repoRuleBzlLabel")?, field("repoRuleName")?),
            ))
        })
        .collect()
}

pub(crate) fn external_dirs(os: Os, output_root: &Path) -> Vec<PathBuf> {
    if os == Os::Windows {
        return vec![PathBuf::from(windows_output_base(output_root)).join("external")];
    }
    fs::read_dir(output_root)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|entry| entry.path().join("external"))
                .filter(|external| external.is_dir())
                .collect()
        })
        .unwrap_or_default()
}

#[must_use]
#[inline]
pub fn external_bzl(external: &Path, label: &str) -> Option<PathBuf> {
    let (repo, path) = label.strip_prefix("@@")?.split_once("//")?;
    let (package, file) = path.split_once(':')?;
    if repo.is_empty() {
        return None;
    }
    Some(external.join(repo).join(package).join(file))
}

pub(crate) fn local_rule_repo(
    context: &str,
    rules: &BTreeMap<String, (String, String)>,
    externals: &[PathBuf],
) -> bool {
    let Some((label, rule)) = context
        .strip_prefix("repository @@")
        .and_then(|name| rules.get(name))
    else {
        return false;
    };
    externals
        .iter()
        .filter_map(|external| external_bzl(external, label))
        .find_map(|bzl| fs::read_to_string(bzl).ok())
        .is_some_and(|source| declares_local_rule(&source, rule))
}

#[must_use]
#[inline]
pub fn declares_local_rule(source: &str, rule: &str) -> bool {
    let mut name = rule.to_owned();
    for _ in 0u8..8u8 {
        let Some(value) = top_level_value(source, &name) else {
            return false;
        };
        if let Some(call) = value
            .strip_prefix("repository_rule")
            .and_then(|rest| rest.trim_start().strip_prefix('('))
        {
            return call_arguments(call)
                .iter()
                .any(|argument| argument.split_whitespace().collect::<String>() == "local=True");
        }
        let alias: String = value
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
            .collect();
        if alias.is_empty() || alias == name {
            return false;
        }
        name = alias;
    }
    false
}

fn top_level_value<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let mut start = 0usize;
    for line in source.split_inclusive('\n') {
        let end = start.saturating_add(line.len());
        let value = line
            .strip_prefix(name)
            .map(|after| after.trim_start_matches([' ', '\t']))
            .and_then(|after| after.strip_prefix('='))
            .filter(|value| !value.starts_with('='));
        if let Some(found) = value {
            return source
                .get(end.saturating_sub(found.len())..)
                .map(str::trim_start);
        }
        start = end;
    }
    None
}

fn call_arguments(call: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    let mut chars = call.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' | '\'' => {
                current.push('"');
                let second = chars.next_if_eq(&ch).is_some();
                let triple = second && chars.next_if_eq(&ch).is_some();
                if second && !triple {
                    continue;
                }
                let mut run = 0u8;
                while let Some(inner) = chars.next() {
                    if inner == '\\' {
                        let _unused27 = chars.next();
                        run = 0;
                    } else if inner == ch {
                        run = run.saturating_add(1);
                        if !triple || run == 3 {
                            break;
                        }
                    } else {
                        run = 0;
                    }
                }
            }
            '#' => while chars.next_if(|inner| *inner != '\n').is_some() {},
            '(' | '[' | '{' => {
                depth = depth.saturating_add(1);
                current.push(ch);
            }
            ')' | ']' | '}' if depth == 0 => break,
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                current.push(ch);
            }
            ',' if depth == 0 => arguments.push(mem::take(&mut current)),
            _ => current.push(ch),
        }
    }
    arguments.push(current);
    arguments
}

#[must_use]
#[inline]
pub fn detected_windows_sh(output_base: &Path) -> Option<String> {
    let entries = fs::read_dir(output_base.join("external")).ok()?;
    let repo = entries
        .filter_map(Result::ok)
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .ends_with("local_config_shell")
        })?
        .path();
    let build = fs::read_to_string(repo.join("BUILD")).ok()?;
    let (_, after_name) = build.split_once("name = \"windows_sh\"")?;
    let (_, rest) = after_name.split_once("path = ")?;
    let quote = rest.chars().next().filter(|ch| *ch == '"' || *ch == '\'')?;
    let value = rest.get(quote.len_utf8()..)?;
    Some(value.get(..value.find(quote)?)?.to_owned())
}

#[inline]
pub fn check_windows_sh(detected: &str, system_root: &str) -> Result<(), String> {
    let normal = |path: &str| path.replace('\\', "/").to_lowercase();
    if detected.is_empty() {
        return Err("rules_shell found no bash for the Windows sh toolchain".to_owned());
    }
    if normal(detected).starts_with(&normal(system_root)) {
        return Err(format!(
            "rules_shell picked {detected}, the WSL stub, for the Windows sh toolchain"
        ));
    }
    Ok(())
}

#[must_use]
#[inline]
pub fn dx_startup_options(output_root: &Path, windows: bool) -> Vec<String> {
    if !windows {
        return Vec::new();
    }
    startup_flags_for(output_root, true)
        .into_iter()
        .filter(|flag| flag != "--nosystem_rc")
        .map(|flag| format!("--bazel-startup-option={flag}"))
        .collect()
}

#[inline]
pub fn dx_windows_path(bin: &Path, bash: Option<&Path>, action_path: &str) -> String {
    let mut dirs = vec![bin.to_string_lossy().into_owned()];
    dirs.extend(
        bash.and_then(Path::parent)
            .map(|dir| dir.to_string_lossy().into_owned()),
    );
    dirs.push(action_path.to_owned());
    dirs.join(";")
}

pub(crate) fn startup_flags(output_root: &Path) -> Vec<String> {
    startup_flags_for(output_root, Os::host() == Os::Windows)
}

pub(crate) fn cache_home(output_root: &Path) -> PathBuf {
    let name = output_root
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    output_root.with_file_name(format!("{name}_cache"))
}

pub(crate) fn xdg_cache_home(output_root: &Path) -> (String, String) {
    (
        "XDG_CACHE_HOME".to_owned(),
        cache_home(output_root).to_string_lossy().into_owned(),
    )
}

#[must_use]
#[inline]
pub fn remove_root(root: &Path) -> bool {
    dx_process::remove_tree(root)
}

pub(crate) fn isolation_check_script(
    denies: &[(PathBuf, bool)],
    bash: Option<&Path>,
) -> Result<String, String> {
    let mut lines = vec!["@echo off".to_owned()];
    for entry in denies {
        let (deny, is_dir) = (&entry.0, &entry.1);
        let path = deny.display().to_string();
        if path.contains('%') {
            return Err(format!(
                "{path} contains % and cannot be checked by cmd.exe"
            ));
        }
        let command = if *is_dir { "dir /b" } else { "type" };
        let echoed = path.replace('^', "^^").replace('&', "^&");
        lines.push(format!(
            "{command} \"{path}\" >nul 2>&1 && echo READABLE {echoed}"
        ));
    }
    if let Some(bash) = bash {
        let path = bash.display().to_string();
        if path.contains('%') {
            return Err(format!("{path} contains % and cannot be run by cmd.exe"));
        }
        lines.push(format!("\"{path}\" -c \"exit 0\""));
        lines.push("echo BASH %ERRORLEVEL%".to_owned());
    }
    lines.push("echo DONE".to_owned());
    lines.push("exit /b 0".to_owned());
    Ok(format!("{}\r\n", lines.join("\r\n")))
}

pub(crate) fn isolation_check_result(outcome: &Outcome, bash: Option<&Path>) -> Result<(), String> {
    let lines: Vec<&str> = outcome.stdout.lines().map(str::trim).collect();
    if outcome.exit != 0i32 || !lines.contains(&"DONE") {
        return Err(preflight_error(outcome));
    }
    if let Some(path) = lines.iter().find_map(|line| line.strip_prefix("READABLE ")) {
        return Err(format!("{path} is still readable inside the isolation"));
    }
    let bash_exit = lines
        .iter()
        .find_map(|line| line.strip_prefix("BASH "))
        .map(|exit| exit.parse::<i32>().unwrap_or(-1i32));
    match (bash, bash_exit) {
        (Some(bash), Some(exit)) if exit != 0 => Err(format!(
            "the isolated account cannot run {} (exit {exit}): {}",
            bash.display(),
            outcome.stderr.trim()
        )),
        _ => Ok(()),
    }
}

pub(crate) fn preflight_error(outcome: &Outcome) -> String {
    format!(
        "namespace isolation is unavailable on this host (exit {}): {}; unprivileged user, mount and network namespaces are required, and Ubuntu 24.04 needs kernel.apparmor_restrict_unprivileged_userns=0",
        outcome.exit,
        outcome.stderr.trim()
    )
}

#[must_use]
#[inline]
pub const fn preflight_argv(os: Os) -> &'static [&'static str] {
    match os {
        Os::Windows => &["cmd.exe", "/c", "exit 0"],
        Os::Macos => &["/usr/bin/true"],
        _ => &["/bin/true"],
    }
}
