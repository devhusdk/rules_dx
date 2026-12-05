//! Apply.
#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

// LCOV_EXCL_START - reason: re-export only, issue: 1055

/// Applier.
pub mod applier;
/// Consensus.
pub mod consensus;
/// Envelope.
pub mod envelope;
/// Validators.
pub mod validators;

pub use applier::{
    AppliedFile, ApplyError, ApplyReport, FileSystem, HookError, HookRunner, NoHooks,
    RealFileSystem, apply_envelope,
};
pub use consensus::{ConsensusError, merge};
pub use envelope::{
    ENVELOPE_VERSION, Envelope, EnvelopeError, FileOperation, emit_envelope, parse_envelope,
};
pub use validators::{
    BLOCKED_EXTENSIONS, MAX_OPERATION_BYTES, ValidationError, validate, validate_path,
};
// LCOV_EXCL_STOP - reason: end re-export only, issue: 1055
