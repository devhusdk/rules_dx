#[cfg(test)]
mod tests {
    use dx_testing::env_file;
    use dx_testing_artifacts::elf;

    fn assert_self_contained(variable: &str) {
        let path = env_file(variable);
        let found =
            elf::dynamic(&path).unwrap_or_else(|| panic!("{} is not an ELF file", path.display()));
        let zstd: Vec<&String> = found
            .needed
            .iter()
            .filter(|name| name.starts_with("libzstd."))
            .collect();
        assert_eq!(
            zstd,
            Vec::<&String>::new(),
            "{} needs a host libzstd: {:?}",
            path.display(),
            found.needed
        );
        assert_eq!(
            (&found.rpath, &found.runpath),
            (&Vec::new(), &Vec::new()),
            "{} has an RPATH or RUNPATH",
            path.display()
        );
    }

    #[test]
    fn zanuda_links_zstd_statically() {
        assert_self_contained("ZANUDA");
    }

    #[test]
    fn bisect_driver_links_zstd_statically() {
        assert_self_contained("BISECT_DRIVER");
    }

    #[test]
    fn bisect_report_links_zstd_statically() {
        assert_self_contained("BISECT_REPORT");
    }
}
