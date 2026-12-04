#[must_use]
pub fn edition_gate() -> i32 {
    let r#async = 1;
    r#async.max(0)
}
