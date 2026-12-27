#[must_use]
pub fn widest(widths: &[u32]) -> Option<u32> {
    inner::largest(widths)
}
