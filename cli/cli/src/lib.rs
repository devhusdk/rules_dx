//! Cli crate.
#![deny(
    clippy::indexing_slicing,
    clippy::let_underscore_must_use,
    clippy::string_slice,
    clippy::wildcard_enum_match_arm
)]
#![cfg_attr(
    test,
    expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )
)]

extern crate alloc;

// LCOV_EXCL_START - reason: re-export only, issue: 1055

/// The adopt module.
pub mod adopt;
/// The exec module.
pub mod exec;
/// The multicall module.
pub mod multicall;
/// The portable git module.
pub mod portable_git;
/// The startup module.
pub mod startup;
#[cfg(test)]
mod test_support;

pub use exec::{ActionTally, Env, execute, print_actions};
// LCOV_EXCL_STOP - reason: end re-export only, issue: 1055
