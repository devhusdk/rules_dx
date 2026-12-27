use dx_error::DxError;
use dx_process::ProtectedFlag;

use super::{BuildPlan, bep_guards, bep_options};
use crate::args::Command;

#[inline]
pub fn plan_managed(
    command: Command,
    scope: &dx_setup::SetupScope,
    repository_roots: &[String],
    bazel_options: &[String],
    bep_path: &str,
    startup_options: &[String],
) -> Result<BuildPlan, DxError> {
    let unsupported = || dx_process::unsupported_command(command.name());
    if !command.is_managed() {
        return Err(unsupported());
    }
    let repo = super::rules_dx_repo();
    let mut options = bazel_options.to_vec();
    let roots = match *scope {
        dx_setup::SetupScope::Repository => {
            options.push("--skip_incompatible_explicit_targets".to_owned());
            let mut roots = vec![
                dx_env_plan::repository_target(repo),
                dx_codegen::repository_target(repo),
            ];
            roots.extend_from_slice(repository_roots);
            roots
        }
        dx_setup::SetupScope::Exact(ref label) => vec![label.clone()],
    };
    let argv = managed_argv(command, &roots, &options, bep_path, startup_options)?;
    let display = match *scope {
        dx_setup::SetupScope::Repository => "//...",
        dx_setup::SetupScope::Exact(ref label) => label,
    };
    let summary = format!("Running {} for {}", command.name(), display);
    Ok(BuildPlan { argv, summary })
}

#[inline]
pub fn plan_managed_with_roots(
    command: Command,
    roots: &[String],
    bazel_options: &[String],
    bep_path: &str,
    startup_options: &[String],
) -> Result<BuildPlan, DxError> {
    let argv = managed_argv(command, roots, bazel_options, bep_path, startup_options)?;
    let summary = format!("Running {} for {}", command.name(), roots.join(" "));
    Ok(BuildPlan { argv, summary })
}

fn managed_aspects() -> [String; 2] {
    let repo = super::rules_dx_repo();
    [
        dx_env_plan::aspect_label(repo),
        dx_codegen::aspect_label(repo),
    ]
}

