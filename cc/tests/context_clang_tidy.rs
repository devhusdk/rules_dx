#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    struct Env {
        root: dx_test_scratch::TempDir,
        tidy: PathBuf,
        tree: PathBuf,
    }

    fn gnu() -> Vec<cc_context::CompilerIdentity> {
        vec![cc_context::CompilerIdentity {
            configuration: "k8-fastbuild".to_owned(),
            compiler: "clang".to_owned(),
            family: "clang".to_owned(),
            driver: cc_context::Driver::Gnu,
            abi: "itanium".to_owned(),
            target: "x86_64-linux-gnu".to_owned(),
        }]
    }

    #[test]
    fn the_selected_toolchain_reports_its_driver() {
        let want = if cfg!(windows) {
            cc_context::Driver::Msvc
        } else {
            cc_context::Driver::Gnu
        };
        let built = cc_context::read_identities(&[
            dx_testing::env_file("DX_IDENTITY"),
            dx_testing::env_file("DX_IDENTITY_EXEC"),
        ])
        .expect("identity");
        assert_eq!(built.len(), 2);
        assert!(built.iter().all(|i| i.driver == want));
        assert!(built.iter().any(|i| i.configuration.contains("-exec")));
    }

    fn stage(name: &str) -> Env {
        let root = dx_test_scratch::tempdir(name);
        let tree = root.path().join("execroot");
        fs::create_dir_all(&tree).expect("execroot");
        let tidy = root.path().join("clang-tidy");
        dx_testing::copy_executable(&dx_testing::env_rlocation("DX_CLANG_TIDY"), &tidy);
        let source = tree.join("cc/tests/fixtures/compilation_db");
        fs::create_dir_all(&source).expect("source dir");
        let _probe_bytes = fs::copy(
            runfiles("cc/tests/fixtures/compilation_db/probe.c"),
            source.join("probe.c"),
        )
        .expect("probe staged");
        let generated =
            tree.join("bazel-out/k8-fastbuild/bin/cc/tests/fixtures/compilation_db/generated");
        fs::create_dir_all(&generated).expect("generated dir");
        let _header_bytes = fs::copy(
            dx_testing::env_file("DX_GENERATED_HEADER"),
            generated.join("limits.h"),
        )
        .expect("generated header staged");
        Env { root, tidy, tree }
    }

    fn runfiles(relative: &str) -> PathBuf {
        dx_testing::runfiles_root().join(relative)
    }

    fn record(name: &str) -> String {
        fs::read_to_string(runfiles(&format!(
            "cc/tests/fixtures/compilation_db/{name}.aquery.json"
        )))
        .expect("aquery record")
    }

    fn policy(env: &Env) -> PathBuf {
        let path = env.root.path().join(".clang-tidy");
        let _policy_bytes = fs::copy(
            runfiles("cc/tests/fixtures/compilation_db/.clang-tidy"),
            &path,
        )
        .expect("policy staged");
        path
    }

    fn produce(
        env: &Env,
        name: &str,
        label: &str,
        out: &str,
    ) -> Result<(Vec<cc_context::Entry>, Vec<cc_context::CompileCommand>), String> {
        let graph = cc_context::AqueryGraph::parse(&record(name)).map_err(|err| err.to_string())?;
        let commands = graph
            .compile_commands(&env.tree, &gnu())
            .map_err(|err| err.to_string())?;
        let sources = vec!["cc/tests/fixtures/compilation_db/probe.c".to_owned()];
        let entries = cc_context::database(&commands, &env.tree, label, &sources)
            .map_err(|err| err.to_string())?;
        let dir = env.root.path().join(out);
        let policy = fs::read_to_string(policy(env)).map_err(|err| err.to_string())?;
        cc_context::write_bundle(&dir, &entries, &policy).map_err(|err| err.to_string())?;
        Ok((entries, commands))
    }

    fn assert_consumer_compiler(commands: &[cc_context::CompileCommand]) {
        let compiler = &commands[0].arguments[0];
        assert!(
            compiler.ends_with("bin/clang"),
            "the consumer's own compiler must be carried verbatim: {compiler}"
        );
    }

    type Finding = (String, u32, u32, &'static str, String);

    fn findings(text: &str) -> Vec<Finding> {
        text.lines()
            .filter_map(|line| {
                let (head, check) = line.strip_suffix(']')?.rsplit_once(" [")?;
                let (location, severity) =
                    ["warning", "error", "note"]
                        .into_iter()
                        .find_map(|severity| {
                            let (location, _) = head.split_once(&format!(": {severity}: "))?;
                            Some((location, severity))
                        })?;
                let (rest, column) = location.rsplit_once(':')?;
                let (path, row) = rest.rsplit_once(':')?;
                Some((
                    Path::new(path).file_name()?.to_str()?.to_owned(),
                    row.parse().ok()?,
                    column.parse().ok()?,
                    severity,
                    check.to_owned(),
                ))
            })
            .collect()
    }

    fn else_after_return(file: &str, row: u32, column: u32) -> Vec<Finding> {
        vec![(
            file.to_owned(),
            row,
            column,
            "error",
            "readability-else-after-return,-warnings-as-errors".to_owned(),
        )]
    }

    fn tidy(env: &Env, bundle: &str) -> (Option<i32>, String) {
        let output = Command::new(&env.tidy)
            .arg("-p")
            .arg(env.root.path().join(bundle))
            .arg("cc/tests/fixtures/compilation_db/probe.c")
            .current_dir(&env.tree)
            .run_output()
            .expect("clang-tidy runs");
        (
            output.status.code(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
        )
    }

    #[test]
    fn the_legacy_configuration_reports_a_real_include_and_macro_finding() {
        let env = stage("legacy");
        let (entries, commands) = produce(
            &env,
            "probe_legacy",
            "//cc/tests/fixtures/compilation_db:probe_legacy",
            "legacy",
        )
        .expect("legacy bundle");
        assert_consumer_compiler(&commands);
        assert_eq!(entries[0].arguments, commands[0].arguments);
        assert_eq!(entries.len(), 1);
        assert!(
            entries[0]
                .arguments
                .contains(&"-DDX_ENABLE_LEGACY_BRANCH".to_owned())
        );
        assert!(
            commands[0].inputs.contains(
                &"bazel-out/k8-fastbuild/bin/cc/tests/fixtures/compilation_db/generated/limits.h"
                    .to_owned()
            ),
            "{:?}",
            commands[0].inputs
        );
        assert_eq!(
            Path::new(&entries[0].file),
            env.tree.join("cc/tests/fixtures/compilation_db/probe.c")
        );
        let (code, text) = tidy(&env, "legacy");
        assert_eq!(code, Some(1i32), "{text}");
        assert_eq!(
            findings(&text),
            else_after_return("probe.c", 9, 3),
            "the policy check fires on the macro-guarded line and the generated header resolves: {text}"
        );
    }

    #[test]
    fn the_plain_configuration_is_clean_because_the_macro_is_absent() {
        let env = stage("plain");
        let (entries, commands) = produce(
            &env,
            "probe_plain",
            "//cc/tests/fixtures/compilation_db:probe_plain",
            "plain",
        )
        .expect("plain bundle");
        assert_consumer_compiler(&commands);
        assert!(
            !entries[0]
                .arguments
                .contains(&"-DDX_ENABLE_LEGACY_BRANCH".to_owned())
        );
        let (code, text) = tidy(&env, "plain");
        assert_eq!(code, Some(0i32), "{text}");
        assert_eq!(findings(&text), [], "{text}");
    }

    #[test]
    fn a_consumer_defined_macro_wins_over_the_generated_default() {
        let env = stage("consumer");
        let (entries, commands) = produce(
            &env,
            "probe_consumer_toolchain",
            "//cc/tests/fixtures/compilation_db:probe_consumer_toolchain",
            "consumer",
        )
        .expect("consumer bundle");
        assert_consumer_compiler(&commands);
        assert_eq!(entries[0].arguments, commands[0].arguments);
        assert!(
            entries[0]
                .arguments
                .contains(&"-DDX_ZERO_RESULT=9".to_owned())
        );
        let (code, text) = tidy(&env, "consumer");
        assert_eq!(code, Some(1i32), "{text}");
        assert_eq!(
            findings(&text),
            else_after_return("probe.c", 9, 3),
            "{text}"
        );
    }

    #[test]
    fn two_configurations_of_one_source_do_not_leak_into_one_database() {
        let env = stage("leak");
        let first = cc_context::AqueryGraph::parse(&record("probe_legacy")).expect("legacy record");
        let second = cc_context::AqueryGraph::parse(&record("probe_plain")).expect("plain record");
        let legacy = first
            .compile_commands(&env.tree, &gnu())
            .expect("legacy commands");
        let plain = second
            .compile_commands(&env.tree, &gnu())
            .expect("plain commands");
        assert_eq!(legacy[0].source, plain[0].source);
        assert_ne!(legacy[0].arguments, plain[0].arguments);
        let mut merged = legacy;
        merged.extend(plain);
        let error = cc_context::database(
            &merged,
            &env.tree,
            "//cc/tests/fixtures/compilation_db:probe_legacy",
            &[],
        )
        .expect_err("two configurations of one source");
        assert_eq!(
            error,
            cc_context::Error::ConflictingSource {
                input: "cc/tests/fixtures/compilation_db/probe.c".to_owned(),
                count: 2
            }
        );
    }

    #[test]
    fn missing_context_fails_closed_instead_of_running_with_no_flags() {
        let env = stage("missing");
        let graph = cc_context::AqueryGraph::parse(&record("probe_legacy")).expect("legacy record");
        let commands = graph.compile_commands(&env.tree, &gnu()).expect("commands");
        let absent = cc_context::database(
            &commands,
            &env.tree,
            "//cc/tests/fixtures/compilation_db:absent",
            &[],
        )
        .expect_err("absent label");
        assert_eq!(
            absent,
            cc_context::Error::NoCompileAction {
                mnemonic: cc_context::COMPILE_MNEMONIC.to_owned(),
                label: "//cc/tests/fixtures/compilation_db:absent".to_owned()
            }
        );
        let unknown = cc_context::database(
            &commands,
            &env.tree,
            "//cc/tests/fixtures/compilation_db:probe_legacy",
            &["cc/tests/fixtures/compilation_db/absent.c".to_owned()],
        )
        .expect_err("absent source");
        assert_eq!(
            unknown,
            cc_context::Error::MissingSource {
                input: "cc/tests/fixtures/compilation_db/absent.c".to_owned()
            }
        );
        assert!(!env.root.path().join("missing").exists());
    }

    #[test]
    fn an_unbound_policy_fails_closed() {
        let env = stage("policy");
        let empty = env.root.path().join("empty/.clang-tidy");
        fs::create_dir_all(empty.parent().expect("policy parent")).expect("policy dir");
        fs::write(&empty, "  \n").expect("empty policy");
        assert_eq!(
            cc_context::read_policy(&empty).expect_err("empty policy"),
            cc_context::Error::EmptyPolicy {
                path: empty.to_string_lossy().into_owned()
            }
        );
        let wrong = env.root.path().join("policy.yaml");
        fs::write(&wrong, "Checks: '-*'\n").expect("wrong extension");
        assert_eq!(
            cc_context::read_policy(&wrong).expect_err("wrong extension"),
            cc_context::Error::WrongPolicyExtension {
                path: wrong.to_string_lossy().into_owned(),
                want: cc_context::POLICY_EXTENSION.to_owned()
            }
        );
    }

    #[test]
    fn a_response_file_carries_the_real_target_flags() {
        let env = stage("response");
        let params = env
            .tree
            .join("bazel-out/k8-fastbuild/bin/probe_legacy.params");
        fs::create_dir_all(params.parent().expect("params parent")).expect("params dir");
        fs::write(
            &params,
            "-DDX_ENABLE_LEGACY_BRANCH -I \"quoted include dir\" -DDX_ZERO_RESULT=11\n",
        )
        .expect("params file");
        let text = record("probe_legacy");
        let mut graph = cc_context::AqueryGraph::parse(&text).expect("record decodes");
        let index = graph.actions[0]
            .arguments
            .iter()
            .position(|arg| arg == "-DDX_ENABLE_LEGACY_BRANCH")
            .expect("define present");
        graph.actions[0].arguments[index] =
            "@bazel-out/k8-fastbuild/bin/probe_legacy.params".to_owned();
        let commands = graph.compile_commands(&env.tree, &gnu()).expect("commands");
        assert!(
            commands[0]
                .arguments
                .iter()
                .any(|arg| arg == "quoted include dir"),
            "quoted"
        );
        assert!(
            commands[0]
                .arguments
                .iter()
                .any(|arg| arg == "-DDX_ZERO_RESULT=11"),
            "zero"
        );
        assert!(
            !commands[0].arguments.iter().any(|arg| arg.starts_with('@')),
            "at"
        );
        let entries = vec![cc_context::Entry {
            directory: env.tree.to_string_lossy().into_owned(),
            file: env
                .tree
                .join("cc/tests/fixtures/compilation_db/probe.c")
                .to_string_lossy()
                .into_owned(),
            arguments: commands[0].arguments.clone(),
        }];
        let dir = env.root.path().join("response");
        let policy = fs::read_to_string(policy(&env)).expect("policy body");
        cc_context::write_bundle(&dir, &entries, &policy).expect("bundle");
        let (code, output) = tidy(&env, "response");
        assert_eq!(code, Some(1i32), "{output}");
        assert_eq!(
            findings(&output),
            else_after_return("probe.c", 9, 3),
            "{output}"
        );
    }

    fn msvc_tidy(name: &str, extra: &str) -> (Option<i32>, String) {
        let env = stage(name);
        let sdk = env.tree.join("sdk");
        fs::create_dir_all(&sdk).expect("sdk dir");
        fs::write(sdk.join("stub.h"), "#define STUB 1\n").expect("stub header");
        fs::write(
            env.tree.join("a.c"),
            "#include <stub.h>\nint f(int x) {\n  if (x) {\n    return STUB;\n  } else {\n    return 2;\n  }\n}\n",
        )
        .expect("source");
        let text = format!(
            r#"{{"actions":[{{"mnemonic":"CppCompile","arguments":["cl.exe","/nologo","/c","a.c","/DX=1","/W4"{extra}],"inputDepSetIds":[1],"outputIds":[2],"targetId":1,"configurationId":1,"environmentVariables":[{{"key":"INCLUDE","value":"sdk"}}]}}],"artifacts":[{{"id":2,"path":"a.obj"}},{{"id":3,"path":"a.c"}}],"depSetOfFiles":[{{"id":1,"directArtifactIds":[3],"transitiveDepSetIds":[]}}],"targets":[{{"id":1,"label":"//:a"}}],"configuration":[{{"id":1,"mnemonic":"k8-fastbuild","checksum":"x"}}]}}"#
        );
        let mut msvc = gnu();
        msvc[0].driver = cc_context::Driver::Msvc;
        msvc[0].target = "x86_64-pc-windows-msvc".to_owned();
        let graph = cc_context::AqueryGraph::parse(&text).expect("graph");
        let commands = graph.compile_commands(&env.tree, &msvc).expect("commands");
        let entries = cc_context::database(&commands, &env.tree, "//:a", &[]).expect("database");
        let policy = "Checks: '-*,readability-else-after-return'\n";
        fs::write(env.tree.join(".clang-tidy"), policy).expect("policy");
        cc_context::write_bundle(&env.root.path().join("msvc"), &entries, policy).expect("bundle");
        let output = Command::new(&env.tidy)
            .arg("-p")
            .arg(env.root.path().join("msvc"))
            .arg("a.c")
            .current_dir(&env.tree)
            .run_output()
            .expect("clang-tidy runs");
        (
            output.status.code(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
        )
    }

    #[test]
    fn an_msvc_entry_finds_its_include_and_reports_in_the_adapter_format() {
        let (_, text) = msvc_tidy("msvc_ok", "");
        assert_eq!(
            findings(&text),
            [(
                "a.c".to_owned(),
                5,
                5,
                "warning",
                "readability-else-after-return".to_owned()
            )],
            "{text}"
        );
    }

    #[test]
    fn an_unknown_cl_flag_makes_clang_tidy_fail() {
        let (code, text) = msvc_tidy("msvc_bad", r#","/Zbogus""#);
        assert_ne!(code, Some(0i32), "{text}");
    }
}
