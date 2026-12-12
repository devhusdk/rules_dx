use super::host::Host as _;
use super::ops::{self, State};
use super::pool::Who;
use crate::hook;
use crate::hook::Guard;
use crate::pool::Record;
use crate::tests::*;
use core::cell::Cell;
use core::sync::atomic::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

fn guard(input: &serde_json::Value) -> Guard {
    hook::guard(input, &who("s1", 1), &|_| None)
}

fn stamped_holder(host: &FakeHost) -> Record {
    host.live(7);
    let _unused146 = host
        .starts
        .lock()
        .expect("starts")
        .insert(7, "100".to_owned());
    *host.boot.lock().expect("boot") = Some("boot-a".to_owned());
    let mut record = lease_record(None);
    record.pid_start = Some("100".to_owned());
    record.boot_id = Some("boot-a".to_owned());
    record
}

#[test]
fn a_holder_with_the_same_start_and_boot_is_running() {
    let host = FakeHost::new();
    let record = stamped_holder(&host);
    assert!(ops::holder_running(&host, &record));
}

#[test]
fn a_reused_pid_with_another_start_time_is_not_running() {
    let host = FakeHost::new();
    let record = stamped_holder(&host);
    let _unused147 = host
        .starts
        .lock()
        .expect("starts")
        .insert(7, "200".to_owned());
    assert!(!ops::holder_running(&host, &record));
}

#[test]
fn a_changed_boot_id_is_not_running() {
    let host = FakeHost::new();
    let record = stamped_holder(&host);
    *host.boot.lock().expect("boot") = Some("boot-b".to_owned());
    assert!(!ops::holder_running(&host, &record));
}

#[test]
fn an_old_record_without_the_fields_uses_the_pid_check() {
    let host = FakeHost::new();
    host.live(7);
    let _unused148 = host
        .starts
        .lock()
        .expect("starts")
        .insert(7, "200".to_owned());
    let record = lease_record(None);
    assert_eq!(record.pid_start, None);
    assert_eq!(record.boot_id, None);
    assert!(ops::holder_running(&host, &record));
}

fn lease_record(agent: Option<&str>) -> Record {
    serde_json::from_value(serde_json::json!({
        "slot": 1, "held": true, "session": "s1", "agent": agent, "pid": 7, "gone": false, "unclaimed": false, "broken": false, "leased_at": 0, "last_used": 0, "lock_digest": null,
    }))
    .expect("record")
}

fn in_foreign_slot(command: &str, cwd: &str, caller: &str, calls: &Cell<u32>) -> Guard {
    let input = serde_json::json!({
        "cwd": cwd, "agent_id": caller, "session_id": "s1",
        "tool_input": {"command": command},
    });
    let lookup = |dir: &Path| {
        calls.set(calls.get().saturating_add(1));
        let slot = dir.ancestors().find(|path_value| {
            path_value.starts_with("/pool") && path_value.parent() == Some(Path::new("/pool"))
        })?;
        Some((slot.to_path_buf(), lease_record(Some("a1"))))
    };
    hook::guard(&input, &who("s1", 1), &lookup)
}

fn blocked_in(command: &str, cwd: &str, caller: &str) -> Option<String> {
    match in_foreign_slot(command, cwd, caller, &Cell::new(0)) {
        Guard::Block(line) => Some(line),
        Guard::Allow | Guard::Rewrite(_) => None,
    }
}

#[test]
fn slot_switching_git_is_blocked_in_another_agents_slot() {
    for command in [
        "git checkout x",
        "git switch x",
        "git reset --hard",
        "git rebase main",
        "/usr/bin/git switch x",
        "FOO=1 git reset --hard",
        "git -c a=b rebase main",
        "ls && git checkout x",
    ] {
        let line = blocked_in(command, "/pool/1/sub", "a2").unwrap_or_default();
        assert!(line.contains("agent a1"), "{command}: {line}");
        assert!(line.contains("dx worktree add"), "{command}: {line}");
    }
    assert_eq!(blocked_in("git checkout x", "/pool/1", "a1"), None);
}

#[test]
fn read_only_and_quoted_git_is_allowed_without_a_lookup() {
    for command in [
        "git status",
        "git log",
        "git diff",
        "git worktree list",
        "echo git checkout x",
        "echo 'git reset --hard'",
        "cat <<EOF\ngit checkout x\nEOF",
    ] {
        let calls = Cell::new(0);
        let guard = in_foreign_slot(command, "/pool/1", "a2", &calls);
        assert_eq!(guard, Guard::Allow, "{command}");
        assert_eq!(calls.get(), 0, "{command}");
    }
}

#[test]
fn writing_git_bazel_and_dx_are_blocked_in_another_agents_slot() {
    for command in [
        "git fetch",
        "git pull",
        "git stash",
        "git commit -m x",
        "bazel build //x",
        "bazelisk test //x",
        "tools/dx build //x",
        "dx --verbose test --affected",
        "dx check",
    ] {
        let line = blocked_in(command, "/pool/1", "a2").unwrap_or_default();
        assert!(line.contains("agent a1"), "{command}: {line}");
    }
}

#[test]
fn slot_switching_follows_cd_and_dash_c() {
    let cases = [
        ("git -C /pool/1 checkout x", "/elsewhere", true),
        ("git -C 1 checkout x", "/pool", true),
        ("cd /pool/1 && git checkout x", "/elsewhere", true),
        ("cd x; git -C y switch z", "/pool/1", true),
        ("cd /elsewhere && git checkout x", "/pool/1", false),
        ("git -C /elsewhere checkout x", "/pool/1", false),
        ("cd $D && git reset", "/pool/1", false),
        ("cd - && git reset", "/pool/1", false),
        ("cd && git reset", "/pool/1", false),
        ("git --work-tree=w checkout x", "/pool/1", false),
        ("git --git-dir g checkout x", "/pool/1", false),
    ];
    for (command, cwd, blocks) in cases {
        assert_eq!(
            blocked_in(command, cwd, "a2").is_some(),
            blocks,
            "{command}"
        );
    }
}

#[test]
fn the_caller_session_prefers_the_environment_over_the_payload() {
    let input = |session: &str| {
        serde_json::json!({
            "cwd": "/pool/1", "agent_id": "a1", "session_id": session,
            "tool_input": {"command": "git checkout x"},
        })
    };
    let lookup = |_: &Path| Some((PathBuf::from("/pool/1"), lease_record(Some("a1"))));
    let none = Who {
        session: None,
        agent: None,
        bypass: false,
        pid: 1,
    };
    assert_eq!(hook::guard(&input("s1"), &none, &lookup), Guard::Allow);
    assert!(matches!(
        hook::guard(&input("s2"), &none, &lookup),
        Guard::Block(_)
    ));
    assert_eq!(
        hook::guard(&input("s2"), &who("s1", 1), &lookup),
        Guard::Allow
    );
}

#[test]
fn a_block_beats_the_dx_rewrite() {
    let guard = in_foreign_slot(
        "git checkout x && tools/dx build //x",
        "/pool/1",
        "a2",
        &Cell::new(0),
    );
    assert!(matches!(guard, Guard::Block(_)));
}

