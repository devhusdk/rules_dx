pub const HOST_LICENSES: &[&str] = if cfg!(windows) {
    &["visual-studio-build-tools"]
} else {
    &[]
};

#[must_use]
#[inline]
pub fn host_license_args() -> Vec<&'static str> {
    HOST_LICENSES
        .iter()
        .flat_map(|id| ["--accept-license", id])
        .collect()
}

#[must_use]
#[inline]
pub fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(ToString::to_string).collect()
}

// Why: a printed command is only right when the shell hands dx the words that were meant.
#[must_use]
#[inline]
pub fn pasted_words(command: &str, windows: bool) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = None::<String>;
    let mut cells = command.chars().peekable();
    while let Some(cell) = cells.next() {
        match cell {
            ' ' => words.extend(word.take()),
            '\'' | '"' => {
                let mut text = String::new();
                while let Some(inner) = cells.next() {
                    let single = |mark: char| matches!(mark, '\'' | '\u{2018}'..='\u{201b}');
                    if windows && cell == '\'' && single(inner) {
                        if cells.next_if(|&next| single(next)).is_none() {
                            break;
                        }
                    } else if inner == cell {
                        break;
                    }
                    text.push(inner);
                }
                if windows {
                    let ending = text.len() - text.trim_end_matches('\\').len();
                    text.truncate(text.len() - ending / 2);
                }
                word.get_or_insert_default().push_str(&text);
            }
            '\\' if !windows => word.get_or_insert_default().extend(cells.next()),
            _ => word.get_or_insert_default().push(cell),
        }
    }
    words.extend(word);
    words
}

#[must_use]
#[inline]
pub fn graph_rule(name: &str, inputs: &[&str], tags: &[&str]) -> String {
    render_graph_rule(name, None, inputs, tags)
}

#[must_use]
#[inline]
pub fn graph_rule_of_kind(name: &str, kind: &str, inputs: &[&str], tags: &[&str]) -> String {
    render_graph_rule(name, Some(kind), inputs, tags)
}

#[must_use]
#[inline]
pub fn graph_rule_from(name: &str, class_key: &str, inputs: &[&str]) -> String {
    let class = class_key.rsplit('%').next().unwrap_or_default();
    serde_json::json!({"type": "RULE", "rule": {
        "name": name,
        "ruleClass": class,
        "ruleClassKey": class_key,
        "ruleInput": inputs,
    }})
    .to_string()
}

#[must_use]
#[inline]
pub fn graph_rule_with_aspect(
    name: &str,
    inputs: &[&str],
    aspect_inputs: &[&str],
    tags: &[&str],
) -> String {
    let rule_inputs: Vec<&str> = aspect_inputs.iter().chain(inputs).copied().collect();
    serde_json::json!({"type": "RULE", "rule": {
        "name": name,
        "ruleInput": rule_inputs,
        "attribute": [
            {"name": "$driver", "type": "LABEL_LIST", "stringListValue": aspect_inputs},
            {"name": "tags", "stringListValue": tags},
        ],
    }})
    .to_string()
}

fn render_graph_rule(name: &str, kind: Option<&str>, inputs: &[&str], tags: &[&str]) -> String {
    let mut rule = serde_json::json!({
        "name": name,
        "ruleInput": inputs,
        "attribute": [{"name": "tags", "stringListValue": tags}],
    });
    if let (Some(kind), Some(fields)) = (kind, rule.as_object_mut()) {
        let _unused = fields.insert("ruleClass".to_owned(), serde_json::json!(kind));
    }
    serde_json::json!({"type": "RULE", "rule": rule}).to_string()
}

