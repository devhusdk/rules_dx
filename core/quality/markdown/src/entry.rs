use std::fs;
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    dx_output::init_diagnostics(false);
    crate::run_cli(
        args,
        &|path| {
            fs::read(path).map_err(|err| crate::MarkdownError::Io {
                message: err.to_string(),
            })
        },
        &mut |line| println!("{line}"),
        &mut |line| tracing::error!("{line}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findings_exit_zero_and_an_unreadable_source_exits_two() {
        let dir = dx_test_scratch::tempdir("quality-markdown-");
        for (name, text) in [("clean.md", "# One\n"), ("dirty.md", "# One\n\n# Two\n")] {
            fs::write(dir.path().join(name), text).expect("source");
        }
        for (name, want) in [("clean.md", 0i32), ("dirty.md", 0i32), ("absent.md", 2i32)] {
            let exec = dir.path().join(name).display().to_string();
            let args = ["--source".to_owned(), format!("{name}={exec}")];
            assert_eq!(run_process(&args), want, "{name}");
        }
    }
}
