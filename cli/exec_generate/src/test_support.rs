use dx_adopt::SourceTree;
use dx_cli_testing::Cli;
use dx_exec_core::common::Env;
use dx_plan::args::Invocation;
use std::path::Path;

#[derive(Debug)]
pub(crate) enum Generate {}

impl Cli for Generate {
    fn execute(invocation: &Invocation, env: Env<'_>) -> i32 {
        crate::execute_generate(invocation, env)
    }

    fn source_tree(_invocation: &Invocation, workspace: &Path) -> SourceTree {
        SourceTree::settled(workspace)
    }
}

pub(crate) type Harness = dx_cli_testing::Harness<Generate>;
