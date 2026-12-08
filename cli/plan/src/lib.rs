//! Plans which targets a dx command builds and tests.
#![cfg_attr(
    test,
    expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )
)]

extern crate alloc;

/// The args module.
pub mod args;
/// The disk module.
pub mod disk;
/// The finalize module.
pub mod finalize;
/// The generate module.
pub mod generate;
/// The plan module.
pub mod plan;
/// The platform module.
pub mod platform;
/// The reports module.
pub mod reports;
/// The resolve module.
pub mod resolve;
/// The slots module.
pub mod slots;
/// The stamp key module.
pub mod stamp_key;
