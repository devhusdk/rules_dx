#[cfg(test)]
mod tests {
    use dx_testing::{env_text, resolve_runfiles, run};
    use std::env;
    use std::fs;
    use std::path::Path;

    fn lines(text: &str) -> Vec<String> {
        text.lines()
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn bench_run_writes_the_named_results() {
        let names = lines(&env_text("BENCH_NAMES"));
        let listed = resolve_runfiles(&env_text("BENCH_COMMAND"));
        let command = lines(&fs::read_to_string(listed).expect("read the bench command"));
        let (program, args) = command
            .split_first()
            .expect("the bench command names a program");
        let program = resolve_runfiles(program);
        if env::var_os("BENCH_NATIVE").is_some() {
            let head = fs::read(&program).expect("read the bench binary");
            assert!(
                !head.starts_with(b"#!"),
                "{} is a launcher script, not a native executable",
                program.display()
            );
        }

        let scratch = dx_test_scratch::tempdir("outputs");
        let outputs = scratch.path();
        let outputs_text = outputs.display().to_string();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let bench = run(
            &program,
            &args,
            &[("TEST_UNDECLARED_OUTPUTS_DIR", &outputs_text)],
        )
        .expect("bench command must execute");
        assert!(bench.status.success(), "bench failed: {}", bench.combined());

        let json = outputs.join("dx-bench.json");
        let json_text = json.display().to_string();
        let mut check_args: Vec<&str> = vec![&json_text];
        check_args.extend(names.iter().map(String::as_str));
        let check = resolve_runfiles(&env_text("BENCH_CHECK"));
        let checked = run(Path::new(&check), &check_args, &[]).expect("bench check must execute");
        assert!(
            checked.status.success(),
            "bench check failed: {}",
            checked.combined()
        );
    }
}