fn managed_argv(
    command: Command,
    roots: &[String],
    bazel_options: &[String],
    bep_path: &str,
    startup_options: &[String],
) -> Result<Vec<String>, DxError> {
    let unsupported = || dx_process::unsupported_command(command.name());
    if !command.is_managed() {
        return Err(unsupported());
    }
    let aspects = managed_aspects();
    let output_groups = [dx_env_plan::OUTPUT_GROUP, dx_codegen::OUTPUT_GROUP];
    let mut required = Vec::with_capacity(
        aspects
            .len()
            .saturating_add(output_groups.len())
            .saturating_add(3),
    );
    for aspect in &aspects {
        required.push(format!("--aspects={aspect}"));
    }
    for group in &output_groups {
        required.push(format!("--output_groups={group}"));
    }
    required.push(super::download_flag(bazel_options).to_owned());
    required.extend(bep_options(bep_path));
    let mut protected = vec![
        ProtectedFlag::new(Vec::new(), "aspects".to_owned(), None),
        ProtectedFlag::new(Vec::new(), "output_groups".to_owned(), None),
    ];
    protected.extend(super::download_guards());
    protected.extend(bep_guards());
    super::with_global_policy(|policy| {
        super::dev_argv(
            policy,
            "build",
            bazel_options,
            &required,
            &protected,
            roots,
            startup_options,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::DOWNLOAD_ALL_FLAG;
    use crate::plan::DOWNLOAD_TOPLEVEL_FLAG;
    use dx_error::ErrorKind;
    use dx_testing::cli::strings;

    #[test]
    fn managed_plan_builds_collection_request() {
        use dx_setup::SetupScope;

        let plan = plan_managed(
            Command::Sync,
            &SetupScope::Repository,
            &[],
            &strings(&["--jobs=4"]),
            "/tmp/bep.json",
            &[],
        )
        .expect("plan");
        assert_eq!(plan.argv[0], "bazel");
        assert!(plan.argv.contains(&"build".to_owned()), "{plan:?}");
        for expected in [
            "--jobs=4",
            "--aspects=@rules_dx//core/env/private:plan.bzl%dx_env_plan_aspect",
            "--aspects=@rules_dx//core/codegen:codegen.bzl%dx_codegen_plan_aspect",
            "--output_groups=dx_env_plans",
            "--output_groups=dx_codegen_plans",
            "--build_event_binary_file=/tmp/bep.json",
            "@rules_dx//dx:env",
            "@rules_dx//dx:codegen",
        ] {
            assert!(
                plan.argv.contains(&expected.to_owned()),
                "{expected}: {plan:?}"
            );
        }
        assert_eq!(plan.summary, "Running sync for //...");
    }

    #[test]
    fn a_repository_plan_builds_the_codegen_rules_it_is_given() {
        let plan = plan_managed(
            Command::Sync,
            &dx_setup::SetupScope::Repository,
            &strings(&["//gen:api_cc"]),
            &[],
            "/tmp/bep.json",
            &[],
        )
        .expect("plan");
        assert!(plan.argv.contains(&"//gen:api_cc".to_owned()), "{plan:?}");
        assert_eq!(plan.summary, "Running sync for //...");
    }

    #[test]
    fn managed_plan_exact_scope_selects_label() {
        use dx_setup::SetupScope;

        let scope = SetupScope::Exact("//a:one".to_owned());
        let plan =
            plan_managed(Command::Sync, &scope, &[], &[], "/tmp/bep.json", &[]).expect("plan");
        assert_eq!(plan.argv.last(), Some(&"//a:one".to_owned()));
        assert_eq!(plan.summary, "Running sync for //a:one");
    }

    #[test]
    fn managed_expanded_roots_join_every_root_in_argv_and_summary() {
        let roots = strings(&[
            "//core/codegen:codegen_prost_fixture",
            "//core/codegen:result_proto",
        ]);
        let plan = plan_managed_with_roots(Command::Sync, &roots, &[], "/tmp/bep.json", &[])
            .expect("plan");
        assert_eq!(
            plan.argv.last(),
            Some(&"//core/codegen:result_proto".to_owned())
        );
        assert!(
            plan.argv
                .contains(&"//core/codegen:codegen_prost_fixture".to_owned())
        );
        assert_eq!(
            plan.summary,
            "Running sync for //core/codegen:codegen_prost_fixture //core/codegen:result_proto"
        );
        for command in [Command::Build, Command::Lint] {
            let err = plan_managed_with_roots(command, &roots, &[], "/tmp/bep.json", &[])
                .expect_err("unmanaged must fail");
            assert!(
                err.kind() == ErrorKind::Failure,
                "{command:?} produced {err:?}"
            );
        }
    }

    fn last_download_flag(argv: &[String]) -> Option<&str> {
        argv.iter()
            .rev()
            .map(String::as_str)
            .find(|arg| arg.starts_with("--remote_download"))
    }

    #[test]
    fn managed_plan_forces_toplevel_download_after_user_config() {
        use dx_setup::SetupScope;

        let options = strings(&["--config=remote", "--jobs=4"]);
        let roots = strings(&["//a:one"]);
        {
            let command = Command::Sync;
            let plans = [
                plan_managed(
                    command,
                    &SetupScope::Repository,
                    &[],
                    &options,
                    "/tmp/bep.json",
                    &[],
                )
                .expect("plan"),
                plan_managed_with_roots(command, &roots, &options, "/tmp/bep.json", &[])
                    .expect("plan"),
            ];
            for plan in plans {
                let config = plan
                    .argv
                    .iter()
                    .position(|arg| arg == "--config=remote")
                    .expect("config kept");
                let download = plan
                    .argv
                    .iter()
                    .position(|arg| arg == DOWNLOAD_TOPLEVEL_FLAG)
                    .expect("toplevel forced");
                assert!(config < download, "{command:?}: {plan:?}");
                assert_eq!(
                    last_download_flag(&plan.argv),
                    Some(DOWNLOAD_TOPLEVEL_FLAG),
                    "{command:?}: {plan:?}"
                );
            }
        }
    }

    #[test]
    fn managed_plan_accepts_options_that_keep_its_outputs() {
        use dx_setup::SetupScope;

        for (option, expected) in [
            ("--remote_download_outputs=toplevel", DOWNLOAD_TOPLEVEL_FLAG),
            ("--remote_download_toplevel", DOWNLOAD_TOPLEVEL_FLAG),
            ("--remote_download_outputs=all", DOWNLOAD_ALL_FLAG),
            ("--remote_download_all", DOWNLOAD_ALL_FLAG),
            (
                "--nobuild_event_binary_file_path_conversion",
                DOWNLOAD_TOPLEVEL_FLAG,
            ),
            (
                "--build_event_binary_file_path_conversion=false",
                DOWNLOAD_TOPLEVEL_FLAG,
            ),
        ] {
            let plan = plan_managed(
                Command::Sync,
                &SetupScope::Repository,
                &[],
                &strings(&[option]),
                "/tmp/bep.json",
                &[],
            )
            .expect("download mode keeps outputs");
            assert!(plan.argv.iter().any(|arg| arg == option), "{plan:?}");
            assert_eq!(last_download_flag(&plan.argv), Some(expected), "{plan:?}");
        }
        let plan = plan_managed(
            Command::Sync,
            &SetupScope::Repository,
            &[],
            &strings(&["--remote_download_all", "--remote_download_toplevel"]),
            "/tmp/bep.json",
            &[],
        )
        .expect("last download choice wins");
        assert_eq!(
            last_download_flag(&plan.argv),
            Some(DOWNLOAD_TOPLEVEL_FLAG),
            "{plan:?}"
        );
    }

    #[test]
    fn managed_plan_rejects_policy_conflicts_and_startup_options() {
        use dx_setup::SetupScope;

        for conflicting in [
            "--aspects=//other.bzl%aspect",
            "--output_groups=other",
            "--build_event_binary_file=/tmp/other.json",
            "--build_event_binary_file_path_conversion",
            "--build_event_binary_file_path_conversion=true",
            "--remote_download_minimal",
            "--remote_download_outputs=minimal",
        ] {
            let err = plan_managed(
                Command::Sync,
                &SetupScope::Repository,
                &[],
                &strings(&[conflicting]),
                "/tmp/bep.json",
                &[],
            )
            .expect_err("conflict must fail");
            assert!(
                err.kind() == ErrorKind::Usage,
                "{conflicting} produced {err:?}"
            );
        }
        let err = plan_managed(
            Command::Sync,
            &SetupScope::Repository,
            &[],
            &strings(&["--home_rc"]),
            "/tmp/bep.json",
            &[],
        )
        .expect_err("startup option must fail");
        assert_eq!(err.kind(), ErrorKind::Usage);
    }

    #[test]
    fn managed_plan_rejects_unmanaged_commands() {
        use dx_setup::SetupScope;

        for command in [Command::Build, Command::Lint, Command::Run] {
            let err = plan_managed(
                command,
                &SetupScope::Repository,
                &[],
                &[],
                "/tmp/bep.json",
                &[],
            )
            .expect_err("unmanaged command must fail");
            assert!(
                err.kind() == ErrorKind::Failure,
                "{command:?} produced {err:?}"
            );
        }
    }
}
