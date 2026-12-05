//! The `dx` launcher: finds, downloads and runs the pinned `dx` release.
#![forbid(unsafe_code)]
#![cfg_attr(
    windows,
    expect(
        clippy::disallowed_methods,
        reason = "runs local tools that exit on their own"
    )
)]

pub mod fetch;
pub mod protocol;
pub mod run;