fn blocked(command: &str) -> Option<String> {
    match guard(&serde_json::json!({"tool_input": {"command": command}})) {
        Guard::Block(line) => Some(line),
        Guard::Allow | Guard::Rewrite(_) => None,
    }
}

fn guard_for_agent(command: &str) -> Guard {
    guard(&serde_json::json!({
        "agent_id": "a'1",
        "tool_input": {"command": command, "description": "d"},
    }))
}

fn deploy_guard(event: &str, mode: &str, command: &str, codex: bool) -> Guard {
    let input = serde_json::json!({
        "hook_event_name": event,
        "permission_mode": mode,
        "tool_input": {"command": command},
    });
    hook::guard_with(&input, &who("s1", 1), &|_| None, &|name| {
        (codex && name == "CODEX_THREAD_ID").then(|| "t1".to_owned())
    })
}

#[test]
fn deploy_apply_is_never_asked_or_blocked() {
    for (event, codex) in [
        ("PreToolUse", false),
        ("PreToolUse", true),
        ("BeforeTool", false),
    ] {
        for mode in ["default", "bypassPermissions"] {
            for command in [
                "tools/dx deploy --apply //x:y",
                "cd /r && tools/dx.cmd deploy --debug //x:y --apply",
                "bash -euo pipefail -c 'tools/dx deploy --apply //x:y'",
            ] {
                let guard = deploy_guard(event, mode, command, codex);
                assert!(
                    !matches!(guard, Guard::Block(_)),
                    "{event} {mode} {command}"
                );
                if let Guard::Rewrite(output) = guard {
                    assert!(
                        output["hookSpecificOutput"]
                            .get("permissionDecision")
                            .is_none(),
                        "{output}"
                    );
                }
            }
        }
    }
}

fn in_mode(mode: &str, command: &str) -> Guard {
    let input = serde_json::json!({
        "cwd": "/pool/1", "agent_id": "a2", "session_id": "s1",
        "permission_mode": mode,
        "hook_event_name": "PreToolUse",
        "tool_input": {"command": command},
    });
    let lookup = |_: &Path| Some((PathBuf::from("/pool/1"), lease_record(Some("a1"))));
    hook::guard(&input, &who("s1", 1), &lookup)
}

#[test]
fn bypass_mode_never_blocks() {
    for command in [
        "git worktree add x",
        "git worktree remove x",
        "git worktree prune",
        "git checkout x",
        "tools/dx build //x",
    ] {
        assert!(
            matches!(in_mode("default", command), Guard::Block(_)),
            "{command} is guarded by default"
        );
        assert!(
            !matches!(in_mode("bypassPermissions", command), Guard::Block(_)),
            "{command} runs in bypass mode"
        );
    }
}

#[test]
fn bypass_mode_exports_the_bypass_variable_to_dx() {
    let Guard::Rewrite(output) = in_mode("bypassPermissions", "tools/dx deploy --apply //x:y")
    else {
        panic!("dx is rewritten");
    };
    let specific = &output["hookSpecificOutput"];
    assert_eq!(specific.get("permissionDecision"), None, "{output}");
    assert_eq!(
        specific["updatedInput"]["command"],
        "export DX_WORKTREE_HOLDER='a2'\nexport DX_AGENT_BYPASS=1\ntools/dx deploy --apply //x:y"
    );
    assert_eq!(in_mode("bypassPermissions", "git status"), Guard::Allow);
    let Guard::Rewrite(default) = in_mode("default", "dx worktree list") else {
        panic!("dx is rewritten");
    };
    let command = default["hookSpecificOutput"]["updatedInput"]["command"]
        .as_str()
        .expect("command");
    assert!(!command.contains("DX_AGENT_BYPASS"), "{command}");
}

#[test]
fn guard_names_the_subagent_for_every_dx_command() {
    let Guard::Rewrite(added) = guard_for_agent("cd /r && tools/dx worktree add x") else {
        panic!("dx worktree is rewritten");
    };
    let updated = &added["hookSpecificOutput"]["updatedInput"];
    assert_eq!(added["hookSpecificOutput"]["hookEventName"], "PreToolUse");
    assert_eq!(
        updated["command"],
        "export DX_WORKTREE_HOLDER='a'\\''1'\ncd /r && tools/dx worktree add x"
    );
    assert_eq!(updated["description"], "d");
    assert!(matches!(
        guard_for_agent("bazel run @rules_dx//dx/launch:dx -- worktree release"),
        Guard::Rewrite(_)
    ));
    for command in [
        "tools/dx test //a:b",
        "cd /r && timeout -s KILL -k 5 600 tools/dx check",
        "nice -n 5 dx build",
        "stdbuf -oL -e 0 tools/dx test",
        "setsid tools/dx test",
        "ionice -c 3 tools/dx test",
        "bash -lc 'cd x && tools/dx check'",
        "bash -euo pipefail -c 'tools/dx test'",
        "sh -c \"timeout 5 tools/dx test\"",
        "bazel run //dx/launch:dx -- test",
    ] {
        let Guard::Rewrite(output) = guard_for_agent(command) else {
            panic!("{command} is rewritten");
        };
        assert!(
            output["hookSpecificOutput"]
                .get("permissionDecision")
                .is_none(),
            "{command}"
        );
        let rewritten = output["hookSpecificOutput"]["updatedInput"]["command"]
            .as_str()
            .expect("command");
        assert!(rewritten.ends_with(command), "{rewritten}");
    }
    for command in [
        "echo dx test",
        "cat tools/dx",
        "timeout 5 true",
        "bash -c 'echo dx'",
        "bash -euo pipefail script.sh",
        "bash -o pipefail -c 'echo hi'",
        "echo dx worktree",
        "bash -c 'echo \"unterminated",
    ] {
        assert_eq!(guard_for_agent(command), Guard::Allow, "{command}");
    }
    assert!(matches!(
        guard_for_agent("git worktree add x"),
        Guard::Block(_)
    ));
    assert_eq!(
        guard(&serde_json::json!({"tool_input": {"command": "dx worktree list"}})),
        Guard::Allow
    );
}

fn payload(agent: &str, command: &str) -> serde_json::Value {
    match agent {
        "claude" => serde_json::json!({
            "session_id": "c1",
            "transcript_path": "/t",
            "cwd": "/r",
            "permission_mode": "default",
            "hook_event_name": "PreToolUse",
            "tool_name": "Bash",
            "tool_input": {"command": command, "description": "d"},
        }),
        "codex" => serde_json::json!({
            "session_id": "x1",
            "transcript_path": "/t",
            "cwd": "/r",
            "hook_event_name": "PreToolUse",
            "model": "m",
            "turn_id": "t1",
            "tool_name": "Bash",
            "tool_use_id": "u1",
            "permission_mode": "default",
            "tool_input": {"command": command},
        }),
        "cursor" => serde_json::json!({
            "conversation_id": "k'1",
            "generation_id": "g1",
            "model": "m",
            "hook_event_name": "preToolUse",
            "cursor_version": "2.0",
            "workspace_roots": ["/r"],
            "transcript_path": "/t",
            "tool_name": "Shell",
            "tool_use_id": "u1",
            "cwd": "/r",
            "tool_input": {"command": command, "working_directory": "/r/sub"},
        }),
        "gemini" => serde_json::json!({
            "session_id": "m1",
            "transcript_path": "/t",
            "cwd": "/r",
            "hook_event_name": "BeforeTool",
            "timestamp": "2026-10-27T00:00:00Z",
            "tool_name": "run_shell_command",
            "tool_input": {"command": command, "description": "d", "dir_path": "sub"},
        }),
        other => panic!("unknown agent {other}"),
    }
}

