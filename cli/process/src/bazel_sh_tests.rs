use super::*;

fn run_with_server(vars: &[(&str, &str)], cmdline: Option<&[u8]>) -> Option<BazelSh> {
    let get = |name: &str| {
        vars.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| OsString::from(value))
    };
    let read = |path: &Path| {
        (path == Path::new(OUTPUT_BASE).join("server").join("cmdline"))
            .then_some(cmdline)
            .flatten()
            .map(<[u8]>::to_vec)
    };
    explicit_bazel_sh(&get, &read)
}

const DETECTED: &str = r"C:\Program Files\Git\usr\bin\bash.exe";
const OUTPUT_BASE: &str = if cfg!(windows) { "C:/ob" } else { "/ob" };
const EXECROOT: &str = if cfg!(windows) {
    "C:/ob/execroot/_main"
} else {
    "/ob/execroot/_main"
};

fn server(root: &str) -> Vec<u8> {
    format!(
        "java\0-Xverify:none\0-Dbazel.windows_unix_root={root}\0--host_jvm_args=-Dbazel.windows_unix_root={root}\0"
    )
    .into_bytes()
}

#[test]
fn bash_the_running_server_detected_is_unset() {
    let vars = [("BAZEL_SH", DETECTED), ("BUILD_EXECROOT", EXECROOT)];
    let cmdline = server(DETECTED);
    assert_eq!(
        run_with_server(&vars, Some(&cmdline)),
        Some(BazelSh::Unset)
    );
}

#[test]
fn bash_the_running_server_read_from_bazel_sh_is_kept() {
    let vars = [("BAZEL_SH", DETECTED), ("BUILD_EXECROOT", EXECROOT)];
    let cmdline = server("C:/Program Files/Git/usr/bin/bash.exe");
    assert_eq!(
        run_with_server(&vars, Some(&cmdline)),
        Some(BazelSh::Keep)
    );
    let forward = [
        ("BAZEL_SH", "C:/Program Files/Git/usr/bin/bash.exe"),
        ("BUILD_EXECROOT", EXECROOT),
    ];
    assert_eq!(
        run_with_server(&forward, Some(&cmdline)),
        Some(BazelSh::Keep)
    );
}

#[test]
fn bazel_sh_without_a_known_server_is_kept() {
    let cmdline = server(DETECTED);
    let outside_run = [("BAZEL_SH", DETECTED)];
    assert_eq!(
        run_with_server(&outside_run, Some(&cmdline)),
        Some(BazelSh::Keep)
    );
    let no_server = [("BAZEL_SH", DETECTED), ("BUILD_EXECROOT", EXECROOT)];
    assert_eq!(run_with_server(&no_server, None), Some(BazelSh::Keep));
    let without_root = b"java\0-Xverify:none\0".to_vec();
    assert_eq!(
        run_with_server(&no_server, Some(&without_root)),
        Some(BazelSh::Keep)
    );
}

#[test]
fn a_user_value_is_kept() {
    let vars = [("BAZEL_SH", "/mine/bash.exe")];
    assert_eq!(run_with_server(&vars, None), Some(BazelSh::Keep));
}

#[test]
fn no_choice_exists_when_bazel_sh_is_unset_or_empty() {
    assert_eq!(run_with_server(&[], None), None);
    assert_eq!(run_with_server(&[("BAZEL_SH", "")], None), None);
}
