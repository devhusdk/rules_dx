use std::fs;

#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    crate::run_cli(
        args,
        &|path| fs::read(path),
        &mut |path, bytes| fs::write(path, bytes),
        &mut |line| println!("{line}"),
        &mut |line| eprintln!("{line}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_rewrites_the_file_until_the_check_is_clean() {
        let dir = dx_test_scratch::tempdir("quality-notebook-");
        let file = dir.path().join("a.ipynb");
        let dirty = r#"{"cells": [{"cell_type": "code", "execution_count": 1, "metadata": {}, "outputs": [{"output_type": "stream"}], "source": []}], "metadata": {}, "nbformat": 4}"#;
        fs::write(&file, dirty).expect("notebook");
        let path = file.display().to_string();
        let run = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            run_process(&args)
        };
        assert_eq!(run(&["outputs", &path]), 1i32);
        assert_eq!(run(&["outputs", "--fix", &path]), 0i32);
        assert_eq!(run(&["outputs", &path]), 0i32);
        let absent = dir.path().join("absent.ipynb").display().to_string();
        assert_eq!(run(&["outputs", &absent]), 2i32);
    }
}
