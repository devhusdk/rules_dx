use dx_adopt::SourceTree;
use dx_cli_testing::Cli;
use dx_exec_core::common::Env;
use dx_plan::args::{Command, Invocation};
use std::path::Path;

#[derive(Debug)]
pub(crate) enum Workflow {}

impl Cli for Workflow {
    fn execute(invocation: &Invocation, env: Env<'_>) -> i32 {
        crate::execute_workflow(invocation, env)
    }

    fn source_tree(invocation: &Invocation, workspace: &Path) -> SourceTree {
        if matches!(invocation.command, Command::Run | Command::Deploy) {
            SourceTree::changing(workspace)
        } else {
            SourceTree::settled(workspace)
        }
    }
}

pub(crate) type Harness = dx_cli_testing::Harness<Workflow>;
