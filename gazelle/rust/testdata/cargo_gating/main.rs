#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

fn encode<T>(value: &T) -> String
where
    T: serde::Serialize,
{
    String::new()
}

#[cfg(all(test, not(unix)))]
#[test]
fn windows_only() {}

fn main() {}
