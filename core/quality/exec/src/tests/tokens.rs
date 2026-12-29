use super::{copy_executable, plan, run_plan, running, stage, step, temp};
use crate::engine::without_verbatim;
use crate::schema::{EXECROOT, SCRATCH, SCRATCH_PARENT, SCRATCH_URL, Step};
#[cfg(unix)]
use crate::scratch::{SHORT_PREFIX, ShortTmp};
use crate::{Root, detokenized, execute, expanded, file_url, scrubbed, sorted_json, tokenized};
use dx_testing::fake_tool;
use std::fs;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

fn joined(base: &Path, parts: &[&str]) -> PathBuf {
    parts
        .iter()
        .fold(base.to_owned(), |path, part| path.join(part))
}

type TokenCase<'case> = (
    &'case [Root<'case>],
    &'case [Root<'case>],
    &'case str,
    &'case str,
    &'case str,
);

#[cfg(unix)]
const SOCKET_NAME: &str = "/plugin1234567890123";

#[cfg(unix)]
const SOCKET_PATH_LIMIT: usize = 104;

#[test]
fn a_spawn_under_the_exec_root_is_recorded_with_the_execroot_token() {
    let root = temp("record-execroot");
    let mut only = stage(&["a.toml"], None);
    let under = format!("{EXECROOT}/data/x");
    only.checks = vec![step(running(vec![
        fake_tool(),
        "echo".to_owned(),
        under.clone(),
    ]))];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    assert_eq!(run.args, vec!["echo".to_owned(), under]);
}

#[test]
fn a_scratch_url_spawn_is_recorded_with_the_scratch_url_token() {
    let root = temp("record-scratch-url");
    let mut only = stage(&["a.toml"], None);
    let under = format!("{SCRATCH_URL}/schema.json");
    only.checks = vec![step(running(vec![
        fake_tool(),
        "echo".to_owned(),
        under.clone(),
    ]))];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    let [ref run] = *capture.runs.as_slice() else {
        panic!("one run")
    };
    assert_eq!(run.args, vec!["echo".to_owned(), under]);
}

#[test]
fn verbatim_prefixes_are_dropped_but_unc_shares_keep_theirs() {
    assert_eq!(
        without_verbatim(PathBuf::from(r"\\?\C:\a\b")),
        PathBuf::from(r"C:\a\b")
    );
    assert_eq!(
        without_verbatim(PathBuf::from(r"\\?\UNC\host\share")),
        PathBuf::from(r"\\?\UNC\host\share")
    );
    assert_eq!(
        without_verbatim(PathBuf::from("/a/b")),
        PathBuf::from("/a/b")
    );
}

#[cfg(unix)]
#[test]
fn a_short_tmp_command_gets_a_private_temp_dir_a_socket_fits_in() {
    let scratch = temp("long_root");
    let root = scratch.join("long".repeat(30));
    fs::create_dir_all(&root).expect("long root");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![fake_tool(), "env".to_owned(), "TMPDIR".to_owned()]);
    check.short_tmp = true;
    let mut printing = step(check);
    printing.stdout_to = Some(format!("{EXECROOT}/printed.txt").into());
    only.checks = vec![printing];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    assert_eq!(capture.runs.len(), 1usize);
    let printed = fs::read_to_string(root.join("printed.txt"))
        .expect("printed")
        .trim_end()
        .to_owned();
    let dir = Path::new(&printed);
    assert!(
        dir.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(SHORT_PREFIX)),
        "{printed}"
    );
    assert!(
        printed.len() + SOCKET_NAME.len() < SOCKET_PATH_LIMIT,
        "a socket under {printed} stays under {SOCKET_PATH_LIMIT} bytes"
    );
    assert!(
        root.to_string_lossy().len() + SOCKET_NAME.len() > SOCKET_PATH_LIMIT,
        "the exec temp dir alone would not fit"
    );
    assert!(!dir.exists(), "the dir is removed after the spawn");
}

