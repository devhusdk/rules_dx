#[cfg(unix)]
#[path = "unix.rs"]
mod imp;
#[cfg(windows)]
#[path = "windows.rs"]
mod imp;

fn main() {
    imp::run();
    #[cfg(not(windows))]
    unix_ops::run();
}
