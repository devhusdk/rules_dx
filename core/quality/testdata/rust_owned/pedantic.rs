// The doc is an attribute, not a `///` line, so the machine-applicable autofix leaves the missing backticks for the test to find.
#[doc = "Returns the VecDeque length."]
#[must_use]
pub fn queue_len(len: usize) -> usize {
    len
}
