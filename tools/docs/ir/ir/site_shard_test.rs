//! Tests the site documentation shards.

extern crate alloc;

use documentation_ir::{decode_shard, proto};
use proto::{DocIr, SymbolKind};
use shard_test_support::symbol;

const SHARD: &str = "tools/docs/rust/fixture/_dx_docs/docs_fixture.ir.pb";
const CHANGED: &str = "tools/docs/rust/fixture/_dx_docs/docs_fixture_changed.ir.pb";

fn decoded(rel: &str) -> Result<DocIr, String> {
    let path = dx_testing::resolve_runfiles(rel);
    let bytes = std::fs::read(&path).map_err(|error| format!("read {rel}: {error}"))?;
    decode_shard(&bytes).map_err(|error| format!("{rel} does not decode: {error:?}"))
}

#[test]
fn the_fixture_shard_names_public_items_once() {
    let shard = decoded(SHARD).unwrap();
    assert_eq!(
        (shard.language.as_str(), shard.package.as_str()),
        ("rust", "docs_fixture")
    );
    let ids = shard_test_support::ids(&shard);
    let unique: alloc::collections::BTreeSet<&str> = ids.iter().copied().collect();
    assert_eq!(unique.len(), ids.len(), "{ids:?}");
    for id in [
        "rust:docs_fixture:add",
        "rust:docs_fixture:shapes.Circle",
        "rust:docs_fixture:shapes.Circle.area",
        "rust:docs_fixture:shapes.unit_circle",
    ] {
        assert!(ids.contains(&id), "{id} missing in {ids:?}");
    }
}

#[test]
fn symbols_carry_signatures_docs_and_repo_sources() {
    let shard = decoded(SHARD).unwrap();
    let add = symbol(&shard, "rust:docs_fixture:add").unwrap();
    assert_eq!(add.kind, i32::from(SymbolKind::Function));
    assert_eq!(
        add.signature_text,
        "pub fn add(left: u64, right: u64) -> u64"
    );
    assert_eq!(add.doc_markdown, "Adds two lengths in meters.");
    let source = add.source.as_ref().expect("add has a source");
    assert_eq!(
        (source.file.as_str(), source.line, source.generated),
        ("tools/docs/rust/fixture/src/lib.rs", 12, false)
    );
    let area = symbol(&shard, "rust:docs_fixture:shapes.Circle.area").unwrap();
    assert_eq!(area.kind, i32::from(SymbolKind::Method));
    assert_eq!(area.signature_text, "pub fn area(&self) -> f64");
    assert_eq!(
        area.relations.as_ref().map(|item| item.member_of.clone()),
        Some(vec!["rust:docs_fixture:shapes.Circle".to_owned()])
    );
}

#[test]
fn a_crate_root_reexport_is_an_alias_of_the_canonical_symbol() {
    let shard = decoded(SHARD).unwrap();
    let circle = symbol(&shard, "rust:docs_fixture:shapes.Circle").unwrap();
    assert_eq!(
        circle
            .relations
            .as_ref()
            .map(|item| item.reexported_as.clone()),
        Some(vec!["rust:docs_fixture:Circle".to_owned()])
    );
}

#[test]
fn build_script_output_is_marked_generated() {
    let shard = decoded(SHARD).unwrap();
    let generated = symbol(&shard, "rust:docs_fixture:GENERATED_VERSION").unwrap();
    let source = generated
        .source
        .as_ref()
        .expect("generated item has a source");
    assert_eq!(
        source.file,
        "tools/docs/rust/fixture/docs_fixture_build_script.out_dir/generated.rs"
    );
    assert!(source.generated);
}

#[test]
fn the_crate_features_select_the_documented_items() {
    let shard = decoded(SHARD).unwrap();
    assert!(
        shard
            .symbols
            .iter()
            .any(|item| item.id.ends_with("shapes.unit_circle"))
    );
    assert!(
        !shard
            .symbols
            .iter()
            .any(|item| item.id.ends_with("without_extra"))
    );
}

#[test]
fn a_changed_signature_reaches_the_shard() {
    let changed = decoded(CHANGED).unwrap();
    let add = symbol(&changed, "rust:docs_fixture:add").unwrap();
    assert_eq!(
        add.signature_text,
        "pub fn add(left: u64, right: u64, carry: u32) -> u64"
    );
    assert_eq!(
        add.doc_markdown,
        "Adds two lengths and a carry, wrapping on overflow."
    );
}
