#[cfg(test)]
mod tests {
    use dx_testing::{
        CommandExt as _, assert_exit_code, assert_success, env_file, path_text, read,
        sidecar_named, stub_tool, write,
    };
    use std::path::Path;
    use std::process::{Command, Output};

    const USAGE: &str = "usage: nfpm_stage <stage> <src>... -- <nfpm> <arg>...\n";

    fn run(args: &[&str]) -> Output {
        Command::new(env_file("DX_NFPM_STAGE"))
            .args(args)
            .run_output()
            .expect("run nfpm_stage")
    }

    fn text(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn source(dir: &Path, name: &str, body: &str) -> String {
        let path = dir.join(name);
        write(&path, body);
        path_text(&path)
    }

    #[test]
    fn nfpm_reads_the_sources_by_position_and_the_stage_goes_away() {
        let scratch = dx_test_scratch::tempdir("nfpm-stage");
        let stage = scratch.path().join("stage");
        let nfpm = path_text(&stub_tool(scratch.path(), "cat"));
        let app = source(scratch.path(), "app", "app\n");
        let license = source(scratch.path(), "LICENSE", "license\n");
        let output = run(&[
            &path_text(&stage),
            &app,
            &license,
            "--",
            &nfpm,
            &path_text(&stage.join("1")),
            &path_text(&stage.join("0")),
        ]);
        assert_success(&output);
        assert_eq!(text(&output.stdout), "license\napp\n");
        assert!(!stage.exists());
        assert_eq!(read(Path::new(&app)), "app\n");
    }

    #[test]
    fn the_arguments_output_and_exit_code_of_nfpm_pass_through() {
        let scratch = dx_test_scratch::tempdir("nfpm-stage");
        let stage = scratch.path().join("stage");
        let nfpm = sidecar_named(scratch.path(), "nfpm", "created\n", "bad arch\n", 3);
        let output = run(&[
            &path_text(&stage),
            "--",
            &path_text(&nfpm),
            "package",
            "--packager",
            "deb",
        ]);
        assert_exit_code(&output, 3);
        assert_eq!(text(&output.stdout), "created\n");
        assert_eq!(text(&output.stderr), "bad arch\n");
        assert_eq!(
            read(&nfpm.with_extension("args")),
            "package\n--packager\ndeb\n"
        );
        assert!(!stage.exists());
    }

    #[test]
    fn an_incomplete_command_line_is_a_usage_error() {
        let cases: [&[&str]; 5] = [
            &[],
            &["stage", "src"],
            &["--", "nfpm"],
            &["stage", "src", "--"],
            &["--"],
        ];
        for args in cases {
            let output = run(args);
            assert_exit_code(&output, 1);
            assert_eq!(text(&output.stderr), USAGE, "{args:?}");
        }
    }

    #[test]
    fn a_missing_source_or_nfpm_is_named() {
        let scratch = dx_test_scratch::tempdir("nfpm-stage");
        let stage = path_text(&scratch.path().join("stage"));
        let gone = path_text(&scratch.path().join("gone"));
        let app = source(scratch.path(), "app", "app\n");
        let cases = [
            (
                &gone,
                format!("nfpm_stage: cannot stage files into {stage}: "),
            ),
            (&app, format!("nfpm_stage: cannot run {gone}: ")),
        ];
        for (src, want) in cases {
            let output = run(&[&stage, src, "--", &gone]);
            assert_exit_code(&output, 1);
            let stderr = text(&output.stderr);
            assert!(stderr.starts_with(&want), "{stderr}");
        }
    }
}
