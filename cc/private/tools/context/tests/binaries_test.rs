#[cfg(test)]
mod tests {
    use dx_testing::{
        CommandExt as _, assert_exit_code, assert_success, env_file, path_prepended, read,
        read_json, sidecar_named, sidecar_reply, write,
    };
    use serde_json::Value;
    use std::fs;
    use std::path::PathBuf;
    use std::process::{Command, Output};

    const PROBE: &str = r#"{"actions":[{"mnemonic":"CppCompile","arguments":["/usr/bin/gcc","-c","pkg/probe.cc"],"targetId":1,"configurationId":1,"actionKey":"k1"}],"targets":[{"id":1,"label":"//pkg:probe"}],"configuration":[{"id":1,"mnemonic":"k8-fastbuild","checksum":"c"}]}"#;

    fn run(binary: &str, args: &[&str]) -> Output {
        Command::new(env_file(binary))
            .args(args)
            .env_remove("BUILD_WORKSPACE_DIRECTORY")
            .run_output()
            .expect("run the tool")
    }

    fn stderr(output: &Output) -> String {
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    #[test]
    fn banner_writes_the_normalized_banner_of_each_compiler() {
        let scratch = dx_test_scratch::tempdir("banner");
        let gcc = sidecar_named(
            scratch.path(),
            "gcc",
            "gcc (GCC) 13.2.0\nInstalledDir: /machine/local/bin\n",
            "",
            0,
        );
        let output_path = scratch.path().join("banner.json");
        let gcc_text = gcc.to_string_lossy().into_owned();
        let output = run("DX_CC_BANNER", &[&output_path.to_string_lossy(), &gcc_text]);
        assert_success(&output);
        let banners: Value = read_json(&output_path).expect("banner JSON");
        assert_eq!(
            banners,
            serde_json::json!([{
                "banner": "gcc (GCC) 13.2.0\n",
                "compiler": gcc_text,
            }])
        );
        assert_eq!(read(&gcc.with_extension("args")), "--version\n");
    }

    #[test]
    fn banner_fails_without_an_output_a_compiler_or_a_writable_file() {
        let scratch = dx_test_scratch::tempdir("banner-fails");
        let usage = run("DX_CC_BANNER", &[]);
        assert_exit_code(&usage, 1);
        assert!(stderr(&usage).contains("usage"), "{}", stderr(&usage));

        let missing = scratch.path().join("no-such-compiler");
        let output_path = scratch.path().join("banner.json");
        let no_compiler = run(
            "DX_CC_BANNER",
            &[&output_path.to_string_lossy(), &missing.to_string_lossy()],
        );
        assert_exit_code(&no_compiler, 1);
        assert!(!output_path.exists(), "no banner without a compiler");

        let gcc = sidecar_named(scratch.path(), "gcc", "gcc 13\n", "", 0);
        let unwritable = scratch.path().join("no-such-dir").join("banner.json");
        let no_output = run(
            "DX_CC_BANNER",
            &[&unwritable.to_string_lossy(), &gcc.to_string_lossy()],
        );
        assert_exit_code(&no_output, 1);
    }

    struct Workspace {
        bazel: PathBuf,
        bin: PathBuf,
        git: PathBuf,
        root: PathBuf,
        _scratch: dx_test_scratch::TempDir,
    }

    fn workspace(compile_record: &str, banner_compiler: &str) -> Workspace {
        let scratch = dx_test_scratch::tempdir("qualify");
        let root = scratch.path().join("workspace");
        let bin = scratch.path().join("bin");
        write(
            &root.join("identity.json"),
            r#"{"configuration":"k8-fastbuild","driver":"gnu"}"#,
        );
        write(
            &root.join("banner.json"),
            serde_json::json!([{"banner": "gcc 13", "compiler": banner_compiler}]).to_string(),
        );
        let bazel = sidecar_named(&bin, "bazel", "", "", 0);
        sidecar_reply(&bazel, "cquery.0", "identity.json\n", "", 0);
        sidecar_reply(&bazel, "cquery.1", "banner.json\n", "", 0);
        sidecar_reply(&bazel, "cquery.2", "[]\n", "", 0);
        sidecar_reply(&bazel, "aquery", compile_record, "", 0);
        sidecar_reply(
            &bazel,
            "info",
            &format!("{}\n", root.join("execroot").display()),
            "",
            0,
        );
        sidecar_reply(&bazel, "version", "Build label: 8.0.0\n", "", 0);
        let git = sidecar_named(&bin, "git", "0123abc\n", "", 0);
        Workspace {
            bazel,
            bin,
            git,
            root,
            _scratch: scratch,
        }
    }

    fn qualify(workspace: &Workspace, args: &[&str]) -> Output {
        let bazel = workspace.bazel.to_string_lossy().into_owned();
        let mut command_line = vec!["--target", "//pkg:probe", "--bazel", &bazel];
        command_line.extend_from_slice(args);
        let mut command = Command::new(env_file("DX_CC_QUALIFY"));
        let _command = command
            .args(command_line)
            .env("BUILD_WORKSPACE_DIRECTORY", &workspace.root)
            .env("PATH", path_prepended([&workspace.bin]));
        command.run_output().expect("run qualify")
    }

    #[test]
    fn qualify_records_the_qualified_commands_with_their_evidence() {
        let workspace = workspace(PROBE, "/usr/bin/gcc");
        let evidence_path = workspace.root.join("evidence.json");
        let output = qualify(
            &workspace,
            &[
                "--compiler",
                "gcc",
                "--output",
                &evidence_path.to_string_lossy(),
                "--",
                "--config=probe",
            ],
        );
        assert_success(&output);
        let evidence: Value = read_json(&evidence_path).expect("evidence JSON");
        assert_eq!(evidence["sha"], "0123abc");
        assert_eq!(evidence["compiler_flag"], "gcc");
        assert_eq!(evidence["compiler_banner"], "gcc 13");
        let qualified = evidence["qualified"].as_array().expect("qualified list");
        assert!(!qualified.is_empty(), "{evidence}");
        let bazel_args = read(&workspace.bazel.with_extension("args"));
        assert!(
            bazel_args.lines().any(|line| line == "--//cc:compiler=gcc"),
            "{bazel_args}"
        );
        assert!(
            bazel_args.lines().any(|line| line == "--config=probe"),
            "{bazel_args}"
        );
    }

    #[test]
    fn qualify_prints_the_evidence_without_an_output_file() {
        let workspace = workspace(PROBE, "/usr/bin/gcc");
        let output = qualify(&workspace, &[]);
        assert_success(&output);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let json_end = stdout.rfind('}').expect("evidence on stdout");
        let evidence: Value = serde_json::from_str(stdout.get(..=json_end).expect("evidence text"))
            .expect("evidence decodes");
        assert_eq!(evidence["compiler_flag"], Value::Null);
    }

    #[test]
    fn qualify_fails_when_the_record_cannot_be_qualified() {
        let empty = workspace(r#"{"actions":[]}"#, "/usr/bin/gcc");
        let no_action = qualify(&empty, &[]);
        assert_exit_code(&no_action, 1);
        assert!(
            stderr(&no_action).contains("no compile action"),
            "{}",
            stderr(&no_action)
        );

        let header_only = workspace(PROBE, "/usr/bin/gcc");
        let partly = qualify(&header_only, &["--target", "//pkg:headers"]);
        assert_exit_code(&partly, 1);
        assert!(
            stderr(&partly).contains("no compile action for //pkg:headers"),
            "{}",
            stderr(&partly)
        );

        let other_compiler = workspace(PROBE, "/usr/bin/clang");
        let no_banner = qualify(&other_compiler, &[]);
        assert_exit_code(&no_banner, 1);
        assert!(
            stderr(&no_banner).contains("/usr/bin/gcc"),
            "{}",
            stderr(&no_banner)
        );

        let lost_banner = workspace(PROBE, "/usr/bin/gcc");
        fs::remove_file(lost_banner.root.join("banner.json")).expect("remove the banner");
        assert_exit_code(&qualify(&lost_banner, &[]), 1);

        let no_repository = workspace(PROBE, "/usr/bin/gcc");
        sidecar_reply(
            &no_repository.git,
            "rev-parse",
            "",
            "not a git repository\n",
            1,
        );
        assert_exit_code(&qualify(&no_repository, &[]), 1);

        let unwritable = workspace(PROBE, "/usr/bin/gcc");
        let evidence_path = unwritable.root.join("no-such-dir").join("evidence.json");
        let no_output = qualify(&unwritable, &["--output", &evidence_path.to_string_lossy()]);
        assert_exit_code(&no_output, 1);
        assert!(
            !evidence_path.exists(),
            "no evidence in a missing directory"
        );
    }

    #[test]
    fn qualify_rejects_bad_arguments_and_a_missing_workspace() {
        let help = run("DX_CC_QUALIFY", &["--help"]);
        assert_success(&help);
        assert!(!help.stdout.is_empty(), "help text");
        for (args, wanted) in [
            (&[][..], "'--target' is required"),
            (&["--target"][..], "'--target' needs a value"),
            (
                &["--target", "//pkg:probe", "--unknown", "x"][..],
                "unknown flag '--unknown'",
            ),
        ] {
            let output = run("DX_CC_QUALIFY", args);
            assert_exit_code(&output, 1);
            assert!(stderr(&output).contains(wanted), "{}", stderr(&output));
        }
        let no_workspace = run("DX_CC_QUALIFY", &["--target", "//pkg:probe"]);
        assert_exit_code(&no_workspace, 1);
        assert!(
            stderr(&no_workspace).contains("bazel run"),
            "{}",
            stderr(&no_workspace)
        );
    }
}
