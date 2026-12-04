//! Checks release assets.

#[cfg(test)]
mod tests {
    use dx_adopt::{DX_VERSION, MODULE_VERSION};
    use dx_module_bazel::ModuleFile;
    use dx_module_bazel::flow::{Binding, bindings};
    use dx_testing::read_runfiles;

    const PINS: &str = "cli/prebuilt/pins.bzl";

    fn pins_version() -> String {
        let table = bindings(&read_runfiles(PINS)).expect("pins.bzl parses");
        match table.get("DX_VERSION") {
            Some(&Binding::Str(ref version)) => version.clone(),
            other => panic!("{PINS} DX_VERSION is {other:?}, not a string"),
        }
    }

    fn module_version() -> String {
        let module =
            ModuleFile::parse(&read_runfiles("MODULE.bazel")).expect("MODULE.bazel parses");
        let call = module
            .calls_named("module")
            .next()
            .expect("MODULE.bazel has a module() call");
        assert_eq!(call.str("name"), Some("rules_dx"), "module name");
        call.str("version")
            .expect("module() has a version")
            .to_owned()
    }

    #[test]
    fn the_prebuilt_version_matches_the_module_and_the_cli() {
        let version = pins_version();
        assert_eq!(module_version(), version, "MODULE.bazel module(version)");
        assert_eq!(DX_VERSION, version, "cli/adopt/src/version.rs DX_VERSION");
        assert_eq!(
            MODULE_VERSION, version,
            "cli/adopt/src/version.rs MODULE_VERSION"
        );
    }
}
