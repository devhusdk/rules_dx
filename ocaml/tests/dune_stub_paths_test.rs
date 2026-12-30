#[cfg(test)]
mod tests {
    use dx_testing::env_files;
    use std::fs;

    #[test]
    fn c_stubs_name_the_ocaml_headers_below_the_mapped_root() {
        let archive = if cfg!(windows) {
            "libfarewell_stubs.lib"
        } else {
            "libfarewell_stubs.a"
        };
        let stubs = env_files("OUTPUTS")
            .into_iter()
            .find(|path| path.ends_with(archive))
            .expect("the stub archive");
        let bytes = fs::read(&stubs).expect("the stub archive is readable");
        let texts: Vec<_> = bytes
            .split(|byte| *byte == 0)
            .map(|text| String::from_utf8_lossy(text).replace('\\', "/"))
            .collect();
        let leaked: Vec<_> = texts
            .iter()
            .filter(|text| text.contains("/execroot/"))
            .collect();
        assert!(leaked.is_empty(), "host paths in {stubs:?}: {leaked:?}");
        let headers: Vec<_> = texts
            .iter()
            .filter(|text| text.contains("/lib/ocaml/caml"))
            .collect();
        assert!(
            cfg!(windows) || !headers.is_empty(),
            "no OCaml header in {stubs:?}"
        );
        for header in headers {
            assert!(
                header
                    .trim_start_matches("/dx/")
                    .starts_with("root/external/"),
                "{header}"
            );
        }
    }
}
