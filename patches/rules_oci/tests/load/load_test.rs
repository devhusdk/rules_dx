#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs::File;
    use std::io::Read as _;
    use std::path::Path;

    use dx_digest::sha256_hex;
    use dx_testing::{assert_success, env_file, run};
    use serde_json::{Value, json};

    fn entries(archive: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut tar = tar::Archive::new(File::open(archive).expect("archive"));
        tar.entries()
            .expect("archive entries")
            .map(|entry| {
                let mut entry = entry.expect("archive entry");
                let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
                let mut bytes = Vec::new();
                let _size = entry.read_to_end(&mut bytes).expect("entry bytes");
                (name, bytes)
            })
            .collect()
    }

    fn blob(entries: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
        format!("blobs/sha256/{}", sha256_hex(&entries[name]))
    }

    #[test]
    fn load_streams_the_tagged_image_to_the_container_tool() {
        let scratch = dx_test_scratch::tempdir("oci-load-");
        let archive = scratch.path().join("loaded.tar");
        let loaded = run(
            &env_file("LOAD"),
            &[],
            &[("LOADED", archive.to_str().expect("UTF-8 path"))],
        )
        .expect("oci_load");
        assert_success(&loaded);
        std::io::Write::write_all(&mut std::io::stderr(), loaded.stderr.as_bytes()).expect("stderr");

        let entries = entries(&archive);
        let names: BTreeSet<&str> = entries.keys().map(String::as_str).collect();
        let manifest: Value = match entries.get("manifest.json") {
            Some(bytes) => serde_json::from_slice(bytes).expect("manifest"),
            None => panic!(
                "no manifest.json in the loaded archive: {names:?}\nstderr:\n{}",
                loaded.stderr
            ),
        };
        let image = &manifest[0];
        assert_eq!(
            image["RepoTags"],
            json!(["loaded:latest", "loaded:nightly"])
        );
        let config = image["Config"].as_str().expect("config");
        let layers: Vec<&str> = image["Layers"]
            .as_array()
            .expect("layers")
            .iter()
            .map(|layer| layer.as_str().expect("layer"))
            .collect();
        assert!(!layers.is_empty(), "{manifest}");
        let listed: BTreeSet<&str> = [config, "manifest.json"]
            .into_iter()
            .chain(layers.iter().copied())
            .collect();
        assert_eq!(names, listed);
        assert_eq!(config, blob(&entries, config));
        for layer in layers {
            assert_eq!(layer, format!("{}.tar.gz", blob(&entries, layer)));
        }
    }
}
