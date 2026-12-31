use super::*;
use dx_testing::cli::strings;

const PLAIN: &str = r#""/usr/bin/gcc","-c","pkg/probe.cc""#;

fn graph_json(arguments: &[&str], source: &str, target: &str) -> String {
    let argv = arguments
        .iter()
        .map(|argument| format!("\"{argument}\""))
        .collect::<Vec<String>>()
        .join(",");
    format!(
        r#"{{"actions":[{{"mnemonic":"CppCompile","arguments":[{argv}],"inputDepSetIds":[1],"outputIds":[2],"targetId":1,"configurationId":1,"executionPlatform":"@@platforms//host:host","actionKey":"deadbeef"}}],"artifacts":[{{"id":2,"path":"bazel-out/k8-fastbuild/bin/pkg/probe.pic.o"}},{{"id":3,"path":"pkg/{source}"}}],"depSetOfFiles":[{{"id":1,"directArtifactIds":[3],"transitiveDepSetIds":[]}}],"targets":[{{"id":1,"label":"{target}"}}],"configuration":[{{"id":1,"mnemonic":"k8-fastbuild","checksum":"f18286977fdf8ec6876d94ee65aa2f1fe504afa7d9e9f3d7d7a5cf34f197a37e"}}]}}"#
    )
}

fn identity(configuration: &str, driver: Driver) -> CompilerIdentity {
    CompilerIdentity {
        configuration: configuration.to_owned(),
        compiler: "cc".to_owned(),
        family: "clang".to_owned(),
        driver,
        abi: "itanium".to_owned(),
        target: "x86_64-linux-gnu".to_owned(),
    }
}

fn gnu() -> CompilerIdentity {
    identity("k8-fastbuild", Driver::Gnu)
}

#[test]
fn configured_compile_action_keeps_its_own_argv_and_inputs() {
    let text = graph_json(
        &[
            "/usr/bin/gcc",
            "-std=c++17",
            "-c",
            "pkg/probe.cc",
            "-o",
            "out.o",
        ],
        "probe.cc",
        "//pkg:probe",
    );
    let graph = AqueryGraph::parse(&text).expect("record decodes");
    let commands = graph
        .compile_commands(Path::new("/execroot"), &[gnu()])
        .expect("compile command");
    assert_eq!(commands.len(), 1);
    let command = &commands[0];
    assert_eq!(command.target, "//pkg:probe");
    assert_eq!(command.source, "pkg/probe.cc");
    assert_eq!(
        command.configuration,
        "k8-fastbuild (f18286977fdf8ec6876d94ee65aa2f1fe504afa7d9e9f3d7d7a5cf34f197a37e)"
    );
    assert_eq!(command.execution_platform, "@@platforms//host:host");
    assert_eq!(command.inputs, vec!["pkg/probe.cc".to_owned()]);
    assert_eq!(
        command.outputs,
        vec!["bazel-out/k8-fastbuild/bin/pkg/probe.pic.o".to_owned()]
    );
    assert_eq!(
        command.arguments,
        vec![
            "/usr/bin/gcc".to_owned(),
            "-std=c++17".to_owned(),
            "-c".to_owned(),
            "pkg/probe.cc".to_owned(),
            "-o".to_owned(),
            "out.o".to_owned(),
        ]
    );
}

#[test]
fn response_file_arguments_are_expanded_in_place() {
    let scratch = dx_test_scratch::tempdir("configured");
    let root = scratch.path();
    fs::write(
        root.join("compile.params"),
        "-I \"quoted dir\" -DFLAG=1\n  -DOTHER=2\n",
    )
    .expect("response file");
    let text = graph_json(
        &["/usr/bin/gcc", "@compile.params", "-c", "pkg/probe.cc"],
        "probe.cc",
        "//pkg:probe",
    );
    let graph = AqueryGraph::parse(&text).expect("record decodes");
    let commands = graph
        .compile_commands(root, &[gnu()])
        .expect("compile command");
    assert_eq!(
        commands[0].arguments,
        vec![
            "/usr/bin/gcc".to_owned(),
            "-I".to_owned(),
            "quoted dir".to_owned(),
            "-DFLAG=1".to_owned(),
            "-DOTHER=2".to_owned(),
            "-c".to_owned(),
            "pkg/probe.cc".to_owned(),
        ]
    );
}

#[test]
fn an_unreadable_response_file_fails_closed() {
    let scratch = dx_test_scratch::tempdir("response_expand");
    let root = scratch.path();
    let text = graph_json(
        &["/usr/bin/gcc", "@absent.params", "-c", "pkg/probe.cc"],
        "probe.cc",
        "//pkg:probe",
    );
    let graph = AqueryGraph::parse(&text).expect("record decodes");
    let error = graph
        .compile_commands(root, &[gnu()])
        .expect_err("missing response file");
    assert!(matches!(error, Error::ResponseFile { .. }), "{error}");
}

