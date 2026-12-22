use std::fs;
use std::path::Path;

use dx_testing::cli::next_steps;
use dx_worktree::hook::{self, Kind};
use dx_worktree::host::SYSTEM;
use dx_worktree::pool::Who;
use dx_worktree::setup;

use crate::hook::{hook_kind, run_hook};

fn who() -> Who {
    Who::from_env(&|name: &str| (name == "CLAUDE_CODE_SESSION_ID").then(|| "s1".to_owned()))
}

fn hook(kind: Kind, stdin: &str, workspace: &Path) -> (i32, String, String) {
    dx_test_git::pin_git();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_hook(kind, stdin, workspace, &SYSTEM, &who(), &mut out, &mut err);
    (
        code,
        String::from_utf8(out).expect("utf8"),
        String::from_utf8(err).expect("utf8"),
    )
}

#[test]
fn hook_kind_matches_only_the_bare_hook_argv() {
    for kind in Kind::ALL {
        assert_eq!(
            hook_kind(&["worktree", "hook", kind.word()]),
            Some((kind, Vec::new()))
        );
    }
    assert_eq!(
        hook_kind(&["worktree", "hook", "bazel", "--", "clean", "--async"]),
        Some((Kind::Bazel, vec!["clean".to_owned(), "--async".to_owned()]))
    );
    assert_eq!(hook_kind(&["worktree", "hook", "bazel", "clean"]), None);
    assert_eq!(hook_kind(&["worktree", "hook", "guard", "--", "x"]), None);
    assert_eq!(hook_kind(&["worktree", "hook", "bogus"]), None);
    assert_eq!(hook_kind(&["worktree", "hook", "guard", "x"]), None);
    assert_eq!(hook_kind(&["--verbose", "worktree", "hook", "guard"]), None);
    assert_eq!(hook_kind(&["worktree", "add", "x"]), None);
    assert_eq!(hook_kind(&["worktree", "hook"]), None);
}

#[test]
fn every_generated_hook_command_parses_back_to_its_kind() {
    const LAUNCHER: &str = "dx ";
    for file in setup::HOOK_FILES {
        let settings: serde_json::Value =
            serde_json::from_str(&setup::settings_text(file)).expect("settings json");
        let mut kinds: Vec<Kind> = settings["hooks"]
            .as_object()
            .expect("hooks object")
            .values()
            .flat_map(|groups| groups.as_array().into_iter().flatten())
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
            .collect::<Vec<_>>()
            .iter()
            .map(|command| {
                let argv: Vec<&str> = command
                    .strip_prefix(LAUNCHER)
                    .expect("launcher prefix")
                    .split_whitespace()
                    .collect();
                hook_kind(&argv)
                    .unwrap_or_else(|| panic!("{command} is not a hook argv"))
                    .0
            })
            .collect();
        kinds.sort_by_key(|kind| kind.word());
        let mut want: Vec<Kind> = file.hooks.iter().map(|item| item.0).collect();
        want.sort_by_key(|kind| kind.word());
        assert_eq!(kinds, want, "{}", file.path);
    }
}

#[test]
fn guard_lets_unreadable_input_through_with_a_note() {
    let dir = dx_test_scratch::tempdir("dx-exec-worktree-");
    for stdin in ["", "not json"] {
        let (code, out, err) = hook(Kind::Guard, stdin, dir.path());
        assert_eq!(code, 0i32, "{stdin:?}: {err}");
        assert_eq!(out, "");
        assert!(err.contains("command not checked"), "{err}");
    }
}

#[test]
fn guard_blocks_only_git_worktree_commands() {
    let dir = dx_test_scratch::tempdir("dx-exec-worktree-");
    let blocked = r#"{"tool_input":{"command":"git worktree add ../x"}}"#;
    let (code, _, err) = hook(Kind::Guard, blocked, dir.path());
    assert_eq!(code, 2i32, "{err}");
    assert!(!err.is_empty(), "expected non-empty");
    let (ls_code, ls_out, ls_err) = hook(
        Kind::Guard,
        r#"{"tool_input":{"command":"ls"}}"#,
        dir.path(),
    );
    assert_eq!((ls_code, ls_out.as_str(), ls_err.as_str()), (0i32, "", ""));
}

#[test]
fn guard_exits_0_for_git_worktree_commands_in_bypass_mode() {
    let dir = dx_test_scratch::tempdir("dx-exec-worktree-");
    for command in [
        "git worktree add ../x",
        "git worktree remove ../x",
        "git worktree prune",
    ] {
        let stdin = serde_json::json!({
            "permission_mode": "bypassPermissions",
            "tool_input": {"command": command},
        })
        .to_string();
        let (code, out, err) = hook(Kind::Guard, &stdin, dir.path());
        assert_eq!(
            (code, out.as_str(), err.as_str()),
            (0i32, "", ""),
            "{command}"
        );
    }
}

