#[cfg(test)]
mod tests {
    use std::path::Path;

    use dx_testing::{env_file, read_json};
    use serde_json::{Value, json};

    fn blob(layout: &Path, descriptor: &Value) -> Value {
        let digest = descriptor["digest"].as_str().expect("descriptor digest");
        let path = layout.join("blobs").join(digest.replace(':', "/"));
        read_json(&path).expect("JSON blob")
    }

    #[test]
    fn image_without_a_base_has_the_platform_it_names() {
        let layout = env_file("SCRATCH_IMAGE");
        let index = read_json(&layout.join("index.json")).expect("image index");
        let manifest = blob(&layout, &index["manifests"][0]);
        let config = blob(&layout, &manifest["config"]);
        assert_eq!(
            json!([config["os"], config["architecture"], config["variant"]]),
            json!(["linux", "arm64", "v8"])
        );
    }
}
