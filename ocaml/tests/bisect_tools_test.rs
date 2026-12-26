#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::fs;
    use std::path::{self, PathBuf};
    use std::process::Command;

    const SOURCE: &str = "let name n = if n = 0 then \"zero\" else \"other\"\n";

    fn run(variable: &str, args: &[&str], dir: &PathBuf) -> String {
        let tool = path::absolute(dx_testing::env_file(variable)).expect("the tool resolves");
        let output = Command::new(&tool)
            .args(args)
            .current_dir(dir)
            .run_output()
            .unwrap_or_else(|error| panic!("{}: {error}", tool.display()));
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).replace('\r', "")
    }

    #[test]
    fn driver_counts_each_branch() {
        let dir = dx_testing::scratch_dir("bisect_driver");
        fs::write(dir.join("a.ml"), SOURCE).expect("the source is written");
        let rewritten = run(
            "BISECT_DRIVER",
            &["-loc-filename", "lib/a.ml", "a.ml"],
            &dir,
        );
        assert!(rewritten.contains("~filename:\"lib/a.ml\""), "{rewritten}");
        assert!(
            rewritten.contains("(___bisect_visit___ 1; \"zero\")")
                && rewritten.contains("(___bisect_visit___ 0; \"other\")"),
            "{rewritten}"
        );
    }

    #[test]
    fn report_writes_the_hits_of_each_line() {
        let dir = dx_testing::scratch_dir("bisect_report");
        fs::write(dir.join("a.ml"), "let a = f 1\nlet b = f 2\n").expect("the source is written");
        fs::write(
            dir.join("bisect1.coverage"),
            "BISECT-COVERAGE-4 1 4 a.ml 2 8 20 2 3 0",
        )
        .expect("the counts are written");
        let _printed = run(
            "BISECT_REPORT",
            &[
                "cobertura",
                "--source-path",
                ".",
                "--coverage-path",
                ".",
                "out.xml",
            ],
            &dir,
        );
        let report = fs::read_to_string(dir.join("out.xml")).expect("the report is written");
        assert!(
            report.contains("<line number=\"1\" hits=\"3\"/>")
                && report.contains("<line number=\"2\" hits=\"0\"/>"),
            "{report}"
        );
    }
}
