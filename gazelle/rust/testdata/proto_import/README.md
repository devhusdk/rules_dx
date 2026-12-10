# Rust Proto Import

Verifies that a `.proto` file gets a `rust_prost_library` next to its `proto_library` when
the module makes the `rules_rust_prost` repo of rules_rs visible with `use_repo`, and that a crate's `use api_proto_rs::` resolves to it.
The crate's `use prost::` resolves to `@rules_dx//rust:prost` with no `gazelle:resolve` directive.
