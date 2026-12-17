#[cfg(test)]
mod tests {
    #[test]
    fn every_indexed_archive_was_built_from_the_current_inputs() {
        let index: fill_pins::Index =
            serde_json::from_str(&dx_testing::read_runfiles("cc/llvm/runtimes_prebuilt.json"))
                .unwrap();
        let inputs =
            fill_pins::parse_inputs(&dx_testing::read_runfiles("cli/prebuilt/inputs.json"))
                .unwrap();
        let archives = fill_pins::parse_registry(fill_pins::ARCHIVES).unwrap();
        let stale: Vec<&str> = index
            .iter()
            .filter(|(platform, archive)| {
                !archives.iter().any(|entry| {
                    &entry.key == *platform && inputs.get(&entry.tool) == Some(&archive.inputs)
                })
            })
            .map(|(platform, _)| platform.as_str())
            .collect();
        assert!(
            stale.is_empty(),
            "cc/llvm/runtimes_prebuilt.json names archives of {} that were not built from the inputs of //cli/prebuilt:inputs_generated; remove those entries so the platforms build from source until a release publishes new archives",
            stale.join(", ")
        );
    }
}
