#[cfg(test)]
mod tests {
    use dx_tool_sys::text::strip_ansi;
    use std::collections::BTreeMap;

    #[test]
    fn each_source_fails_with_its_message() {
        let messages: BTreeMap<String, String> =
            serde_json::from_str(&dx_testing::env_text("DX_COMPILE_FAILURES"))
                .expect("DX_COMPILE_FAILURES maps logs to messages");
        let mut wrong = Vec::new();
        for (log, want) in messages {
            let raw = dx_testing::read(&dx_testing::resolve_runfiles(&log));
            let text = strip_ansi(&raw);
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
