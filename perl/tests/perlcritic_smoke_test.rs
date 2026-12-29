#[cfg(test)]
mod tests {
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
        run_command(command.current_dir(cwd).args([
            "--profile",
            &profile,
            "--nocolor",
            "--quiet",
            r"--verbose=%f\t%l\t%p\t%m\n",
            &source_text,
        ]))
        .expect("perlcritic runs")
    }

    #[test]
    fn clean_file_passes() {
        let scratch = dx_test_scratch::tempdir("dx-perlcritic-clean-");
        let out = perlcritic("CLEAN", scratch.path());
        assert_success(&out);
    }

    #[test]
    fn dirty_file_reports_require_use_strict() {
        let scratch = dx_test_scratch::tempdir("dx-perlcritic-dirty-");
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
        let scratch = dx_test_scratch::tempdir("dx-perlcritic-profile-");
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
        let scratch = dx_test_scratch::tempdir("dx-perlcritic-config-");
        let work = scratch.path();
        let source = work.join(name);
        write(&source, text);
        let profile = path_text(&env_file("PERLCRITIC_CONFIG"));
        let mut command = command_for(&env_file("PERLCRITIC"), &[]).expect("command");
        run_command(command.current_dir(work).args([
            "--profile",
            &profile,
            "--nocolor",
            "--quiet",
            r"--verbose=%l\t%p\n",
            &path_text(&source),
        ]))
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
    fn config_reads_a_program_without_a_shebang_as_a_program() {
        for name in ["script.pl", "app.psgi", "stock.t"] {
            let out = config_findings(name, "use strict;\nuse warnings;\n\nprint q{hi} or die;\n");
            for policy in [
                "Modules::RequireExplicitPackage",
                "Modules::RequireEndWithOne",
            ] {
                assert!(
                    !out.stdout.contains(policy),
                    "{name}: {policy}: {}",
                    out.combined()
                );
            }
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
    #[test]
    fn a_mojolicious_signature_is_not_a_prototype() {
        for (import, is_prototype) in [
            ("use Mojo::Base 'Mojolicious', -signatures;", false),
            ("use Mojo::Base 'Mojolicious';", true),
        ] {
            let out = config_findings(
                "App.pm",
                &format!(
                    "package App;\n{import}\n\nsub startup ($self) {{\n    return $self;\n}}\n\n1;\n"
                ),
            );
            assert_eq!(
                out.stdout
                    .contains("Subroutines::ProhibitSubroutinePrototypes"),
                is_prototype,
                "{import}: {}",
                out.combined()
            );
        }
    }
}