#[test]
fn guard_tells_the_agent_about_slots_in_the_main_checkout() {
    let dir = dx_test_scratch::tempdir("dx-exec-worktree-");
    fs::create_dir_all(dir.path().join(".git")).expect("git dir");
    let stdin = serde_json::json!({
        "cwd": dir.path(),
        "tool_input": {"command": "git commit -m x"},
    })
    .to_string();
    let (code, out, err) = hook(Kind::Guard, &stdin, dir.path());
    assert_eq!((code, err.as_str()), (0i32, ""), "{out}");
    let output: serde_json::Value = serde_json::from_str(&out).expect("json");
    assert_eq!(
        output,
        serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "additionalContext": hook::MAIN_CHECKOUT_TIP,
            }
        })
    );
}

#[test]
fn copilot_pre_tool_use_payload_is_blocked_like_claudes() {
    let dir = dx_test_scratch::tempdir("dx-exec-worktree-");
    let payload = r#"{"hook_event_name":"PreToolUse","session_id":"c1","timestamp":"2026-11-05T00:00:00.000Z","cwd":"/r","tool_name":"Bash","tool_input":{"command":"git worktree remove ../x"}}"#;
    let (code, _, err) = hook(Kind::Guard, payload, dir.path());
    assert_eq!(code, 2i32, "{err}");
    assert!(!err.is_empty(), "expected non-empty");
}

#[test]
fn gemini_and_cursor_hooks_exit_with_the_codes_they_read() {
    let dir = dx_test_scratch::tempdir("dx-exec-worktree-");
    let gemini = r#"{"session_id":"m1","hook_event_name":"BeforeTool","tool_name":"run_shell_command","tool_input":{"command":"git worktree add ../x"}}"#;
    let (code, out, err) = hook(Kind::Guard, gemini, dir.path());
    assert_eq!((code, out.as_str()), (2i32, ""), "{err}");
    assert!(err.contains("dx worktree add"), "{err}");
    let cursor = r#"{"conversation_id":"k1","cursor_version":"2.0","hook_event_name":"subagentStop","subagent_type":"explore","status":"completed"}"#;
    let (stop_code, stop_out, stop_err) = hook(Kind::Stop, cursor, dir.path());
    assert_eq!(
        (stop_code, stop_out.as_str(), stop_err.as_str()),
        (0i32, "", "")
    );
}

#[test]
fn stop_and_remove_hooks_warn_instead_of_failing_in_bypass_mode() {
    let dir = dx_test_scratch::tempdir("dx-exec-worktree-");
    for (kind, mode, code, start, steps) in [
        (Kind::Remove, "default", 1i32, "dx: ", 1usize),
        (
            Kind::Remove,
            "bypassPermissions",
            0i32,
            "dx worktree: warning: ",
            0usize,
        ),
        (Kind::Stop, "default", 1i32, "dx: ", 1usize),
        (
            Kind::Stop,
            "bypassPermissions",
            0i32,
            "dx worktree: warning: ",
            0usize,
        ),
    ] {
        let stdin = serde_json::json!({ "permission_mode": mode, "cwd": dir.path() }).to_string();
        let (got, out, err) = hook(kind, &stdin, dir.path());
        assert_eq!(got, code, "{kind:?} {mode}: {err}");
        assert_eq!(out, "", "{kind:?} {mode}");
        assert!(err.starts_with(start), "{err}");
        assert_eq!(next_steps(&err).len(), steps, "{err}");
    }
}

#[test]
fn pool_hooks_fail_with_exit_1() {
    let dir = dx_test_scratch::tempdir("dx-exec-worktree-");
    fs::write(dir.path().join(".git"), "not a gitfile").expect("write .git");
    let named = serde_json::json!({ "name": "x", "cwd": dir.path() }).to_string();
    for (kind, stdin, start) in [
        (Kind::Create, "", "dx: bad_hook_input: "),
        (Kind::Create, "not json", "dx: bad_hook_input: "),
        (Kind::Create, named.as_str(), "dx: "),
        (Kind::Remove, "", "dx: bad_hook_input: "),
        (Kind::Stop, "", "dx: bad_hook_input: "),
    ] {
        let (code, out, err) = hook(kind, stdin, dir.path());
        assert_eq!(code, 1i32, "{kind:?} {stdin:?}: {err}");
        assert_eq!(out, "", "{kind:?} {stdin:?}");
        assert!(err.starts_with(start), "{err}");
        assert_eq!(next_steps(&err).len(), 1usize, "{err}");
        if matches!(stdin, "" | "not json") {
            assert!(err.contains("on stdin"), "{err}");
        }
    }
}

#[test]
fn hook_names_list_every_kind() {
    assert_eq!(Kind::names(), "create, remove, stop, guard, bazel");
    for kind in Kind::ALL {
        assert_eq!(Kind::from_word(kind.word()), Some(kind));
    }
    assert_eq!(Kind::from_word("Guard"), None);
}
