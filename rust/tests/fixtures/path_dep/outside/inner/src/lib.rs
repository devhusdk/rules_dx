#[must_use]
pub fn largest(values: &[u32]) -> Option<u32> {
    let (first, rest) = values.split_first()?;
    if let Some(largest) = largest(rest)
        && largest > *first
    {
        return Some(largest);
    }
    Some(*first)
}
