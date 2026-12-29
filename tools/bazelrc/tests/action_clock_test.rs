#[cfg(test)]
mod tests {
    use dx_testing::{env_file_ending, read};
    use std::fs;

    const PROBES: [&str; 2] = ["DX_TARGET_PROBE", "DX_EXEC_PROBE"];

    fn reports() -> [String; 2] {
        PROBES.map(|probe| read(&env_file_ending(probe, ".txt")))
    }

    fn line<'a>(report: &'a str, name: &str) -> &'a str {
        report
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .unwrap_or_else(|| panic!("no {name} line in {report}"))
            .trim()
    }

    #[test]
    fn actions_run_in_utc() {
        for report in reports() {
            assert_eq!(line(&report, "zone"), "UTC");
            assert_eq!(line(&report, "offset"), "0");
        }
    }

    #[test]
    fn a_tool_that_stamps_its_output_takes_the_first_time_a_zip_file_can_hold() {
        for report in reports() {
            assert_eq!(line(&report, "zip entry"), "(1980, 1, 1, 0, 0, 0)");
        }
    }

    #[test]
    fn python_hashes_a_string_alike_in_every_process() {
        let [target, exec] = reports();
        assert_eq!(line(&target, "hash"), line(&exec, "hash"));
    }

    #[test]
    fn python_bytecode_holds_no_modification_time() {
        for probe in PROBES {
            let path = env_file_ending(probe, ".pyc");
            let bytecode =
                fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            let flags = bytecode.get(4..8).expect("a .pyc header has 16 bytes");
            assert_ne!(
                flags, [0; 4],
                "{probe}: the header holds the time of the source"
            );
        }
    }
}
