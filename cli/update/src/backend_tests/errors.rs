use crate::backend::{BackendError, UV_BIN_VAR};
use dx_error::DxError;
use dx_error::code::ErrorCode;

#[test]
fn backend_error_names_its_code_once() {
    let set = || "go".to_owned();
    let cases = [
        (
            BackendError::Unsupported {
                set: set(),
                reason: "why",
            },
            ErrorCode::UpdateSetUnsupported,
            "unsupported selective update for go: why",
        ),
        (
            BackendError::OfflineRequired { set: set() },
            ErrorCode::OfflineRequired,
            "offline_required: cannot update go without network (re-run without --offline once connected)",
        ),
        (
            BackendError::FrozenLocked { set: set() },
            ErrorCode::FrozenLocked,
            "frozen_locked: cannot change go resolution while frozen (re-run without --frozen to allow resolver changes)",
        ),
        (
            BackendError::NonUtf8Path {
                set: set(),
                path: "p".to_owned(),
            },
            ErrorCode::InvalidPath,
            "invalid_path: cannot update go: p is not valid UTF-8",
        ),
        (
            BackendError::NoCacheDir {
                set: set(),
                tool: "opam",
            },
            ErrorCode::NoCacheDir,
            "no_cache_dir: cannot run opam for go: set XDG_CACHE_HOME, HOME or LOCALAPPDATA to give it a cache directory",
        ),
        (
            BackendError::BackendUnavailable {
                set: set(),
                tool: "uv",
                var: UV_BIN_VAR,
                what: "uv",
                detail: None,
            },
            ErrorCode::BackendUnavailable,
            "backend_unavailable: cannot run uv for go: set DX_UV_BIN to the absolute path of uv; PATH is never searched",
        ),
        (
            BackendError::Hubs {
                detail: DxError::failure("MODULE.bazel: bad"),
            },
            ErrorCode::SetupHubs,
            "MODULE.bazel: bad",
        ),
    ];
    let got: Vec<(ErrorCode, String)> = cases
        .iter()
        .map(|(error, _, _)| (error.code(), error.coded()))
        .collect();
    let want: Vec<(ErrorCode, String)> = cases
        .iter()
        .map(|&(_, code, coded)| (code, coded.to_owned()))
        .collect();
    assert_eq!(got, want);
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
        let text = error.coded();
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
