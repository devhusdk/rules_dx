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
            &[
                ("TEST_UNDECLARED_OUTPUTS_DIR", &outputs_text),
                ("DX_BENCH", "1"),
            ],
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

        let once = dx_test_scratch::tempdir("once");
        let once_text = once.path().display().to_string();
        let tried = run(
            &program,
            &args,
            &[("TEST_UNDECLARED_OUTPUTS_DIR", &once_text)],
        )
        .expect("bench command must execute");
        assert!(tried.status.success(), "bench failed: {}", tried.combined());
        if env::var_os("BENCH_ONCE").is_some() {
            let written = once.path().join("dx-bench.json");
            let text = if written.exists() {
                fs::read_to_string(written).expect("read dx-bench.json")
            } else {
                String::new()
            };
            for count in text.split("\"iterations\":").skip(1) {
                assert!(count.starts_with("1}"), "measured without DX_BENCH: {text}");
            }
        }
    }
}
