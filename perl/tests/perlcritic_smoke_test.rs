#[cfg(test)]
mod tests {
    use core::time::Duration;
    use std::path::Path;

    use dx_testing::assert_exit_code;
    use dx_testing::assert_success;
    use dx_testing::{Run, command_for, env_file, path_text, run_command, write};

    const GUARDED: &str = "package Guard;
use strict;
use warnings;

sub run {
    my ($path) = @_;
    eval q{1};
    open my $fh, q{<}, $path;
    open FH, $path or die;
    unlink $path;
    {
        no warnings;
        ## no critic
        my $x = 1;
    }
    {
        no warnings q{once};
    }
    return undef;
}

1;
";

    fn perlcritic(source: &str, cwd: &Path) -> Run {
        let source_text = path_text(&env_file(source));
        let profile = path_text(&env_file("PERLCRITIC_CONFIG"));
        let mut command = command_for(&env_file("PERLCRITIC"), &[]).expect("command");
        run_command(
            command.current_dir(cwd).args([
                "--profile",
                &profile,
                "--nocolor",
                "--quiet",
                "--verbose=%f\t%l\t%p\t%m\n",
                &source_text,
            ]),
            Duration::from_secs(120),
        )
        .expect("perlcritic runs")
    }

    #[test]
    fn clean_file_passes() {
        let scratch = dx_test_scratch::scratch("dx-perlcritic-clean-").expect("scratch");
        let out = perlcritic("CLEAN", scratch.path());
        assert_success(&out);
    }

    #[test]
    fn dirty_file_reports_require_use_strict() {
        let scratch = dx_test_scratch::scratch("dx-perlcritic-dirty-").expect("scratch");
        let out = perlcritic("DIRTY", scratch.path());
        assert_exit_code(&out, 2);
        assert!(
            out.stdout.contains("TestingAndDebugging::RequireUseStrict"),
            "{}",
            out.combined()
        );
    }

    #[test]
    fn bound_profile_ignores_working_directory_profile() {
        let scratch = dx_test_scratch::scratch("dx-perlcritic-profile-").expect("scratch");
        let work = scratch.path();
        write(
            &work.join(".perlcriticrc"),
            "[-TestingAndDebugging::RequireUseStrict]\n",
        );
        let out = perlcritic("DIRTY", work);
        assert_exit_code(&out, 2);
        assert!(
            out.stdout.contains("TestingAndDebugging::RequireUseStrict"),
            "{}",
            out.combined()
        );
    }

    fn config_findings(name: &str, text: &str) -> Run {
        let scratch = dx_test_scratch::scratch("dx-perlcritic-config-").expect("scratch");
        let work = scratch.path();
        let source = work.join(name);
        write(&source, text);
        let profile = path_text(&env_file("PERLCRITIC_CONFIG"));
        let mut command = command_for(&env_file("PERLCRITIC"), &[]).expect("command");
        run_command(
            command.current_dir(work).args([
                "--profile",
                &profile,
                "--nocolor",
                "--quiet",
                "--verbose=%l\t%p\n",
                &path_text(&source),
            ]),
            Duration::from_secs(120),
        )
        .expect("perlcritic runs")
    }

    #[test]
    fn config_reports_each_guard_policy() {
        let out = config_findings("Guard.pm", GUARDED);
        assert_exit_code(&out, 2);
        for expected in [
            "7\tBuiltinFunctions::ProhibitStringyEval",
            "8\tInputOutput::RequireCheckedOpen",
            "9\tInputOutput::ProhibitBarewordFileHandles",
            "9\tInputOutput::ProhibitTwoArgOpen",
            "10\tInputOutput::RequireCheckedSyscalls",
            "12\tTestingAndDebugging::ProhibitNoWarnings",
            "13\tMiscellanea::ProhibitUnrestrictedNoCritic",
            "19\tSubroutines::ProhibitExplicitReturnUndef",
        ] {
            assert!(
                out.stdout.contains(expected),
                "{expected}: {}",
                out.combined()
            );
        }
        assert!(
            !out.stdout
                .contains("17\tTestingAndDebugging::ProhibitNoWarnings"),
            "a category-restricted no warnings is allowed: {}",
            out.combined()
        );
    }

    #[test]
    fn config_requires_strict_and_warnings() {
        let out = config_findings("script.pl", "print q{hi};\n");
        assert_exit_code(&out, 2);
        for expected in [
            "TestingAndDebugging::RequireUseStrict",
            "TestingAndDebugging::RequireUseWarnings",
        ] {
            assert!(
                out.stdout.contains(expected),
                "{expected}: {}",
                out.combined()
            );
        }
    }

    #[test]
    fn config_passes_a_clean_module() {
        let out = config_findings(
            "Clean.pm",
            "package Clean;\nuse strict;\nuse warnings;\n\nour $VERSION = q{1.0};\n\nsub double {\n    my ($value) = @_;\n    return $value * 2;\n}\n\n1;\n",
        );
        assert_success(&out);
    }
}
