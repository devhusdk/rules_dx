//! Tests that the rustdoc JSON of the docs fixture names every source by a relative path.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    #[test]
    fn span_filenames_are_relative() {
        let json = fs::read_to_string(
            dx_testing::env_file("DX_FIXTURE_RUSTDOC").join("docs_fixture.json"),
        )
        .expect("read fixture JSON");
        let names: Vec<&str> = json
            .split("\"filename\":\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect();
        assert!(
            names.iter().any(|name| name.ends_with("/generated.rs")),
            "the build script's generated.rs has a span: {names:?}"
        );
        for name in names {
            assert!(
                !Path::new(name).is_absolute() && !name.contains(":\\\\"),
                "{name}"
            );
        }
    }
}
