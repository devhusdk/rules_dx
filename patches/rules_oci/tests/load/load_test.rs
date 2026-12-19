#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::path::Path;

    use dx_testing::{assert_success, env_file, read_json, run, sha256_file};
    use serde_json::json;

    fn blob_digest(root: &Path, entry: &str) -> String {
        let digest = sha256_file(&root.join(entry)).expect("blob");
        format!("blobs/sha256/{digest}")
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

        let root = scratch.path().join("image");
        tar::Archive::new(File::open(&archive).expect("archive"))
            .unpack(&root)
            .expect("unpack the image");
        let manifest = read_json(&root.join("manifest.json")).expect("manifest");
        let image = &manifest[0];
        assert_eq!(
            image["RepoTags"],
            json!(["loaded:latest", "loaded:nightly"])
        );
        let config = image["Config"].as_str().expect("config");
        assert_eq!(config, blob_digest(&root, config));
        let layers = image["Layers"].as_array().expect("layers");
        assert!(!layers.is_empty(), "{manifest}");
        for layer in layers.iter().map(|name| name.as_str().expect("layer")) {
            assert_eq!(layer, format!("{}.tar.gz", blob_digest(&root, layer)));
        }
    }
}
