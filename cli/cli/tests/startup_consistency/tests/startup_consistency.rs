//! Every plan builder shares the same startup prefix.

#[cfg(test)]
mod tests {
    use dx_plan::args::{BuildMode, Command, WorkflowVerb};
    use dx_plan::plan::{
        plan_build, plan_deploy_build, plan_deploy_run, plan_generate, plan_managed_with_roots,
        plan_run_build, plan_run_targets, plan_workflow,
    };
    use dx_plan::resolve::{ResolvedScope, SelectionContext};
    use dx_process::{RcPolicy, Scope};
    use std::path::PathBuf;

    const OUTPUT_BASE: &str = "--output_base=/ob";
    const DISK_CACHE: &str = "--disk_cache=/c/dx/disk-cache";

    fn local() {
        dx_process::configure(RcPolicy {
            bazel_disk_cache: Some(PathBuf::from("/c/dx/disk-cache")),
            contents_cache_gc: false,
            disk_cache: Some("/c/dx/disk-cache".to_owned()),
            disk_cache_gc: true,
            gc_idle_delay_secs: None,
            local_cpu: dx_process::VerbMask::ALL,
            local_memory: dx_process::VerbMask::ALL,
            profile_dir: None,
            rc_color: dx_process::RcColor::NONE,
            read_user_rc: true,
            remote_cache_read_only: false,
            slot_heap_arg: None,
            slot_idle_secs: None,
        });
    }

    fn startup() -> Vec<String> {
        vec![OUTPUT_BASE.to_owned()]
    }

    fn resolved() -> ResolvedScope {
        ResolvedScope {
            excluded: Vec::new(),
            kept: Vec::new(),
            scope: Scope::Labels(vec!["//a:x".to_owned()]),
            targets: vec!["//a:x".to_owned()],
        }
    }

    fn assert_prefix(argv: &[String], verb: &str) {
        let head: Vec<&str> = argv.iter().take(4).map(String::as_str).collect();
        assert_eq!(head, ["bazel", OUTPUT_BASE, verb, DISK_CACHE], "{argv:?}");
        for flag in ["--nohome_rc", "--nosystem_rc"] {
            assert!(!argv.iter().any(|word| word == flag), "{flag} in {argv:?}");
        }
    }

    #[test]
    fn workflow_verbs_share_the_startup_prefix() {
        local();
        for verb in [
            WorkflowVerb::Build,
            WorkflowVerb::Test,
            WorkflowVerb::Coverage,
            WorkflowVerb::Run,
        ] {
            let plan = plan_workflow(
                verb,
                &resolved(),
                &[],
                Some("/tmp/bep.json"),
                None,
                &startup(),
            )
            .expect("plan");
            assert_prefix(&plan.argv, verb.name());
        }
    }

    #[test]
    fn quality_builds_share_the_startup_prefix() {
        local();
        for command in [Command::Lint, Command::Typecheck, Command::Format] {
            let plan =
                plan_build(command, &resolved(), &[], "/tmp/bep.json", &startup()).expect("plan");
            assert_prefix(&plan.argv, "build");
        }
    }

    #[test]
    fn generate_shares_the_startup_prefix() {
        local();
        for check in [false, true] {
            let plan = plan_generate(&resolved(), &[], check, &startup(), None).expect("plan");
            assert_prefix(&plan.argv, "run");
        }
    }

    #[test]
    fn managed_builds_share_the_startup_prefix() {
        local();
        let plan = plan_managed_with_roots(
            Command::Sync,
            &["//a:x".to_owned()],
            &[],
            "/tmp/bep.json",
            &startup(),
        )
        .expect("plan");
        assert_prefix(&plan.argv, "build");
    }

    #[test]
    fn run_and_deploy_share_the_startup_prefix() {
        local();
        let targets = vec!["//a:x".to_owned()];
        let run = plan_run_targets(&targets, &[], &[], BuildMode::Dev, &startup()).expect("plan");
        assert_prefix(&run.argv, "run");
        let build = plan_run_build(&targets, &[], BuildMode::Dev, &startup()).expect("plan");
        assert_prefix(&build.argv, "build");
        let deploy_build =
            plan_deploy_build("//a:x", BuildMode::Release, &startup()).expect("plan");
        assert_prefix(&deploy_build.argv, "build");
        let deploy_run =
            plan_deploy_run("//a:x", &[], BuildMode::Release, &startup()).expect("plan");
        assert_prefix(&deploy_run.argv, "run");
    }

    #[test]
    #[expect(clippy::disallowed_methods, reason = "test asserts the launcher head")]
    fn query_and_shutdown_share_the_startup_prefix() {
        local();
        assert_eq!(dx_process::startup_argv(&startup()), ["bazel", OUTPUT_BASE]);
        assert!(
            dx_process::current().startup_opts().is_empty(),
            "{:?}",
            dx_process::current().startup_opts()
        );
        let query = SelectionContext::unconfigured(&startup())
            .selection_argv("query", &[], "//a:x")
            .expect("query argv");
        let head: Vec<&str> = query.iter().take(3).map(String::as_str).collect();
        assert_eq!(head, ["bazel", OUTPUT_BASE, "query"], "{query:?}");
        assert_eq!(query.last().map(String::as_str), Some("//a:x"), "{query:?}");
    }
}
