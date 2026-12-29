#[cfg(test)]
mod tests {
    use dx_module_bazel::ModuleFile;
    use dx_platforms::RUST_TRIPLES;
    use dx_testing::read_runfiles;

    #[test]
    fn every_crate_hub_resolves_every_rust_triple() {
        let module =
            ModuleFile::parse(&read_runfiles("MODULE.bazel")).expect("MODULE.bazel parses");
        let hubs = module.cargo_hubs().expect("crate hubs are literal");
        assert!(!hubs.is_empty(), "MODULE.bazel declares no crate hub");
        for hub in hubs {
            let call = module
                .calls()
                .iter()
                .find(|call| call.line == hub.line)
                .expect("the hub call");
            let triples = call.str_list("platform_triples");
            let missing: Vec<&str> = RUST_TRIPLES
                .into_iter()
                .filter(|triple| !triples.contains(triple))
                .collect();
            assert!(
                missing.is_empty(),
                "crate hub {} platform_triples lacks {missing:?}",
                hub.name
            );
        }
    }
}
