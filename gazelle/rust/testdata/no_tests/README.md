# Rust Sources Without A Test

Verifies that a crate gets a `rust_test` only when something in it may be a test.

- `helpers`: the `#[cfg(test)]` module holds helpers only, and so does `tests/api.rs`, so the crate gets no `rust_test`.
- `emptied`: the last test is gone, so its `rust_test` goes too.
- `macros`: a macro in the `#[cfg(test)]` module may write tests, so the crate keeps its `rust_test`.