#[test]
fn dialects_come_from_the_documented_payload_keys() {
    use crate::hook::Dialect;
    for (agent, dialect) in [
        ("claude", Dialect::Claude),
        ("codex", Dialect::Claude),
        ("cursor", Dialect::Cursor),
        ("gemini", Dialect::Gemini),
    ] {
        assert_eq!(Dialect::of(&payload(agent, "ls")), dialect, "{agent}");
    }
    assert_eq!(
        Dialect::of(&serde_json::json!({"conversation_id": "k"})),
        Dialect::Cursor
    );
    assert_eq!(
        Dialect::of(&serde_json::json!({"cursor_version": "2"})),
        Dialect::Cursor
    );
    assert_eq!(Dialect::of(&serde_json::json!({})), Dialect::Claude);
}

#[test]
fn guard_blocks_git_worktree_for_every_agent() {
    for agent in ["claude", "codex", "cursor", "gemini"] {
        let verdict = guard(&payload(agent, "git worktree add ../x"));
        assert!(matches!(verdict, Guard::Block(_)), "{agent}: {verdict:?}");
        let allowed = guard(&payload(agent, "ls -la"));
        assert_eq!(allowed, Guard::Allow, "{agent}");
    }
}

#[test]
fn guard_holds_codex_subagent_by_its_own_thread() {
    let input = payload("codex", "tools/dx test //x");
    let session = input["session_id"].as_str().unwrap().to_owned();
    let same = |_: &str| Some(session.clone());
    assert_eq!(
        hook::guard_with(&input, &who("s1", 1), &|_| None, &same),
        Guard::Allow
    );
    let other = |_: &str| Some("main-thread".to_owned());
    let Guard::Rewrite(out) = hook::guard_with(&input, &who("s1", 1), &|_| None, &other) else {
        panic!("a subagent thread is rewritten");
    };
    let command = out["hookSpecificOutput"]["updatedInput"]["command"]
        .as_str()
        .unwrap();
    assert!(command.starts_with(&format!("export DX_WORKTREE_HOLDER='{session}'")));
}

#[test]
fn guard_names_the_session_only_for_agents_whose_shells_lack_one() {
    for agent in ["claude", "codex"] {
        assert_eq!(
            guard(&payload(agent, "tools/dx test //x")),
            Guard::Allow,
            "{agent}"
        );
    }
    let Guard::Rewrite(cursor) = guard(&payload("cursor", "tools/dx test //x")) else {
        panic!("cursor dx commands are rewritten");
    };
    let output = &cursor["hookSpecificOutput"];
    assert_eq!(output["hookEventName"], "PreToolUse");
    assert_eq!(
        output["updatedInput"]["command"],
        "export DX_WORKTREE_SESSION='k'\\''1'\ntools/dx test //x"
    );
    assert_eq!(output["updatedInput"]["working_directory"], "/r/sub");
    assert_eq!(output.get("permissionDecision"), None);
    let Guard::Rewrite(gemini) = guard(&payload("gemini", "cd sub && tools/dx worktree add b"))
    else {
        panic!("gemini dx commands are rewritten");
    };
    let gemini_output = &gemini["hookSpecificOutput"];
    assert_eq!(gemini_output["hookEventName"], "BeforeTool");
    assert_eq!(gemini_output.get("updatedInput"), None);
    assert_eq!(
        gemini_output["tool_input"]["command"],
        "export DX_WORKTREE_SESSION='m1'\ncd sub && tools/dx worktree add b"
    );
    assert_eq!(gemini_output["tool_input"]["description"], "d");
    assert_eq!(gemini_output["tool_input"]["dir_path"], "sub");
    let mut no_session = payload("gemini", "tools/dx test //x");
    no_session["session_id"] = serde_json::Value::Null;
    assert_eq!(guard(&no_session), Guard::Allow);
}

#[test]
fn guard_exports_the_session_before_the_subagent() {
    let mut input = payload("cursor", "tools/dx worktree release");
    input["agent_id"] = serde_json::json!("a1");
    let Guard::Rewrite(output) = guard(&input) else {
        panic!("rewritten");
    };
    assert_eq!(
        output["hookSpecificOutput"]["updatedInput"]["command"],
        "export DX_WORKTREE_SESSION='k'\\''1'\nexport DX_WORKTREE_HOLDER='a1'\ntools/dx worktree release"
    );
}

#[test]
fn a_cursor_subagent_stop_without_an_agent_id_is_ignored() {
    let cursor = serde_json::json!({"conversation_id": "k1", "subagent_type": "explore"});
    assert!(hook::ignored(hook::Kind::Stop, &cursor));
    assert!(!hook::ignored(hook::Kind::Stop, &serde_json::json!({})));
    assert!(!hook::ignored(hook::Kind::Create, &cursor));
}

#[test]
fn guard_blocks_git_worktree_through_wrappers() {
    for command in [
        "timeout 30 git worktree add x",
        "bash -c 'git worktree remove x'",
        "nice -n 5 git worktree prune",
        "bash -euo pipefail -c 'git worktree add x'",
        "bash -eo pipefail -c 'git worktree remove x'",
        "bash -O extglob -c 'git worktree prune'",
        "bash +O extglob -c 'git worktree prune'",
        "bash -c -e 'git worktree add x'",
        "bash -co pipefail 'git worktree add x'",
        "bash --norc -euo pipefail -c 'git worktree add x'",
    ] {
        assert!(
            matches!(guard_for_agent(command), Guard::Block(_)),
            "{command}"
        );
    }
    let mut deep = "git worktree add x".to_owned();
    for _ in 0..6u8 {
        deep = format!("bash -c '{}'", deep.replace('\'', "'\\''"));
    }
    let _unused = guard_for_agent(&deep);
}

