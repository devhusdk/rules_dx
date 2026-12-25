#[cfg(test)]
mod tests {
    use object::read::archive::ArchiveFile;
    use object::{Endianness, File};

    const MACOS_15: u32 = 15 << 16;

    #[test]
    fn build_script_gets_min_os() {
        assert_eq!(env!("BUILD_SCRIPT_MACOS_MINIMUM"), "15.0");
    }

    #[test]
    fn rustc_gets_min_os() {
        assert_eq!(env!("MACOSX_DEPLOYMENT_TARGET"), "15.0");
    }

    #[test]
    fn library_objects_have_min_os() {
        let library = std::fs::read(dx_testing::env_rlocation("MACOS_MINIMUM_LIB"))
            .expect("the library is readable");
        let archive = ArchiveFile::parse(library.as_slice()).expect("an archive");
        let versions: Vec<u32> = archive
            .members()
            .filter_map(|member| {
                let member = member.expect("an archive member");
                if !member.name().ends_with(b".rcgu.o") {
                    return None;
                }
                let data = member.data(library.as_slice()).expect("member data");
                let Ok(File::MachO64(object)) = File::parse(data) else {
                    panic!("a 64-bit Mach-O object");
                };
                let version = object
                    .build_version()
                    .expect("load commands")
                    .expect("a build version");
                Some(version.minos.get(Endianness::Little))
            })
            .collect();
        assert!(!versions.is_empty(), "the library has an object file");
        assert!(
            versions.iter().all(|version| *version == MACOS_15),
            "{versions:x?}"
        );
    }
}
