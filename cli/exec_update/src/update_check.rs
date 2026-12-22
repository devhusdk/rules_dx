use crate::step;
use dx_error::ErrorKind;

#[test]
fn check_summary_names_the_plain_update_command() {
    assert_eq!(super::RunMode::Check.command_text(), "dx update");
}

#[test]
fn backend_and_runner_failures_pick_status_and_lead() {
    use dx_update::backend::BackendError as BackendFailure;
    use dx_update::outcome::SetStatus as SetOutcome;

    let errors = vec![
        (
            BackendFailure::Unsupported {
                set: "go".to_owned(),
                reason: "nope",
            },
            false,
        ),
        (
            BackendFailure::OfflineRequired {
                set: "go".to_owned(),
            },
            true,
        ),
        (
            BackendFailure::FrozenLocked {
                set: "go".to_owned(),
            },
            true,
        ),
        (
            BackendFailure::BackendUnavailable {
                set: "go".to_owned(),
                tool: "uv",
                var: "DX_UV_BIN",
                what: "the pinned uv",
                detail: None,
            },
            true,
        ),
    ];
    for error_row in &errors {
        let (ref error, ref failed) = *error_row;
        for verb in ["update", "check"] {
            let (status, message) = super::backend_error_status(error, verb, "go");
            let (want_status, lead) = if *failed {
                (SetOutcome::Failed, "failed to")
            } else {
                (SetOutcome::Unsupported, "cannot")
            };
            assert_eq!(status, want_status);
            assert!(
                message.starts_with(&format!("{lead} {verb} go: ")),
                "{message}"
            );
            assert!(message.contains(&error.to_string()), "{message}");
        }
    }

    let ok = || (SetOutcome::Updated, "ok".to_owned());
    assert_eq!(super::runner_status(None, "update", "go", ok()), ok());
    let exited = step::Failure {
        exited: true,
        kind: ErrorKind::Failure,
        text: "`uv lock` exited 3".to_owned(),
    };
    assert_eq!(
        super::runner_status(Some(&exited), "update", "go", ok()),
        (
            SetOutcome::Failed,
            "failed to update go: `uv lock` exited 3".to_owned()
        )
    );
}