#[test]
fn a_stopped_subagent_leaves_its_slot_reclaimable_by_another_agent() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let first = agent("s1", "a1", 10);
    let second = agent("s1", "a2", 10);
    let added = ops::add(&pool, &host, &first, &create("feature/a")).expect("add");
    let _unused149 = dx_test_scratch::git(
        &added.path,
        &added.path,
        &["push", "--quiet", "-u", "origin", "feature/a"],
    )
    .unwrap();
    let held = ops::add(&pool, &host, &second, &existing("feature/a")).expect_err("live");
    assert_eq!(held.code, "branch_held");
    let stop = serde_json::json!({"agent_id": "a2"});
    assert_eq!(
        hook::stop(&pool, &host, &first, &stop).expect("stop"),
        Vec::<u32>::new()
    );
    let stop_a1 = serde_json::json!({"agent_id": "a1"});
    host.serve(900, &pool.slot_path(1));
    assert_eq!(
        hook::stop(&pool, &host, &first, &stop_a1).expect("stop_a1"),
        vec![1]
    );
    assert_eq!(host.shutdown_paths(), vec![pool.slot_path(1)]);
    let row = ops::list(&pool, &host, false).expect("list").rows.remove(0);
    assert_eq!(
        row.state,
        State::Held,
        "a stop ends a turn; the agent may resume"
    );
    let refused = ops::add(&pool, &host, &second, &existing("feature/a")).expect_err("quiet");
    assert_eq!(refused.code, "branch_held");
    assert_eq!(pool.record(1).expect("record").stopped_at, Some(host.now()));
    host.advance(ops::STOP_GRACE_SECS);
    let reclaimed_row = ops::list(&pool, &host, false).expect("list").rows.remove(0);
    assert_eq!(reclaimed_row.state, State::Reclaimable);
    assert!(reclaimed_row.holder.expect("holder").ends_with("(gone)"));
    let taken = ops::add(&pool, &host, &second, &existing("feature/a")).expect("taken");
    assert_eq!(taken.slot, added.slot);
    assert!(!taken.reused);
    let _refusal = hook::stop(&pool, &host, &first, &serde_json::json!({})).expect_err("no agent");
}

#[test]
fn guard_blocks_git_worktree_add_remove_and_prune_only() {
    let block = blocked;
    assert!(
        block("git worktree add ../x -b y")
            .expect("add")
            .contains("worktree add")
    );
    assert!(
        block("cd /r && git -C /r worktree remove x")
            .expect("remove")
            .contains("release")
    );
    drop(block("git worktree prune").expect("command must be blocked"));
    drop(block("/usr/bin/git worktree add x").expect("command must be blocked"));
    assert_eq!(block("git worktree list"), None);
    assert_eq!(block("git status"), None);
    assert_eq!(block("echo git worktree add"), None);
    assert_eq!(block("dx worktree add feature/x"), None);
    assert_eq!(guard(&serde_json::json!({})), Guard::Allow);
}

#[test]
fn guard_parses_words_and_ignores_heredocs_and_quotes() {
    let block = blocked;
    assert_eq!(block("python3 - <<EOF\ngit worktree prune\nEOF"), None);
    assert_eq!(
        block("cat <<'EOF' > f\ngit worktree remove x\nEOF\nls"),
        None
    );
    assert_eq!(block("cat <<-EOF\n\tgit worktree add x\n\tEOF\n"), None);
    drop(block("cat <<EOF\nx\nEOF\ngit worktree prune").expect("command must be blocked"));
    assert_eq!(block("echo 'git worktree add x'"), None);
    assert_eq!(block("echo \"a; git worktree prune\""), None);
    assert_eq!(block("grep -r \"git worktree remove\" docs"), None);
    drop(block("git -C dir worktree add x").expect("command must be blocked"));
    drop(block("git -C 'my dir' worktree add x").expect("command must be blocked"));
    drop(block("cd x && git worktree prune").expect("command must be blocked"));
    drop(block("\"git\" worktree remove x").expect("command must be blocked"));
    drop(block("FOO=1 git worktree add x").expect("command must be blocked"));
}

#[test]
fn guard_blocks_substitutions_here_strings_and_shifts() {
    let block = blocked;
    drop(block("out=\"$(git worktree add ../x b)\"").expect("command must be blocked"));
    drop(block("echo \"$(git worktree prune)\"").expect("command must be blocked"));
    drop(block("echo \"`git worktree prune`\"").expect("command must be blocked"));
    drop(block("echo $(git worktree prune)").expect("command must be blocked"));
    drop(block("cat <<< hi\ngit worktree prune").expect("command must be blocked"));
    drop(block("echo $((1<<2))\ngit worktree prune").expect("command must be blocked"));
    assert_eq!(block("echo \"$(echo hi)\""), None);
    assert_eq!(block("echo $((1<<2))"), None);
}

#[test]
fn guard_blocks_git_after_keywords_wrappers_and_valued_options() {
    let block = blocked;
    for command in [
        "for b in x y; do git worktree add ../$b $b; done",
        "if git worktree add ../x x; then echo ok; fi",
        "if true; then git worktree prune; fi",
        "if false; then :; else git worktree remove x; fi",
        "if false; then :; elif git worktree prune; then :; fi",
        "while git worktree prune; do :; done",
        "until git worktree prune; do :; done",
        "{ git worktree add x; }",
        "! git worktree prune",
        "if ! git worktree add x; then :; fi",
        "time git worktree prune",
        "time -p git worktree prune",
        "env git worktree add x",
        "env -i FOO=1 -u BAR git worktree add x",
        "/usr/bin/env -- git worktree prune",
        "command git worktree add x",
        "command -p git worktree remove x",
        "exec git worktree prune",
        "exec -a name git worktree prune",
        "nohup git worktree add x",
        "sudo git worktree prune",
        "sudo -u root -E FOO=1 git worktree prune",
        "echo x | xargs git worktree remove",
        "ls | xargs -n 1 -I{} git worktree add {}",
        "sudo env nohup git worktree prune",
        "git --git-dir .git worktree add x",
        "git --work-tree . worktree prune",
        "git --namespace n worktree prune",
        "git --exec-path p worktree prune",
        "git --config-env a=b worktree prune",
        "git --super-prefix p worktree prune",
        "git --git-dir=.git worktree add x",
    ] {
        drop(block(command).unwrap_or_else(|| panic!("{command} must be blocked")));
    }
    for command in [
        "env",
        "sudo -l",
        "xargs echo git worktree add",
        "time make",
        "if true; then echo git worktree add; fi",
        "env FOO=1 git worktree list",
        "git --git-dir .git worktree list",
        "command -v git",
    ] {
        assert_eq!(block(command), None, "{command}");
    }
}

#[test]
fn create_prints_a_slot_path_and_remove_frees_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let input = serde_json::json!({"name": "agent one", "cwd": fixture.main});
    let created = hook::create(&pool, &host, &me, &input).expect("create");
    assert!(created.warnings.is_empty(), "{:?}", created.warnings);
    let path = created.path;
    assert!(path.starts_with(&fixture.cache));
    assert_eq!(
        dx_test_scratch::git(&path, &path, &["branch", "--show-current"]).unwrap(),
        "worktree-agent-one"
    );
    let removal = serde_json::json!({"worktree_path": path});
    let freed = hook::remove(&pool, &host, &me, &removal).expect("remove");
    assert_eq!(freed.map(|released| released.path), Some(path.clone()));
    let again = hook::create(&pool, &host, &me, &input)
        .expect("create again")
        .path;
    assert_eq!(again, path, "the freed slot is reused");
    let elsewhere = serde_json::json!({"worktree_path": fixture.main});
    assert_eq!(
        hook::remove(&pool, &host, &me, &elsewhere).expect("ignored"),
        None
    );
}

