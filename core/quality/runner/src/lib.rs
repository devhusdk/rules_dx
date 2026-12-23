#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

pub mod entry;
mod real;
pub mod request;
pub mod split;

use quality_parse::outcome::{FileInput, RunnerError};
use quality_result::MAX_COMPLETED_ROUNDS;

#[must_use]
#[inline]
pub fn max_rounds_for_capability(capability: &str) -> u32 {
    if capability == "typecheck" {
        1
    } else {
        MAX_COMPLETED_ROUNDS
    }
}