#[test]
fn tokenize_response_rejects_an_unterminated_quote() {
    let error = tokenize_response("compile.params", "-I \"open", Quoting::Gnu)
        .expect_err("unterminated quote");
    assert_eq!(
        error,
        Error::UnterminatedQuote {
            path: "compile.params".to_owned()
        }
    );
}

#[test]
fn database_entries_resolve_against_the_execroot() {
    let scratch = dx_test_scratch::tempdir("response_absent");
    let root = scratch.path();
    let text = graph_json(
        &["/usr/bin/gcc", "-c", "pkg/probe.cc", "-o", "out.o"],
        "probe.cc",
        "//pkg:probe",
    );
    let graph = AqueryGraph::parse(&text).expect("record decodes");
    let commands = graph
        .compile_commands(root, &[gnu()])
        .expect("compile command");
    let entries =
        database(&commands, root, "//pkg:probe", &["pkg/probe.cc".to_owned()]).expect("database");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].directory, root.to_string_lossy());
    assert_eq!(entries[0].file, root.join("pkg/probe.cc").to_string_lossy());
    assert_eq!(entries[0].arguments[0], "/usr/bin/gcc");
}

#[test]
fn layering_flags_passed_through_xclang_leave_no_xclang_behind() {
    let apple = strings(&[
        "clang",
        "-fmodules-strict-decluse",
        "-Wprivate-header",
        "-Xclang",
        "-fmodule-name=//p:a",
        "-Xclang",
        "-fmodule-map-file=bazel-out/k8/bin/p/a.cppmap",
        "-Xclang",
        "-fmodule-map-file-home-is-cwd",
        "-c",
        "a.cc",
    ]);
    assert_eq!(
        without_layering_check(apple),
        strings(&[
            "clang",
            "-Wprivate-header",
            "-Xclang",
            "-fmodule-map-file-home-is-cwd",
            "-c",
            "a.cc",
        ])
    );
}

#[test]
fn a_wrapper_target_owns_its_upstream_action() {
    assert!(owns_label("//pkg:probe_upstream", "//pkg:probe"));
    assert!(!owns_label("//pkg:other_upstream", "//pkg:probe"));
    assert!(owns_label("//pkg:probe", "//pkg:probe"));
}

#[test]
fn a_label_without_a_compile_action_fails_closed() {
    let scratch = dx_test_scratch::tempdir("database");
    let root = scratch.path();
    let text = graph_json(
        &["/usr/bin/gcc", "-c", "pkg/probe.cc"],
        "probe.cc",
        "//pkg:probe_upstream",
    );
    let graph = AqueryGraph::parse(&text).expect("record decodes");
    let commands = graph
        .compile_commands(root, &[gnu()])
        .expect("compile command");
    let error = database(&commands, root, "//pkg:absent", &[]).expect_err("no compile action");
    assert_eq!(
        error,
        Error::NoCompileAction {
            mnemonic: COMPILE_MNEMONIC.to_owned(),
            label: "//pkg:absent".to_owned()
        }
    );
}

#[test]
fn two_configurations_of_one_source_fail_closed() {
    let scratch = dx_test_scratch::tempdir("no_action");
    let root = scratch.path();
    let first = graph_json(
        &["/usr/bin/gcc", "-DDX=1", "-c", "pkg/probe.cc"],
        "probe.cc",
        "//pkg:alpha_upstream",
    );
    let second = graph_json(
        &["/usr/bin/gcc", "-c", "pkg/probe.cc"],
        "probe.cc",
        "//pkg:beta_upstream",
    );
    let mut graph = AqueryGraph::parse(&first).expect("first record decodes");
    let other = AqueryGraph::parse(&second).expect("second record decodes");
    graph.actions.extend(other.actions);
    graph
        .artifacts
        .extend(other.artifacts.into_iter().map(|artifact| Artifact {
            id: artifact.id + 100,
            path: artifact.path,
            path_fragment_id: artifact.path_fragment_id,
        }));
    let commands = graph
        .compile_commands(root, &[gnu()])
        .expect("compile commands");
    let error = database(&commands, root, "//pkg:alpha", &[]).expect_err("leaked context");
    assert_eq!(
        error,
        Error::ConflictingSource {
            input: "pkg/probe.cc".to_owned(),
            count: 2
        }
    );
}