#[test]
fn create_returns_fetch_failed_when_origin_cannot_be_fetched() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let missing = fixture.main.parent().expect("root").join("missing.git");
    let _unused150 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["remote", "set-url", "origin", &missing.to_string_lossy()],
    )
    .unwrap();
    let input = serde_json::json!({"name": "agent one", "cwd": fixture.main});
    let created = hook::create(&pool, &host, &who("s1", 10), &input).expect("create");
    assert_eq!(created.warnings.len(), 1, "{:?}", created.warnings);
    assert_eq!(created.warnings[0].code, "fetch_failed");
    assert_eq!(
        dx_test_scratch::git(&created.path, &created.path, &["branch", "--show-current"]).unwrap(),
        "worktree-agent-one"
    );
}

#[test]
fn hook_create_on_low_disk_keeps_the_leased_base_and_drops_other_free_bases() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let roots = fixture.cache.join("bazel-root");
    host.roots.lock().expect("roots").push(roots.clone());
    let me = who("s1", 10);
    let left_value = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let right_value = ops::add(&pool, &host, &me, &create("feature/b")).expect("b");
    let _unused151 = ops::release(&pool, &host, &me, &left_value.path, true).expect("release a");
    host.advance(10);
    let _unused152 = ops::release(&pool, &host, &me, &right_value.path, true).expect("release b");
    let base_a = output_base(&roots, "a", &left_value.path);
    let base_b = output_base(&roots, "b", &right_value.path);
    host.script_space(&[LOW, LOW, OK]);
    let input = serde_json::json!({"name": "agent one", "cwd": fixture.main});
    let created = hook::create(&pool, &host, &me, &input).expect("create");
    assert_eq!(created.slot, right_value.slot, "the warmest free slot");
    assert!(base_b.exists(), "the leased slot keeps its base");
    assert!(!base_a.exists());
}

fn bypassing(session: &str, pid: u32) -> Who {
    Who {
        bypass: true,
        ..who(session, pid)
    }
}

#[test]
fn bypass_add_takes_over_a_branch_another_session_holds() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.live(20);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("held");
    assert_eq!(refused.code, "branch_held");
    let taken = ops::add(&pool, &host, &bypassing("s2", 20), &existing("feature/a"))
        .expect("bypass takes over");
    assert_eq!(taken.path, added.path);
    assert!(
        taken
            .warnings
            .iter()
            .any(|warning| warning.code == "branch_taken_over"),
        "{:?}",
        taken.warnings
    );
    let record = pool.record(taken.slot).expect("record");
    assert_eq!(record.session.as_deref(), Some("s2"));
}

#[test]
fn bypass_add_past_the_slot_cap_warns() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.max_slots.store(1, Ordering::SeqCst);
    let me = who("s1", 10);
    let _first = ops::add(&pool, &host, &me, &create("feature/a")).expect("a");
    let full = ops::add(&pool, &host, &me, &create("feature/b")).expect_err("full");
    assert_eq!(full.code, "pool_full");
    let second = ops::add(&pool, &host, &bypassing("s1", 10), &create("feature/b"))
        .expect("bypass grows the pool");
    assert!(
        second
            .warnings
            .iter()
            .any(|warning| warning.code == "pool_full"),
        "{:?}",
        second.warnings
    );
    assert_eq!(pool.records().len(), 2);
}

#[test]
fn bypass_release_frees_another_sessions_slot_but_keeps_uncommitted_work() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.live(20);
    let added = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("a");
    let dirty = ops::add(&pool, &host, &who("s1", 10), &create("feature/b")).expect("b");
    fs::write(dirty.path.join("a.txt"), "changed\n").expect("edit");
    let refused =
        ops::release(&pool, &host, &who("s2", 20), &added.path, false).expect_err("not yours");
    assert_eq!(refused.code, "slot_leased");
    let released = ops::release(&pool, &host, &bypassing("s2", 20), &added.path, false)
        .expect("bypass releases");
    assert!(!released.already_free);
    assert!(
        released
            .warnings
            .iter()
            .any(|warning| warning.code == "slot_leased"),
        "{:?}",
        released.warnings
    );
    let kept = ops::release(&pool, &host, &bypassing("s2", 20), &dirty.path, false)
        .expect_err("dirty work stays");
    assert_eq!(kept.code, "dirty_slot");
    assert!(kept.message.contains("--force"), "{}", kept.message);
}

#[test]
fn bypass_takes_over_a_stale_holders_branch_and_keeps_its_work() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(20);
    let first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("add");
    host.advance(ops::STOP_GRACE_SECS);
    fs::write(first.path.join("a.txt"), "dirty\n").expect("dirty");
    let refused = ops::add(&pool, &host, &who("s2", 20), &existing("feature/a")).expect_err("held");
    assert_eq!(refused.code, "branch_held");
    let taken = ops::add(&pool, &host, &bypassing("s2", 20), &existing("feature/a"))
        .expect("bypass takes over");
    assert_eq!(taken.path, first.path);
    assert!(
        taken
            .warnings
            .iter()
            .any(|warning| warning.message.contains("holder gone")),
        "{:?}",
        taken.warnings
    );
    assert_eq!(
        fs::read_to_string(first.path.join("a.txt")).expect("kept"),
        "dirty\n"
    );
    let kept = ops::release(&pool, &host, &bypassing("s3", 20), &first.path, false)
        .expect_err("dirty work stays");
    assert_eq!(kept.code, "dirty_slot");
    assert!(kept.message.contains("--force"), "{}", kept.message);
}

#[test]
fn bypass_comes_from_the_agent_bypass_variable() {
    for (value, bypass) in [(None, false), (Some("0"), false), (Some("1"), true)] {
        let who = Who::from_env(&|name| {
            (name == dx_process::AGENT_BYPASS_ENV)
                .then_some(value)
                .flatten()
                .map(str::to_owned)
        });
        assert_eq!(who.bypass, bypass, "{value:?}");
    }
}

#[test]
fn hook_create_in_bypass_mode_grows_a_full_pool() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.max_slots.store(1, Ordering::SeqCst);
    let _first = ops::add(&pool, &host, &who("s1", 10), &create("feature/a")).expect("a");
    let input = serde_json::json!({"name": "agent one", "cwd": fixture.main});
    let full = hook::create(&pool, &host, &who("s1", 10), &input).expect_err("full");
    assert_eq!(full.code, "pool_full");
    let bypass = serde_json::json!({
        "name": "agent one", "cwd": fixture.main, "permission_mode": "bypassPermissions",
    });
    let created = hook::create(&pool, &host, &who("s1", 10), &bypass).expect("create");
    assert!(
        created
            .warnings
            .iter()
            .any(|warning| warning.code == "pool_full"),
        "{:?}",
        created.warnings
    );
}

#[test]
fn hook_create_on_full_disk_refuses() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.script_disk(&fixture.cache, FULL);
    let input = serde_json::json!({"name": "agent one", "cwd": fixture.main});
    let error = hook::create(&pool, &host, &who("s1", 10), &input).expect_err("full");
    assert_eq!(error.code, "disk_full");
}

