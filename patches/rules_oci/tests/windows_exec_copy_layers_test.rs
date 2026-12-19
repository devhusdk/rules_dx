#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use dx_testing::{env_file, read_json};
    use serde_json::Value;

    fn blob_path(descriptor: &Value) -> String {
        let digest = descriptor["digest"].as_str().expect("descriptor digest");
        format!("blobs/{}", digest.replace(':', "/"))
    }

    fn layers(layout: &Path) -> Vec<String> {
        let index = read_json(&layout.join("index.json")).expect("image index");
        let manifest =
            read_json(&layout.join(blob_path(&index["manifests"][0]))).expect("image manifest");
        let layers = manifest["layers"].as_array().expect("manifest layers");
        for layer in layers {
            let size = fs::metadata(layout.join(blob_path(layer)))
                .expect("layer blob")
                .len();
            assert_eq!(Some(size), layer["size"].as_u64());
        }
        layers.iter().map(blob_path).collect()
    }

    #[test]
    fn image_without_changes_has_the_layers_of_its_base() {
        assert_eq!(
            layers(&env_file("UNCHANGED_IMAGE")),
            layers(&env_file("BASE_IMAGE"))
        );
    }

    #[test]
    fn layer_that_the_base_already_has_can_be_added_again() {
        let mut expected = layers(&env_file("BASE_IMAGE"));
        expected.extend(expected.last().cloned());
        assert_eq!(layers(&env_file("REPEATED_IMAGE")), expected);
    }
}
