pub fn pid() -> anyhow::Result<i32> {
    Ok(unsafe { libc::getpid() })
}
