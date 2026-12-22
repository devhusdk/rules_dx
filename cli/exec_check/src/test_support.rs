use dx_adopt::SourceTree;
use dx_cli_testing::Cli;
use dx_exec_core::common::Env;
use dx_plan::args::{Command, Invocation};
use std::path::Path;

#[derive(Debug)]
pub(crate) enum Check {}

impl Cli for Check {
    fn execute(invocation: &Invocation, env: Env<'_>) -> i32 {
        if invocation.command == Command::Generate {
            dx_exec_generate::execute_generate(invocation, env)
        } else {
            crate::execute_umbrella(invocation, env)
        }
    }

    fn source_tree(_invocation: &Invocation, workspace: &Path) -> SourceTree {
        SourceTree::settled(workspace)
    }
}

pub(crate) type Harness = dx_cli_testing::Harness<Check>;
