#[inline]
#[must_use]
pub const fn assigned(header: usize) -> usize {
    header & 0xffff_ffff
}

// Why: the job also counts a process that it does not list, so a short list is cut off only when it fills the buffer.
#[inline]
#[must_use]
pub const fn complete_len(header: usize, capacity: usize) -> Option<usize> {
    let listed = header >> 32i32;
    if listed < capacity || (listed == capacity && assigned(header) <= listed) {
        Some(listed)
    } else {
        None
    }
}
