use std::io;
#[test]
fn check_summary_names_the_plain_update_command() {
    assert_eq!(super::RunMode::Check.command_text(), "dx update");
}

#[test]
fn backend_error_codes_match_the_shared_constants() {
    use dx_exec_core::common::{
        CODE_BACKEND_UNAVAILABLE, CODE_FROZEN_LOCKED, CODE_OFFLINE_REQUIRED,
    };
    use dx_update::backend::BackendError;
    let set = "s".to_owned();
    let unavailable = BackendError::BackendUnavailable {
        set: set.clone(),
        tool: "uv",
        var: "DX_UV_BIN",
        what: "uv",
        detail: None,
    };
    assert_eq!(
        BackendError::OfflineRequired { set: set.clone() }.code(),
        CODE_OFFLINE_REQUIRED
    );
    assert_eq!(
        BackendError::FrozenLocked { set }.code(),
        CODE_FROZEN_LOCKED
    );
    assert_eq!(unavailable.code(), CODE_BACKEND_UNAVAILABLE);
}

#[test]
fn backend_and_runner_failures_pick_status_and_lead() {
    use dx_process::ChildStatus;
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
    let launch = Err(io::Error::other("boom"));
    assert_eq!(
        super::runner_status(launch, "check", "go", ok()),
        (
            SetOutcome::Failed,
            "failed to check go: failed to launch updater: boom".to_owned()
        )
    );
    assert_eq!(
        super::runner_status(Ok(ChildStatus::exited(0)), "update", "go", ok()),
        ok()
    );
    assert_eq!(
        super::runner_status(Ok(ChildStatus::exited(3)), "update", "go", ok()),
        (
            SetOutcome::Failed,
            "failed to update go: updater exited 3".to_owned()
        )
    );
    assert_eq!(
        super::runner_status(Ok(ChildStatus::signalled(None)), "check", "go", ok()),
        (
            SetOutcome::Failed,
            "failed to check go: updater terminated by signal".to_owned()
        )
    );
}
