#[cfg(test)]
mod tests {
    extern crate alloc;

    use alloc::collections::BTreeMap;
    use std::env;
    use std::path::PathBuf;
    use std::process::Output;

    const DEFAULT: [&str; 5] = [
        "argv=[]",
        "declared=<unset>",
        "hostile=hidden",
        "data=no-access",
        "probe=no-access",
    ];

    fn run(args: &[&str], vars: &[(&str, &str)], mounts: &[(&str, &str)]) -> Output {
        assert_eq!(
            env::var("DX_WASI_HOSTILE").as_deref(),
            Ok("1"),
            "the hostile variable must be set"
        );
        let input = env::var("DX_WASI_INPUT").expect("DX_WASI_INPUT must be set");
        let words: Vec<String> = args.iter().map(ToString::to_string).collect();
        let env_map: BTreeMap<String, String> = vars
            .iter()
            .map(|&(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        let preopens: Vec<(String, PathBuf)> = mounts
            .iter()
            .map(|&(guest, _)| (guest.to_owned(), PathBuf::from(&input)))
            .collect();
        wasi_run::run(
            &dx_testing::env_file("DX_WASI_RUNTIME"),
            &dx_testing::env_file("DX_WASI_MODULE"),
            &words,
            &env_map,
            &preopens,
        )
        .expect("the WASI runtime runs")
    }

    fn expect(output: &Output, code: i32, lines: [&str; 5]) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(code), "stderr: {stderr}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let mut want = lines.join("\n");
        want.push_str(
            "\nmodule=wasm\nbuild_target=wasm32-wasip1\nbuild_script=native\nproc_macro=native",
        );
        assert_eq!(
            stdout.trim_end_matches(['\r', '\n']),
            want,
            "stderr: {stderr}"
        );
    }

    #[test]
    fn default_run() {
        expect(&run(&[], &[], &[]), 0, DEFAULT);
    }

    #[test]
    fn declared_capabilities() {
        let output = run(
            &["one", "two"],
            &[
                ("DX_WASI_DECLARED", "declared-value"),
                ("DX_WASI_PROBE", "/data/input.txt"),
            ],
            &[("/data", "")],
        );
        expect(
            &output,
            0,
            [
                r#"argv=["one", "two"]"#,
                "declared=declared-value",
                "hostile=hidden",
                "data=staged input",
                "probe=staged input",
            ],
        );
    }

    #[test]
    fn shared_preopen() {
        let output = run(
            &["one", "two"],
            &[
                ("DX_WASI_DECLARED", "declared-value"),
                ("DX_WASI_PROBE", "/b/input.txt"),
            ],
            &[("/a", ""), ("/b", "")],
        );
        expect(
            &output,
            0,
            [
                r#"argv=["one", "two"]"#,
                "declared=declared-value",
                "hostile=hidden",
                "data=no-access",
                "probe=staged input",
            ],
        );
    }

    #[test]
    fn a_preopen_hides_the_files_beside_it() {
        let output = run(
            &[],
            &[("DX_WASI_PROBE", "/data/secret.txt")],
            &[("/data", "")],
        );
        expect(
            &output,
            0,
            [
                "argv=[]",
                "declared=<unset>",
                "hostile=hidden",
                "data=staged input",
                "probe=no-access",
            ],
        );
    }

    #[test]
    fn dollar_literals() {
        let output = run(
            &["--price", "$5", "$(BINDIR)"],
            &[
                ("DX_WASI_DECLARED", "$HOME"),
                ("DX_WASI_PROBE", "/d$ta/input.txt"),
            ],
            &[("/d$ta", "")],
        );
        expect(
            &output,
            0,
            [
                r#"argv=["--price", "$5", "$(BINDIR)"]"#,
                "declared=$HOME",
                "hostile=hidden",
                "data=no-access",
                "probe=staged input",
            ],
        );
    }

    #[test]
    fn custom_exit() {
        expect(&run(&[], &[("DX_WASI_EXIT", "3")], &[]), 3, DEFAULT);
    }
}