#[test]
fn a_missing_required_source_fails_closed() {
    let scratch = dx_test_scratch::tempdir("conflict");
    let root = scratch.path();
    let text = graph_json(
        &["/usr/bin/gcc", "-c", "pkg/probe.cc"],
        "probe.cc",
        "//pkg:probe",
    );
    let graph = AqueryGraph::parse(&text).expect("record decodes");
    let commands = graph
        .compile_commands(root, &[gnu()])
        .expect("compile command");
    let error = database(&commands, root, "//pkg:probe", &["pkg/other.cc".to_owned()])
        .expect_err("required source");
    assert_eq!(
        error,
        Error::MissingSource {
            input: "pkg/other.cc".to_owned()
        }
    );
}

#[test]
fn a_relative_execroot_fails_closed() {
    let scratch = dx_test_scratch::tempdir("missing_source");
    let root = scratch.path();
    let text = graph_json(
        &["/usr/bin/gcc", "-c", "pkg/probe.cc"],
        "probe.cc",
        "//pkg:probe",
    );
    let graph = AqueryGraph::parse(&text).expect("record decodes");
    let commands = graph
        .compile_commands(root, &[gnu()])
        .expect("compile command");
    let error =
        database(&commands, Path::new("relative"), "//pkg:probe", &[]).expect_err("execroot");
    assert_eq!(
        error,
        Error::RelativeExecroot {
            path: "relative".to_owned()
        }
    );
}

#[test]
fn a_compile_action_without_a_source_flag_fails_closed() {
    let scratch = dx_test_scratch::tempdir("relative_execroot");
    let root = scratch.path();
    let text = graph_json(&["/usr/bin/gcc", "-c"], "probe.cc", "//pkg:probe");
    let graph = AqueryGraph::parse(&text).expect("record decodes");
    let error = graph
        .compile_commands(root, &[gnu()])
        .expect_err("source flag");
    assert_eq!(
        error,
        Error::MissingSourceFlag {
            target: "//pkg:probe".to_owned(),
            flag: "-c".to_owned()
        }
    );
}

#[test]
fn a_header_check_is_not_a_compile() {
    let text = graph_json(
        &["header-parser", "-fsyntax-only", "pkg/probe.h"],
        "probe.h",
        "//pkg:probe",
    )
    .replace("probe.pic.o", "probe.h.processed");
    let graph = AqueryGraph::parse(&text).expect("record decodes");
    let commands = graph
        .compile_commands(Path::new("/execroot"), &[gnu()])
        .expect("compile commands");
    assert_eq!(commands, []);
    assert_eq!(
        graph.without_compile(&["//pkg:probe".to_owned()]),
        ["//pkg:probe"]
    );
}

#[test]
fn policy_validation_fails_closed() {
    let scratch = dx_test_scratch::tempdir("no_source_flag");
    let root = scratch.path();
    let wrong = root.join("clang-tidy.yaml");
    fs::write(&wrong, "Checks: '-*'\n").expect("policy");
    assert_eq!(
        read_policy(&wrong).expect_err("extension"),
        Error::WrongPolicyExtension {
            path: wrong.to_string_lossy().into_owned(),
            want: POLICY_EXTENSION.to_owned()
        }
    );
    let empty = root.join(POLICY_FILE);
    fs::write(&empty, "  \n").expect("policy");
    assert_eq!(
        read_policy(&empty).expect_err("empty"),
        Error::EmptyPolicy {
            path: empty.to_string_lossy().into_owned()
        }
    );
    let absent = root.join("absent/.clang-tidy");
    assert!(matches!(
        read_policy(&absent).expect_err("absent"),
        Error::UnreadablePolicy { .. }
    ));
}

#[test]
fn a_bundle_carries_the_database_and_the_bound_policy() {
    let scratch = dx_test_scratch::tempdir("bundle");
    let root = scratch.path();
    let bundle = root.join("bundle");
    let entries = vec![Entry {
        directory: root.to_string_lossy().into_owned(),
        file: root.join("pkg/probe.cc").to_string_lossy().into_owned(),
        arguments: vec!["/usr/bin/gcc".to_owned(), "-c".to_owned()],
    }];
    write_bundle(&bundle, &entries, "Checks: '-*'\n").expect("bundle");
    let database_text = fs::read_to_string(bundle.join(DATABASE_FILE)).expect("database");
    let parsed: Vec<Entry> = serde_json::from_str(&database_text).expect("database decodes");
    assert_eq!(parsed, entries);
    assert_eq!(
        fs::read_to_string(bundle.join(POLICY_FILE)).expect("policy"),
        "Checks: '-*'\n"
    );
}

#[test]
fn a_malformed_record_fails_closed() {
    let error = AqueryGraph::parse("{").expect_err("malformed");
    assert!(matches!(error, Error::Malformed(_)), "{error}");
}

fn windows(text: &str) -> Vec<String> {
    tokenize_response("x.rsp", text, Quoting::Windows).expect("tokens")
}

