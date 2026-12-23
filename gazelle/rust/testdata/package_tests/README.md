# Tests Beside The BUILD File

Verifies the `rust_test` for each `*_test.rs` directly in a package without `Cargo.toml`.

- `lib`: a crate outside `src/`, whose hand-written rule lists `inner_test.rs` as a module. That file gets no test of its own.
- `checks`: `new_test.rs` has no rule yet. `named_test.rs` has a hand-written rule with another name, which keeps its name, `data`, `env` and `tags` and gets the dependencies of its imports. `module_test.rs` is a module of `new_test.rs`. `wrapped_test.rs` and `looped_test.rs` belong to a macro call and a list comprehension. A `filegroup` that globs the sources owns none of them.
- `fresh`: a directory without a BUILD file gets one. `fresh/helper` holds a module, so it gets none.
- `owned`: `owned/cases/case_test.rs` belongs to a rule of the parent package, so its directory gets no BUILD file.
- `outer`: `outer/tests/smoke_test.rs` belongs to the crate layout of `outer`, so `outer/tests` gets no BUILD file.
- `globbed`: a hand-written library globs its sources. Its modules `foo_test.rs` and `parts/deep_test.rs` get no test. `alone_test.rs` is no module, so it gets one.
- `suite`: a `rust_test_suite` and a list comprehension glob their tests, so only `free_test.rs` gets a rule.
- `paths`: `archive_test.rs` uses `tar` only by path and nothing maps it. The written dependency stays, and the unused one goes.
