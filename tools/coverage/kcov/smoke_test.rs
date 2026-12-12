#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::fs;
    use std::path::{self, Path, PathBuf};
    use std::process::Command;

    fn cobertura(dir: &Path) -> Option<PathBuf> {
        for entry in fs::read_dir(dir)
            .unwrap_or_else(|error| panic!("read {}: {error}", dir.display()))
            .flatten()
        {
            let path = entry.path();
            let found = if path.is_dir() {
                cobertura(&path)
            } else if path.file_name().is_some_and(|name| name == "cobertura.xml") {
                Some(path)
            } else {
                None
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }

    fn report(kcov: &Path, args: &[&str], out: &Path, bin: &Path) -> String {
        let output = Command::new(kcov)
            .args(args)
            .arg(out)
            .arg(bin)
            .run_output()
            .unwrap_or_else(|error| panic!("{}: {error}", kcov.display()));
        assert!(
            output.status.success(),
            "kcov failed: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let found =
            cobertura(out).unwrap_or_else(|| panic!("no cobertura.xml under {}", out.display()));
        dx_testing::read(&found)
    }

    fn tools() -> (PathBuf, PathBuf) {
        let kcov = path::absolute(dx_testing::env_file("DX_KCOV")).expect("kcov resolves");
        let bin = path::absolute(dx_testing::env_file("DX_KCOV_SMOKE")).expect("smoke resolves");
        (kcov, bin)
    }

    #[test]
    fn kcov_reports_a_covered_line() {
        let (kcov, bin) = tools();
        let scratch = dx_test_scratch::scratch("kcov_out").expect("scratch");
        let text = report(&kcov, &[], scratch.path(), &bin);
        let covered = text
            .split("hits=\"")
            .skip(1)
            .any(|rest| rest.starts_with(|ch: char| ('1'..='9').contains(&ch)));
        assert!(covered, "no covered line in\n{text}");
    }

    #[test]
    fn lazy_prefix_keeps_the_longest_source() {
        let (kcov, bin) = tools();
        let cwd = env::current_dir().expect("the test runs in a directory");
        let replace = format!(
            "--replace-src-path=^.*?/(?=(smoke.c|tools/coverage/kcov/smoke.c)$):{}/",
            cwd.display()
        );
        let scratch = dx_test_scratch::scratch("kcov_out_lazy").expect("scratch");
        let text = report(&kcov, &[&replace], scratch.path(), &bin);
        let kept = text
            .split("filename=\"")
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .any(|name| name.ends_with("tools/coverage/kcov/smoke.c"));
        assert!(kept, "lazy prefix did not keep the longest source\n{text}");
    }
}