#[cfg(unix)]
#[test]
fn a_short_tmp_dir_is_private() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = ShortTmp::create().expect("short tmp");
    let mode = fs::metadata(dir.path())
        .expect("metadata")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn output_tokenizes_each_spelling_of_each_root_and_restores_the_roots_of_the_replay() {
    let windows = [
        Root::scratch(r"C:\s\dx-scratch-1"),
        Root::execroot(r"C:\e\execroot\_main"),
    ];
    let windows_replay = [Root::scratch(r"D:\t\dx-scratch-9"), Root::execroot(r"D:\x")];
    let unix = [
        Root::execroot("/e/execroot/_main"),
        Root::scratch("/e/execroot/_main/tmp/dx-scratch-1"),
        Root::execroot("/b/execroot/_main"),
        Root::short_tmp("/tmp/dxtmp-1"),
    ];
    let unix_replay = [
        Root::scratch("/w/dx-scratch-7"),
        Root::execroot("/x"),
        Root::short_tmp("/t"),
    ];
    let macos = [
        Root::execroot("/private/var/tmp/_bazel/execroot/_main"),
        Root::scratch("/private/var/folders/T/dx-scratch-1"),
    ];
    let escaped = [Root::scratch("/w/a+b@c d/dx-scratch-1")];
    let escaped_replay = [Root::scratch("/w/e+f/dx-scratch-7")];
    let spaced = [Root::scratch(r"C:\Users\First Last\dx-scratch-1")];
    let spaced_replay = [Root::scratch(r"D:\Other Name\dx-scratch-9")];
    let cases: [TokenCase<'_>; 18] = [
        (
            &macos,
            &unix_replay,
            r#"/private/var/folders/T/dx-scratch-1/a.swift "/var/folders/T/dx-scratch-1/b.swift" /var/tmp/_bazel/execroot/_main/c.swift"#,
            r#"${scratch}/a.swift "${scratch}/b.swift" ${execroot}/c.swift"#,
            r#"/w/dx-scratch-7/a.swift "/w/dx-scratch-7/b.swift" /x/c.swift"#,
        ),
        (
            &windows,
            &windows_replay,
            r#"raw C:\s\dx-scratch-1\a.php json "C:\\s\\dx-scratch-1\\a.php""#,
            r#"raw ${scratch}\a.php json "${scratch_json}\\a.php""#,
            r#"raw D:\t\dx-scratch-9\a.php json "D:\\t\\dx-scratch-9\\a.php""#,
        ),
        (
            &windows,
            &windows_replay,
            r#"err="no cache at \"C:\\\\s\\\\dx-scratch-1\\\\policy\"""#,
            r#"err="no cache at \"${scratch_json_json}\\\\policy\"""#,
            r#"err="no cache at \"D:\\\\t\\\\dx-scratch-9\\\\policy\"""#,
        ),
        (
            &windows,
            &windows_replay,
            "flatc C:/s/dx-scratch-1/a.fbs c:/s/dx-scratch-1/b.fbs",
            "flatc ${scratch_fwd}/a.fbs ${scratch_fwd}/b.fbs",
            "flatc D:/t/dx-scratch-9/a.fbs D:/t/dx-scratch-9/b.fbs",
        ),
        (
            &windows,
            &windows_replay,
            r#"{"file":"C:/s/dx-scratch-1/a.json"}"#,
            r#"{"file":"${scratch_fwd}/a.json"}"#,
            r#"{"file":"D:/t/dx-scratch-9/a.json"}"#,
        ),
        (
            &windows,
            &windows_replay,
            r"at \\?\C:\e\execroot\_main\x.cs and \\?\c:\e\execroot\_main\y.cs and c:\e\execroot\_main",
            r"at ${execroot}\x.cs and ${execroot}\y.cs and ${execroot}",
            r"at D:\x\x.cs and D:\x\y.cs and D:\x",
        ),
        (
            &windows,
            &windows_replay,
            r#"{"uri":"file:\/\/\/C:\/e\/execroot\/_main\/x.cs","path":"C:\/e\/execroot\/_main"}"#,
            r#"{"uri":"file:\/\/\/${execroot_fwd_json_slashes}\/x.cs","path":"${execroot_fwd_json_slashes}"}"#,
            r#"{"uri":"file:\/\/\/D:\/x\/x.cs","path":"D:\/x"}"#,
        ),
        (
            &windows,
            &windows_replay,
            r#"{"artifactLocation":{"uri":"file:///C:/s/dx-scratch-1/A.java"},"base":"file:///c:/e/execroot/_main/","file":"C:\\s\\dx-scratch-1\\A.java"}"#,
            r#"{"artifactLocation":{"uri":"file:///${scratch_fwd}/A.java"},"base":"file:///${execroot_fwd}/","file":"${scratch_json}\\A.java"}"#,
            r#"{"artifactLocation":{"uri":"file:///D:/t/dx-scratch-9/A.java"},"base":"file:///D:/x/","file":"D:\\t\\dx-scratch-9\\A.java"}"#,
        ),
        (
            &windows,
            &windows_replay,
            r#"{"file:///c%3A/s/dx-scratch-1/a.lua":[],"file:///C%3A/e/execroot/_main":[]}"#,
            r#"{"file:///${scratch_uri}/a.lua":[],"file:///${execroot_uri}":[]}"#,
            r#"{"file:///D%3A/t/dx-scratch-9/a.lua":[],"file:///D%3A/x":[]}"#,
        ),
        (
            &spaced,
            &spaced_replay,
            r#"["file:///C:/Users/First%20Last/dx-scratch-1/a.cs","file:///c%3A/Users/First%20Last/dx-scratch-1/a.lua"]"#,
            r#"["file:///${scratch_fwd_uri}/a.cs","file:///${scratch_uri}/a.lua"]"#,
            r#"["file:///D:/Other%20Name/dx-scratch-9/a.cs","file:///D%3A/Other%20Name/dx-scratch-9/a.lua"]"#,
        ),
        (
            &escaped,
            &escaped_replay,
            r#"{"file:///w/a%2Bb%40c%20d/dx-scratch-1/a.lua":"/w/a+b@c d/dx-scratch-1"}"#,
            r#"{"file://${scratch_uri}/a.lua":"${scratch}"}"#,
            r#"{"file:///w/e%2Bf/dx-scratch-7/a.lua":"/w/e+f/dx-scratch-7"}"#,
        ),
        (
            &unix,
            &unix_replay,
            r#"{"files":{"\/e\/execroot\/_main\/tmp\/dx-scratch-1\/a.php":{}},"plain":"/e/execroot/_main/tmp/dx-scratch-1/a.php"}"#,
            r#"{"files":{"${scratch_json_slashes}\/a.php":{}},"plain":"${scratch}/a.php"}"#,
            r#"{"files":{"\/w\/dx-scratch-7\/a.php":{}},"plain":"/w/dx-scratch-7/a.php"}"#,
        ),
        (
            &unix,
            &unix_replay,
            "/e/execroot/_main/a.cc /b/execroot/_main/bazel-out/x.jar",
            "${execroot}/a.cc ${execroot}/bazel-out/x.jar",
            "/x/a.cc /x/bazel-out/x.jar",
        ),
        (
            &unix,
            &unix_replay,
            "socket /tmp/dxtmp-1/plugin1 /tmp/x/a /tmp/x",
            "socket ${short_tmp}/plugin1 /tmp/x/a /tmp/x",
            "socket /t/plugin1 /tmp/x/a /tmp/x",
        ),
        (
            &unix,
            &unix_replay,
            "(/e/execroot/_main) [/tmp/dxtmp-1] </b/execroot/_main> /e/execroot/_main,/tmp/dxtmp-1|x",
            "(${execroot}) [${short_tmp}] <${execroot}> ${execroot},${short_tmp}|x",
            "(/x) [/t] </x> /x,/t|x",
        ),
        (
            &unix,
            &unix_replay,
            "no root here",
            "no root here",
            "no root here",
        ),
        (
            &unix,
            &unix_replay,
            "/e/execroot/_main2/a /b/execroot/_mainline:/tmp/dxtmp-10 /b/execroot/_main:/tmp/dxtmp-1",
            "/e/execroot/_main2/a /b/execroot/_mainline:/tmp/dxtmp-10 ${execroot}:${short_tmp}",
            "/e/execroot/_main2/a /b/execroot/_mainline:/tmp/dxtmp-10 /x:/t",
        ),
        (
            &[],
            &[],
            "/e/execroot/_main",
            "/e/execroot/_main",
            "/e/execroot/_main",
        ),
    ];
    for (roots, replay, output, tokens, restored) in cases {
        let got = tokenized(output.as_bytes(), roots);
        assert_eq!(String::from_utf8_lossy(&got), tokens, "{output}");
        assert_eq!(
            String::from_utf8_lossy(&detokenized(&got, replay)),
            restored,
            "{output}"
        );
    }
}

