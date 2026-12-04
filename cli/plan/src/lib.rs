//! Plan library.
#![deny(clippy::indexing_slicing, clippy::panic, clippy::string_slice)]
#![cfg_attr(
    test,
    expect(
        clippy::disallowed_methods,
        reason = "tests run local programs under the Bazel test timeout"
    )
)]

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

extern crate alloc;
