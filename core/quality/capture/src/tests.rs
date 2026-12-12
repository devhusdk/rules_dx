use super::*;
use dx_testing::cli::strings;

const NO_XCODE: Placeholders<'_> = Placeholders {
    developer_dir: None,
    execution_root: "/root",
    sdkroot: None,
};

fn fake_tool() -> String {
    dx_testing::env_file("FAKE_TOOL")
        .to_string_lossy()
        .into_owned()
}

fn lines(path: &Path) -> Vec<String> {
    dx_testing::read(path).lines().map(str::to_owned).collect()
}

#[test]
fn parse_reads_every_option_and_the_command() {
    let request = parse(strings(&[
        "--stdout",
        "o",
        "--stderr",
        "e",
        "--status",
        "s",
        "--ignore-exit",
        "--expand-bazel",
        "--relativize",
        "--",
        "tool",
        "--stdout",
        "x",
    ]))
    .expect("valid arguments");
    assert_eq!(
        request,
        Request {
            command: strings(&["tool", "--stdout", "x"]),
            expand_bazel: true,
            fail: None,
            ignore_exit: true,
            relativize: true,
            status: Some(PathBuf::from("s")),
            stderr: Some(PathBuf::from("e")),
            stdout: Some(PathBuf::from("o")),
        }
    );
}

#[test]
fn parse_rejects_bad_arguments() {
    assert_eq!(
        parse(strings(&["--status", "s", "--"])),
        Err("no program after --".to_owned())
    );
    assert_eq!(
        parse(strings(&["--status", "s"])),
        Err("no program after --".to_owned())
    );
    assert_eq!(
        parse(strings(&["--status"])),
        Err("--status needs a value".to_owned())
    );
    assert_eq!(
        parse(strings(&["--log", "l", "--", "tool"])),
        Err("unknown option --log".to_owned())
    );
    assert_eq!(
        parse(strings(&["--fail", "m", "--", "tool"])),
        Err("--fail takes no program".to_owned())
    );
}

#[test]
fn placeholders_expand_from_the_given_values() {
    let values = Placeholders {
        developer_dir: Some("/dev"),
        execution_root: "/exec",
        sdkroot: Some("/sdk"),
    };
    let args = strings(&[
        "-isysroot",
        "__BAZEL_XCODE_SDKROOT__",
        "-F__BAZEL_XCODE_DEVELOPER_DIR__/x",
        "-I__BAZEL_EXECUTION_ROOT__/inc",
    ]);
    assert_eq!(
        expand_bazel(&args, &values),
        Ok(strings(&["-isysroot", "/sdk", "-F/dev/x", "-I/exec/inc"]))
    );
}

#[test]
fn ampersands_are_not_special_in_replacements() {
    let values = Placeholders {
        developer_dir: Some("/d&v"),
        execution_root: "/a&b",
        sdkroot: Some("/s&k"),
    };
    let args = strings(&[
        "__BAZEL_XCODE_SDKROOT__",
        "-F__BAZEL_XCODE_DEVELOPER_DIR__/x",
        "-I__BAZEL_EXECUTION_ROOT__/inc",
    ]);
    assert_eq!(
        expand_bazel(&args, &values),
        Ok(strings(&["/s&k", "-F/d&v/x", "-I/a&b/inc"]))
    );
}

#[test]
fn xcode_placeholder_without_values_is_an_error() {
    let args = strings(&["-isysroot", "__BAZEL_XCODE_SDKROOT__"]);
    assert_eq!(
        expand_bazel(&args, &NO_XCODE),
        Err("cannot expand an Xcode placeholder in '__BAZEL_XCODE_SDKROOT__': DEVELOPER_DIR and SDKROOT must both be set".to_owned())
    );
    let only_sdk = Placeholders {
        developer_dir: None,
        execution_root: "/root",
        sdkroot: Some("/sdk"),
    };
    assert_eq!(
        expand_bazel(&args, &only_sdk),
        Err("cannot expand an Xcode placeholder in '__BAZEL_XCODE_SDKROOT__': DEVELOPER_DIR and SDKROOT must both be set".to_owned())
    );
}

