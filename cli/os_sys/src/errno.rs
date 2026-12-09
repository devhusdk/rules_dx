#[derive(Debug)]
#[must_use = "errno is restored when the guard drops"]
pub struct Guard(::errno::Errno);

impl Guard {
    #[inline]
    pub fn save() -> Self {
        Self(::errno::errno())
    }
}

impl Drop for Guard {
    #[inline]
    fn drop(&mut self) {
        ::errno::set_errno(self.0);
    }
}

#[must_use]
#[inline]
pub fn get() -> i32 {
    ::errno::errno().0
}

#[inline]
pub fn set(code: i32) {
    ::errno::set_errno(::errno::Errno(code));
}