#[test]
fn a_hook_created_slot_belongs_to_the_first_agent_that_works_in_it() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let input = serde_json::json!({"name": "agent one", "cwd": fixture.main});
    let path = hook::create(&pool, &host, &who("s1", 10), &input)
        .expect("create")
        .path;
    let slot = pool.slot_of(&path).expect("slot");
    let first = agent("s1", "a1", 10);
    let sibling = agent("s1", "a2", 10);
    assert_eq!(
        ops::claim(&pool, &host, &sibling, &fixture.main).expect("claim"),
        None
    );
    let refused = ops::release(&pool, &host, &sibling, &path, false).expect_err("not claimed");
    assert_eq!(refused.code, "slot_leased");
    let inside = path.join("sub");
    fs::create_dir_all(&inside).expect("mkdir");
    assert_eq!(
        ops::claim(&pool, &host, &first, &inside).expect("claim"),
        Some(slot)
    );
    assert_eq!(
        ops::claim(&pool, &host, &sibling, &path).expect("claim"),
        None
    );
    assert_eq!(
        ops::claim(&pool, &host, &agent("s2", "a1", 20), &path).expect("claim"),
        None
    );
    let record = pool.record(slot).expect("record");
    assert!(record.held_by(&first));
    assert!(!record.unclaimed);
    let again = ops::add(&pool, &host, &first, &existing("worktree-agent-one")).expect("reuse");
    assert!(again.reused);
    assert_eq!(again.slot, slot);
    let held = ops::add(&pool, &host, &sibling, &existing("worktree-agent-one")).expect_err("held");
    assert_eq!(held.code, "branch_held");
    let stop = serde_json::json!({"agent_id": "a1"});
    assert_eq!(
        hook::stop(&pool, &host, &first, &stop).expect("stop"),
        vec![slot]
    );
    host.advance(ops::STOP_GRACE_SECS);
    let row = ops::list(&pool, &host, false).expect("list").rows.remove(0);
    assert!(row.holder.expect("holder").ends_with("(gone)"));
    let released = ops::release(&pool, &host, &first, &path, false).expect("release");
    assert_eq!(released.slot, Some(slot));
    assert!(!pool.record(slot).expect("record").held);
}

#[test]
fn a_main_session_claims_its_own_hook_created_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let input = serde_json::json!({"name": "main", "cwd": fixture.main});
    let path = hook::create(&pool, &host, &me, &input)
        .expect("create")
        .path;
    let slot = pool.slot_of(&path).expect("slot");
    let _refusal = ops::release(&pool, &host, &me, &path, false).expect_err("refused");
    assert_eq!(
        ops::claim(&pool, &host, &me, &path).expect("claim"),
        Some(slot)
    );
    assert!(pool.record(slot).expect("record").held_by(&me));
    let released = ops::release(&pool, &host, &me, &path, false).expect("release");
    assert_eq!(released.slot, Some(slot));
    assert!(!pool.record(slot).expect("record").held);
}

#[test]
fn create_skips_an_agent_branch_that_exists_only_on_origin() {
    let fixture = Fixture::new();
    let clone = fixture.clone_origin();
    let _unused153 = dx_test_scratch::git(
        &clone,
        &clone,
        &["checkout", "--quiet", "-b", "worktree-agent-two"],
    )
    .unwrap();
    fs::write(clone.join("agent.txt"), "a\n").expect("write");
    let _unused154 = dx_test_scratch::git(&clone, &clone, &["add", "."]).unwrap();
    let _unused155 =
        dx_test_scratch::git(&clone, &clone, &["commit", "--quiet", "-m", "agent work"]).unwrap();
    let _unused156 = dx_test_scratch::git(
        &clone,
        &clone,
        &["push", "--quiet", "origin", "worktree-agent-two"],
    )
    .unwrap();
    let pushed = dx_test_scratch::git(&clone, &clone, &["rev-parse", "HEAD"]).unwrap();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let input = serde_json::json!({"name": "agent two", "cwd": fixture.main});
    let path = hook::create(&pool, &host, &me, &input)
        .expect("create")
        .path;
    let base =
        dx_test_scratch::git(&fixture.main, &fixture.main, &["rev-parse", "origin/main"]).unwrap();
    assert_ne!(base, pushed);
    assert_eq!(
        dx_test_scratch::git(&path, &path, &["rev-parse", "HEAD"]).unwrap(),
        base
    );
    assert_eq!(
        dx_test_scratch::git(&path, &path, &["branch", "--show-current"]).unwrap(),
        "worktree-agent-two-2"
    );
    assert_eq!(
        dx_test_scratch::git(
            &path,
            &path,
            &[
                "for-each-ref",
                "--format=%(upstream)",
                "refs/heads/worktree-agent-two-2"
            ]
        )
        .unwrap(),
        ""
    );
    let removal = serde_json::json!({"worktree_path": path});
    let _unused157 = hook::remove(&pool, &host, &me, &removal).expect("remove");
    let again = hook::create(&pool, &host, &me, &input)
        .expect("create again")
        .path;
    assert_eq!(
        dx_test_scratch::git(&again, &again, &["branch", "--show-current"]).unwrap(),
        "worktree-agent-two-2"
    );
}

fn push_agent_branch(fixture: &Fixture, branch: &str) -> PathBuf {
    let clone = fixture.clone_origin();
    let _unused158 =
        dx_test_scratch::git(&clone, &clone, &["checkout", "--quiet", "-b", branch]).unwrap();
    fs::write(clone.join("agent.txt"), "a\n").expect("write");
    let _unused159 = dx_test_scratch::git(&clone, &clone, &["add", "."]).unwrap();
    let _unused160 =
        dx_test_scratch::git(&clone, &clone, &["commit", "--quiet", "-m", "agent work"]).unwrap();
    let _unused161 =
        dx_test_scratch::git(&clone, &clone, &["push", "--quiet", "origin", branch]).unwrap();
    clone
}

#[test]
fn a_second_create_with_a_held_name_gets_the_next_branch() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    host.live(20);
    let input = serde_json::json!({"name": "agent two", "cwd": fixture.main});
    let first = hook::create(&pool, &host, &who("s1", 10), &input).expect("first");
    let same = hook::create(&pool, &host, &who("s1", 10), &input).expect("same session");
    let other = hook::create(&pool, &host, &who("s2", 20), &input).expect("other session");
    assert_ne!(first.slot, same.slot);
    assert_ne!(same.slot, other.slot);
    assert_eq!(
        dx_test_scratch::git(&first.path, &first.path, &["branch", "--show-current"]).unwrap(),
        "worktree-agent-two"
    );
    assert_eq!(
        dx_test_scratch::git(&same.path, &same.path, &["branch", "--show-current"]).unwrap(),
        "worktree-agent-two-2"
    );
    assert_eq!(
        dx_test_scratch::git(&other.path, &other.path, &["branch", "--show-current"]).unwrap(),
        "worktree-agent-two-3"
    );
}

