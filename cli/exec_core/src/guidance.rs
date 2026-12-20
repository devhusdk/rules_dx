use dx_plan::args::QualityRequest;
use dx_plan::plan::quality;

use dx_plan::plan::shell_quote;

pub const EVIDENCE_GAP_NEXT: &str =
    "next: fix the test or coverage problem reported above and run the command again.";

pub const REPORT_WRITABLE_NEXT: &str =
    "next: make the report destination writable and run the command again.";

pub const DISK_FULL_NEXT: &str =
    "next: free disk space (try `dx worktree prune --apply`) and run the command again.";

pub const REPORT_BUG_NEXT: &str =
    "next: dx built an inconsistent report; file a dx bug with the error above.";

pub const REPORT_IS_DIRECTORY_NEXT: &str =
    "next: name a report file, not a directory, and run the command again.";

pub const REPORT_PARENT_MISSING_NEXT: &str =
    "next: create the report's parent directory and run the command again.";

pub const REPORT_STDOUT_NEXT: &str = "next: keep stdout open until dx finishes, or write the report to a file, and run the command again.";

#[inline]
#[must_use]
pub fn report_write_next(kind: std::io::ErrorKind) -> &'static str {
    use std::io::ErrorKind;
    match kind {
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => REPORT_WRITABLE_NEXT,
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => DISK_FULL_NEXT,
        ErrorKind::InvalidFilename => {
            "next: pick a shorter or valid report file name and run the command again."
        }
        _ => "next: fix the write error above and run the command again.",
    }
}

#[inline]
#[must_use]
pub fn sarif_render_next(error: &dx_plan::reports::ReportError) -> &'static str {
    use dx_plan::reports::ReportError;
    match error {
        ReportError::StaleSnapshot { .. } => {
            "next: a source file changed while dx ran; run the command again."
        }
        ReportError::UnreadableSnapshot { .. } => {
            "next: make the source file readable, or run the command again if it was removed."
        }
        ReportError::NonUtf8Snapshot { .. } => {
            "next: save the source file as UTF-8, or drop the SARIF report, and run the command again."
        }
        _ => REPORT_BUG_NEXT,
    }
}

fn echoed(options: &[String]) -> (Vec<String>, bool) {
    let mut words = Vec::new();
    let mut changed = false;
    let mut index = 0;
    while let Some(option) = options.get(index) {
        let paired = option.starts_with("--")
            && !option.contains('=')
            && options.get(index + 1).is_some_and(|next| {
                !next.starts_with("--") && !next.starts_with("//") && !next.starts_with('@')
            });
        let Some(unit) = options.get(index..index + if paired { 2 } else { 1 }) else {
            break;
        };
        index += unit.len();
        let (safe, withheld) = quality::partition_provenance_options(unit);
        if withheld.is_empty() && safe == unit {
            words.extend_from_slice(unit);
        } else {
            changed = true;
        }
    }
    (words, changed)
}

#[inline]
#[must_use]
pub fn command_line(request: &QualityRequest, apply: bool) -> String {
    let command = match request.origin.as_ref() {
        Some(origin) => origin.command,
        None => request.command,
    };
    let mut words = vec!["dx".to_owned(), command.name().to_owned()];
    if apply {
        words.push("--apply".to_owned());
    }
    if let Some(workspace) = request.workspace.as_ref() {
        words.push("--workspace".to_owned());
        words.push(shell_quote(workspace));
    }
    for option in echoed(&request.bazel_startup_options).0 {
        words.push(shell_quote(&format!("--bazel-startup-option={option}")));
    }
    let targets = match request.origin.as_ref() {
        Some(origin) => &*origin.targets,
        None => &*request.targets,
    };
    words.extend(targets.iter().map(|target| shell_quote(target)));
    let options: Vec<String> = echoed(&request.bazel_options)
        .0
        .iter()
        .map(|option| shell_quote(option))
        .collect();
    if !options.is_empty() {
        words.push("--".to_owned());
        words.extend(options);
    }
    words.join(" ")
}

#[inline]
#[must_use]
pub fn omitted_options(request: &QualityRequest) -> bool {
    echoed(&request.bazel_options).1 || echoed(&request.bazel_startup_options).1
}