#[test]
fn scrub_patterns_fix_timestamps_durations_and_ids_in_place() {
    let cases: [(&str, &str, &str); 10] = [
        (
            r#""duration":#"#,
            r#"{"duration":1002521,"errors":0}"#,
            r#"{"duration":0,"errors":0}"#,
        ),
        (
            "#/#/# #:#:# ",
            "2026/12/07 06:56:21 Using output mode: json\n2026/12/07 06:56:22 done",
            "0/0/0 0:0:0 Using output mode: json\n0/0/0 0:0:0 done",
        ),
        (
            "Running rule '*'...",
            "0/0/0 0:0:0 Running rule 'minphony'...\n0/0/0 0:0:0 Running rule 'maxbodylength'...\n",
            "0/0/0 0:0:0 Running rule ''...\n0/0/0 0:0:0 Running rule ''...\n",
        ),
        (
            r#"time="*""#,
            r#"time="2026-12-07T06:56:22Z" level=fatal"#,
            r#"time="" level=fatal"#,
        ),
        (
            "in #.# seconds",
            "Formatted 1 file (1 changed) in 0.01 seconds.",
            "Formatted 1 file (1 changed) in 0.0 seconds.",
        ),
        (
            r#""ReportID": "*""#,
            "  \"ReportID\": \"01a24f49-f182\",\n",
            "  \"ReportID\": \"\",\n",
        ),
        (
            "validated in #ms",
            "a.yaml: validated in 20ms\nb.yaml: validated in ms",
            "a.yaml: validated in 0ms\nb.yaml: validated in ms",
        ),
        ("x*", "xab\nxc", "x\nx"),
        ("", "kept", "kept"),
        ("#", "kept", "kept"),
    ];
    for (pattern, output, fixed) in cases {
        assert_eq!(
            String::from_utf8_lossy(&scrubbed(output.as_bytes(), &[pattern.to_owned()])),
            fixed,
            "{pattern}"
        );
    }
    let root = temp("scrub");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        fake_tool(),
        "echo".to_owned(),
        "a.yaml: validated in 20ms".to_owned(),
    ]);
    check.scrub = vec!["validated in #ms".to_owned()];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    assert_eq!(
        String::from_utf8_lossy(&capture.runs[0].stdout),
        "a.yaml: validated in 0ms\n"
    );
}

