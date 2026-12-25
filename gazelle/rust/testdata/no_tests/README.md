# Rust Sources Without A Test

Verifies that a crate gets a `rust_test` only when something in it may be a test.

- `helpers`: the `#[cfg(test)]` module holds helpers only, and so does `tests/api.rs`, so the crate gets no `rust_test`.
- `emptied`: the last test is gone, so its `rust_test` goes too.
- `macros`: a macro in the `#[cfg(test)]` module may write tests, so the crate keeps its `rust_test`.
- `item_macro_kept`: a macro outside test scope may write tests, so the `rust_test` that is there stays.
- `item_macro_globbed`: the same when the library takes its sources from a `glob` without a `crate_root`. The binary next to it gets no `rust_test`.
- `item_macro_computed`: the same when the library takes its sources from a constant.
- `item_macro_new`: the same crate without a `rust_test` gets none, because most such macros and derives write no tests.
