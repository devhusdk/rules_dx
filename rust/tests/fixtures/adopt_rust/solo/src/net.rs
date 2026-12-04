//! Word frequency counting.

use std::collections::HashMap;

/// Counts how often each word occurs.
#[inline]
#[must_use]
pub fn histogram<'word>(words: &[&'word str]) -> HashMap<&'word str, usize> {
    let mut counts = HashMap::new();
    for word in words {
        let count = counts.entry(*word).or_insert(0_usize);
        *count = count.saturating_add(1);
    }
    counts
}
