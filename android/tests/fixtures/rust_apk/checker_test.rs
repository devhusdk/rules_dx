//! Runs the dx android checker and apk-set builder on bad input and matches their exit codes and diagnostics.

#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::exit_codes::text;
    use dx_testing::path_text;
    use std::fs;
    use std::path::Path;

    struct Row {
        label: String,
        code: String,
        pattern: String,
        args: Vec<String>,
    }

    fn rows(table: &str) -> Vec<Row> {
        table
            .lines()
            .map(|line| {
                let fields: Vec<&str> = line.split('\t').collect();
                let [label, code, pattern, args] = fields.as_slice() else {
                    panic!("row {line:?} needs label, code, pattern and args");
                };
                Row {
                    label: (*label).to_owned(),
                    code: (*code).to_owned(),
                    pattern: (*pattern).to_owned(),
                    args: args
                        .split(' ')
                        .filter(|arg| !arg.is_empty())
                        .map(str::to_owned)
                        .collect(),
                }
            })
            .collect()
    }

    fn argument(arg: &str, tmp: &Path) -> String {
        if let Some(rel) = arg.strip_prefix('@') {
            path_text(&dx_testing::resolve_runfiles(rel))
        } else if let Some(rel) = arg.strip_prefix('!') {
            format!("{}.missing", path_text(&dx_testing::resolve_runfiles(rel)))
        } else {
            arg.replace("{tmp}", &path_text(tmp))
        }
    }

    fn glob_matches(line: &str, prefix: &str, pattern: &str) -> bool {
        let Some(mut rest) = line.strip_prefix(prefix) else {
            return false;
        };
        for (index, fragment) in pattern.split('*').enumerate() {
            if index == 0 {
                let Some(tail) = rest.strip_prefix(fragment) else {
                    return false;
                };
                rest = tail;
            } else {
                let Some(at) = rest.find(fragment) else {
                    return false;
                };
                rest = &rest[at + fragment.len()..];
            }
        }
        true
    }

    #[test]
    fn checker_reports_each_row() {
        let scratch = dx_test_scratch::scratch("checker").expect("scratch");
        let tmp = scratch.path();
        if let Ok(source) = std::env::var("CHECK_MALFORMED") {
            let _bytes = fs::copy(
                dx_testing::resolve_runfiles(&source),
                tmp.join("malformed.aab"),
            )
            .expect("copy malformed bundle");
        }
        let bin = dx_testing::env_file("CHECK_BIN");
        let tool = dx_testing::env_text("CHECK_TOOL");
        let prefix = dx_testing::env_text("CHECK_PREFIX");
        let table = dx_testing::env_text("CHECK_ROWS");
        for row in rows(&table) {
            let args: Vec<String> = row.args.iter().map(|arg| argument(arg, tmp)).collect();
            let run = dx_testing::command_for(&bin, &[])
                .expect("checker command")
                .arg(&tool)
                .args(&args)
                .run_output()
                .expect("checker runs");
            let out = format!("{}{}", text(&run.stdout), text(&run.stderr));
            let code = run.status.code();
            if row.code == "nonzero" {
                assert!(
                    code.is_some_and(|code| code != 0),
                    "{} exited {code:?}, want nonzero: {out}",
                    row.label
                );
            } else {
                assert_eq!(
                    code.map(|code| code.to_string()),
                    Some(row.code.clone()),
                    "{} exited {code:?}, want {}: {out}",
                    row.label,
                    row.code
                );
            }
            if !row.pattern.is_empty() {
                assert!(
                    out.lines()
                        .any(|line| glob_matches(line, &prefix, &row.pattern)),
                    "{} misses '{}': {out}",
                    row.label,
                    row.pattern
                );
            }
        }
    }
}
