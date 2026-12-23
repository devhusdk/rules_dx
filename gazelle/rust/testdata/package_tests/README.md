# Tests Beside The BUILD File

Verifies the `rust_test` for each `*_test.rs` directly in a package without `Cargo.toml`.

- `lib`: a crate outside `src/`, whose hand-written rule lists `inner_test.rs` as a module. That file gets no test of its own.
- `checks`: `new_test.rs` has no rule yet. `named_test.rs` has a hand-written rule with another name, which keeps its name, `data`, `env` and `tags` and gets the dependencies of its imports. `module_test.rs` is a module of `new_test.rs`. `wrapped_test.rs` and `looped_test.rs` belong to a macro call and a list comprehension. A `filegroup` that globs the sources owns none of them.
- `fresh`: a directory without a BUILD file gets one. `fresh/helper` holds a module, so it gets none.
- `owned`: `owned/cases/case_test.rs` belongs to a rule of the parent package, so its directory gets no BUILD file.