#[inline]
#[must_use]
pub fn apply_hint(request: &QualityRequest, files: usize) -> String {
    let mut line = format!(
        "{files} file(s) need changes. Apply them with: {}",
        command_line(request, true)
    );
    if omitted_options(request) {
        line.push_str(" (add your credential options again)");
    }
    line
}

#[inline]
#[must_use]
pub fn rerun_hint(request: &QualityRequest, action: &str) -> String {
    let mut line = format!("next: {action}, then run: {}", command_line(request, false));
    if omitted_options(request) {
        line.push_str(" (add your credential options again)");
    }
    line
}

#[inline]
#[must_use]
pub fn next_action(code: &str) -> Option<&'static str> {
    Some(match code {
        "bazel_failed" => "next: fix the Bazel error above and run the command again.",
        "analysis_failed" => "next: fix the Bazel analysis error above and run the command again.",
        "query_failed" => {
            "next: check the scope in the query error above and run the command again."
        }
        "invalid_scope" | "no_owner" | "no_tests" => {
            "next: check the target or path scope and run the command again."
        }
        "report_failed" => REPORT_WRITABLE_NEXT,
        "disk_full" => DISK_FULL_NEXT,
        "server_out_of_memory" => {
            "next: the Bazel server ran out of its heap; narrow the scope (one package instead of `//...`) and run the command again, or free memory."
        }
        "server_crashed" => "next: the Bazel server crashed; run the command again.",
        "invalid_bep" | "unreadable_bep" | "collection_failed" | "invalid_result" => {
            "next: results are incomplete; run the command again."
        }
        "no_capability" => {
            "next: pick a target that has a dx environment or codegen and run the command again."
        }
        "clean_failed" => {
            "next: check that the workspace and .dx are readable and writable and run the command again."
        }
        "launch_failed" => "next: install Bazelisk as `bazel` and put it on PATH.",
        "managed_commit_failed" => {
            "next: run `dx sync` again; if it still fails, check that .dx is writable."
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_plan::args;
    use dx_plan::args::Command;
    use dx_plan::args::UmbrellaOrigin;
    use dx_testing::cli;
    pub(super) fn request() -> QualityRequest {
        request_of(&[
            "lint",
            "--workspace",
            "/repo dir/it's",
            "//a:one",
            "//b c:d",
            "--",
            "--config=ci",
        ])
    }

    pub(super) fn request_of(words: &[&str]) -> QualityRequest {
        args::parse(&cli::strings(words))
            .expect("parse")
            .quality_request()
            .expect("quality")
    }

    #[test]
    fn quote_leaves_plain_words_and_wraps_the_rest() {
        assert_eq!(shell_quote("//a:one"), "//a:one");
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(shell_quote("$(x)"), "'$(x)'");
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn apply_command_keeps_workspace_scope_and_configuration() {
        assert_eq!(
            command_line(&request(), true),
            "dx lint --apply --workspace '/repo dir/it'\\''s' //a:one '//b c:d' -- --config=ci"
        );
        assert_eq!(
            apply_hint(&request(), 2),
            "2 file(s) need changes. Apply them with: dx lint --apply --workspace '/repo dir/it'\\''s' //a:one '//b c:d' -- --config=ci"
        );
    }

    fn umbrella(command: Command, targets: &[&str]) -> QualityRequest {
        let mut request = request_of(&["format", "//a:x", "//a:y", "--", "--config=ci"]);
        request.origin = Some(UmbrellaOrigin {
            command,
            targets: targets.iter().map(|&target| target.to_owned()).collect(),
        });
        request
    }

    #[test]
    fn umbrella_hints_name_the_umbrella_command_and_user_scope() {
        let patterns = umbrella(Command::Check, &["//a/..."]);
        assert_eq!(
            command_line(&patterns, true),
            "dx check --apply //a/... -- --config=ci"
        );
        assert_eq!(
            apply_hint(&patterns, 3),
            "3 file(s) need changes. Apply them with: dx check --apply //a/... -- --config=ci"
        );
        assert_eq!(
            rerun_hint(&patterns, "fix it"),
            "next: fix it, then run: dx check //a/... -- --config=ci"
        );
        let mut secret = umbrella(Command::Check, &["//a/..."]);
        secret.bazel_options = vec!["--remote_header=x-token=abc".to_owned()];
        assert_eq!(
            apply_hint(&secret, 1),
            "1 file(s) need changes. Apply them with: dx check --apply //a/... (add your credential options again)"
        );
    }

    #[test]
    fn credential_options_never_enter_a_suggested_command() {
        let mut secret = request();
        secret.bazel_options = vec![
            "--remote_header=Authorization=Bearer abc".to_owned(),
            "--config=ci".to_owned(),
        ];
        let line = command_line(&secret, true);
        assert!(!line.contains("abc") && !line.contains("Bearer"), "{line}");
        assert!(line.ends_with("-- --config=ci"), "{line}");
        assert!(apply_hint(&secret, 1).ends_with("(add your credential options again)"));
    }

    #[test]
    fn hints_redact_url_credentials_and_env_values() {
        let mut secret = request();
        secret.bazel_options = cli::strings(&[
            "--remote_cache=https://u:p@h",
            "--bes_backend=grpcs://u:p@h",
            "--action_env=GH_PAT=x",
            "--action_env",
            "GH_PAT=x",
            "--bes_header",
            "x=hunter2",
            "--config=ci",
        ]);
        for line in [apply_hint(&secret, 1), rerun_hint(&secret, "fix")] {
            for leaked in ["u:p", "GH_PAT=x", "hunter2"] {
                assert!(!line.contains(leaked), "{line}");
            }
            assert!(
                !line.contains("(value)") && !line.contains("--bes_header"),
                "{line}"
            );
            assert!(
                line.ends_with("-- --config=ci (add your credential options again)"),
                "{line}"
            );
        }
    }

    #[test]
    fn startup_option_secrets_are_withheld() {
        let mut secret = request();
        secret.bazel_startup_options = cli::strings(&["--host_jvm_args=-Dauth.token=hunter2"]);
        let line = apply_hint(&secret, 1);
        assert!(!line.contains("hunter2"), "{line}");
        assert!(
            line.ends_with("(add your credential options again)"),
            "{line}"
        );
    }

    #[test]
    fn split_secret_values_drop_their_flag_and_keep_order() {
        let mut secret = request();
        secret.bazel_options = cli::strings(&[
            "--keep_going",
            "--copt",
            "-DAPI_KEY=x",
            "--config=ci",
            "--remote_header=A=b",
            "--action_env=GH_PAT=x",
            "--define",
            "version=1.2",
            "//pkg:extra",
        ]);
        assert!(
            command_line(&secret, false)
                .ends_with("-- --keep_going --config=ci --define version=1.2 //pkg:extra"),
            "{}",
            command_line(&secret, false)
        );
        assert!(omitted_options(&secret));
    }

    #[test]
    fn safe_only_options_add_no_note() {
        let mut safe = request();
        safe.bazel_options = cli::strings(&["--config=ci", "--remote_cache=grpcs://cache.example"]);
        let line = apply_hint(&safe, 1);
        assert!(
            line.ends_with("-- --config=ci --remote_cache=grpcs://cache.example"),
            "{line}"
        );
        assert!(!line.contains("credential"), "{line}");
    }

    #[test]
    fn a_rerun_is_a_check() {
        let line = rerun_hint(&request(), "fix the report path");
        assert!(
            line.starts_with("next: fix the report path, then run: dx lint "),
            "{line}"
        );
        assert!(!line.contains("--apply"), "{line}");
    }

    #[test]
    fn the_out_of_memory_hint_names_the_heap() {
        let text = next_action("server_out_of_memory").expect("hint");
        assert!(text.contains("ran out of its heap"), "{text}");
        assert!(text.contains("narrow the scope"), "{text}");
    }

    #[test]
    fn next_actions_cover_failures_with_a_supported_fix() {
        for code in [
            "bazel_failed",
            "analysis_failed",
            "query_failed",
            "report_failed",
            "invalid_bep",
            "disk_full",
            "no_capability",
            "clean_failed",
            "managed_commit_failed",
            "launch_failed",
        ] {
            let text = next_action(code).expect(code);
            assert!(text.starts_with("next: "), "{text}");
            for banned in [
                "dry-run",
                "dx bazel",
                "dx verify",
                "rerun",
                "hooks",
                "setup",
                "clean",
                "reset",
            ] {
                assert!(!text.contains(banned), "{text}");
            }
        }
        assert_eq!(next_action("tests_failed"), None);
    }
}