#[test]
fn plain_arguments_pass_through() {
    let args = strings(&["-DX=1", "a.c"]);
    assert_eq!(expand_bazel(&args, &NO_XCODE), Ok(args.clone()));
}

#[test]
fn stderr_and_status_are_recorded_and_stdout_is_left_alone() {
    let dir = dx_test_scratch::scratch("capture-stderr").unwrap();
    let log = dir.path().join("a.log");
    let status = dir.path().join("a.exit");
    let request = Request {
        command: vec![
            fake_tool(),
            "3".to_owned(),
            "boom".to_owned(),
            "x".to_owned(),
        ],
        status: Some(status.clone()),
        stderr: Some(log.clone()),
        ..Request::default()
    };
    assert_eq!(run(&request, &NO_XCODE), Ok(0i32));
    assert_eq!(lines(&log), vec!["boom"]);
    assert_eq!(dx_testing::read(&status), "3\n");
}

#[test]
fn one_file_for_both_streams_holds_both() {
    let dir = dx_test_scratch::scratch("capture-merged").unwrap();
    let log = dir.path().join("b.log");
    let request = Request {
        command: vec![
            fake_tool(),
            "1".to_owned(),
            "boom".to_owned(),
            "x".to_owned(),
        ],
        ignore_exit: true,
        stderr: Some(log.clone()),
        stdout: Some(log.clone()),
        ..Request::default()
    };
    assert_eq!(run(&request, &NO_XCODE), Ok(0i32));
    assert_eq!(lines(&log), vec!["ARG:x", "boom"]);
}

#[test]
fn separate_files_split_the_streams() {
    let dir = dx_test_scratch::scratch("capture-split").unwrap();
    let out = dir.path().join("c.out");
    let err = dir.path().join("c.err");
    let request = Request {
        command: vec![
            fake_tool(),
            "0".to_owned(),
            "boom".to_owned(),
            "x".to_owned(),
        ],
        stderr: Some(err.clone()),
        stdout: Some(out.clone()),
        ..Request::default()
    };
    assert_eq!(run(&request, &NO_XCODE), Ok(0i32));
    assert_eq!(lines(&out), vec!["ARG:x"]);
    assert_eq!(lines(&err), vec!["boom"]);
}

#[test]
fn exit_code_passes_through_without_status_or_ignore_exit() {
    let request = Request {
        command: vec![fake_tool(), "4".to_owned(), String::new()],
        ..Request::default()
    };
    assert_eq!(run(&request, &NO_XCODE), Ok(4i32));
}

#[test]
fn expanded_arguments_reach_the_program() {
    let dir = dx_test_scratch::scratch("capture-expand").unwrap();
    let log = dir.path().join("d.log");
    let request = Request {
        command: vec![
            fake_tool(),
            "0".to_owned(),
            String::new(),
            "-I__BAZEL_EXECUTION_ROOT__/inc".to_owned(),
        ],
        expand_bazel: true,
        ignore_exit: true,
        stderr: Some(log.clone()),
        stdout: Some(log.clone()),
        ..Request::default()
    };
    assert_eq!(run(&request, &NO_XCODE), Ok(0i32));
    assert_eq!(lines(&log), vec!["ARG:-I/root/inc"]);
}

#[test]
fn unexpandable_placeholder_does_not_run_the_program() {
    let dir = dx_test_scratch::scratch("capture-unset").unwrap();
    let log = dir.path().join("e.log");
    let request = Request {
        command: vec![
            fake_tool(),
            "0".to_owned(),
            String::new(),
            "__BAZEL_XCODE_SDKROOT__".to_owned(),
        ],
        expand_bazel: true,
        ignore_exit: true,
        stderr: Some(log.clone()),
        stdout: Some(log.clone()),
        ..Request::default()
    };
    assert_eq!(
        run(&request, &NO_XCODE),
        Err("cannot expand an Xcode placeholder in '__BAZEL_XCODE_SDKROOT__': DEVELOPER_DIR and SDKROOT must both be set".to_owned())
    );
    assert!(!log.exists());
}