#[test]
fn windows_quoting_keeps_backslash_paths() {
    assert_eq!(
        windows(r"/IC:\inc\dir /Fo:out\a.obj"),
        strings(&[r"/IC:\inc\dir", r"/Fo:out\a.obj"])
    );
}

#[test]
fn windows_quoting_handles_quotes_and_backslashes() {
    assert_eq!(
        windows(r#""C:\Program Files\cl.exe" a"#),
        strings(&[r"C:\Program Files\cl.exe", "a"])
    );
    assert_eq!(windows(r#"a\"b"#), strings(&[r#"a"b"#]));
    assert_eq!(windows(r#""a\\" b"#), strings(&[r"a\", "b"]));
    assert_eq!(windows(r#""a""b""#), strings(&[r#"a"b"#]));
}

#[test]
fn gnu_quoting_handles_single_quotes() {
    let tokens = tokenize_response("x.rsp", "'a b' \"c d\" e\\ f", Quoting::Gnu).expect("tokens");
    assert_eq!(tokens, strings(&["a b", "c d", "e f"]));
}

#[test]
fn quoting_follows_the_selected_driver() {
    let cl = strings(&["cl.exe"]);
    assert_eq!(rsp_quoting(&cl, Driver::Gnu), Some(Quoting::Gnu));
    assert_eq!(rsp_quoting(&cl, Driver::Msvc), Some(Quoting::Windows));
    assert_eq!(rsp_quoting(&cl, Driver::Unknown), None);
    let mode = strings(&["clang", "--driver-mode=cl"]);
    assert_eq!(rsp_quoting(&mode, Driver::Unknown), Some(Quoting::Windows));
    let posix = strings(&["cl.exe", "--rsp-quoting=posix"]);
    assert_eq!(rsp_quoting(&posix, Driver::Msvc), Some(Quoting::Gnu));
    let windows = strings(&["gcc", "--rsp-quoting=windows"]);
    assert_eq!(rsp_quoting(&windows, Driver::Gnu), Some(Quoting::Windows));
}

fn rsp_graph(root: &Path, rsp: &str, configuration: &str) -> AqueryGraph {
    fs::write(root.join("x.rsp"), rsp).expect("rsp");
    let text = graph_json(
        &["tool", "--odd", "-c", "pkg/a.cc", "@x.rsp"],
        "a.cc",
        "//pkg:a",
    )
    .replace("k8-fastbuild\"", &format!("{configuration}\""));
    AqueryGraph::parse(&text).expect("graph")
}

#[test]
fn an_unknown_driver_keeps_argv_and_response_files_as_recorded() {
    let scratch = dx_test_scratch::tempdir("unknown");
    let root = scratch.path();
    let graph = rsp_graph(root, "-DX=1", "k8-fastbuild");
    for identities in [vec![identity("k8-fastbuild", Driver::Unknown)], vec![]] {
        let commands = graph.compile_commands(root, &identities).expect("commands");
        assert_eq!(
            commands[0].arguments,
            strings(&["tool", "--odd", "-c", "pkg/a.cc", "@x.rsp"])
        );
    }
}

fn with_env(graph: &mut AqueryGraph, include: &str, external: &str) {
    graph.actions[0].environment_variables = [("INCLUDE", include), ("EXTERNAL_INCLUDE", external)]
        .into_iter()
        .map(|(key, value)| EnvironmentVariable {
            key: key.to_owned(),
            value: value.to_owned(),
        })
        .collect();
}

#[test]
fn an_msvc_identity_keeps_every_argument_and_adds_the_env_context() {
    let scratch = dx_test_scratch::tempdir("msvc");
    let root = scratch.path();
    let mut graph = rsp_graph(root, "/DX=1 \"a b\"", "k8-fastbuild");
    with_env(&mut graph, "C:\\sdk\\inc;C:\\crt", "C:\\ext");
    let commands = graph
        .compile_commands(root, &[identity("k8-fastbuild", Driver::Msvc)])
        .expect("commands");
    assert_eq!(
        commands[0].arguments,
        strings(&[
            "tool",
            "/imsvcC:/sdk/inc",
            "/imsvcC:/crt",
            "/imsvcC:/ext",
            "/X",
            "--target=x86_64-linux-gnu",
            "--odd",
            "-c",
            "pkg/a.cc",
            "/DX=1",
            "a b"
        ])
    );
}

#[test]
fn an_msvc_action_keeps_its_own_target_flag() {
    let scratch = dx_test_scratch::tempdir("msvc_target");
    let root = scratch.path();
    let mut graph = rsp_graph(root, "--target=aarch64-windows-msvc", "k8-fastbuild");
    with_env(&mut graph, "inc", "");
    let commands = graph
        .compile_commands(root, &[identity("k8-fastbuild", Driver::Msvc)])
        .expect("commands");
    let flags = &commands[0].arguments;
    assert!(flags.contains(&"/imsvcinc".to_owned()));
    assert!(flags.contains(&"/X".to_owned()));
    assert_eq!(
        flags.iter().filter(|item| item.contains("target")).count(),
        1
    );
}

#[test]
fn an_msvc_action_without_its_context_names_what_is_missing() {
    let scratch = dx_test_scratch::tempdir("msvc_missing");
    let root = scratch.path();
    let without_target = CompilerIdentity {
        target: String::new(),
        ..identity("k8-fastbuild", Driver::Msvc)
    };
    for (include, compiler, wanted) in [
        (
            "",
            identity("k8-fastbuild", Driver::Msvc),
            "INCLUDE in the action env or /imsvc in argv",
        ),
        ("inc", without_target, "target in the compiler identity"),
    ] {
        let mut graph = rsp_graph(root, "/DX=1", "k8-fastbuild");
        with_env(&mut graph, include, "");
        assert_eq!(
            graph.compile_commands(root, &[compiler]),
            Err(Error::MissingMsvcContext {
                target: "//pkg:a".to_owned(),
                missing: wanted.to_owned(),
            })
        );
    }
}

#[test]
fn an_msvc_action_with_argv_imsvc_needs_no_env() {
    let scratch = dx_test_scratch::tempdir("msvc_argv");
    let root = scratch.path();
    let graph = rsp_graph(
        root,
        "/imsvcC:/inc --target=x86_64-pc-windows-msvc",
        "k8-fastbuild",
    );
    let commands = graph
        .compile_commands(root, &[identity("k8-fastbuild", Driver::Msvc)])
        .expect("commands");
    assert_eq!(
        commands[0].arguments,
        strings(&[
            "tool",
            "--odd",
            "-c",
            "pkg/a.cc",
            "/imsvcC:/inc",
            "--target=x86_64-pc-windows-msvc"
        ])
    );
    assert!(!commands[0].arguments.contains(&"/X".to_owned()));
}

#[test]
fn the_version_probe_skips_the_flag_for_cl() {
    assert_eq!(
        version_probe("external/llvm/bin/clang-cl.exe"),
        strings(&["--version"])
    );
    assert_eq!(
        version_probe("external/msvc/bin/Hostx64/x64/CL.exe"),
        Vec::<String>::new()
    );
    assert_eq!(
        version_probe("external\\msvc\\bin\\cl.exe"),
        Vec::<String>::new()
    );
    assert_eq!(
        version_probe("bazel-out/bin/wrapper"),
        strings(&["--version"])
    );
}

#[test]
fn each_configuration_gets_its_own_identity() {
    let scratch = dx_test_scratch::tempdir("configs");
    let root = scratch.path();
    let mut graph = rsp_graph(root, "-DX=1", "arm64-opt");
    with_env(&mut graph, "inc", "");
    let identities = [gnu(), identity("arm64-opt", Driver::Msvc)];
    let commands = graph.compile_commands(root, &identities).expect("commands");
    let found = commands[0].identity.as_ref().expect("identity");
    assert_eq!(found.driver, Driver::Msvc);
}

#[test]
fn target_and_exec_actions_each_get_their_identity_and_expand() {
    let scratch = dx_test_scratch::tempdir("exec");
    let root = scratch.path();
    fs::write(root.join("x.rsp"), "-DX=1").expect("rsp");
    let action = |target: u32, out: u32, config: u32, source: &str| {
        format!(
            r#"{{"mnemonic":"CppCompile","arguments":["gcc","-c","{source}","@x.rsp"],"inputDepSetIds":[{config}],"outputIds":[{out}],"targetId":{target},"configurationId":{config},"executionPlatform":"@@platforms//host:host","actionKey":"k{config}"}}"#
        )
    };
    let text = format!(
        r#"{{"actions":[{},{}],"artifacts":[{{"id":2,"path":"bazel-out/k8-fastbuild/bin/pkg/a.o"}},{{"id":3,"path":"pkg/a.cc"}},{{"id":4,"path":"bazel-out/k8-opt-exec-ST-0/bin/tool/t.o"}},{{"id":5,"path":"tool/t.cc"}}],"depSetOfFiles":[{{"id":1,"directArtifactIds":[3],"transitiveDepSetIds":[]}},{{"id":2,"directArtifactIds":[5],"transitiveDepSetIds":[]}}],"targets":[{{"id":1,"label":"//pkg:a"}},{{"id":2,"label":"//tool:t"}}],"configuration":[{{"id":1,"mnemonic":"k8-fastbuild","checksum":"a"}},{{"id":2,"mnemonic":"k8-opt-exec-ST-0","checksum":"b"}}]}}"#,
        action(1, 2, 1, "pkg/a.cc"),
        action(2, 4, 2, "tool/t.cc"),
    );
    let graph = AqueryGraph::parse(&text).expect("graph");
    let identities = [gnu(), identity("k8-opt-exec-ST-0", Driver::Gnu)];
    let commands = graph.compile_commands(root, &identities).expect("commands");
    assert_eq!(commands.len(), 2);
    for command in &commands {
        assert!(command.identity.is_some());
        assert_eq!(command.arguments.last().map(String::as_str), Some("-DX=1"));
    }
}

#[test]
fn the_database_keeps_the_arguments_of_a_compiler_without_a_known_driver() {
    let scratch = dx_test_scratch::tempdir("projection");
    let root = scratch.path();
    let graph = rsp_graph(root, "-DX=1", "k8-fastbuild");
    for identities in [vec![identity("k8-fastbuild", Driver::Unknown)], vec![]] {
        let commands = graph.compile_commands(root, &identities).expect("commands");
        let entries = database(&commands, root, "//pkg:a", &[]).expect("database");
        assert_eq!(entries[0].arguments, commands[0].arguments);
    }
}

#[test]
fn identity_files_are_read_and_checked() {
    let scratch = dx_test_scratch::tempdir("identity-files");
    let root = scratch.path();
    let write = |name: &str, text: &str| {
        let path = root.join(name);
        fs::write(&path, text).expect("identity");
        path
    };
    let first = write("a.json", r#"{"configuration":"c","driver":"gnu"}"#);
    let same = write("b.json", r#"{"configuration":"c","driver":"gnu"}"#);
    let other = write("c.json", r#"{"configuration":"c","driver":"msvc"}"#);
    let odd = write("d.json", r#"{"configuration":"d","driver":"borland"}"#);
    let bad = write("e.json", "{");
    assert_eq!(
        read_identities(&[first.clone(), same]).expect("same").len(),
        1
    );
    assert!(matches!(
        read_identities(&[first, other]),
        Err(Error::ConflictingIdentity { .. })
    ));
    assert_eq!(
        read_identities(&[odd]).expect("odd")[0].driver,
        Driver::Unknown
    );
    assert!(matches!(
        read_identities(&[bad]),
        Err(Error::MalformedIdentity { .. })
    ));
}

#[test]
fn response_files_decode_boms_and_nest() {
    let scratch = dx_test_scratch::tempdir("encodings");
    let root = scratch.path();
    let mut utf16 = vec![0xFF, 0xFE];
    for unit in "/DA=1 @inner.rsp".encode_utf16() {
        utf16.extend(unit.to_le_bytes());
    }
    fs::write(root.join("outer.rsp"), utf16).expect("outer");
    fs::write(root.join("inner.rsp"), b"\xEF\xBB\xBF/DB=2").expect("inner");
    let args = strings(&["cl.exe", "@outer.rsp", "/Tcfoo.c"]);
    let expanded = expand_response_files(&args, &[], root, Quoting::Windows).expect("expands");
    assert_eq!(expanded, strings(&["cl.exe", "/DA=1", "/DB=2", "/Tcfoo.c"]));
    assert_eq!(source_argument("//p:t", &expanded), Ok("foo.c"));
}

#[test]
fn a_self_including_response_file_fails() {
    let scratch = dx_test_scratch::tempdir("cycle");
    let root = scratch.path();
    fs::write(root.join("a.rsp"), "@a.rsp").expect("a");
    let error = expand_response_files(&strings(&["gcc", "@a.rsp"]), &[], root, Quoting::Gnu)
        .expect_err("cycle");
    assert_eq!(
        error,
        Error::ResponseFileCycle {
            path: "a.rsp".to_owned()
        }
    );
}

#[test]
fn an_invalid_utf8_response_file_fails() {
    let scratch = dx_test_scratch::tempdir("badutf8");
    let root = scratch.path();
    fs::write(root.join("a.rsp"), b"\xFF\xFF\xFF").expect("a");
    let error = expand_response_files(&strings(&["gcc", "@a.rsp"]), &[], root, Quoting::Gnu)
        .expect_err("bad");
    assert!(
        matches!(error, Error::ResponseFileEncoding { .. }),
        "{error}"
    );
}

fn qualify_graph(arguments: &str, param_files: &str) -> AqueryGraph {
    let text = format!(
        r#"{{"actions":[{{"mnemonic":"CppCompile","arguments":[{arguments}],"targetId":1,"configurationId":1,"actionKey":"k1","paramFiles":[{param_files}]}}],"targets":[{{"id":1,"label":"//pkg:probe"}}],"configuration":[{{"id":1,"mnemonic":"k8-fastbuild","checksum":"c"}}]}}"#
    );
    AqueryGraph::parse(&text).expect("record decodes")
}

fn exported(arguments: &[&str], identity: Option<CompilerIdentity>) -> CompileCommand {
    CompileCommand {
        target: "//pkg:probe".to_owned(),
        configuration: "k8-fastbuild (c)".to_owned(),
        execution_platform: String::new(),
        action_key: "k1".to_owned(),
        source: "pkg/probe.cc".to_owned(),
        arguments: arguments.iter().map(ToString::to_string).collect(),
        inputs: Vec::new(),
        outputs: Vec::new(),
        identity,
    }
}

#[test]
fn qualify_accepts_exact_gnu_argv() {
    let graph = qualify_graph(PLAIN, "");
    let command = exported(&["/usr/bin/gcc", "-c", "pkg/probe.cc"], Some(gnu()));
    let done = qualify(&graph, &[command]).expect("qualified");
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].driver, "Gnu");
}

#[test]
fn qualify_expands_param_file_with_spaced_backslash_path() {
    let graph = qualify_graph(
        r#""cl.exe","@bazel-out/p.params""#,
        r#"{"execPath":"bazel-out/p.params","arguments":["/c","C:\\Program Files\\x y\\a.cc"]}"#,
    );
    let command = exported(
        &["cl.exe", "/c", "C:\\Program Files\\x y\\a.cc"],
        Some(gnu()),
    );
    let _qualified = qualify(&graph, &[command]).expect("qualified");
}

fn msvc() -> CompilerIdentity {
    identity("k8-fastbuild", Driver::Msvc)
}

#[test]
fn qualify_accepts_msvc_projected_prefix() {
    let graph = qualify_graph(r#""clang-cl.exe","/c","a.cc""#, "");
    let command = exported(
        &[
            "clang-cl.exe",
            "/imsvcC:/inc",
            "/X",
            "--target=x86_64-pc-windows-msvc",
            "/c",
            "a.cc",
        ],
        Some(msvc()),
    );
    let _qualified = qualify(&graph, &[command]).expect("qualified");
}

#[test]
fn qualify_accepts_clang_cl_argv_imsvc_unchanged() {
    let argv = ["clang-cl.exe", "/imsvcC:/inc", "/c", "a.cc"];
    let graph = qualify_graph(r#""clang-cl.exe","/imsvcC:/inc","/c","a.cc""#, "");
    let done = qualify(&graph, &[exported(&argv, Some(msvc()))]).expect("qualified");
    assert_eq!(done[0].expected, done[0].exported);
}

#[test]
fn qualify_names_what_differs_from_the_action() {
    let plain = ["/usr/bin/gcc", "-c", "pkg/probe.cc"];
    let clang_cl = r#""clang-cl.exe","/c","a.cc""#;
    let other_key = CompileCommand {
        action_key: "k2".to_owned(),
        ..exported(&plain, Some(gnu()))
    };
    let cases = [
        (
            "dropped argument",
            PLAIN,
            exported(&["/usr/bin/gcc", "pkg/probe.cc"], Some(gnu())),
            "first difference at 1: exported Some(\"pkg/probe.cc\"), action Some(\"-c\")",
        ),
        (
            "argument added at the end",
            PLAIN,
            exported(&["/usr/bin/gcc", "-c", "pkg/probe.cc", "-w"], Some(gnu())),
            "first difference at 3: exported Some(\"-w\"), action None",
        ),
        (
            "another compiler",
            PLAIN,
            exported(&["/usr/bin/cc", "-c", "pkg/probe.cc"], Some(gnu())),
            "argv0 Some(\"/usr/bin/cc\") differs from Some(\"/usr/bin/gcc\")",
        ),
        (
            "flag between the projected ones",
            clang_cl,
            exported(
                &["clang-cl.exe", "/imsvcC:/inc", "-DEVIL", "/c", "a.cc"],
                Some(msvc()),
            ),
            "beyond the projected prefix",
        ),
        (
            "msvc command shorter than the action",
            clang_cl,
            exported(&["clang-cl.exe", "a.cc"], Some(msvc())),
            "beyond the projected prefix",
        ),
        (
            "driver nobody knows",
            PLAIN,
            exported(&plain, Some(identity("k8-fastbuild", Driver::Unknown))),
            "no compiler identity with a known driver",
        ),
        (
            "no identity",
            PLAIN,
            exported(&plain, None),
            "no compiler identity with a known driver",
        ),
        (
            "param file outside the record",
            r#""cl.exe","@bazel-out/p.params""#,
            exported(&["cl.exe", "/c"], Some(gnu())),
            "param file 'bazel-out/p.params' is not in the aquery paramFiles",
        ),
        (
            "key of no action",
            PLAIN,
            other_key,
            "no action with key 'k2'",
        ),
    ];
    for (case, arguments, command, wanted) in cases {
        match qualify(&qualify_graph(arguments, ""), &[command]) {
            Err(Error::Unqualified { target, reason }) => {
                assert_eq!(target, "//pkg:probe", "{case}");
                assert!(reason.contains(wanted), "{case}: {reason}");
            }
            other => panic!("{case}: {other:?}"),
        }
    }
}

#[test]
fn retain_owned_drops_compile_actions_of_other_targets() {
    let text = r#"{"actions":[
        {"mnemonic":"CppCompile","targetId":1},
        {"mnemonic":"CppCompile","targetId":2},
        {"mnemonic":"Other","targetId":2}],
      "targets":[{"id":1,"label":"//pkg:probe_upstream"},{"id":2,"label":"@@llvm+//tools:tool"}]}"#;
    let mut graph = AqueryGraph::parse(text).expect("graph");
    graph.retain_owned(&["//pkg:probe".to_owned()]);
    let ids: Vec<(&str, i64)> = graph
        .actions
        .iter()
        .map(|item| (item.mnemonic.as_str(), item.target_id))
        .collect();
    assert_eq!(ids, [("CppCompile", 1), ("Other", 2)]);
}

#[test]
fn listed_param_files_expand_from_aquery_without_the_execroot() {
    let nested = qualify_graph(
        r#""/usr/bin/gcc","@bazel-out/p.params""#,
        r#"{"execPath":"bazel-out/p.params","arguments":["-c","@bazel-out/q.params"]},{"execPath":"bazel-out/q.params","arguments":["pkg/probe.cc"]}"#,
    );
    let execroot = Path::new("/no/such/execroot");
    let nested_commands = nested
        .compile_commands(execroot, &[gnu()])
        .expect("commands");
    assert_eq!(
        nested_commands[0].arguments,
        strings(&["/usr/bin/gcc", "-c", "pkg/probe.cc"])
    );
    let graph = qualify_graph(
        r#""/usr/bin/gcc","@bazel-out/p.params""#,
        r#"{"execPath":"bazel-out/p.params","arguments":["-c","pkg/probe.cc"]}"#,
    );
    let commands = graph
        .compile_commands(execroot, &[gnu()])
        .expect("commands");
    let done = qualify(&graph, &commands).expect("qualified");
    assert_eq!(done[0].expected, done[0].exported);
}

#[test]
fn normalize_banner_drops_machine_local_paths() {
    let clang = "clang version 19.1.7 (https://github.com/llvm/llvm-project abc)\nTarget: x86_64-unknown-linux-gnu\nThread model: posix\nInstalledDir: /home/someone/.cache/bazel/external/llvm/bin\nConfiguration file: /home/someone/clang.cfg\n";
    assert_eq!(
        normalize_banner(clang, ""),
        "clang version 19.1.7 (https://github.com/llvm/llvm-project abc)\nTarget: x86_64-unknown-linux-gnu\n"
    );
    let cl_stderr = "Microsoft (R) C/C++ Optimizing Compiler Version 19.40.33811 for x64\r\nCopyright (C) Microsoft Corporation.  All rights reserved.\r\n\r\n";
    assert_eq!(
        normalize_banner(
            "usage: cl [ option... ] filename... [ /link linkoption... ]\r\n",
            cl_stderr
        ),
        "Microsoft (R) C/C++ Optimizing Compiler Version 19.40.33811 for x64\n"
    );
}

#[test]
fn compiler_param_file_rebuilds_from_starlark_argv() {
    let mut graph = qualify_graph(
        r#""cl.exe","@bazel-out/x64/bin/pkg/_objs/probe/probe.obj.params""#,
        "",
    );
    let compiles = parse_starlark_compiles(
        "[]\n[{\"argv\":[\"cl.exe\",\"/c\",\"pkg/probe.cc\"],\"outputs\":[\"bazel-out/x64/bin/pkg/_objs/probe/probe.obj\"]}]\n",
    )
    .expect("cquery lines decode");
    graph.add_compiler_param_files(&compiles);
    let commands = graph
        .compile_commands(Path::new("/no/such/execroot"), &[gnu()])
        .expect("commands");
    assert_eq!(
        commands[0].arguments,
        strings(&["cl.exe", "/c", "pkg/probe.cc"])
    );
    let done = qualify(&graph, &commands).expect("qualified");
    assert_eq!(done[0].expected, done[0].exported);
}
