#[cfg(test)]
mod tests {
    use dx_testing::{CommandExt as _, env_text, resolve_runfiles};
    use serde_json::Value;
    use std::iter;
    use std::process::Command;

    fn text<'case>(case: &'case Value, key: &str) -> &'case str {
        case[key]
            .as_str()
            .unwrap_or_else(|| panic!("{key} is a string: {case}"))
    }

    fn run<'arg>(case: &Value, args: impl IntoIterator<Item = &'arg str>) -> (Option<i32>, String) {
        let dir = dx_test_scratch::tempdir("subcommand");
        let name = text(case, "name");
        let output = Command::new(resolve_runfiles(text(case, "binary")))
            .args(args)
            .current_dir(dir.path())
            .env_remove("COVERAGE_DIR")
            .run_output()
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.code(), stderr)
    }

    fn failures(check: impl Fn(&Value) -> Option<String>) -> Vec<String> {
        let cases: Vec<Value> =
            serde_json::from_str(&env_text("DX_SUBCOMMAND_CASES")).expect("the cases are json");
        cases.iter().filter_map(check).collect()
    }

    #[test]
    fn another_subcommand_is_a_usage_error() {
        let failed = failures(|case| {
            let name = text(case, "name");
            let wanted = format!("{name}: the first argument must be {name}");
            let (code, stderr) = run(case, ["other"]);
            (code != Some(2i32) || stderr.trim_end() != wanted)
                .then(|| format!("{name} ({code:?}): {stderr}"))
        });
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn every_tool_gets_the_arguments_and_rejects_them() {
        let failed = failures(|case| {
            let name = text(case, "name");
            let args = case["args"].as_array().expect("args is a list");
            let args = args
                .iter()
                .map(|arg| arg.as_str().expect("an argument is a string"));
            let (code, stderr) = run(case, iter::once(name).chain(args));
            (code == Some(0i32) || !stderr.contains(text(case, "stderr")))
                .then(|| format!("{name} ({code:?}): {stderr}"))
        });
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }
}
