extern crate alloc;

pub mod adopt;
pub mod after_first_line;
pub mod exec;
pub mod multicall;
pub mod portable_git;
pub mod shim_flags;
pub mod startup;
pub mod state_loss_output;
#[cfg(test)]
mod test_support;

pub use exec::{ActionTally, Env, execute, print_actions};
