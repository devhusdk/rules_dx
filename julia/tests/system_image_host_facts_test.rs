#[cfg(test)]
mod tests {
    #[test]
    fn a_system_image_stores_nothing_about_the_host_that_built_it() {
        let standalone = dx_testing::env_text("DX_STANDALONE");
        let directory = standalone.rsplit_once('/').expect("a directory").0;
        let image = dx_testing::rlocation(&format!(
            "{directory}/hello_standalone.sysimage/sys.{}",
            std::env::consts::DLL_EXTENSION
        ))
        .expect("the system image");
        let (names, neutral): (Vec<_>, Vec<_>) = system_image::host_facts()
            .into_iter()
            .map(|(name, value)| (format!("Sys.{name}"), value))
            .unzip();
        assert_eq!(
            system_image::stored_values(&image, &names),
            neutral,
            "{names:?}"
        );
    }
}
