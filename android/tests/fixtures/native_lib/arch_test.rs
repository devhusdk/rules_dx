#[cfg(test)]
mod tests {
    use dx_testing_artifacts::package::elf_facts;

    fn assert_android_library(library: &str, machine: &str) {
        let elf = elf_facts(&dx_testing::read_bytes(&dx_testing::env_file(library)));
        assert_eq!(elf.machine, machine, "{library}");
        assert_eq!(elf.android_api_level, Some(31), "{library}");
        for symbol in [
            "native_lib_add",
            "native_lib_offset",
            "native_lib_accelerated",
        ] {
            assert!(
                elf.symbols.iter().any(|name| name == symbol),
                "{library} does not export {symbol}: {:?}",
                elf.symbols
            );
        }
    }

    #[test]
    fn device_library_is_aarch64() {
        assert_android_library("DX_DEVICE_SO", "aarch64");
    }

    #[test]
    fn emulator_library_is_x86_64() {
        assert_android_library("DX_EMULATOR_SO", "x86_64");
    }
}
