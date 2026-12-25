use dx_atomic_fs::path_io::{self, PathIoError};
use dx_merge::jsonc;
use dx_process_core::{WORKTREE_HOLDER_ENV, WORKTREE_SESSION_ENV};
use std::io;
use std::path::Path;

use serde_json::{Value, json};

use super::hook::Kind;
use super::written;

pub const CLAUDE: HookFile = HookFile {
    allow: true,
    flat: false,
    hooks: &[
        (Kind::Create, "WorktreeCreate", None),
        (Kind::Remove, "WorktreeRemove", None),
        (Kind::Stop, "SubagentStop", None),
        (
            Kind::Guard,
            "PreToolUse",
            Some("Bash|Edit|Write|NotebookEdit"),
        ),
    ],
    path: ".claude/settings.json",
};

pub const SETTINGS: &str = CLAUDE.path;

pub const CODEX: HookFile = HookFile {
    allow: false,
    flat: false,
    hooks: &[(Kind::Guard, "PreToolUse", Some("Bash"))],
    path: ".codex/hooks.json",
};

pub const GEMINI: HookFile = HookFile {
    allow: false,
    flat: false,
    hooks: &[(
        Kind::Guard,
        "BeforeTool",
        Some("run_shell_command|write_file|replace"),
    )],
    path: ".gemini/settings.json",
};

pub const COPILOT: HookFile = HookFile {
    allow: false,
    flat: true,
    hooks: &[(Kind::Guard, "PreToolUse", Some("Bash"))],
    path: ".github/hooks/dx.json",
};

pub const HOOK_FILES: [&HookFile; 4] = [&CLAUDE, &CODEX, &GEMINI, &COPILOT];

const ALLOW: [&str; 4] = ["check", "test", "build", "status"];

const EXPORT_ALLOW: [&str; 2] = [WORKTREE_SESSION_ENV, WORKTREE_HOLDER_ENV];

#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct HookFile {
    pub allow: bool,
    pub flat: bool,
    pub hooks: &'static [(Kind, &'static str, Option<&'static str>)],
    pub path: &'static str,
}

#[derive(Debug, Default)]
#[non_exhaustive]
pub struct Outcome {
    pub mergeable: Vec<&'static str>,
    pub missing: Vec<(&'static str, Vec<String>)>,
    pub missing_allow: Vec<String>,
    pub unparsable: Vec<&'static str>,
    pub wrote: Vec<String>,
}

fn hook_command(kind: Kind) -> String {
    format!("dx worktree hook {}", kind.word())
}

fn entries(file: &HookFile) -> Vec<(&'static str, Option<&'static str>, String)> {
    file.hooks
        .iter()
        .map(|&(kind, event, matcher)| (event, matcher, hook_command(kind)))
        .collect()
}

fn entry_value(file: &HookFile, matcher: Option<&str>, command: &str) -> Value {
    if file.flat {
        let mut entry = json!({ "type": "command", "bash": command });
        if let Some(name) = matcher
            && let Some(object) = entry.as_object_mut()
        {
            let _unused1 = object.insert("matcher".to_owned(), json!(name));
        }
        return entry;
    }
    let hooks = json!([{ "type": "command", "command": command }]);
    matcher.map_or_else(
        || json!({ "hooks": hooks }),
        |name| json!({ "matcher": name, "hooks": hooks }),
    )
}

#[must_use]
#[inline]
pub fn allow_rules() -> Vec<String> {
    ALLOW
        .into_iter()
        .map(|command| format!("Bash(dx {command} *)"))
        .chain(
            EXPORT_ALLOW
                .into_iter()
                .map(|var| format!("Bash(export {var}=*)")),
        )
        .collect()
}

fn parse(text: &str) -> Value {
    jsonc::parse(text).unwrap_or(Value::Null)
}

fn missing_rules(existing: &str, list: &str, rules: Vec<String>) -> Vec<String> {
    let parsed = parse(existing);
    let have: Vec<&str> = parsed
        .get("permissions")
        .and_then(|permissions| permissions.get(list))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    rules
        .into_iter()
        .filter(|rule| !have.contains(&rule.as_str()))
        .collect()
}

#[must_use]
#[inline]
pub fn missing_allow(existing: &str) -> Vec<String> {
    missing_rules(existing, "allow", allow_rules())
}

#[must_use]
#[inline]
pub fn settings_text(file: &HookFile) -> String {
    let mut hooks = serde_json::Map::new();
    for (event, matcher, command) in entries(file) {
        let _unused2 = hooks.insert(
            event.to_owned(),
            json!([entry_value(file, matcher, &command)]),
        );
    }
    let mut settings = json!({ "hooks": hooks });
    if let Some(object) = settings.as_object_mut() {
        if file.flat {
            let _unused3 = object.insert("version".to_owned(), json!(1i32));
        }
        if file.allow {
            let _unused4 =
                object.insert("permissions".to_owned(), json!({ "allow": allow_rules() }));
        }
    }
    let text = serde_json::to_string_pretty(&settings).unwrap_or_default();
    format!("{text}\n")
}

fn command_entries<'input>(
    file: &HookFile,
    existing: &'input Value,
    event: &str,
    command: &str,
) -> Vec<&'input Value> {
    let key = if file.flat { "bash" } else { "command" };
    existing
        .get("hooks")
        .and_then(|hooks| hooks.get(event))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|group| {
            if file.flat {
                return group.get(key).and_then(Value::as_str) == Some(command);
            }
            group
                .get("hooks")
                .and_then(Value::as_array)
                .is_some_and(|list| {
                    list.iter()
                        .any(|hook| hook.get(key).and_then(Value::as_str) == Some(command))
                })
        })
        .collect()
}

