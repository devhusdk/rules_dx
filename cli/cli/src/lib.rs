extern crate alloc;

// LCOV_EXCL_START - reason: re-export only, issue: 1055

pub mod adopt;
pub mod after_first_line;
pub mod exec;
pub mod multicall;
pub mod portable_git;
pub mod startup;
pub mod state_loss_output;
#[cfg(test)]
mod test_support;

pub use exec::{ActionTally, Env, execute, print_actions};
// LCOV_EXCL_STOP - reason: end re-export only, issue: 1055
