#[cfg(test)]
mod tests {
    use dx_testing::{Run, assert_exit_code, assert_success, env_file, env_files, path_text};
    use std::{env, fs, path::Path};

    fn finalize(template: &Path, output: &Path, command: &[&str]) -> Run {
        let (template, output) = (path_text(template), path_text(output));
        let mut args = vec![
            "--template",
            &template,
            "-o",
            &output,
            "--export-runfiles-env=false",
        ];
        args.extend(command);
        dx_testing::run(&env_file("DX_FINALIZER"), &args, &[]).expect("the finalizer must start")
    }

    #[test]
    fn every_template_it_embeds_is_accepted() {
        let scratch = dx_test_scratch::tempdir("accepted");
        for template in env_files("DX_ACCEPTED_TEMPLATES") {
            let output = scratch.path().join("launcher.exe");
            assert_success(&finalize(&template, &output, &["--", "program"]));
            assert_ne!(
                fs::read(&output).expect("the launcher must read"),
                fs::read(&template).expect("the template must read"),
                "{}",
                template.display()
            );
        }
    }

    #[test]
    fn a_launcher_runs_its_program_with_both_argument_lists_and_returns_its_exit_code() {
        let scratch = dx_test_scratch::tempdir("launcher");
        let probe = env::var("DX_PROCESS_PROBE").expect("the probe must be declared");
        for (index, template) in env_files("DX_HOST_TEMPLATES").iter().enumerate() {
            let case = template.display();
            let launcher = scratch.path().join(format!("launcher{index}.exe"));
            assert_success(&finalize(
                template,
                &launcher,
                &[
                    "--transform=0",
                    "--",
                    &probe,
                    "--print-argv",
                    "--stderr-text=two words",
                ],
            ));
            let run = dx_testing::run(&launcher, &["--exit-code=7"], &[])
                .expect("the launcher must start");
            assert_exit_code(&run, 7);
            let arguments: Vec<&str> = run.stdout.lines().collect();
            assert_eq!(
                arguments,
                ["--print-argv", "--stderr-text=two words", "--exit-code=7"],
                "{case}"
            );
            assert_eq!(run.stderr, "two words", "{case}");
        }
    }

    #[test]
    fn a_template_it_does_not_embed_is_rejected() {
        let scratch = dx_test_scratch::tempdir("rejected");
        let templates = env_files("DX_HOST_TEMPLATES");
        let host = templates.first().expect("a host template must exist");
        let bytes = fs::read(host).expect("the template must read");
        let (last, start) = bytes.split_last().expect("the template must have bytes");
        for (case, content) in [
            ("shorter", start.to_vec()),
            ("changed", [start, &[!last]].concat()),
            ("longer", [bytes.as_slice(), &[0]].concat()),
        ] {
            let template = scratch.path().join(case);
            fs::write(&template, content).expect("the template must write");
            let output = scratch.path().join(format!("{case}.exe"));
            let run = finalize(&template, &output, &["--", "program"]);
            assert_exit_code(&run, 1);
            assert!(
                run.stderr
                    .contains("invalid or mismatched launcher template"),
                "{case}: {}",
                run.stderr
            );
            assert!(!output.exists(), "{case}");
        }
    }
}
