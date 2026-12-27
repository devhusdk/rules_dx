#[cfg(test)]
mod tests {
    use dx_testing::env_file;
    use dx_testing_artifacts::elf;
    use std::env;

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
        let floor = env::var("GLIBC_FLOOR").expect("GLIBC_FLOOR is set");
        let glibc = found.glibc();
        assert!(
            glibc.is_some() && glibc <= elf::glibc_version(&floor),
            "{} needs glibc {glibc:?}, over the floor {floor}",
            path.display()
        );
    }

    #[test]
    fn odoc_runs_on_the_oldest_supported_linux() {
        assert_self_contained("ODOC");
    }

    #[test]
    fn zanuda_runs_on_the_oldest_supported_linux() {
        assert_self_contained("ZANUDA");
    }

    #[test]
    fn bisect_driver_runs_on_the_oldest_supported_linux() {
        assert_self_contained("BISECT_DRIVER");
    }

    #[test]
    fn bisect_report_runs_on_the_oldest_supported_linux() {
        assert_self_contained("BISECT_REPORT");
    }
}
