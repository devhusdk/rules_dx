use dx_plan::args::{Command, WorkflowVerb};
use dx_plan::plan::{
    crate_licenses_argv, plan_build, plan_docs, plan_generate, plan_managed, plan_workflow,
    platform_option, set_rules_dx_repo,
};
use dx_plan::resolve::ResolvedScope;
use dx_process::Scope;
use dx_setup::SetupScope;
use std::collections::BTreeSet;
use std::fs;

const BEP: &str = "/tmp/bep.json";
const MODULE: &str = "bazel_dep(name = \"rules_dx\", version = \"1.0.0\", repo_name = \"dx\")\n";

#[test]
fn every_planned_command_uses_the_name_the_module_gives_rules_dx() {
    let dir = dx_test_scratch::tempdir("dx-renamed-");
    fs::write(dir.path().join("MODULE.bazel"), MODULE).expect("module");
    set_rules_dx_repo(dir.path()).expect("repo");
    let targets = vec!["//a:a".to_owned()];
    let scope = ResolvedScope {
        excluded: Vec::new(),
        kept: Vec::new(),
        scope: Scope::ResolvedOwners(targets.clone()),
        targets: targets.clone(),
    };
    let mut planned = vec![
        (
            "crate licenses".to_owned(),
            crate_licenses_argv(&targets, &[], BEP, false, &[]).expect("crate licenses"),
        ),
        ("platform".to_owned(), vec![platform_option("linux_x86_64")]),
        (
            "docs".to_owned(),
            plan_docs(&scope, &[], BEP, &[], &BTreeSet::from(["rust"]))
                .expect("docs")
                .argv,
        ),
    ];
    for check in [false, true] {
        let plan = plan_generate(&scope, &[], check, &[], None).expect("generate");
        planned.push((format!("generate, check {check}"), plan.argv));
    }
    for command in [Command::Check, Command::Format, Command::Lint] {
        let plan = plan_build(command, &scope, &[], BEP, &[]).expect("quality");
        planned.push((command.name().to_owned(), plan.argv));
    }
    let sync =
        plan_managed(Command::Sync, &SetupScope::Repository, &[], &[], BEP, &[]).expect("sync");
    planned.push(("sync".to_owned(), sync.argv));
    for verb in [
        WorkflowVerb::Bench,
        WorkflowVerb::Build,
        WorkflowVerb::Coverage,
        WorkflowVerb::Run,
        WorkflowVerb::Test,
    ] {
        let plan = plan_workflow(verb, &scope, &[], Some(BEP), None, &[]).expect("workflow");
        planned.push((format!("{verb:?}"), plan.argv));
    }
    for (command, argv) in planned {
        assert!(
            argv.iter().any(|arg| arg.contains("@dx//")),
            "{command}: {argv:?}"
        );
        assert!(
            argv.iter().all(|arg| !arg.contains("@rules_dx//")),
            "{command}: {argv:?}"
        );
    }
}
