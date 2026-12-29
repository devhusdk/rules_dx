extern crate alloc;
mod chosen;
mod dep_edit;
mod github;
mod guard;
mod npm_peers;
mod package_edit;
mod patch_drop;
mod staged;
mod step;
#[cfg(test)]
mod test_env;
mod update;
mod update_graph;
mod update_hub;
mod update_outdated;
mod update_peers;
mod update_pr;
mod update_prune;
mod update_registries;
mod update_unused;
mod update_version;

use dx_exec_core::common::{Dispatch, Env};
use dx_plan::args::{Command, Invocation};

pub use patch_drop::released_in_bumps;
pub use update_outdated::{registry_fetch, release_fetch};
pub use update_version::COMMIT_JSON_ENV;

#[inline]
pub fn execute_update(invocation: &Invocation, env: Env<'_>, dispatch: Dispatch<'_>) -> i32 {
    debug_assert!(
        matches!(
            invocation.command,
            Command::Add | Command::Remove | Command::Update
        ),
        "update dispatch guards commands"
    );
    if matches!(invocation.command, Command::Add | Command::Remove) {
        package_edit::execute_package_edit(invocation, env)
    } else if invocation.pr {
        update_pr::execute_update_pr(invocation, env, dispatch)
    } else if invocation.outdated {
        update_outdated::execute_update_outdated(invocation, env)
    } else if invocation.edits_version() {
        update_version::execute_update_version(invocation, env)
    } else {
        update::execute_update(invocation, env)
    }
}