fn has_command(
    file: &HookFile,
    existing: &Value,
    event: &str,
    matcher: Option<&str>,
    command: &str,
) -> bool {
    command_entries(file, existing, event, command)
        .into_iter()
        .any(|group| group.get("matcher").and_then(Value::as_str) == matcher)
}

fn stale_entries(
    file: &HookFile,
    existing: &Value,
    event: &str,
    matcher: Option<&str>,
    command: &str,
) -> Vec<Value> {
    command_entries(file, existing, event, command)
        .into_iter()
        .filter(|group| {
            let other = group.get("matcher").and_then(Value::as_str);
            other != matcher && **group == entry_value(file, other, command)
        })
        .cloned()
        .collect()
}

#[must_use]
#[inline]
pub fn missing_entries(file: &HookFile, existing: &str) -> Vec<String> {
    let parsed = parse(existing);
    entries(file)
        .into_iter()
        .filter(|entry| !has_command(file, &parsed, entry.0, entry.1, &entry.2))
        .map(|(event, matcher, command)| {
            matcher.map_or_else(
                || format!("{event}: {command}"),
                |name| format!("{event} ({name}): {command}"),
            )
        })
        .collect()
}

#[inline]
#[must_use]
pub fn workspace_missing(workspace: &Path) -> (Vec<(&'static str, Vec<String>)>, Vec<PathIoError>) {
    let mut found = Vec::new();
    let mut unread = Vec::new();
    for file in HOOK_FILES {
        match path_io::read_to_string_if_exists(&workspace.join(file.path)) {
            Ok(None) => {}
            Ok(Some(existing)) => {
                let missing = missing_entries(file, &existing);
                if !missing.is_empty() {
                    found.push((file.path, missing));
                }
            }
            Err(error) => unread.push(error),
        }
    }
    (found, unread)
}

#[inline]
pub fn apply(workspace: &Path, create: &[&str], outcome: &mut Outcome) -> io::Result<()> {
    sync(workspace, true, create, &read, outcome)
}

#[inline]
pub fn refresh(workspace: &Path, outcome: &mut Outcome) -> io::Result<()> {
    sync(workspace, true, &[], &read, outcome)
}

#[inline]
pub fn inspect(workspace: &Path, create: &[&str]) -> io::Result<Outcome> {
    let mut outcome = Outcome::default();
    sync(workspace, false, create, &read, &mut outcome)?;
    Ok(outcome)
}

fn merge(file: &HookFile, existing: &str) -> Result<String, dx_merge::Error> {
    let parsed = parse(existing);
    let mut text = existing.to_owned();
    for (event, matcher, command) in entries(file) {
        if !has_command(file, &parsed, event, matcher, &command) {
            let stale = stale_entries(file, &parsed, event, matcher, &command);
            if !stale.is_empty() {
                text = jsonc::remove_array_values(&text, &["hooks", event], &stale)?;
            }
            text = jsonc::append_missing(
                &text,
                &["hooks", event],
                &entry_value(file, matcher, &command),
            )?;
        }
    }
    if file.allow {
        for rule in missing_allow(existing) {
            text = jsonc::append_missing(&text, &["permissions", "allow"], &json!(rule))?;
        }
    }
    Ok(text)
}

fn create_settings(path: &Path, file: &HookFile) -> io::Result<bool> {
    let text = settings_text(file);
    if path.is_symlink() {
        dx_atomic_fs::write_scratch(path, text.as_bytes())?;
        return Ok(true);
    }
    written::create(path, &text)
}

fn read(path: &Path) -> io::Result<String> {
    Ok(path_io::read_to_string(path)?)
}

fn sync(
    workspace: &Path,
    write: bool,
    create: &[&str],
    read: &dyn Fn(&Path) -> io::Result<String>,
    outcome: &mut Outcome,
) -> io::Result<()> {
    for file in HOOK_FILES {
        let path = workspace.join(file.path);
        if !path.exists() {
            if !create.contains(&file.path) {
                continue;
            }
            if !write || create_settings(&path, file)? {
                outcome.wrote.push(file.path.to_owned());
                continue;
            }
        }
        let existing = read(&path)?;
        if !matches!(jsonc::parse(&existing), Ok(Value::Object(_))) {
            outcome.unparsable.push(file.path);
            continue;
        }
        let rules = if file.allow {
            missing_allow(&existing)
        } else {
            Vec::new()
        };
        let missing = missing_entries(file, &existing);
        if !missing.is_empty() || !rules.is_empty() {
            match merge(file, &existing) {
                Ok(_) if !write => outcome.mergeable.push(file.path),
                Ok(merged) => {
                    if written::replace(&path, &existing, &merged)? {
                        outcome.wrote.push(file.path.to_owned());
                        continue;
                    }
                }
                Err(_) => outcome.unparsable.push(file.path),
            }
        }
        outcome.missing_allow.extend(rules);
        if !missing.is_empty() {
            outcome.missing.push((file.path, missing));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_test_scratch::tempdir;
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    const ALL: [&str; 4] = [
        ".claude/settings.json",
        ".codex/hooks.json",
        ".gemini/settings.json",
        ".github/hooks/dx.json",
    ];

    const USER_SETTINGS: &str = "{\n  // mine\n  \"hooks\": {\n    \"PreToolUse\": [\n      { \"matcher\": \"Bash\", \"hooks\": [{ \"type\": \"command\", \"command\": \"mine\" }] },\n    ],\n  },\n  \"model\": \"opus\", /* keep */\n}\n";

    fn applied(workspace: &Path, create: &[&str]) -> io::Result<Outcome> {
        let mut outcome = Outcome::default();
        apply(workspace, create, &mut outcome)?;
        Ok(outcome)
    }

    fn refreshed(workspace: &Path) -> io::Result<Outcome> {
        let mut outcome = Outcome::default();
        refresh(workspace, &mut outcome)?;
        Ok(outcome)
    }

    #[test]
    fn refresh_creates_nothing_and_merges_into_an_existing_file() {
        let dir = tempdir("dx-worktree-setup-refresh-");
        let path = HOOK_FILES[0].path;
        fs::create_dir_all(dir.path().join(path).parent().expect("parent")).expect("dir");
        fs::write(dir.path().join(path), "{}").expect("write");
        let outcome = refreshed(dir.path()).expect("refresh");
        assert_eq!(outcome.wrote, vec![path.to_owned()]);
        for file in &HOOK_FILES[1..] {
            assert!(!dir.path().join(file.path).exists(), "{}", file.path);
        }
    }

    #[test]
    fn a_fresh_repository_gets_every_hooks_file() {
        let dir = tempdir("dx-worktree-setup-fresh-");
        let outcome = applied(dir.path(), &ALL).expect("apply");
        assert_eq!(
            outcome.wrote,
            vec![
                ".claude/settings.json",
                ".codex/hooks.json",
                ".gemini/settings.json",
                ".github/hooks/dx.json"
            ]
        );
        for file in HOOK_FILES {
            let text = fs::read_to_string(dir.path().join(file.path)).expect("file");
            assert!(missing_entries(file, &text).is_empty(), "{}", file.path);
        }
        assert_eq!(
            workspace_missing(dir.path()).0,
            Vec::<(&str, Vec<String>)>::new()
        );
    }

    #[test]
    fn apply_creates_only_the_paths_it_is_given_and_reports_only_existing_files() {
        let dir = tempdir("dx-worktree-setup-create-");
        let outcome = applied(dir.path(), &[CODEX.path]).expect("apply");
        assert_eq!(outcome.wrote, vec![CODEX.path.to_owned()]);
        assert!(!dir.path().join(CLAUDE.path).exists());
        assert_eq!(
            workspace_missing(dir.path()).0,
            Vec::<(&str, Vec<String>)>::new()
        );
    }

    #[test]
    fn a_failed_file_keeps_the_ones_written_before_it() {
        let dir = tempdir("dx-worktree-setup-partial-");
        fs::create_dir_all(dir.path().join(CODEX.path)).expect("dir");
        let mut outcome = Outcome::default();
        drop(apply(dir.path(), &ALL, &mut outcome).unwrap_err());
        assert_eq!(outcome.wrote, [CLAUDE.path]);
        assert!(dir.path().join(CLAUDE.path).is_file());
        assert!(!dir.path().join(ALL[2]).exists());
    }

    #[test]
    fn inspect_writes_nothing_and_fails_on_a_directory() {
        let dir = tempdir("dx-worktree-setup-inspect-");
        let outcome = inspect(dir.path(), &ALL).expect("inspect");
        assert_eq!(outcome.wrote.len(), HOOK_FILES.len());
        assert!(!dir.path().join(".claude").exists());
        fs::create_dir_all(dir.path().join(CLAUDE.path)).expect("dir");
        drop(inspect(dir.path(), &ALL).unwrap_err());
    }

    #[test]
    fn missing_entries_are_added_in_place_and_user_bytes_stay() {
        let dir = tempdir("dx-worktree-setup-merge-");
        fs::create_dir_all(dir.path().join(".claude")).expect("dir");
        fs::write(dir.path().join(CLAUDE.path), USER_SETTINGS).expect("settings");
        let outcome = applied(dir.path(), &ALL).expect("apply");
        assert!(outcome.wrote.contains(&CLAUDE.path.to_owned()));
        assert!(outcome.missing.is_empty() && outcome.missing_allow.is_empty());
        let text = fs::read_to_string(dir.path().join(CLAUDE.path)).expect("read");
        assert!(text.contains("// mine"));
        assert!(text.contains("/* keep */"));
        assert!(text.contains("\"command\": \"mine\""));
        assert_eq!(missing_entries(&CLAUDE, &text), Vec::<String>::new());
        assert_eq!(missing_allow(&text), Vec::<String>::new());
        let parsed = parse(&text);
        assert_eq!(commands(&parsed, "PreToolUse").len(), 2);
        assert_eq!(parsed["model"], "opus");
    }

    #[test]
    fn inspect_leaves_an_existing_file_and_reports_what_is_missing() {
        let dir = tempdir("dx-worktree-setup-report-");
        fs::create_dir_all(dir.path().join(".claude")).expect("dir");
        fs::write(dir.path().join(CLAUDE.path), USER_SETTINGS).expect("settings");
        let outcome = inspect(dir.path(), &ALL).expect("inspect");
        let (path, missing) = outcome.missing[0].clone();
        assert_eq!(path, CLAUDE.path);
        assert!(missing.iter().any(|entry| entry.contains("WorktreeCreate")));
        assert_eq!(outcome.missing_allow, allow_rules());
        assert_eq!(outcome.mergeable, [CLAUDE.path]);
        assert_eq!(
            fs::read_to_string(dir.path().join(CLAUDE.path)).expect("read"),
            USER_SETTINGS
        );
    }

    #[test]
    fn a_second_apply_writes_zero_bytes_to_a_merged_file() {
        let dir = tempdir("dx-worktree-setup-merge-twice-");
        fs::create_dir_all(dir.path().join(".claude")).expect("dir");
        fs::write(dir.path().join(CLAUDE.path), USER_SETTINGS).expect("settings");
        let _unused5 = applied(dir.path(), &ALL).expect("first");
        let once = fs::read_to_string(dir.path().join(CLAUDE.path)).expect("read");
        let outcome = applied(dir.path(), &ALL).expect("second");
        assert!(!outcome.wrote.contains(&CLAUDE.path.to_owned()));
        assert_eq!(
            fs::read_to_string(dir.path().join(CLAUDE.path)).expect("read"),
            once
        );
    }

    #[test]
    fn an_existing_gemini_settings_file_gains_only_its_guard() {
        let dir = tempdir("dx-worktree-setup-gemini-");
        fs::create_dir_all(dir.path().join(".gemini")).expect("dir");
        let own = "{\"general\": {\"vimMode\": true}}\n";
        fs::write(dir.path().join(GEMINI.path), own).expect("settings");
        let outcome = applied(dir.path(), &ALL).expect("apply");
        assert!(outcome.wrote.contains(&GEMINI.path.to_owned()));
        let text = fs::read_to_string(dir.path().join(GEMINI.path)).expect("read");
        assert_eq!(parse(&text)["general"]["vimMode"], true);
        assert_eq!(missing_entries(&GEMINI, &text), Vec::<String>::new());
        assert!(!text.contains("permissions"));
    }

    #[test]
    fn the_copilot_file_is_flat_and_merges_into_a_users_hooks() {
        let dir = tempdir("dx-worktree-setup-copilot-");
        let fresh = settings_text(&COPILOT);
        let parsed = parse(&fresh);
        assert_eq!(parsed["version"], 1i32);
        let entry = &parsed["hooks"]["PreToolUse"][0];
        assert_eq!(entry["matcher"], "Bash");
        assert!(
            entry["bash"]
                .as_str()
                .expect("bash")
                .ends_with("worktree hook guard")
        );
        fs::create_dir_all(dir.path().join(".github/hooks")).expect("dir");
        let own = "{\"version\": 1, \"hooks\": {\"PreToolUse\": [{\"bash\": \"mine\"}]}}\n";
        fs::write(dir.path().join(COPILOT.path), own).expect("hooks");
        let _unused6 = applied(dir.path(), &ALL).expect("apply");
        let text = fs::read_to_string(dir.path().join(COPILOT.path)).expect("read");
        assert!(text.contains("\"mine\""));
        assert_eq!(missing_entries(&COPILOT, &text), Vec::<String>::new());
        assert_eq!(
            parse(&text)["hooks"]["PreToolUse"].as_array().map(Vec::len),
            Some(2)
        );
    }

    #[test]
    fn an_unparsable_file_is_left_alone_and_reported() {
        let dir = tempdir("dx-worktree-setup-broken-");
        fs::create_dir_all(dir.path().join(".gemini")).expect("dir");
        fs::write(dir.path().join(GEMINI.path), "{ nope").expect("settings");
        let outcome = applied(dir.path(), &ALL).expect("apply");
        assert_eq!(outcome.unparsable, vec![GEMINI.path]);
        assert!(!outcome.wrote.contains(&GEMINI.path.to_owned()));
        assert_eq!(
            fs::read_to_string(dir.path().join(GEMINI.path)).expect("read"),
            "{ nope"
        );
    }

    #[test]
    fn truncated_settings_file_is_reported() {
        let fresh = settings_text(&CLAUDE);
        let half = fresh.get(..40).expect("prefix");
        for broken in ["", half] {
            let dir = tempdir("dx-worktree-setup-truncated-");
            fs::create_dir_all(dir.path().join(".claude")).expect("dir");
            fs::write(dir.path().join(CLAUDE.path), broken).expect("settings");
            for outcome in [
                refreshed(dir.path()).expect("refresh"),
                inspect(dir.path(), &ALL).expect("inspect"),
            ] {
                assert_eq!(outcome.unparsable, vec![CLAUDE.path], "{broken:?}");
                assert!(!outcome.wrote.contains(&CLAUDE.path.to_owned()));
            }
            assert_eq!(
                fs::read_to_string(dir.path().join(CLAUDE.path)).expect("read"),
                broken
            );
        }
    }

    #[test]
    fn a_settings_file_merge_cannot_edit_is_reported() {
        let dir = tempdir("dx-worktree-setup-wrong-type-");
        fs::create_dir_all(dir.path().join(".codex")).expect("dir");
        let own = "{\"hooks\": []}\n";
        fs::write(dir.path().join(CODEX.path), own).expect("hooks");
        let outcome = refreshed(dir.path()).expect("refresh");
        assert_eq!(outcome.unparsable, vec![CODEX.path]);
        assert_eq!(
            fs::read_to_string(dir.path().join(CODEX.path)).expect("read"),
            own
        );
    }

    #[cfg(unix)]
    #[test]
    fn create_uses_atomic_write() {
        let dir = tempdir("dx-worktree-setup-atomic-");
        fs::create_dir_all(dir.path().join(".codex")).expect("dir");
        let target = dir.path().join("elsewhere.json");
        symlink(&target, dir.path().join(CODEX.path)).expect("link");
        let outcome = applied(dir.path(), &[CODEX.path]).expect("apply");
        assert_eq!(outcome.wrote, vec![CODEX.path.to_owned()]);
        assert!(!target.exists());
        let meta = fs::symlink_metadata(dir.path().join(CODEX.path)).expect("meta");
        assert!(meta.is_file());
        let text = fs::read_to_string(dir.path().join(CODEX.path)).expect("read");
        assert_eq!(text, settings_text(&CODEX));
        let names: Vec<_> = fs::read_dir(dir.path().join(".codex"))
            .expect("list")
            .collect();
        assert_eq!(names.len(), 1);
    }

    #[test]
    fn a_settings_file_saved_meanwhile_is_kept() {
        let dir = tempdir("dx-worktree-setup-saved-");
        let path = dir.path().join(CODEX.path);
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(&path, "{}\n").expect("settings");
        let read_then_save = |file: &Path| {
            let text = read(file)?;
            fs::write(file, "mine\n")?;
            Ok(text)
        };
        let mut outcome = Outcome::default();
        sync(dir.path(), true, &[], &read_then_save, &mut outcome).expect("sync");
        assert_eq!(fs::read_to_string(&path).expect("read"), "mine\n");
        assert_eq!(outcome.wrote, Vec::<String>::new());
        assert_eq!(outcome.missing.len(), 1);
        assert!(!create_settings(&path, &CODEX).expect("create"));
        assert_eq!(fs::read_to_string(&path).expect("read"), "mine\n");
    }

    #[test]
    fn no_file_is_reported_when_absent() {
        let dir = tempdir("dx-worktree-setup-absent-");
        assert_eq!(
            workspace_missing(dir.path()).0,
            Vec::<(&str, Vec<String>)>::new()
        );
    }

    #[test]
    fn a_second_apply_changes_nothing() {
        let dir = tempdir("dx-worktree-setup-twice-");
        let _unused7 = applied(dir.path(), &ALL).expect("first");
        let outcome = applied(dir.path(), &ALL).expect("second");
        assert!(
            outcome.wrote.is_empty()
                && outcome.missing.is_empty()
                && outcome.missing_allow.is_empty()
        );
    }

    #[test]
    fn a_fresh_repository_gets_every_allow_rule() {
        let dir = tempdir("dx-worktree-setup-allow-");
        let _unused8 = applied(dir.path(), &ALL).expect("apply");
        let settings = fs::read_to_string(dir.path().join(SETTINGS)).expect("settings");
        assert_eq!(missing_allow(&settings), Vec::<String>::new());
        assert!(!allow_rules().iter().any(|rule| rule.contains("deploy")));
        for file in [&CODEX, &GEMINI] {
            let text = fs::read_to_string(dir.path().join(file.path)).expect("file");
            assert_eq!(parse(&text).get("permissions"), None, "{}", file.path);
        }
    }

    #[test]
    fn a_hooks_only_file_lacks_every_allow_rule() {
        let hooks_only = "{\"hooks\": {}}\n";
        assert_eq!(missing_allow(hooks_only), allow_rules());
        assert_eq!(missing_allow("not json"), allow_rules());
    }

    fn commands(settings: &Value, event: &str) -> Vec<String> {
        settings["hooks"][event]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|group| {
                group["hooks"]
                    .as_array()
                    .map_or_else(|| vec![group.clone()], Clone::clone)
            })
            .filter_map(|hook| {
                hook["command"]
                    .as_str()
                    .or_else(|| hook["bash"].as_str())
                    .map(str::to_owned)
            })
            .collect()
    }

    #[test]
    fn every_generated_hook_command_is_the_bare_fast_path() {
        for file in HOOK_FILES {
            let settings: Value =
                serde_json::from_str(&settings_text(file)).expect("settings json");
            let events = settings["hooks"].as_object().expect("hooks object");
            let total: usize = events
                .keys()
                .map(|event| commands(&settings, event).len())
                .sum();
            assert_eq!(total, file.hooks.len(), "{}", file.path);
            for &(kind, event, _) in file.hooks {
                let expected = match kind {
                    Kind::Create => "dx worktree hook create",
                    Kind::Remove => "dx worktree hook remove",
                    Kind::Stop => "dx worktree hook stop",
                    Kind::Guard => "dx worktree hook guard",
                    Kind::Bazel => continue,
                };
                assert_eq!(commands(&settings, event), vec![expected.to_owned()]);
            }
        }
    }

    #[test]
    fn the_claude_file_carries_every_hook_at_its_claude_event() {
        let kinds: Vec<Kind> = CLAUDE.hooks.iter().map(|&(kind, _, _)| kind).collect();
        let agent_kinds: Vec<Kind> = Kind::ALL
            .into_iter()
            .filter(|kind| kind.event().is_some())
            .collect();
        assert_eq!(kinds, agent_kinds);
        for &(kind, event, _) in CLAUDE.hooks {
            assert_eq!(kind.event(), Some(event));
        }
    }

    #[test]
    fn a_guard_with_an_old_matcher_is_replaced_and_a_users_entry_stays() {
        let dir = tempdir("dx-worktree-setup-matcher-");
        fs::create_dir_all(dir.path().join(".claude")).expect("dir");
        let command = hook_command(Kind::Guard);
        let old = entry_value(&CLAUDE, Some("Bash"), &command);
        let mine =
            json!({ "matcher": "Bash", "hooks": [{ "type": "command", "command": "mine" }] });
        let own = json!({ "hooks": { "PreToolUse": [old, mine] } }).to_string();
        fs::write(dir.path().join(CLAUDE.path), &own).expect("settings");
        assert_ne!(missing_entries(&CLAUDE, &own), Vec::<String>::new());
        let _unused10 = applied(dir.path(), &ALL).expect("apply");
        let text = fs::read_to_string(dir.path().join(CLAUDE.path)).expect("read");
        assert_eq!(missing_entries(&CLAUDE, &text), Vec::<String>::new());
        let matchers: Vec<Value> = parse(&text)["hooks"]["PreToolUse"]
            .as_array()
            .expect("entries")
            .iter()
            .map(|entry| entry["matcher"].clone())
            .collect();
        assert_eq!(
            matchers,
            [json!("Bash"), json!("Bash|Edit|Write|NotebookEdit")]
        );
        assert!(text.contains("\"mine\""));
    }

    #[test]
    fn hook_commands_with_global_flags_count_as_missing() {
        let text = settings_text(&CLAUDE);
        let flagged = text.replace("dx worktree", "dx --verbose worktree");
        assert_ne!(flagged, text);
        assert_eq!(missing_entries(&CLAUDE, &flagged).len(), CLAUDE.hooks.len());
    }
}
