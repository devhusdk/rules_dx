#![forbid(unsafe_code)]
#![cfg_attr(
    windows,
    expect(
        clippy::disallowed_methods,
        reason = "runs local tools that exit on their own"
    )
)]

pub mod fetch;
mod head;
pub mod protocol;
pub mod run;
