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

    #[test]
    fn the_image_was_built_with_the_facts_of_a_made_up_host() {
        let names: Vec<_> = system_image::host_facts()
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            system_image::stored_values(
                &dx_testing::env_rlocation("DX_IMAGE"),
                &["Main.made_up_host_facts".to_owned()]
            ),
            [format!("{:?}", names.join(" "))]
        );
    }
}
