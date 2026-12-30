#[cfg(test)]
mod tests {
    use dx_tool_sys::text::strip_ansi;
    use std::collections::BTreeMap;

    fn gnu_positions(text: &str) -> String {
        text.lines()
            .map(|line| gnu_position(line).unwrap_or_else(|| line.to_owned()))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn gnu_position(line: &str) -> Option<String> {
        let (head, rest) = line.split_once("): ")?;
        let (file, position) = head.rsplit_once('(')?;
        let (row, column) = position.split_once(',')?;
        let number = |text: &str| text.parse::<u32>().ok();
        let (row, column) = (number(row)?, number(column)?);
        Some(format!("{file}:{row}:{column}: {rest}"))
    }

    #[test]
    fn each_source_fails_with_its_message() {
        let messages: BTreeMap<String, String> =
            serde_json::from_str(&dx_testing::env_text("DX_COMPILE_FAILURES"))
                .expect("DX_COMPILE_FAILURES maps logs to messages");
        let mut wrong = Vec::new();
        for (log, want) in messages {
            let raw = dx_testing::read(&dx_testing::resolve_runfiles(&log));
            let text = gnu_positions(&strip_ansi(&raw));
            let (first, output) = text.split_once('\n').expect("the log has an exit line");
            let code: i32 = first
                .strip_prefix("exit: ")
                .and_then(|code| code.parse().ok())
                .unwrap_or_else(|| panic!("{log}: exit line {first:?}"));
            if code == 0i32 || !output.contains(&want) {
                wrong.push(format!(
                    "{log}: want a failure with {want:?}, got exit code {code}:\n{output}"
                ));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