#[must_use]
#[inline]
pub fn graph_stdout(lines: &[String]) -> String {
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

#[track_caller]
#[inline]
pub fn json_events(out: &str) -> Vec<serde_json::Value> {
    out.lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()
        .unwrap_or_else(|err| panic!("NDJSON: {err}"))
}

#[must_use]
#[track_caller]
#[inline]
pub fn event_kinds(events: &[serde_json::Value]) -> Vec<&str> {
    events
        .iter()
        .map(|event| {
            event["event"]
                .as_str()
                .unwrap_or_else(|| panic!("event without a kind: {event}"))
        })
        .collect()
}

#[must_use]
#[track_caller]
#[inline]
pub fn event<'a>(events: &'a [serde_json::Value], kind: &str) -> &'a serde_json::Value {
    events
        .iter()
        .find(|event| event["event"] == serde_json::json!(kind))
        .unwrap_or_else(|| panic!("missing {kind} event"))
}

#[must_use]
#[inline]
pub fn events_of_kind<'a>(
    events: &'a [serde_json::Value],
    kind: &str,
) -> Vec<&'a serde_json::Value> {
    events
        .iter()
        .filter(|event| event["event"] == serde_json::json!(kind))
        .collect()
}

#[must_use]
#[inline]
pub fn event_codes(events: &[serde_json::Value]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| event["code"].as_str())
        .collect()
}

pub type ChangeEffect = (String, String, String);

#[must_use]
#[track_caller]
#[inline]
pub fn change_effects(out: &str) -> Vec<ChangeEffect> {
    events_of_kind(&json_events(out), "change")
        .into_iter()
        .map(|change| {
            let field = |key: &str| change[key].as_str().unwrap_or_default().to_owned();
            (field("path"), field("effect"), field("reason"))
        })
        .collect()
}

#[must_use]
#[inline]
pub fn applied_change(path: &str) -> ChangeEffect {
    (path.to_owned(), "applied".to_owned(), String::new())
}

#[must_use]
#[inline]
pub fn refused_change(path: &str, reason: &str) -> ChangeEffect {
    (path.to_owned(), "refused".to_owned(), reason.to_owned())
}

#[must_use]
#[inline]
pub fn not_applied(err: &str) -> Vec<ChangeEffect> {
    err.lines()
        .filter_map(|line| {
            let (path, reason) = line.strip_prefix("Not applied: ")?.rsplit_once(" (")?;
            Some(refused_change(path, reason.strip_suffix(')')?))
        })
        .collect()
}

#[must_use]
#[inline]
pub fn patch_paths(patch: &str) -> Vec<&str> {
    patch
        .lines()
        .filter_map(|line| line.strip_prefix("+++ b/"))
        .collect()
}

#[must_use]
#[inline]
pub fn plan_summaries(text: &str) -> Vec<(&str, &str)> {
    text.lines()
        .filter_map(|line| line.strip_prefix("Running ")?.split_once(" for "))
        .collect()
}

#[must_use]
#[inline]
pub fn generated_files(text: &str) -> Vec<(&str, &str)> {
    text.lines()
        .filter_map(|line| {
            let (verb, path) = line.split_once(' ')?;
            matches!(verb, "Created" | "Modified").then_some((verb, path))
        })
        .collect()
}

#[must_use]
#[inline]
pub fn next_steps(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| line.strip_prefix("next: "))
        .collect()
}

#[must_use]
#[inline]
pub fn dx_notes(err: &str) -> Vec<&str> {
    err.lines()
        .filter_map(|line| line.strip_prefix("dx: "))
        .collect()
}

#[must_use]
#[inline]
pub fn stderr_diagnostics(err: &str) -> Vec<(&str, &str)> {
    err.lines()
        .filter_map(|line| {
            let line = line.strip_prefix("dx: ")?;
            let (code, message) = line
                .strip_prefix("warning: ")
                .unwrap_or(line)
                .split_once(": ")?;
            code.bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
                .then_some((code, message))
        })
        .collect()
}

