#[cfg(test)]
mod tests {

    use dx_testing_image::fatbin::{self, Entry, Kind};

    fn expected() -> Vec<Entry> {
        vec![
            Entry {
                arch: 80,
                kind: Kind::Ptx,
            },
            Entry {
                arch: 80,
                kind: Kind::Elf,
            },
            Entry {
                arch: 90,
                kind: Kind::Elf,
            },
        ]
    }

    #[test]
    fn kernels_archive_holds_device_code_for_each_arch() {
        fatbin::assert_archives_hold(&expected(), &[".a", ".lib"]);
    }

    #[test]
    fn app_holds_device_code_and_links_the_static_runtime() {
        let binary = fatbin::binary_with_device_code(&expected());
        let _needed = fatbin::static_runtime_needed(&binary, "app");
    }
}
