use crate::backend::{BackendError, UV_BIN_VAR};
use dx_error::DxError;

#[test]
fn backend_error_message_starts_with_code() {
    let set = "go".to_owned();
    for error in [
        BackendError::Unsupported {
            set: set.clone(),
            reason: "why",
        },
        BackendError::OfflineRequired { set: set.clone() },
        BackendError::FrozenLocked { set: set.clone() },
        BackendError::NoCacheDir {
            set: set.clone(),
            tool: "opam",
        },
        BackendError::BackendUnavailable {
            set,
            tool: "uv",
            var: UV_BIN_VAR,
            what: "uv",
            detail: None,
        },
    ] {
        assert!(error.to_string().starts_with(error.code()), "{error}");
    }
}

#[test]
fn backend_error_maps_to_a_dx_error_kind() {
    use dx_error::ErrorKind;
    let set = || "go".to_owned();
    let cases = [
        (
            BackendError::Unsupported {
                set: set(),
                reason: "why",
            },
            ErrorKind::Failure,
        ),
        (
            BackendError::OfflineRequired { set: set() },
            ErrorKind::Failure,
        ),
        (
            BackendError::FrozenLocked { set: set() },
            ErrorKind::Failure,
        ),
        (
            BackendError::NonUtf8Path {
                set: set(),
                path: "p".to_owned(),
            },
            ErrorKind::Failure,
        ),
        (
            BackendError::NoCacheDir {
                set: set(),
                tool: "opam",
            },
            ErrorKind::Infra,
        ),
        (
            BackendError::BackendUnavailable {
                set: set(),
                tool: "uv",
                var: UV_BIN_VAR,
                what: "uv",
                detail: None,
            },
            ErrorKind::Infra,
        ),
    ];
    for (error, kind) in cases {
        let text = error.to_string();
        let mapped = DxError::from(error);
        assert_eq!(mapped.kind(), kind, "{text}");
        assert_eq!(mapped.message(), text);
    }
}

#[test]
fn unavailable_renders_the_bazel_detail_and_keeps_the_pin_text() {
    let error = BackendError::BackendUnavailable {
        set: "s".to_owned(),
        tool: "uv",
        var: UV_BIN_VAR,
        what: "uv",
        detail: Some("exit 1: boom".to_owned()),
    };
    let text = error.to_string();
    assert!(text.contains("set DX_UV_BIN"), "{text}");
    assert!(text.contains("PATH is never searched"), "{text}");
    assert!(
        text.ends_with("; Bazel resolution failed: exit 1: boom"),
        "{text}"
    );
}
