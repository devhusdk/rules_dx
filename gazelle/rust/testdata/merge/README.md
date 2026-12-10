# Rust Merge And Cleanup

Verifies generated attribute refresh, user-owned attribute preservation, and conservative stale-rule cleanup.

Matrix: `merge` (source rename with rule/attribute/value `# keep`, unfamiliar attrs, stale lib+test removal), `binary` (binary refresh, unit-test wrapper merge, stale binary+test removal), `cargo_trim` (manifest-entry removal drops the stale test rule), `empty` (comment-only BUILD passes through unchanged), `unit_shape` (an outer `#[cfg(test)] mod tests;` file leaves the library srcs and the `crate=` unit test becomes self-contained, keeping its name and inheriting `compile_data`), `mapped_coverage` (a map_kind'ed `rust_test` keeps its hand-written `coverage_lib` without `# keep`), `excluded_src` (a hand-written binary whose source sits in a `gazelle:exclude`d subdirectory stays), `shared_dev` (tests that share one manifest's dev-dependencies swap a stale `all_crate_deps` call for the crates each imports).
