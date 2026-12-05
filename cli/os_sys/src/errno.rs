/// The `ErrnoGuard` struct.
#[must_use = "errno is restored when the guard drops"]
pub struct ErrnoGuard(::errno::Errno);

impl ErrnoGuard {
    /// The `save` function.
    #[inline]
    pub fn save() -> Self {
        Self(::errno::errno())
    }
}

impl Drop for ErrnoGuard {
    #[inline]
    fn drop(&mut self) {
        ::errno::set_errno(self.0);
    }
}

/// The `get` function.
#[must_use]
#[inline]
pub fn get() -> i32 {
    ::errno::errno().0
}

/// The `set` function.
#[inline]
pub fn set(code: i32) {
    ::errno::set_errno(::errno::Errno(code));
}