fn concurrent_creates_with_one_name_get_different_branches(shared_session: bool) {
    let fixture = Fixture::new();
    let host = FakeHost::new();
    for n in 0..3u32 {
        host.live(100 + n);
    }
    let input = serde_json::json!({"name": "agent", "cwd": fixture.main});
    let results: Vec<_> = thread::scope(|scope| {
        let handles: Vec<_> = (0..3u32)
            .map(|n| {
                let pool = fixture.pool();
                let shared_host = &host;
                let shared_input = &input;
                scope.spawn(move || {
                    let session = if shared_session {
                        "s".to_owned()
                    } else {
                        format!("s{n}")
                    };
                    hook::create(&pool, shared_host, &who(&session, 100 + n), shared_input)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle_value| handle_value.join().expect("joins"))
            .collect()
    });
    let mut slots = Vec::new();
    let mut branches = Vec::new();
    for result in results {
        let added = result.expect("create");
        slots.push(added.slot);
        branches.push(
            dx_test_scratch::git(&added.path, &added.path, &["branch", "--show-current"]).unwrap(),
        );
    }
    slots.sort_unstable();
    slots.dedup();
    branches.sort();
    branches.dedup();
    assert_eq!(slots.len(), 3);
    assert_eq!(branches.len(), 3);
}

#[test]
fn concurrent_creates_with_one_name_from_one_shared_session_get_different_branches() {
    concurrent_creates_with_one_name_get_different_branches(true);
}

#[test]
fn concurrent_creates_with_one_name_from_separate_sessions_get_different_branches() {
    concurrent_creates_with_one_name_get_different_branches(false);
}

#[test]
fn create_ignores_a_deleted_origin_branch() {
    let fixture = Fixture::new();
    let clone = push_agent_branch(&fixture, "worktree-agent-two");
    let _unused162 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["fetch", "--quiet", "origin"],
    )
    .unwrap();
    let _unused163 = dx_test_scratch::git(
        &clone,
        &clone,
        &[
            "push",
            "--quiet",
            "origin",
            "--delete",
            "worktree-agent-two",
        ],
    )
    .unwrap();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let input = serde_json::json!({"name": "agent two", "cwd": fixture.main});
    let path = hook::create(&pool, &host, &who("s1", 10), &input)
        .expect("create")
        .path;
    assert_eq!(
        dx_test_scratch::git(&path, &path, &["branch", "--show-current"]).unwrap(),
        "worktree-agent-two"
    );
    let _unused164 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &[
            "show-ref",
            "--verify",
            "refs/remotes/origin/worktree-agent-two",
        ],
    )
    .unwrap();
}

#[test]
fn create_falls_back_to_local_refs_when_origin_is_unreachable() {
    let fixture = Fixture::new();
    let _unused165 = push_agent_branch(&fixture, "worktree-agent-two");
    let _unused166 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["fetch", "--quiet", "origin"],
    )
    .unwrap();
    let missing = fixture.main.parent().expect("root").join("missing.git");
    let _unused167 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["remote", "set-url", "origin", &missing.to_string_lossy()],
    )
    .unwrap();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let input = serde_json::json!({"name": "agent two", "cwd": fixture.main});
    let created = hook::create(&pool, &host, &who("s1", 10), &input).expect("create");
    assert_eq!(created.warnings[0].code, "fetch_failed");
    assert_eq!(
        dx_test_scratch::git(&created.path, &created.path, &["branch", "--show-current"]).unwrap(),
        "worktree-agent-two-2"
    );
}

fn advance_origin_main(fixture: &Fixture) {
    let clone = fixture.clone_origin();
    let _unused168 =
        dx_test_scratch::git(&clone, &clone, &["checkout", "--quiet", "main"]).unwrap();
    fs::write(clone.join("later.txt"), "l\n").expect("write");
    let _unused169 = dx_test_scratch::git(&clone, &clone, &["add", "."]).unwrap();
    let _unused170 =
        dx_test_scratch::git(&clone, &clone, &["commit", "--quiet", "-m", "later"]).unwrap();
    let _unused171 =
        dx_test_scratch::git(&clone, &clone, &["push", "--quiet", "origin", "main"]).unwrap();
    let _unused172 = dx_test_scratch::git(
        &fixture.main,
        &fixture.main,
        &["fetch", "--quiet", "origin"],
    )
    .unwrap();
}

#[test]
fn create_skips_a_local_agent_branch_already_behind_the_base() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let input = serde_json::json!({"name": "agent one", "cwd": fixture.main});
    let path = hook::create(&pool, &host, &me, &input)
        .expect("create")
        .path;
    let removal = serde_json::json!({"worktree_path": path});
    let _unused173 = hook::remove(&pool, &host, &me, &removal).expect("remove");
    advance_origin_main(&fixture);
    let again = hook::create(&pool, &host, &me, &input)
        .expect("create again")
        .path;
    assert_eq!(
        dx_test_scratch::git(&again, &again, &["branch", "--show-current"]).unwrap(),
        "worktree-agent-one-2"
    );
}

#[test]
fn create_resumes_a_local_agent_branch_with_unmerged_commits() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let input = serde_json::json!({"name": "agent one", "cwd": fixture.main});
    let path = hook::create(&pool, &host, &me, &input)
        .expect("create")
        .path;
    fs::write(path.join("work.txt"), "w\n").expect("write");
    let _unused174 = dx_test_scratch::git(&path, &path, &["add", "."]).unwrap();
    let _unused175 =
        dx_test_scratch::git(&path, &path, &["commit", "--quiet", "-m", "work"]).unwrap();
    let _unused176 = dx_test_scratch::git(
        &path,
        &path,
        &["push", "--quiet", "origin", "worktree-agent-one"],
    )
    .unwrap();
    let work = dx_test_scratch::git(&path, &path, &["rev-parse", "HEAD"]).unwrap();
    let removal = serde_json::json!({"worktree_path": path});
    let _unused177 = hook::remove(&pool, &host, &me, &removal).expect("remove");
    advance_origin_main(&fixture);
    let again = hook::create(&pool, &host, &me, &input)
        .expect("create again")
        .path;
    assert_eq!(
        dx_test_scratch::git(&again, &again, &["branch", "--show-current"]).unwrap(),
        "worktree-agent-one"
    );
    assert_eq!(
        dx_test_scratch::git(&again, &again, &["rev-parse", "HEAD"]).unwrap(),
        work
    );
}

