#[cfg(test)]
mod tests {
    use core::iter;
    use dx_testing::env_file;
    use std::env;
    use std::fs;
    use std::path::PathBuf;

    fn run_dx(subcommand: &str, args: &[&str]) -> dx_testing::Run {
        let full: Vec<&str> = iter::once(subcommand).chain(args.iter().copied()).collect();
        dx_testing::run(&env_file("DX"), &full, &[]).unwrap()
    }

    fn contains(haystack: &[u8], needle: &str) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle.as_bytes())
    }

    fn symbols(var: &str, suffix: &str) -> PathBuf {
        let list = env::var(var).unwrap_or_else(|_| panic!("{var} must list the symbols"));
        let rel = list
            .split_whitespace()
            .find(|path| path.ends_with(suffix))
            .unwrap_or_else(|| panic!("{var} has no {suffix}"));
        dx_testing::resolve_runfiles(rel)
    }

    fn known_split() -> (PathBuf, PathBuf, PathBuf) {
        (
            env_file("DX_KNOWN_STRIPPED"),
            symbols("DX_KNOWN_SYMBOLS", ".debug"),
            symbols("DX_KNOWN_SYMBOLS", ".symbols.json"),
        )
    }

    #[test]
    fn symbolizes_known_function_from_debug_file() {
        let (_, debug, _) = known_split();
        let scratch = dx_test_scratch::scratch("symbols").unwrap();
        let tmp = scratch.path();
        let copy = tmp.join("known.debug");
        assert!(fs::copy(&debug, &copy).unwrap() > 0u64);
        let names =
            dx_testing::run(&env_file("DX_LLVM_NM"), &[copy.to_str().unwrap()], &[]).unwrap();
        let addr = names
            .stdout
            .lines()
            .find(|entry| entry.ends_with(" dx_known_function"))
            .and_then(|entry| entry.split_whitespace().next())
            .expect("dx_known_function in the debug file");
        let symbolized = dx_testing::run(
            &env_file("DX_LLVM_SYMBOLIZER"),
            &[&format!("--obj={}", copy.display()), &format!("0x{addr}")],
            &[],
        )
        .unwrap();
        assert!(symbolized.status.success(), "{}", symbolized.stderr);
        let lines: Vec<&str> = symbolized.stdout.lines().collect();
        assert_eq!(lines[0], "dx_known_function");
        let parts: Vec<&str> = lines[1].split(':').collect();
        assert!(parts.len() >= 3, "{}", lines[1]);
        let file = parts[parts.len() - 3];
        let line_text = parts[parts.len() - 2];
        assert!(
            file.ends_with("known.c") && !file.starts_with('/'),
            "{file}"
        );
        let line: usize = line_text.parse().unwrap();
        assert!(line > 0, "{}", symbolized.stdout);
        let source =
            String::from_utf8(dx_testing::read_bytes(&env_file("DX_KNOWN_SOURCE"))).unwrap();
        let source_lines: Vec<&str> = source.lines().collect();
        let start = source_lines
            .iter()
            .position(|text| text.contains("dx_known_function(int value)"))
            .expect("dx_known_function in known.c");
        let end = source_lines
            .iter()
            .skip(start)
            .position(|text| *text == "}")
            .expect("end of dx_known_function")
            .saturating_add(start);
        assert!(
            (start..=end).contains(&(line - 1)),
            "line {line} is {:?}, outside dx_known_function",
            source_lines.get(line - 1)
        );
    }

    #[test]
    fn stripped_binary_has_no_debug_info_and_runs_the_same() {
        let (stripped, _, _) = known_split();
        let bytes = dx_testing::read_bytes(&stripped);
        assert!(!contains(&bytes, ".debug_info"));
        assert!(!contains(&bytes, ".symtab"));
        let stripped_run = dx_testing::run(&stripped, &[], &[]).unwrap();
        let original_run = dx_testing::run(&env_file("DX_KNOWN_BINARY"), &[], &[]).unwrap();
        assert_eq!(stripped_run.stdout, original_run.stdout);
        assert_eq!(stripped_run.status.code(), original_run.status.code());
    }

    #[test]
    fn manifest_matches_the_binary() {
        let (stripped, debug, manifest) = known_split();
        let pair = dx_symbols::check_pair(
            &dx_testing::read_bytes(&stripped),
            &dx_testing::read_bytes(&debug),
        )
        .unwrap();
        let json = dx_testing::read_json(&manifest).unwrap();
        assert_eq!(json["build_id"], pair.build_id);
        assert_eq!(json["arch"], pair.arch);
        assert_eq!(
            json["sha256"].as_str().unwrap(),
            dx_testing::sha256_file(&stripped).unwrap()
        );
    }

    #[test]
    fn split_without_build_id_writes_nothing() {
        let scratch = dx_test_scratch::scratch("symbols-nobuildid").unwrap();
        let tmp = scratch.path();
        let out = |name: &str| tmp.join(name).to_str().unwrap().to_owned();
        let args = [
            "--objcopy".to_owned(),
            env_file("DX_LLVM_OBJCOPY").to_str().unwrap().to_owned(),
            "--in".to_owned(),
            env_file("DX_NO_BUILD_ID").to_str().unwrap().to_owned(),
            "--stripped".to_owned(),
            out("stripped"),
            "--debug".to_owned(),
            out("debug"),
            "--manifest".to_owned(),
            out("manifest"),
        ];
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let run = run_dx("symbols_split", &refs);
        assert!(!run.status.success());
        assert!(run.stderr.contains("build-id"), "{}", run.stderr);
        for name in ["stripped", "debug", "manifest"] {
            assert!(!tmp.join(name).exists(), "{name} was written");
        }
    }

    #[test]
    fn split_missing_input_fails() {
        let scratch = dx_test_scratch::scratch("symbols-missing").unwrap();
        let tmp = scratch.path();
        let missing = tmp.join("missing");
        let out = |name: &str| tmp.join(name).to_str().unwrap().to_owned();
        let objcopy = env_file("DX_LLVM_OBJCOPY");
        let args = [
            "--objcopy",
            objcopy.to_str().unwrap(),
            "--in",
            missing.to_str().unwrap(),
            "--stripped",
            &out("stripped"),
            "--debug",
            &out("debug"),
            "--manifest",
            &out("manifest"),
        ];
        let run = run_dx("symbols_split", &args);
        assert!(!run.status.success());
        for name in ["stripped", "debug", "manifest"] {
            assert!(!tmp.join(name).exists(), "{name} was written");
        }
    }

    #[test]
    fn check_pair_rejects_bad_pairs() {
        let (stripped, debug, _) = known_split();
        let stripped_bytes = dx_testing::read_bytes(&stripped);
        let debug_bytes = dx_testing::read_bytes(&debug);
        let other = dx_testing::read_bytes(&symbols("DX_OTHER_SYMBOLS", ".debug"));
        let error = dx_symbols::check_pair(&stripped_bytes, &other)
            .unwrap_err()
            .to_string();
        assert!(error.contains("build-id mismatch"), "{error}");
        let _unused_short =
            dx_symbols::check_pair(&stripped_bytes, &debug_bytes[..64]).unwrap_err();
        let mut patched = debug_bytes;
        patched[18] = 0x3e ^ 0x28;
        patched[19] = 0;
        let _unused_patched = dx_symbols::check_pair(&stripped_bytes, &patched).unwrap_err();
    }
}