#[test]
fn sorted_json_orders_keys_and_array_items_and_keeps_other_output() {
    let cases = [
        (
            r#"{"error_map": {"b.md": [{"url": "y"}, {"url": "x"}], "a.md": []}, "total": 2}"#,
            r#"{"error_map":{"a.md":[],"b.md":[{"url":"x"},{"url":"y"}]},"total":2}"#,
        ),
        (
            "{\"b\": 1, \"a\": 2}\n{\"a\": 1}\n",
            "{\"a\":1}\n{\"a\":2,\"b\":1}",
        ),
        ("{\"b\": 1}\nnot json\n", "{\"b\": 1}\nnot json\n"),
        ("not json\n", "not json\n"),
        ("", ""),
    ];
    for (output, sorted) in cases {
        assert_eq!(
            String::from_utf8_lossy(&sorted_json(output.as_bytes())),
            sorted,
            "{output}"
        );
    }
    let root = temp("sort-json");
    let mut only = stage(&["a.toml"], None);
    let mut check = running(vec![
        fake_tool(),
        "echo".to_owned(),
        r#"{"b": [2, 1], "a": 0}"#.to_owned(),
    ]);
    check.sort_json = true;
    let report = format!("{SCRATCH}/report.json");
    check.make_files = vec![(report.clone(), r#"{"d": [4, 3], "c": 0}"#.to_owned())];
    check.outputs = vec![report.clone()];
    only.checks = vec![step(check)];
    let capture = run_plan(&root, &plan(&root, &[("a.toml", "x")], vec![only]));
    assert_eq!(
        String::from_utf8_lossy(&capture.runs[0].stdout),
        r#"{"a":0,"b":[1,2]}"#
    );
    assert_eq!(
        String::from_utf8_lossy(&capture.runs[0].files[&report]),
        r#"{"c":0,"d":[3,4]}"#
    );
}

#[test]
fn a_capture_names_the_exec_root_and_its_real_copy_only_by_token() {
    let root = temp("capture-roots");
    let exec_root = joined(&root, &["sandbox", "1", "execroot", "_main"]);
    let real = joined(&root, &["out", "execroot", "_main"]);
    let tool_name = dx_host::host_filename("tool");
    fs::create_dir_all(&exec_root).expect("exec root");
    fs::create_dir_all(real.join("bin")).expect("bin");
    copy_executable(Path::new(&fake_tool()), &real.join("bin").join(&tool_name))
        .expect("copy tool");
    dx_os_sys_core::fs::link_dir(&real.join("bin"), &exec_root.join("bin")).expect("link bin");
    let parent = root.join("scratch");
    fs::create_dir_all(&parent).expect("scratch parent");
    let tool = format!("{EXECROOT}/bin/{tool_name}");
    let mut argv0 = running(vec![tool.clone(), "argv0".to_owned()]);
    argv0.resolve_program = true;
    let echo = running(vec![
        tool,
        "echo".to_owned(),
        exec_root.join("data").to_str().expect("utf8").to_owned(),
    ]);
    let mut only = stage(&["a.toml"], None);
    only.checks = [argv0, echo]
        .into_iter()
        .enumerate()
        .map(|(at, check)| Step {
            stdout_to: Some(format!("{SCRATCH_PARENT}/printed-{at}.txt").into()),
            ..step(check)
        })
        .collect();
    let planned = plan(&root, &[("a.toml", "x")], vec![only]);
    let capture = execute(
        &planned,
        &exec_root,
        &parent,
        dx_test_wait::time_left(),
        None,
    )
    .expect("execute");
    let printed: Vec<String> = (0..2usize)
        .map(|at| {
            fs::read_to_string(parent.join(format!("printed-{at}.txt")))
                .expect("printed")
                .trim_end()
                .to_owned()
        })
        .collect();
    assert_eq!(
        printed[0],
        without_verbatim(
            fs::canonicalize(real.join("bin").join(&tool_name)).expect("canonical tool")
        )
        .to_str()
        .expect("utf8")
    );
    assert_eq!(printed[1], exec_root.join("data").to_str().expect("utf8"));
    let stdout: Vec<String> = capture
        .runs
        .iter()
        .map(|run| String::from_utf8_lossy(&run.stdout).trim_end().to_owned())
        .collect();
    assert_eq!(
        stdout,
        [
            format!("${{execroot}}{MAIN_SEPARATOR}bin{MAIN_SEPARATOR}{tool_name}"),
            format!("${{execroot}}{MAIN_SEPARATOR}data"),
        ]
    );
    let json = capture.to_json();
    assert!(!json.contains(root.to_str().expect("utf8")), "{json}");
}

#[cfg(unix)]
#[test]
fn a_capture_names_the_short_tmp_only_by_token() {
    let root = temp("capture-short-tmp");
    let parent = root.join("scratch");
    fs::create_dir_all(&parent).expect("scratch parent");
    let mut short = running(vec![fake_tool(), "env".to_owned(), "TMPDIR".to_owned()]);
    short.short_tmp = true;
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![Step {
        stdout_to: Some(format!("{SCRATCH_PARENT}/printed.txt").into()),
        ..step(short)
    }];
    let planned = plan(&root, &[("a.toml", "x")], vec![only]);
    let capture =
        execute(&planned, &root, &parent, dx_test_wait::time_left(), None).expect("execute");
    let printed = fs::read_to_string(parent.join("printed.txt")).expect("printed");
    assert!(printed.contains(SHORT_PREFIX), "{printed}");
    assert_eq!(
        String::from_utf8_lossy(&capture.runs[0].stdout).trim_end(),
        "${short_tmp}"
    );
    assert!(!capture.to_json().contains(SHORT_PREFIX));
}

#[test]
fn a_tool_in_an_external_repo_does_not_make_the_output_base_an_exec_root() {
    let root = temp("external-tool");
    let exec_root = joined(&root, &["sandbox", "1", "execroot", "_main"]);
    let repo = joined(&root, &["out", "external", "repo"]);
    fs::create_dir_all(exec_root.join("external")).expect("external");
    fs::create_dir_all(repo.join("bin")).expect("bin");
    copy_executable(
        Path::new(&fake_tool()),
        &repo.join("bin").join(dx_host::host_filename("tool")),
    )
    .expect("copy tool");
    dx_os_sys_core::fs::link_dir(&repo, &exec_root.join("external").join("repo"))
        .expect("link repo");
    let parent = root.join("scratch");
    fs::create_dir_all(&parent).expect("scratch parent");
    let output = joined(&root, &["out", "execroot", "_main", "bazel-out", "x"]);
    let output_text = output.to_str().expect("utf8").to_owned();
    let mut echo = running(vec![
        format!(
            "{EXECROOT}/external/repo/bin/{}",
            dx_host::host_filename("tool")
        ),
        "echo".to_owned(),
        output_text.clone(),
    ]);
    echo.resolve_program = true;
    let mut only = stage(&["a.toml"], None);
    only.checks = vec![step(echo)];
    let planned = plan(&root, &[("a.toml", "x")], vec![only]);
    let capture = execute(
        &planned,
        &exec_root,
        &parent,
        dx_test_wait::time_left(),
        None,
    )
    .expect("execute");
    assert_eq!(
        String::from_utf8_lossy(&capture.runs[0].stdout).trim_end(),
        output_text
    );
}

#[test]
fn file_url_spells_drive_and_unix_roots_with_forward_slashes() {
    assert_eq!(
        file_url(r"C:\Users\a b\x#1\scratch"),
        "file:///C:/Users/a%20b/x%231/scratch"
    );
    assert_eq!(file_url("/tmp/x/y"), "file:///tmp/x/y");
    assert_eq!(file_url("/t\u{e9}st/100%"), "file:///t%C3%A9st/100%25");
    assert_eq!(file_url("/"), "file:///");
    assert_eq!(
        expanded(&format!("{SCRATCH_URL}/s.json"), r"C:\x\y", ""),
        "file:///C:/x/y/s.json"
    );
}
