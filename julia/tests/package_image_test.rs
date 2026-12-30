#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::{env, fs};

    fn package_image(
        root: &Path,
        package: &str,
        heap_target_increment: &str,
        ticks: &str,
    ) -> (u64, Vec<Vec<u8>>) {
        let driver = dx_testing::env_rlocation("DX_PACKAGE_IMAGE");
        let common = dx_testing::env_rlocation("DX_RULES_JULIA_COMMON");
        let cpu_target = env::var("DX_JULIA_CPU_TARGET").expect("DX_JULIA_CPU_TARGET must be set");
        let run = dx_testing::run(
            &dx_testing::env_rlocation("DX_TOOLCHAIN_JULIA"),
            &[
                "--startup-file=no",
                &driver.to_string_lossy(),
                &root.to_string_lossy(),
                package,
                heap_target_increment,
            ],
            &[
                ("DX_RULES_JULIA_COMMON", &common.to_string_lossy()),
                ("DX_TICKS", ticks),
                ("JULIA_CPU_TARGET", &cpu_target),
                ("SOURCE_DATE_EPOCH", "0"),
            ],
        )
        .expect("spawn julia");
        assert!(run.status.success(), "julia failed: {}", run.stderr);
        let mut lines = run.stdout.lines();
        let measured = lines
            .next()
            .and_then(|line| line.parse().ok())
            .unwrap_or_else(|| panic!("package's number first, stdout: {}", run.stdout));
        let images = lines
            .map(|path| fs::read(path).unwrap_or_else(|error| panic!("read {path}: {error}")))
            .collect();
        (measured, images)
    }

    #[test]
    fn package_images_do_not_depend_on_when_the_collector_runs() {
        let scratch = dx_test_scratch::tempdir("package_image");
        let (few, rare) = package_image(scratch.path(), "Churn", "4M", "0");
        let (many, frequent) = package_image(scratch.path(), "Churn", "1M", "0");
        assert!(few < many, "collections: {few} at 4M, {many} at 1M");
        assert!(!rare.is_empty(), "no package image written");
        assert!(rare == frequent, "package images differ");
    }

    #[test]
    fn package_images_do_not_depend_on_times_or_old_memory() {
        let scratch = dx_test_scratch::tempdir("package_image");
        let (short_box, short) = package_image(scratch.path(), "Leftover", "4M", "0200");
        let (long_box, long) = package_image(scratch.path(), "Leftover", "4M", "4095");
        assert_eq!(short_box, long_box, "bytes allocated to box a UInt64");
        assert!(!short.is_empty(), "no package image written");
        assert!(short == long, "package images differ");
    }

    fn assert_independent_of_addresses(package: &str, one: &str, other: &str) {
        let scratch = dx_test_scratch::tempdir("package_image");
        let (one_order, one_image) = package_image(scratch.path(), package, "4M", one);
        let (other_order, other_image) = package_image(scratch.path(), package, "4M", other);
        let moved = (one_order ^ other_order).count_ones();
        assert!(
            moved >= 16,
            "only {moved} of 63 neighbours swap their order"
        );
        assert!(!one_image.is_empty(), "no package image written");
        assert!(one_image == other_image, "package images differ");
    }

    #[test]
    fn package_images_do_not_depend_on_addresses_of_constants() {
        assert_independent_of_addresses("Placed", "1", "-64");
    }

    #[test]
    fn package_images_do_not_depend_on_addresses_of_code_instances() {
        assert_independent_of_addresses("Listed", "1", "2");
    }

    #[test]
    fn package_images_do_not_depend_on_addresses_of_cloned_functions() {
        assert_independent_of_addresses("Cloned", "-90000", "1");
    }

    #[test]
    fn package_images_do_not_depend_on_addresses_of_basic_blocks() {
        assert_independent_of_addresses("Ended", "-90000", "1");
    }
}
