#[path = "ignores_find.rs"]
mod ignores_find;

#[path = "ignores_policy.rs"]
mod ignores_policy;

#[path = "ignores_scan.rs"]
mod ignores_scan;

#[cfg(test)]
#[path = "ignores_tests.rs"]
mod ignores_tests;
use alloc::collections::BTreeMap;
pub use ignores_find::*;

pub use ignores_policy::*;
pub(crate) use ignores_scan::{comment_text, take_word};
#[derive(Debug, Default, PartialEq, Eq, Clone)]
/// The ignores type.
pub struct Ignores {
    /// The ranges field.
    pub ranges: Vec<(u32, u32, String)>,
    /// The singles field.
    pub singles: BTreeMap<u32, String>,
}

#[must_use]
/// Is ignored.
#[inline]
pub fn is_ignored(ignores: &Ignores, line: u32) -> bool {
    if ignores.singles.contains_key(&line) {
        return true;
    }
    for range in &ignores.ranges {
        if (range.0..=range.1).contains(&line) {
            return true;
        }
    }
    false
}
