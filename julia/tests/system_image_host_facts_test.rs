#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    #[track_caller]
    fn image() -> PathBuf {
        let standalone = dx_testing::env_text("DX_STANDALONE");
        let directory = standalone.rsplit_once('/').expect("a directory").0;
        dx_testing::rlocation(&format!(
            "{directory}/hello_standalone.sysimage/sys.{}",
            std::env::consts::DLL_EXTENSION
        ))
        .expect("the system image")
    }

    #[test]
    fn a_system_image_stores_nothing_about_the_host_that_built_it() {
        let (names, neutral): (Vec<_>, Vec<_>) = system_image::host_facts()
            .into_iter()
            .map(|(name, value)| (format!("Sys.{name}"), value))
            .unzip();
        assert_eq!(
            system_image::stored_values(&image(), &names),
            neutral,
            "{names:?}"
        );
    }

    #[test]
    fn a_system_image_stores_no_standard_stream_of_its_build() {
        let streams = [
            ("Base.stdin", "Base.DevNull"),
            ("Base.stdout", "Core.CoreSTDOUT"),
            ("Base.stderr", "Core.CoreSTDERR"),
        ];
        let types = streams.map(|(stream, _)| format!("typeof({stream})"));
        assert_eq!(
            system_image::stored_values(&image(), &types),
            streams.map(|(_, neutral)| neutral)
        );
    }
}
