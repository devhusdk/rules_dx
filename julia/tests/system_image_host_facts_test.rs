#[cfg(test)]
mod tests {
    #[test]
    fn a_system_image_stores_nothing_about_the_host_that_built_it() {
        let scratch = dx_test_scratch::tempdir("julia_system_image");
        let standalone = std::env::var("DX_STANDALONE").expect("DX_STANDALONE");
        let directory = standalone.rsplit_once('/').expect("a directory").0;
        let image = dx_testing::rlocation(&format!(
            "{directory}/hello_standalone.sysimage/sys.{}",
            std::env::consts::DLL_EXTENSION
        ))
        .expect("the system image");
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