#[test]
fn missing_program_is_status_127_with_the_error_in_the_log() {
    let dir = dx_test_scratch::scratch("capture-missing").unwrap();
    let log = dir.path().join("f.log");
    let status = dir.path().join("f.exit");
    let missing = dir
        .path()
        .join("no_such_tool")
        .to_string_lossy()
        .into_owned();
    let request = Request {
        command: vec![missing],
        status: Some(status.clone()),
        stderr: Some(log.clone()),
        ..Request::default()
    };
    assert_eq!(run(&request, &NO_XCODE), Ok(0i32));
    assert_eq!(dx_testing::read(&status), "127\n");
    assert!(dx_testing::read(&log).starts_with("capture: "));
}

#[test]
fn fail_exits_one_without_running_anything() {
    let request = parse(strings(&["--fail", "no config"])).expect("valid arguments");
    assert_eq!(run(&request, &NO_XCODE), Ok(1i32));
}

fn relativized_log(name: &str, root: &str, tool_args: &[&str]) -> Vec<u8> {
    let dir = dx_test_scratch::scratch(name).unwrap();
    let log = dir.path().join("t.log");
    let mut command = vec![
        fake_tool(),
        "1".to_owned(),
        "from stderr at ROOT/b.cc".replace("ROOT", root),
    ];
    command.extend(tool_args.iter().map(|arg| arg.replace("ROOT", root)));
    let request = Request {
        command,
        ignore_exit: true,
        relativize: true,
        stderr: Some(log.clone()),
        stdout: Some(log.clone()),
        ..Request::default()
    };
    let values = Placeholders {
        developer_dir: None,
        execution_root: root,
        sdkroot: None,
    };
    assert_eq!(run(&request, &values), Ok(0i32));
    fs::read(&log).unwrap()
}

#[test]
fn relativize_makes_the_log_independent_of_the_execution_root() {
    let args = ["ROOT/a.cc:3:1: warning: x", "keep /other/a.cc"];
    let first = relativized_log("capture-rel-a", "/work/one/execroot", &args);
    let second = relativized_log("capture-rel-b", "/work/two/sandbox/7/execroot", &args);
    assert_eq!(first, second);
    assert_eq!(
        String::from_utf8(first).unwrap(),
        "ARG:a.cc:3:1: warning: x\nARG:keep /other/a.cc\nfrom stderr at b.cc\n"
    );
}

#[test]
fn relativize_keeps_a_path_that_only_shares_the_root_as_a_prefix() {
    let out = relativize(b"/w/root2/a.cc /w/root/a.cc", "/w/root");
    assert_eq!(out, b"/w/root2/a.cc a.cc");
}

#[test]
fn relativize_handles_windows_roots_in_both_slash_styles_and_any_drive_case() {
    let root = r"C:\w\exec";
    let text = br"C:\w\exec\src\a.cs(1,2) C:/w/exec/src/b.cs c:\w\exec\c.cs \\?\C:\w\exec\d.cs";
    assert_eq!(
        String::from_utf8(relativize(text, root)).unwrap(),
        "src/a.cs(1,2) src/b.cs c.cs d.cs"
    );
}

#[test]
fn relativize_writes_forward_slashes_in_a_windows_remainder() {
    let root = r"D:\_b\execroot\_main";
    let text = br"D:\_b\execroot\_main\cc\x.cc:12:3: warning: see D:\_b\execroot\_main\cc\sub\y.h";
    assert_eq!(
        String::from_utf8(relativize(text, root)).unwrap(),
        "cc/x.cc:12:3: warning: see cc/sub/y.h"
    );
}

#[test]
fn windows_spells_program_paths_with_backslashes_and_others_keep_them() {
    assert_eq!(program("bin/tool", Os::Windows), "bin\\tool");
    assert_eq!(program("bin/tool", Os::Linux), "bin/tool");
    assert_eq!(program("bin/tool", Os::Macos), "bin/tool");
}
