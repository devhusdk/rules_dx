#[cfg(test)]
mod tests {
    use object::read::archive::ArchiveFile;
    use std::fs;

    #[test]
    fn a_system_image_is_compiled_in_eight_parts() {
        let path = dx_testing::env_rlocation("DX_ARCHIVE");
        let bytes = fs::read(path).expect("read the archive");
        let archive = ArchiveFile::parse(&*bytes).expect("an archive");
        let parts: Vec<_> = archive
            .members()
            .map(|member| member.expect("archive member").name().to_vec())
            .filter(|name| name.starts_with(b"text"))
            .collect();
        assert_eq!(parts.len(), 8, "{parts:?}");
    }
}
