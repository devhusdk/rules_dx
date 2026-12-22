pub(crate) use dx_cli_testing::*;
use dx_exec_core::common::Env;
use dx_plan::args::Invocation;
use std::path::Path;

#[derive(Debug)]
pub(crate) enum Dx {}

impl Cli for Dx {
    fn execute(invocation: &Invocation, env: Env<'_>) -> i32 {
        dx_cli::exec::execute(invocation, env)
    }

    fn source_tree(invocation: &Invocation, workspace: &Path) -> SourceTree {
        dx_cli::exec::source_tree(invocation, workspace)
    }
}

pub(crate) type Harness = dx_cli_testing::Harness<Dx>;
