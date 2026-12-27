use dx_error::code::ErrorCode;
use dx_plan::args::{AGENT_QUIET_FLAGS, QualityRequest};
use dx_plan::plan::quality;

use dx_plan::plan::shell_quote;
use dx_process_core::shell::{shell_note, workspace_flag};

pub const EVIDENCE_GAP_NEXT: &str =
    "next: fix the test or coverage problem reported above and run the command again.";

pub const REPORT_WRITABLE_NEXT: &str = ErrorCode::ReportFailed.next();

pub const DISK_FULL_NEXT: &str = ErrorCode::DiskFull.next();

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

fn passed(options: &[String]) -> Vec<String> {
    let mut passed = options.to_vec();
    if let Some(start) = options
        .windows(AGENT_QUIET_FLAGS.len())
        .position(|run| run == AGENT_QUIET_FLAGS)
    {
        drop(passed.drain(start..start + AGENT_QUIET_FLAGS.len()));
    }
    passed
}

fn command_line(request: &QualityRequest, apply: bool, windows: bool) -> String {
    let command = match request.origin.as_ref() {
        Some(origin) => origin.command,
        None => request.command,
    };
    let mut words = vec!["dx".to_owned(), command.name().to_owned()];
    if apply {
        words.push("--apply".to_owned());
    }
    if let Some(workspace) = request.workspace.as_ref() {
        words.push(workspace_flag(workspace, windows));
    }
    for option in echoed(&request.bazel_startup_options).0 {
        words.push(shell_quote(&format!("--bazel-startup-option={option}")));
    }
    let targets = match request.origin.as_ref() {
        Some(origin) => &*origin.targets,
        None => &*request.targets,
    };
    words.extend(targets.iter().map(|target| shell_quote(target)));
    let options: Vec<String> = echoed(&passed(&request.bazel_options))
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
    apply_hint_for(request, files, cfg!(windows))
}

fn apply_hint_for(request: &QualityRequest, files: usize, windows: bool) -> String {
    let mut line = format!(
        "{files} file(s) need changes. Apply them{} with: {}",
        shell_note(request.workspace.as_deref().as_slice(), windows),
        command_line(request, true, windows)
    );
    if omitted_options(request) {
        line.push_str(" (add your credential options again)");
    }
    line
}

#[inline]
#[must_use]
pub fn fix_hint(request: &QualityRequest) -> String {
    fix_hint_for(request, cfg!(windows))
}

fn fix_hint_for(request: &QualityRequest, windows: bool) -> String {
    let mut line = format!(
        "next: to fix the files that need changes, run{}: {}",
        shell_note(request.workspace.as_deref().as_slice(), windows),
        command_line(request, true, windows)
    );
    if omitted_options(request) {
        line.push_str(" (add your credential options again)");
    }
    line
}

#[inline]
#[must_use]
pub fn rerun_hint(request: &QualityRequest, action: &str) -> String {
    rerun_hint_for(request, action, cfg!(windows))
}

fn rerun_hint_for(request: &QualityRequest, action: &str, windows: bool) -> String {
    let mut line = format!(
        "next: {action}, then run{}: {}",
        shell_note(request.workspace.as_deref().as_slice(), windows),
        command_line(request, false, windows)
    );
    if omitted_options(request) {
        line.push_str(" (add your credential options again)");
    }
    line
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
        for (workspace, windows, shell, shown) in [
            ("/repo dir/it's", false, "", r"'/repo dir/it'\''s'"),
            ("/repo dir/it's", true, "", "\"/repo dir/it's\""),
            ("/%NAME%", true, " in PowerShell", "'/%NAME%'"),
            ("-ws", false, "", "-ws"),
        ] {
            let mut scoped = request();
            scoped.workspace = Some(workspace.to_owned());
            let rest = format!("--workspace={shown} //a:one '//b c:d' -- --config=ci");
            assert_eq!(
                apply_hint_for(&scoped, 2, windows),
                format!("2 file(s) need changes. Apply them{shell} with: dx lint --apply {rest}")
            );
            assert_eq!(
                rerun_hint_for(&scoped, "fix it", windows),
                format!("next: fix it, then run{shell}: dx lint {rest}")
            );
            let words = cli::pasted_words(&command_line(&scoped, true, windows), windows);
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            let again = request_of(&words[1..]);
            assert_eq!(again.workspace, scoped.workspace);
            assert_eq!(again.targets, scoped.targets);
            assert_eq!(again.bazel_options, scoped.bazel_options);
        }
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
            command_line(&patterns, true, false),
            "dx check --apply //a/... -- --config=ci"
        );
        assert_eq!(
            apply_hint(&patterns, 3),
            "3 file(s) need changes. Apply them with: dx check --apply //a/... -- --config=ci"
        );
        assert_eq!(
            fix_hint_for(&patterns, false),
            "next: to fix the files that need changes, run: dx check --apply //a/... -- --config=ci"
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
    fn a_suggested_command_leaves_out_the_flags_dx_adds_to_a_piped_run() {
        let mut request = request_of(&["lint", "//a:one", "--", "--curses=no"]);
        request.bazel_options = AGENT_QUIET_FLAGS
            .iter()
            .map(|flag| (*flag).to_owned())
            .chain(request.bazel_options)
            .collect();
        assert_eq!(
            command_line(&request, true, false),
            "dx lint --apply //a:one -- --curses=no"
        );
    }

    #[test]
    fn credential_options_never_enter_a_suggested_command() {
        let mut secret = request();
        secret.bazel_options = vec![
            "--remote_header=Authorization=Bearer abc".to_owned(),
            "--config=ci".to_owned(),
        ];
        let line = command_line(&secret, true, false);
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
            command_line(&secret, false, false)
                .ends_with("-- --keep_going --config=ci --define version=1.2 //pkg:extra"),
            "{}",
            command_line(&secret, false, false)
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
}