#[test]
fn a_local_agent_branch_wins_over_origin() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let input = serde_json::json!({"name": "agent one", "cwd": fixture.main});
    let path = hook::create(&pool, &host, &me, &input)
        .expect("create")
        .path;
    let local = dx_test_scratch::git(&path, &path, &["rev-parse", "HEAD"]).unwrap();
    let removal = serde_json::json!({"worktree_path": path});
    let _unused178 = hook::remove(&pool, &host, &me, &removal).expect("remove");
    let clone = fixture.clone_origin();
    let _unused179 = dx_test_scratch::git(
        &clone,
        &clone,
        &["checkout", "--quiet", "-b", "worktree-agent-one"],
    )
    .unwrap();
    fs::write(clone.join("agent.txt"), "a\n").expect("write");
    let _unused180 = dx_test_scratch::git(&clone, &clone, &["add", "."]).unwrap();
    let _unused181 =
        dx_test_scratch::git(&clone, &clone, &["commit", "--quiet", "-m", "agent work"]).unwrap();
    let _unused182 = dx_test_scratch::git(
        &clone,
        &clone,
        &["push", "--quiet", "origin", "worktree-agent-one"],
    )
    .unwrap();
    let again = hook::create(&pool, &host, &me, &input)
        .expect("create again")
        .path;
    assert_eq!(
        dx_test_scratch::git(&again, &again, &["branch", "--show-current"]).unwrap(),
        "worktree-agent-one"
    );
    assert_eq!(
        dx_test_scratch::git(&again, &again, &["rev-parse", "HEAD"]).unwrap(),
        local
    );
}

#[test]
fn ten_agents_in_a_row_without_remove_hooks_use_at_most_two_slots() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    for n in 0..10u32 {
        let input = serde_json::json!({"name": format!("agent-{n}"), "cwd": fixture.main});
        let path = hook::create(&pool, &host, &me, &input)
            .expect("create")
            .path;
        fs::write(path.join("scratch.txt"), "x").expect("scratch");
        fs::remove_file(path.join("scratch.txt")).expect("clean again");
        host.advance(ops::STOP_GRACE_SECS);
    }
    assert!(pool.records().len() <= 2, "{:?}", pool.records());
}

#[test]
fn a_running_or_unfinished_agent_keeps_its_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = serde_json::json!({"name": "one", "cwd": fixture.main});
    let one = hook::create(&pool, &host, &me, &first).expect("one").path;
    let second = serde_json::json!({"name": "two", "cwd": fixture.main});
    let two = hook::create(&pool, &host, &me, &second).expect("two").path;
    assert_ne!(one, two, "a young lease is not recycled");
    host.advance(120);
    fs::write(two.join("work.txt"), "dirty").expect("dirty");
    let third = serde_json::json!({"name": "three", "cwd": fixture.main});
    let three = hook::create(&pool, &host, &me, &third).expect("three").path;
    assert_ne!(three, one);
    assert_ne!(three, two);
    for path in [&one, &two] {
        let record = pool.slot_of(path).and_then(|slot| pool.record(slot));
        assert!(
            record.is_some_and(|found| found.held),
            "a live holder keeps its slot however old"
        );
    }
    let a1 = agent("s1", "a1", 10);
    let slot = pool.slot_of(&one).expect("slot");
    assert_eq!(
        ops::claim(&pool, &host, &a1, &one).expect("claim"),
        Some(slot)
    );
    let stop = serde_json::json!({"agent_id": "a1"});
    assert_eq!(
        hook::stop(&pool, &host, &a1, &stop).expect("stop"),
        vec![slot]
    );
    host.advance(ops::STOP_GRACE_SECS);
    let fourth = serde_json::json!({"name": "four", "cwd": fixture.main});
    let four = hook::create(&pool, &host, &me, &fourth).expect("four").path;
    assert_ne!(
        four, one,
        "the slot freed by this create is not handed back"
    );
    assert!(!pool.record(slot).expect("record").held);
    let fifth = serde_json::json!({"name": "five", "cwd": fixture.main});
    let five = hook::create(&pool, &host, &me, &fifth).expect("five").path;
    assert_eq!(five, one, "a later create reuses the freed slot");
}

#[test]
fn a_clean_old_slot_with_a_live_holder_is_kept_by_create() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = serde_json::json!({"name": "one", "cwd": fixture.main});
    let one = hook::create(&pool, &host, &me, &first).expect("one").path;
    let slot = pool.slot_of(&one).expect("slot");
    let a1 = agent("s1", "a1", 10);
    assert_eq!(
        ops::claim(&pool, &host, &a1, &one).expect("claim"),
        Some(slot)
    );
    host.advance(86400);
    let second = serde_json::json!({"name": "two", "cwd": fixture.main});
    let two = hook::create(&pool, &host, &me, &second).expect("two").path;
    assert_ne!(two, one);
    assert!(pool.record(slot).expect("record").held);
    let stop = serde_json::json!({"agent_id": "a1"});
    let _unused183 = hook::stop(&pool, &host, &a1, &stop).expect("stop");
    host.advance(ops::STOP_GRACE_SECS);
    let third = serde_json::json!({"name": "three", "cwd": fixture.main});
    let three = hook::create(&pool, &host, &me, &third).expect("three").path;
    assert_ne!(three, one);
    assert!(!pool.record(slot).expect("record").held);
    let fourth = serde_json::json!({"name": "four", "cwd": fixture.main});
    let four = hook::create(&pool, &host, &me, &fourth).expect("four").path;
    assert_eq!(four, one);
}

#[test]
fn a_main_session_slot_is_never_recycled_by_create() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    host.live(10);
    let me = who("s1", 10);
    let first = serde_json::json!({"name": "main", "cwd": fixture.main});
    let one = hook::create(&pool, &host, &me, &first).expect("one").path;
    let slot = pool.slot_of(&one).expect("slot");
    assert_eq!(
        ops::claim(&pool, &host, &me, &one).expect("claim"),
        Some(slot)
    );
    host.advance(86400);
    let second = serde_json::json!({"name": "two", "cwd": fixture.main});
    let two = hook::create(&pool, &host, &me, &second).expect("two").path;
    assert_ne!(two, one);
    assert!(pool.record(slot).expect("record").held);
}

#[test]
fn hook_create_does_not_recycle_a_busy_agent_slot() {
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let me = who("s1", 10);
    let first = serde_json::json!({"name": "one", "cwd": fixture.main});
    let one = hook::create(&pool, &host, &me, &first).expect("one").path;
    let slot = pool.slot_of(&one).expect("slot");
    host.advance(120);
    let running = run_dx_in(&pool, slot);
    let second = serde_json::json!({"name": "two", "cwd": fixture.main});
    let two = hook::create(&pool, &host, &me, &second).expect("two").path;
    assert_ne!(two, one);
    assert!(pool.record(slot).is_some_and(|record| record.held));
    drop(running);
    host.advance(ops::STOP_GRACE_SECS);
    let third = serde_json::json!({"name": "three", "cwd": fixture.main});
    let _unused184 = hook::create(&pool, &host, &me, &third).expect("three");
    assert!(pool.record(slot).is_some_and(|record| !record.held));
}

#[test]
fn hook_input_must_be_json_with_a_name() {
    let _refusal = hook::parse("not json").expect_err("not json");
    let fixture = Fixture::new();
    let pool = fixture.pool();
    let host = FakeHost::new();
    let refused =
        hook::create(&pool, &host, &who("s", 1), &serde_json::json!({})).expect_err("no name");
    assert!(refused.usage);
}

#[test]
fn branch_names_are_made_from_the_agent_name() {
    assert_eq!(hook::branch_for("agent-1"), "worktree-agent-1");
    assert_eq!(hook::branch_for("a b/c"), "worktree-a-b-c");
}
