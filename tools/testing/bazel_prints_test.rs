#[cfg(test)]
mod tests {
    use dx_nested_core as nested;

    const WARNING: &str = "WARNING: dx_prints: module 'dep' sets dx_prints.tag(...), which only the root module may set";

    const TRACE: &str = "dx_prints trace";

    fn prints(stderr: &str) -> Vec<&str> {
        stderr
            .lines()
            .filter_map(|line| line.strip_prefix("DEBUG: ")?.split_once(": "))
            .map(|(_, message)| message)
            .collect()
    }

    #[test]
    fn a_piped_dx_build_shows_print_warnings_once_and_drops_other_prints() {
        let case = nested::case("prints");
        case.write("MODULE.bazel", "module(name = \"prints\")\n");
        case.write(
            "defs.bzl",
            &format!("print(\"{WARNING}\")\nprint(\"{TRACE}\")\nNAME = \"a\"\n"),
        );
        case.write(
            "BUILD.bazel",
            "load(\":defs.bzl\", \"NAME\")\n\nfilegroup(name = NAME, srcs = [\"a.txt\"])\n",
        );
        case.write("a.txt", "a\n");
        case.write(
            ".bazelrc",
            "build:dx_build_dev --compilation_mode=fastbuild\n",
        );
        let root = case.root().display().to_string();

        let run = case.run(
            &dx_testing::dx_binary(),
            &["build", "--workspace", &root, "--output=json", "//:a"],
            &[],
        );
        let output = run.combined();
        assert!(run.status.success(), "{output}");
        assert_eq!(prints(&run.stderr), [WARNING], "{output}");
        assert!(!run.stdout.contains(TRACE), "{output}");
    }
}
