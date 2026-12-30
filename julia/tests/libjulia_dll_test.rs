extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use object::Object as _;
    use object::read::pe::PeFile64;
    use std::fs;
    use std::path::{Path, PathBuf};

    const LIBRARIES: [&str; 2] = ["libjulia-codegen.dll", "libjulia-internal.dll"];

    fn bin(variable: &str) -> PathBuf {
        let julia = dx_testing::env_rlocation(variable);
        julia.parent().expect("julia lives in bin").to_path_buf()
    }

    fn read(path: &Path) -> Vec<u8> {
        fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
    }

    fn exports(data: &[u8]) -> BTreeSet<String> {
        let image = PeFile64::parse(data).expect("parse PE");
        let table = image.exports().expect("export table");
        table
            .iter()
            .map(|export| String::from_utf8_lossy(export.name()).into_owned())
            .collect()
    }

    fn imported_libraries(data: &[u8]) -> BTreeSet<String> {
        let image = PeFile64::parse(data).expect("parse PE");
        let table = image.imports().expect("import table");
        table
            .iter()
            .map(|import| String::from_utf8_lossy(import.library()).to_ascii_lowercase())
            .collect()
    }

    #[test]
    fn libraries_can_replace_the_shipped_ones() {
        let available: BTreeSet<String> = fs::read_dir(bin("DX_JULIA"))
            .expect("read bin")
            .map(|listed| listed.expect("bin entry").file_name())
            .map(|name| name.to_string_lossy().to_ascii_lowercase())
            .collect();
        for library in LIBRARIES {
            let ours = read(&bin("DX_TOOLCHAIN_JULIA").join(library));
            let theirs = read(&bin("DX_JULIA").join(library));
            assert!(ours != theirs, "the toolchain holds the shipped {library}");
            let offered = exports(&ours);
            let wanted = exports(&theirs);
            assert!(!wanted.is_empty(), "the shipped {library} exports nothing");
            let missing: Vec<_> = wanted.difference(&offered).collect();
            assert!(missing.is_empty(), "{library} does not export {missing:?}");
            let system = imported_libraries(&theirs);
            let absent: Vec<_> = imported_libraries(&ours)
                .into_iter()
                .filter(|name| !system.contains(name) && !available.contains(name))
                .collect();
            assert!(
                absent.is_empty(),
                "{library} needs {absent:?}, which Julia does not ship"
            );
        }
    }

    #[test]
    fn the_registered_toolchain_runs_on_the_built_libraries() {
        let julia = dx_testing::env_rlocation("DX_TOOLCHAIN_JULIA");
        let program = r#"using Libdl; println(1 + 1); foreach(println, sort(filter(p -> occursin(r"libjulia-(codegen|internal)", p), Libdl.dllist())))"#;
        let run = dx_testing::run(&julia, &["--startup-file=no", "-e", program], &[])
            .expect("spawn julia");
        assert!(run.status.success(), "julia failed: {}", run.stderr);
        let mut lines = run.stdout.lines();
        assert_eq!(lines.next(), Some("2"));
        let loaded: Vec<_> = lines.map(|path| read(Path::new(path))).collect();
        let built = LIBRARIES.map(|library| read(&bin("DX_TOOLCHAIN_JULIA").join(library)));
        assert!(
            loaded == built,
            "julia loaded other libraries: {}",
            run.stdout
        );
    }
}
