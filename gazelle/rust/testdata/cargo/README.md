# Cargo-Aware Rust Generation

Verifies authoritative Cargo names, paths, editions, dependency scopes, and custom test harnesses.

`shapes` covers examples with and without `test = true` plus a `harness = false` bench;
`proc_macro`, `cdylib`, and `staticlib` cover library flavors; `scripted` covers an explicit
build script and its consumer edge.

`suite` covers implicit `tests/*.rs` roots, which must be emitted in sorted order.
`delta` imports no library item, so its test has no `:suite` dep.
`alpha`, `bravo` and `charlie` share the dev-dependencies. A test that uses some of them lists
exactly those crates; `charlie` uses all of them and gets `all_crate_deps`.
The exact labels come from `Cargo.lock`; without a lock the tests fall back to `all_crate_deps`.
