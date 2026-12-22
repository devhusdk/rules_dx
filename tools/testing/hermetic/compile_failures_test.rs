#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    fn plain(text: &str) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(start) = rest.find("\x1b[") {
            out.push_str(rest.get(..start).expect("string slice within bounds"));
            let tail = rest
                .get(start.saturating_add(2)..)
                .expect("string slice within bounds");
            let end = tail.find('m').map_or(tail.len(), |at| at.saturating_add(1));
            rest = tail.get(end..).expect("string slice within bounds");
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn each_source_fails_with_its_message() {
        let messages: BTreeMap<String, String> =
            serde_json::from_str(&dx_testing::env_text("DX_COMPILE_FAILURES"))
                .expect("DX_COMPILE_FAILURES maps logs to messages");
        let mut wrong = Vec::new();
        for (log, want) in messages {
            let text = plain(&dx_testing::read(&dx_testing::resolve_runfiles(&log)));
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
