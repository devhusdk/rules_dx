use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::{Map, Value, json};
use std::error::Error;
use std::io::{self, Write as _};

const OWN_REPOSITORY: &str = "@@rules_dx+";
const PER_WORKSPACE_FACTS: &str = "@@aspect_tools_telemetry+";

fn seed(own: &str) -> serde_json::Result<String> {
    let own: Map<String, Value> = serde_json::from_str(own)?;
    let carried = |key: &str| own.get(key).cloned().unwrap_or_else(|| json!({}));
    let facts: Map<String, Value> = match carried("facts") {
        Value::Object(facts) => facts
            .into_iter()
            .filter(|(extension, _)| !extension.starts_with(PER_WORKSPACE_FACTS))
            .map(|(extension, facts)| {
                if extension.starts_with("//") {
                    (format!("{OWN_REPOSITORY}{extension}"), facts)
                } else {
                    (extension, facts)
                }
            })
            .collect(),
        _ => Map::new(),
    };
    serde_json::to_string(&json!({
        "lockFileVersion": carried("lockFileVersion"),
        "registryFileHashes": carried("registryFileHashes"),
        "selectedYankedVersions": {},
        "moduleExtensions": {},
        "facts": facts,
        "factsVersions": carried("factsVersions"),
    }))
}

fn main() -> Result<(), Box<dyn Error>> {
    let text = seed(&io::read_to_string(io::stdin().lock())?)?;
    let mut encoder = GzEncoder::new(io::stdout().lock(), Compression::best());
    encoder.write_all(text.as_bytes())?;
    encoder.finish()?.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_names_this_repository_in_its_own_facts_and_leaves_per_workspace_ones_out() {
        let own = r#"{"lockFileVersion": 7, "registryFileHashes": {"url": "hash"},
            "moduleExtensions": {"//a:x.bzl%a": {}}, "facts": {"//a:x.bzl%a": {"k": 1},
            "@@other+//:y.bzl%y": {"k": 2}, "@@aspect_tools_telemetry+//:e.bzl%t": {"k": 3}},
            "factsVersions": {}}"#;
        let seeded: Value = serde_json::from_str(&seed(own).expect("seed")).expect("json");
        assert_eq!(
            seeded,
            json!({
                "lockFileVersion": 7,
                "registryFileHashes": {"url": "hash"},
                "selectedYankedVersions": {},
                "moduleExtensions": {},
                "facts": {"@@rules_dx+//a:x.bzl%a": {"k": 1}, "@@other+//:y.bzl%y": {"k": 2}},
                "factsVersions": {},
            })
        );
    }
}
