use crate::session::Outcome;
use crate::startup::{
    check_windows_sh, command_line_batches, declares_local_rule, detected_windows_sh,
    dx_startup_options, dx_windows_path, external_bzl, external_dirs, host, isolation_check_result,
    isolation_check_script, preflight_argv, qualification_root_for, quoted_len, refetch_candidates,
    show_repo_rules, startup_flags_for, windows_output_base,
};
use crate::workspace::rename_preset;
use dx_path::host::Os;
use serde_json::json;
use std::env::consts::ARCH;
use std::fs;
use std::path::{Path, PathBuf};

const LOCAL_RULES: &str = r#"load(":x.bzl", "y")

def _impl(rctx):
    rctx.file("BUILD", "local = True")

host_platform_repo = repository_rule(
    implementation = _impl,
    doc = """Generates (constraints), with "quotes" and local = True inside.""",
    attrs = {"a": attr.string(default = "local = True")},
    local = True,
)

configured = repository_rule(
    implementation = _impl,
    environ = ["PATH"],  # local = True
    configure = True,
)

pinned = repository_rule(implementation = _impl, doc = "", local = False)

alias = host_platform_repo
"#;

#[test]
fn qualification_root_stays_under_tmp_off_windows() {
    let tmp = Path::new("/tmp/t");
    assert_eq!(
        qualification_root_for(tmp, false),
        tmp.join("qualification")
    );
}

