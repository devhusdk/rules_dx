use super::shard::{CLEAN, Shard, Texts, exit, staged};
use super::tool_case::found_in;
use quality_exec::schema::SCRATCH;

const AVRO: Shard = Shard {
    capability: "lint",
    class: "avro",
    config: None,
    files: &[],
    id: "avro_tools",
    tool_files: &[],
};

const E: &str = r#"{"type":"enum","name":"E","namespace":"n","symbols":["A"]}"#;
const USES_E: &str =
    r#"{"type":"record","name":"R","namespace":"n","fields":[{"name":"e","type":["null","E"]}]}"#;
const USES_R: &str =
    r#"{"type":"record","name":"T","fields":[{"name":"r","type":{"type":"array","items":"n.R"}}]}"#;
const ALONE: &str = r#"{"type":"record","name":"Alone","fields":[{"name":"a","type":"int"}]}"#;
const BARE: &str = r#"{"type":"enum","name":"Bare","symbols":["A"]}"#;
const USES_BARE: &str = r#"{"type":"record","name":"n.B","fields":[{"name":"b","type":{"type":"map","values":"Bare"}}]}"#;
const USES_UNKNOWN: &str =
    r#"{"type":"record","name":"U","fields":[{"name":"u","type":"Unknown"}]}"#;
const FIRST: &str =
    r#"{"type":"record","name":"First","fields":[{"name":"s","type":["null","Second"]}]}"#;
const SECOND: &str =
    r#"{"type":"record","name":"Second","fields":[{"name":"f","type":["null","First"]}]}"#;

fn needed(files: Texts, resolves: &[(&str, &str)]) -> Vec<String> {
    let planned = Shard { files, ..AVRO }.planned_with(|root, doc| {
        doc["resolves"] = staged(root, resolves);
    });
    planned
        .steps()
        .into_iter()
        .map(|step| {
            let schemas = &step[2..step.len() - 1];
            schemas.join(" ").replace(&format!("{SCRATCH}/"), "")
        })
        .collect()
}

#[test]
fn a_schema_is_compiled_with_only_the_schemas_it_needs() {
    let cases: [(Texts, Texts, &[&str]); 6] = [
        (
            &[("a.avsc", ALONE), ("e.avsc", E)],
            &[],
            &["a.avsc", "e.avsc"],
        ),
        (
            &[("a.avsc", USES_R), ("b.avsc", USES_E), ("c.avsc", ALONE)],
            &[("lib/e.avsc", E)],
            &["lib/e.avsc b.avsc a.avsc", "lib/e.avsc b.avsc", "c.avsc"],
        ),
        (
            &[("a.avsc", USES_BARE), ("b.avsc", BARE)],
            &[],
            &["b.avsc a.avsc", "b.avsc"],
        ),
        (
            &[("a.avsc", E), ("b.avsc", E), ("c.avsc", ALONE)],
            &[],
            &["b.avsc a.avsc", "a.avsc b.avsc", "c.avsc"],
        ),
        (
            &[("a.avsc", FIRST), ("b.avsc", SECOND)],
            &[],
            &["b.avsc a.avsc", "a.avsc b.avsc"],
        ),
        (
            &[("a.avsc", "{"), ("b.avsc", USES_UNKNOWN), ("c.avsc", ALONE)],
            &[],
            &["a.avsc", "a.avsc b.avsc", "c.avsc"],
        ),
    ];
    for (files, resolves, want) in cases {
        assert_eq!(needed(files, resolves), want, "{files:?}");
    }
}

#[test]
fn an_error_is_reported_on_the_schema_that_has_it() {
    let failed = exit(
        1,
        "",
        "Exception in thread \"main\" org.apache.avro.AvroTypeException: wrong\n",
    );
    let chain: Texts = &[("a.avsc", USES_R), ("b.avsc", USES_E), ("e.avsc", E)];
    let cycle: Texts = &[("a.avsc", FIRST), ("b.avsc", SECOND), ("c.avsc", ALONE)];
    for (files, outs, want) in [
        (chain, [failed, failed, failed], &["e.avsc"][..]),
        (chain, [failed, failed, CLEAN], &["b.avsc"]),
        (chain, [failed, CLEAN, CLEAN], &["a.avsc"]),
        (cycle, [failed, failed, CLEAN], &["a.avsc", "b.avsc"]),
        (
            cycle,
            [failed, failed, failed],
            &["a.avsc", "b.avsc", "c.avsc"],
        ),
    ] {
        let result = Shard { files, ..AVRO }.planned().checked(&outs).unwrap();
        let paths: Vec<String> = found_in("avro_tools", &result.initial_diagnostics)
            .into_iter()
            .map(|found| found.0)
            .collect();
        assert_eq!(paths, want);
    }
}
