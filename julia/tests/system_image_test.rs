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
    fn a_system_image_stores_nothing_about_the_host_that_built_it() {
        let scratch = dx_test_scratch::tempdir("julia_system_image");
        let image = dx_testing::env_rlocation("DX_IMAGE");
        let image = format!("--sysimage={}", image.display());
        let output = format!("--output-ji={}/unused.ji", scratch.path().display());
        let script = dx_testing::env_rlocation("DX_SCRIPT");
        let run = dx_testing::run(
            &dx_testing::env_rlocation("DX_JULIA"),
            &[
                "--startup-file=no",
                &image,
                &output,
                &script.to_string_lossy(),
            ],
            &[],
        )
        .expect("spawn julia");
        assert!(run.status.success(), "julia failed: {}", run.stderr);
        assert_eq!(
            run.stdout,
            "CPU_NAME=\nCPU_THREADS=1\nEFFECTIVE_CPU_THREADS=1\nSC_CLK_TCK=0\nPAGESIZE=0\n"
        );
    }
}