#[must_use]
#[track_caller]
#[inline]
pub fn finished_event(events: &[serde_json::Value]) -> &serde_json::Value {
    let last = events
        .last()
        .unwrap_or_else(|| panic!("no events, so no command_finished"));
    assert_eq!(
        last["event"], "command_finished",
        "the last event is not command_finished: {events:?}"
    );
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    const STREAM: &str = concat!(
        r#"{"event":"command_started","exit_code":0}"#,
        "\n",
        r#"{"event":"notice","detail":"//a:one"}"#,
        "\n",
        r#"{"event":"command_finished","exit_code":0}"#,
        "\n",
    );

    #[test]
    fn strings_owns_every_word_in_order() {
        assert_eq!(
            strings(&["lint", "--check", "lint"]),
            vec!["lint".to_owned(), "--check".to_owned(), "lint".to_owned()]
        );
    }

    #[test]
    fn graph_stdout_holds_one_rule_per_line() {
        let out = graph_stdout(&[
            graph_rule("//a:lib", &["//a:a.txt"], &[]),
            graph_rule("//a:t", &["//a:lib"], &["manual"]),
        ]);
        let rules: Vec<serde_json::Value> = out
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0]["rule"]["ruleInput"][0], "//a:a.txt");
        assert_eq!(
            rules[1]["rule"]["attribute"][0]["stringListValue"][0],
            "manual"
        );
    }

    #[test]
    fn strings_owns_nothing_from_no_words() {
        assert_eq!(strings(&[]), Vec::<String>::new());
    }

    #[test]
    fn json_events_reads_one_value_per_line() {
        let events = json_events(STREAM);
        assert_eq!(events.len(), 3);
        assert_eq!(events[1]["detail"], serde_json::json!("//a:one"));
    }

    #[test]
    fn json_events_reads_nothing_from_empty_output() {
        assert_eq!(json_events(""), Vec::<serde_json::Value>::new());
    }

    #[test]
    #[should_panic(expected = "NDJSON")]
    fn json_events_rejects_a_line_that_is_not_json() {
        let _unused = json_events("{\"event\":\"notice\"}\nnot json\n");
    }

    #[test]
    fn event_kinds_reports_every_kind_in_order() {
        assert_eq!(
            event_kinds(&json_events(STREAM)),
            vec!["command_started", "notice", "command_finished"]
        );
    }

    #[test]
    #[should_panic(expected = "event")]
    fn event_kinds_rejects_an_event_without_a_kind() {
        drop(event_kinds(&json_events(r#"{"detail":"//a:one"}"#)));
    }

    #[test]
    fn event_returns_the_first_event_of_a_kind() {
        let events = json_events(STREAM);
        assert_eq!(event(&events, "notice")["detail"], "//a:one");
    }

    #[test]
    fn event_prefers_the_earlier_of_two_events_of_a_kind() {
        let events = json_events(concat!(
            r#"{"event":"notice","detail":"first"}"#,
            "\n",
            r#"{"event":"notice","detail":"second"}"#,
            "\n",
        ));
        assert_eq!(event(&events, "notice")["detail"], "first");
    }

    #[test]
    fn event_codes_lists_the_code_of_every_coded_event_in_order() {
        let events = json_events(concat!(
            r#"{"event":"command_started"}"#,
            "\n",
            r#"{"event":"notice","code":"disk_low"}"#,
            "\n",
            r#"{"event":"error","code":"bazel_failed"}"#,
            "\n",
        ));
        assert_eq!(event_codes(&events), vec!["disk_low", "bazel_failed"]);
    }

    #[test]
    fn finished_event_is_the_last_event() {
        let events = json_events(STREAM);
        assert_eq!(finished_event(&events)["exit_code"], 0i32);
    }

    #[test]
    #[should_panic(expected = "the last event is not command_finished")]
    fn finished_event_rejects_a_stream_that_ends_early() {
        let events = json_events(r#"{"event":"command_started","exit_code":0}"#);
        assert!(finished_event(&events).is_null());
    }

    #[test]
    #[should_panic(expected = "no events")]
    fn finished_event_rejects_an_empty_stream() {
        assert!(finished_event(&[]).is_null());
    }

    #[test]
    #[should_panic(expected = "missing error event")]
    fn event_panics_when_the_kind_is_absent() {
        assert!(event(&json_events(STREAM), "error").is_null());
    }

    #[test]
    fn events_of_kind_returns_every_match_in_order() {
        let events = json_events(concat!(
            r#"{"event":"notice","detail":"first"}"#,
            "\n",
            r#"{"event":"error","detail":"boom"}"#,
            "\n",
            r#"{"event":"notice","detail":"second"}"#,
            "\n",
        ));
        let notices = events_of_kind(&events, "notice");
        assert_eq!(notices.len(), 2);
        assert_eq!(notices[0]["detail"], "first");
        assert_eq!(notices[1]["detail"], "second");
        assert_eq!(
            events_of_kind(&events, "warning"),
            Vec::<&serde_json::Value>::new()
        );
    }

    #[test]
    fn graph_rule_of_kind_names_the_rule_class() {
        let line = graph_rule_of_kind("//a:gen", "genrule", &["//a:in"], &[]);
        let rule: serde_json::Value = serde_json::from_str(&line).expect("json");
        assert_eq!(rule["rule"]["ruleClass"], "genrule");
        assert_eq!(rule["rule"]["name"], "//a:gen");
        let plain: serde_json::Value =
            serde_json::from_str(&graph_rule("//a:lib", &[], &[])).expect("json");
        assert!(plain["rule"].get("ruleClass").is_none());
    }

    #[test]
    fn change_effects_reads_path_effect_and_reason_of_each_change() {
        let out = concat!(
            r#"{"event":"change","path":"a","effect":"applied"}"#,
            "\n",
            r#"{"event":"notice","path":"x"}"#,
            "\n",
            r#"{"event":"change","path":"b","effect":"refused","reason":"stale_source"}"#,
            "\n",
        );
        assert_eq!(
            change_effects(out),
            vec![applied_change("a"), refused_change("b", "stale_source")]
        );
    }

    #[test]
    fn patch_paths_names_each_new_side_file_header() {
        let patch = "--- a/x.py\n+++ b/x.py\n@@ -1 +1 @@\n-+++ b/no.py\n++++ b/no.py\n--- /dev/null\n+++ b/y.py\n";
        assert_eq!(patch_paths(patch), vec!["x.py", "y.py"]);
    }

    #[test]
    fn plan_summaries_split_each_running_line_into_work_and_scope() {
        let text = "Running format analysis for //a //b (offline)\nno findings\nRunning generate for //...\n";
        assert_eq!(
            plan_summaries(text),
            vec![
                ("format analysis", "//a //b (offline)"),
                ("generate", "//...")
            ]
        );
    }

    #[test]
    fn generated_files_read_each_created_or_modified_line() {
        let text = "Running generate for //...\nModified a/BUILD.bazel\nCreated b c/BUILD.bazel\nIgnored import 'x' in a [go]: y\n";
        assert_eq!(
            generated_files(text),
            vec![
                ("Modified", "a/BUILD.bazel"),
                ("Created", "b c/BUILD.bazel")
            ]
        );
    }

    #[test]
    fn stderr_diagnostics_split_each_coded_dx_line_into_code_and_message() {
        let err = "progress\ndx: diff_failed: no change for \"a\": identical\n  excerpt\ndx: bare\ndx: skipped 1 target: x\ndx: warning: sync_failed: exit 1; next: dx sync\n";
        assert_eq!(
            stderr_diagnostics(err),
            vec![
                ("diff_failed", "no change for \"a\": identical"),
                ("sync_failed", "exit 1; next: dx sync")
            ]
        );
    }

    #[test]
    fn next_steps_and_dx_notes_read_each_line_after_their_prefix() {
        let err = "progress\nnext: run dx check\ndx: skipped 1 target\n  next: indented\ndx: diff_failed: x\n";
        assert_eq!(next_steps(err), vec!["run dx check"]);
        assert_eq!(dx_notes(err), vec!["skipped 1 target", "diff_failed: x"]);
    }

    #[test]
    fn not_applied_reads_each_refusal_line_as_a_refused_change() {
        let err = "Not applied: a b.py (stale_source)\nnext: rerun\nNot applied: c.py (io_error)\n";
        assert_eq!(
            not_applied(err),
            vec![
                refused_change("a b.py", "stale_source"),
                refused_change("c.py", "io_error")
            ]
        );
    }
}