#[test]
fn qualification_root_on_windows_is_short_and_stable() {
    let tmp = Path::new(r"D:\_bazel\execroot\_main\_tmp\0123456789abcdef0123456789abcdef");
    let root = qualification_root_for(tmp, true);
    let text = root.to_string_lossy().into_owned();
    assert!(text.starts_with(r"D:\q\"), "{text}");
    assert_eq!(text.len(), r"D:\q\".len() + 6);
    assert_eq!(qualification_root_for(tmp, true), root);
    assert_ne!(qualification_root_for(Path::new(r"D:\other"), true), root);
    let relative = Path::new("tmp");
    assert_eq!(
        qualification_root_for(relative, true),
        relative.join("qualification")
    );
}

#[test]
fn longest_npm_package_dir_fits_the_windows_chdir_limit() {
    let tmp = Path::new(r"D:\_bazel\execroot\_main\_tmp\0123456789abcdef0123456789abcdef");
    let package = "bazel-out/x64_windows-fastbuild/bin/javascript/tests/fixtures/node_app/node_modules/.aspect_rules_js/@babel+plugin-syntax-logical-assignment-operators@_-2147483648/node_modules/@babel/plugin-syntax-logical-assignment-operators";
    let output_base = startup_flags_for(&qualification_root_for(tmp, true).join("cold"), true)
        .iter()
        .find_map(|flag| flag.strip_prefix("--output_base=").map(str::to_owned))
        .expect("windows pins the output base");
    let dir = format!(r"{output_base}\execroot\_main\{package}");
    assert!(dir.len() <= 258, "{} characters: {dir}", dir.len());
}

#[test]
fn startup_flags_pin_the_output_base_only_on_windows() {
    assert_eq!(
        startup_flags_for(Path::new(r"D:\q\abc\cold"), true),
        [
            "--nosystem_rc",
            r"--output_user_root=D:\q\abc\cold",
            r"--output_base=D:\q\abc\c",
        ]
    );
    assert_eq!(
        startup_flags_for(Path::new("/q/cold"), false),
        ["--nosystem_rc", "--output_user_root=/q/cold"]
    );
}

#[test]
fn dx_startup_options_carry_the_windows_roots() {
    let options = dx_startup_options(Path::new(r"D:\q\abc\cold"), true);
    assert_eq!(
        options,
        [
            r"--bazel-startup-option=--output_user_root=D:\q\abc\cold",
            r"--bazel-startup-option=--output_base=D:\q\abc\c",
        ]
    );
    for option in &options {
        let token = option.strip_prefix("--bazel-startup-option=").unwrap();
        assert_eq!(
            dx_process::validate_startup_option(token).as_deref(),
            Ok(token)
        );
    }
    assert_eq!(
        dx_startup_options(Path::new("/q/cold"), false),
        Vec::<String>::new()
    );
}

#[test]
fn dx_windows_path_puts_bash_ahead_of_system32() {
    let bin = Path::new(r"D:\q\abc\bin");
    let bash = Path::new("C:/msys64/usr/bin/bash.exe");
    assert_eq!(
        dx_windows_path(bin, Some(bash), r"C:\Windows\System32;C:\Windows"),
        r"D:\q\abc\bin;C:/msys64/usr/bin;C:\Windows\System32;C:\Windows"
    );
    assert_eq!(
        dx_windows_path(bin, None, r"C:\Windows\System32"),
        r"D:\q\abc\bin;C:\Windows\System32"
    );
}

#[test]
fn detected_windows_sh_reads_the_rules_shell_build() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    assert_eq!(detected_windows_sh(dir.path()), None);
    let repo = dir
        .path()
        .join("external")
        .join("rules_shell++sh_configure+local_config_shell");
    fs::create_dir_all(&repo).unwrap();
    fs::write(
        repo.join("BUILD"),
        "sh_toolchain(\n    name = \"linux_sh\",\n    path = \"/bin/bash\",\n)\n\
         sh_toolchain(\n    name = \"windows_sh\",\n    path = \"C:/Windows/System32/bash.exe\",\n)\n",
    )
    .unwrap();
    assert_eq!(
        detected_windows_sh(dir.path()).as_deref(),
        Some("C:/Windows/System32/bash.exe")
    );
}

#[test]
fn check_windows_sh_rejects_the_wsl_stub_and_an_empty_path() {
    let root = r"C:\Windows";
    check_windows_sh("C:/msys64/usr/bin/bash.exe", root).expect("expected success");
    let stub = check_windows_sh("c:/windows/system32/bash.exe", root).unwrap_err();
    assert!(stub.contains("WSL stub"), "{stub}");
    assert!(check_windows_sh("", root).is_err());
}

#[test]
fn host_names_this_machine() {
    let host = host();
    assert_eq!(host["os"], json!(Os::host().as_str()));
    assert_eq!(host["arch"], json!(ARCH));
    assert_ne!(host["kernel"].as_str().unwrap(), "");
}

#[test]
fn preflight_argv_follows_the_os() {
    assert_eq!(preflight_argv(Os::Windows), ["cmd.exe", "/c", "exit 0"]);
    assert_eq!(preflight_argv(Os::Macos), ["/usr/bin/true"]);
    assert_eq!(preflight_argv(Os::Linux), ["/bin/true"]);
}

#[test]
fn rename_preset_points_the_preset_at_the_consumer_repo_name() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-");
    let layer = dir.path().join(dx_preset::PRESET_FILE);
    fs::create_dir_all(layer.parent().unwrap()).unwrap();
    fs::write(
        &layer,
        "common:windows --extra_execution_platforms=@rules_dx//tools/platforms:windows_msvc_host,@rules_dx//tools/platforms:host\n",
    )
    .unwrap();
    rename_preset(dir.path(), "my_dx").unwrap();
    assert_eq!(
        fs::read_to_string(&layer).unwrap(),
        "common:windows --extra_execution_platforms=@my_dx//tools/platforms:windows_msvc_host,@my_dx//tools/platforms:host\n"
    );
}

#[test]
fn isolation_check_script_probes_each_deny_and_bash_in_one_file() {
    let denies = [
        (PathBuf::from(r"C:\Program Files (x86)\Windows Kits"), true),
        (PathBuf::from(r"C:\a&b\secret.txt"), false),
    ];
    let script =
        isolation_check_script(&denies, Some(Path::new(r"C:\msys64\usr\bin\bash.exe"))).unwrap();
    assert_eq!(
        script,
        "@echo off\r\n\
         dir /b \"C:\\Program Files (x86)\\Windows Kits\" >nul 2>&1 && echo READABLE C:\\Program Files (x86)\\Windows Kits\r\n\
         type \"C:\\a&b\\secret.txt\" >nul 2>&1 && echo READABLE C:\\a^&b\\secret.txt\r\n\
         \"C:\\msys64\\usr\\bin\\bash.exe\" -c \"exit 0\"\r\n\
         echo BASH %ERRORLEVEL%\r\n\
         echo DONE\r\n\
         exit /b 0\r\n"
    );
    assert_eq!(
        isolation_check_script(&[], None).unwrap(),
        "@echo off\r\necho DONE\r\nexit /b 0\r\n"
    );
    let err = isolation_check_script(&[(PathBuf::from(r"C:\100%\x"), true)], None).unwrap_err();
    assert!(err.contains("contains %"), "{err}");
}

#[test]
fn isolation_check_result_reports_the_first_failure() {
    let outcome = |exit: i32, stdout: &str| Outcome {
        exit,
        stdout: stdout.to_owned(),
        stderr: " why \n".to_owned(),
    };
    let bash = Path::new(r"C:\msys64\usr\bin\bash.exe");
    let launch = isolation_check_result(&outcome(5i32, ""), Some(bash)).unwrap_err();
    assert!(
        launch.starts_with("namespace isolation is unavailable on this host (exit 5): why;"),
        "{launch}"
    );
    let unfinished = isolation_check_result(&outcome(0i32, "BASH 0\r\n"), Some(bash)).unwrap_err();
    assert!(
        unfinished.starts_with("namespace isolation is unavailable"),
        "{unfinished}"
    );
    let readable = isolation_check_result(
        &outcome(0i32, "READABLE C:\\VS\r\nBASH 127\r\nDONE\r\n"),
        Some(bash),
    );
    assert_eq!(
        readable.unwrap_err(),
        r"C:\VS is still readable inside the isolation"
    );
    let no_bash = isolation_check_result(&outcome(0i32, "BASH 127\r\nDONE\r\n"), Some(bash));
    assert_eq!(
        no_bash.unwrap_err(),
        r"the isolated account cannot run C:\msys64\usr\bin\bash.exe (exit 127): why"
    );
    assert_eq!(
        isolation_check_result(&outcome(0i32, "BASH 0\r\nDONE\r\n"), Some(bash)),
        Ok(())
    );
    assert_eq!(
        isolation_check_result(&outcome(0i32, "DONE\r\n"), None),
        Ok(())
    );
}

#[test]
fn refetch_candidates_drop_local_path_overrides() {
    let module = "local_path_override(\n    module_name = \"rules_dx\",\n    path = \"/src\",\n)\n";
    let contexts = vec![
        "repository @@rules_dx+".to_owned(),
        "repository @@platforms+host_platform+host_platform".to_owned(),
    ];
    assert_eq!(
        refetch_candidates(contexts, module),
        ["repository @@platforms+host_platform+host_platform"]
    );
}

#[test]
fn show_repo_rules_reads_the_rule_of_each_repo() {
    let stdout = "{\"canonicalName\":\"platforms+host_platform+host_platform\",\"repoRuleName\":\"host_platform_repo\",\"repoRuleBzlLabel\":\"@@platforms//host:extension.bzl\",\"originalName\":\"host_platform\"}\nINFO: noise\n";
    let rules = show_repo_rules(stdout);
    assert_eq!(
        rules.get("platforms+host_platform+host_platform"),
        Some(&(
            "@@platforms//host:extension.bzl".to_owned(),
            "host_platform_repo".to_owned()
        ))
    );
    assert_eq!(rules.len(), 1);
}

#[test]
fn external_bzl_maps_a_label_into_external() {
    let external = Path::new("/o/external");
    assert_eq!(
        external_bzl(
            external,
            "@@rules_java+//toolchains:local_java_repository.bzl"
        ),
        Some(
            external
                .join("rules_java+")
                .join("toolchains")
                .join("local_java_repository.bzl")
        )
    );
    assert_eq!(external_bzl(external, "@@//a:b.bzl"), None);
    assert_eq!(external_bzl(external, "//a:b.bzl"), None);
}

#[test]
fn declares_local_rule_reads_the_local_attribute() {
    assert!(declares_local_rule(LOCAL_RULES, "host_platform_repo"));
    assert!(declares_local_rule(LOCAL_RULES, "alias"));
    assert!(!declares_local_rule(LOCAL_RULES, "configured"));
    assert!(!declares_local_rule(LOCAL_RULES, "pinned"));
    assert!(!declares_local_rule(LOCAL_RULES, "missing"));
    assert!(!declares_local_rule(LOCAL_RULES, "host_platform"));
}

#[test]
fn command_line_batches_stay_within_the_limit() {
    let args: Vec<String> = ["aaaa", "bbbb", "cccc", "dd"].map(str::to_owned).to_vec();
    assert_eq!(
        command_line_batches(10, &args, 20),
        [
            vec!["aaaa".to_owned(), "bbbb".to_owned()],
            vec!["cccc".to_owned(), "dd".to_owned()]
        ]
    );
    assert_eq!(command_line_batches(10, &args, 100).len(), 1);
    assert_eq!(command_line_batches(10, &[], 20), Vec::<Vec<String>>::new());
    assert_eq!(quoted_len("a b"), 8);
}

#[test]
fn external_dirs_follow_the_os() {
    let dir = dx_test_scratch::tempdir("dx-hermetic-external-");
    let root = dir.path().join("out");
    fs::create_dir_all(root.join("base/external")).unwrap();
    fs::create_dir_all(root.join("empty")).unwrap();
    for os in [Os::Linux, Os::Macos] {
        assert_eq!(
            external_dirs(os, &root),
            [root.join("base/external")],
            "{os:?}"
        );
    }
    assert_eq!(
        external_dirs(Os::Windows, &root),
        [PathBuf::from(windows_output_base(&root)).join("external")]
    );
}
