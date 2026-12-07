//! Re-exports the macro of a transitive crate.
#![expect(
    clippy::pub_use,
    reason = "the fixture expands a macro re-exported from a transitive crate"
)]

pub use dep_srcs_inner::hex;
