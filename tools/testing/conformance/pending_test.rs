#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use std::collections::BTreeSet;
    use std::{env, fs};

    fn read(var: &str) -> String {
        let key = env::var(var).unwrap_or_else(|_| panic!("{var} must be set"));
        let path = dx_testing::rlocation(&key).expect("file must resolve from runfiles");
        fs::read_to_string(path).expect("file must be readable")
    }

    fn split_at_word<'a, 'b>(
        fields: &'a [&'b str],
        word: &str,
    ) -> (&'a [&'b str], Option<&'a [&'b str]>) {
        let mut parts = fields.splitn(2, |field| *field == word);
        (parts.next().unwrap_or_default(), parts.next())
    }

    fn problems(pending_body: &str, manifest: &Value) -> Vec<String> {
        let mut out = Vec::new();
        let platforms = manifest["platforms"].as_object().expect("platforms map");
        let entries = manifest["entries"].as_array().expect("entries list");

        let lines: Vec<&str> = pending_body
            .lines()
            .filter(|text| !text.trim().is_empty())
            .collect();
        let mut sorted = lines.clone();
        sorted.sort_unstable();
        sorted.dedup();
        if lines != sorted {
            out.push("pending.bzl lines must be sorted and unique".to_owned());
        }

        for line in &lines {
            let fields: Vec<&str> = line.split(' ').collect();
            let &[lang, test, platform, issue, ref differences @ ..] = fields.as_slice() else {
                out.push(format!("want '<lang> <test> <platform> #<issue>': {line}"));
                continue;
            };
            if issue
                .strip_prefix('#')
                .is_none_or(|number| number.parse::<u32>().is_err())
            {
                out.push(format!("want an issue such as #123: {line}"));
            }
            let (always, sometimes) = split_at_word(differences, "intermittent");
            if let Some(sometimes) = sometimes {
                let (named, reason) = split_at_word(sometimes, "because");
                if lang != "msix" || named.is_empty() || reason.is_none_or(<[_]>::is_empty) {
                    out.push(format!(
                        "want intermittent <difference>... because <reason>, for msix only: {line}"
                    ));
                }
            }
            let named = sometimes.map_or(&[][..], |rest| split_at_word(rest, "because").0);
            if differences.is_empty() == (test == "identical_test")
                || !always.iter().chain(named).all(|difference| {
                    difference
                        .split_once(':')
                        .is_some_and(|(kind, file)| !kind.is_empty() && !file.is_empty())
                })
            {
                out.push(format!(
                    "want <mnemonic>:<end of the file name> for identical_test only: {line}"
                ));
            }
            let Some(known) = platforms.get(lang).and_then(Value::as_array) else {
                out.push(format!("unknown language in: {line}"));
                continue;
            };
            if !entries.iter().any(|entry| entry["capability"] == test) {
                out.push(format!("unknown test in: {line}"));
                continue;
            }
            if platform != "*"
                && !known
                    .iter()
                    .any(|known_platform| known_platform == platform)
            {
                out.push(format!("unknown platform in: {line}"));
                continue;
            }
            let pending = entries.iter().any(|entry| {
                entry["lang"] == lang
                    && entry["capability"] == test
                    && entry["status"] == "pending"
                    && (platform == "*" || entry["platform"] == platform)
            });
            if !pending {
                out.push(format!("stale line, no pending manifest row: {line}"));
            }
            if platform != "*"
                && lines
                    .iter()
                    .any(|other| other.starts_with(&format!("{lang} {test} * ")))
            {
                out.push(format!("redundant, shadowed by '*' line: {line}"));
            }
        }
        out
    }

    #[test]
    fn pending_lines_are_valid() {
        let source = read("DX_CONFORMANCE_PENDING");
        let body = source.split("\"\"\"").nth(3usize).expect("PENDING string");
        let manifest: Value = serde_json::from_str(&read("DX_CONFORMANCE_MANIFEST")).unwrap();
        assert_eq!(problems(body, &manifest), Vec::<String>::new());
        let named: BTreeSet<u64> = body
            .lines()
            .filter_map(|line| line.split(' ').nth(3)?.strip_prefix('#')?.parse().ok())
            .collect();
        let issues: Vec<u64> = serde_json::from_str(&read("DX_CONFORMANCE_ISSUES")).unwrap();
        assert_eq!(issues, Vec::from_iter(named));
    }

    fn manifest() -> Value {
        json!({
            "platforms": {"go": ["linux_x86_64", "macos_arm64"], "msix": ["windows_x86_64"], "qt": []},
            "entries": [
                {"lang": "go", "capability": "pass_test", "platform": "linux_x86_64", "status": "pending"},
                {"lang": "go", "capability": "pass_test", "platform": "macos_arm64", "status": "run"},
                {"lang": "go", "capability": "coverage_test", "platform": "linux_x86_64", "status": "pending"},
                {"lang": "go", "capability": "coverage_test", "platform": "macos_arm64", "status": "pending"},
                {"lang": "go", "capability": "identical_test", "platform": "linux_x86_64", "status": "pending"},
                {"lang": "go", "capability": "fail_test", "platform": "linux_x86_64", "status": "n/a"},
                {"lang": "go", "capability": "fail_test", "platform": "macos_arm64", "status": "n/a"},
                {"lang": "msix", "capability": "identical_test", "platform": "windows_x86_64", "status": "pending"},
                {"lang": "qt", "capability": "build_test", "platform": "*", "status": "pending"},
            ],
        })
    }

    fn bad(body: &str) -> bool {
        !problems(body, &manifest()).is_empty()
    }

    #[test]
    fn valid_lines_pass() {
        assert_eq!(
            problems("\ngo pass_test linux_x86_64 #1\n", &manifest()).len(),
            0
        );
    }

    #[test]
    fn coverage_test_line_passes() {
        assert_eq!(problems("\ngo coverage_test * #1\n", &manifest()).len(), 0);
    }

    #[test]
    fn star_line_for_empty_platform_language_passes() {
        assert_eq!(problems("\nqt build_test * #1\n", &manifest()).len(), 0);
    }

    #[test]
    fn an_identical_test_line_names_its_differences() {
        let line = "go identical_test linux_x86_64 #1";
        assert_eq!(
            problems(&format!("{line} Make:.o unseen:a.h"), &manifest()).len(),
            0
        );
        assert!(bad(line));
        assert!(bad(&format!("{line} Make")));
        assert!(bad(&format!("{line} Make:")));
        assert!(bad(&format!("{line} :.o")));
        assert!(bad("go pass_test linux_x86_64 #1 Make:.o"));
    }

    #[test]
    fn only_an_msix_line_names_intermittent_differences_and_gives_the_reason() {
        let line = "msix identical_test windows_x86_64 #1";
        for good in [
            "Make:.d intermittent Pack:.msix because of time",
            "intermittent Pack:.msix Pack:.json because of time",
        ] {
            assert_eq!(
                problems(&format!("{line} {good}"), &manifest()),
                Vec::<String>::new()
            );
        }
        assert!(bad(&format!("{line} Make:.d intermittent Pack:.msix")));
        assert!(bad(&format!(
            "{line} Make:.d intermittent Pack:.msix because"
        )));
        assert!(bad(&format!("{line} Make:.d intermittent because of time")));
        assert!(bad(&format!(
            "{line} Make:.d intermittent Pack because of time"
        )));
        assert!(bad(
            "go identical_test linux_x86_64 #1 intermittent Make:.o because of time"
        ));
    }

    #[test]
    fn invalid_lines_fail() {
        assert!(bad(
            "\ngo pass_test macos_arm64 #1\ngo pass_test linux_x86_64 #1\n"
        ));
        assert!(bad(
            "\ngo pass_test linux_x86_64 #1\ngo pass_test linux_x86_64 #1\n"
        ));
        assert!(bad("\ngo pass_test linux_x86_64\n"));
        assert!(bad("\ngo pass_test linux_x86_64 #\n"));
        assert!(bad("\ngo pass_test linux_x86_64 later\n"));
        assert!(bad("\nzig pass_test * #1\n"));
        assert!(bad("\ngo run_test * #1\n"));
        assert!(bad("\ngo pass_test windows_x86_64 #1\n"));
        assert!(bad("\ngo fail_test linux_x86_64 #1\n"));
        assert!(bad("\ngo pass_test * #1\ngo pass_test linux_x86_64 #1\n"));
    }
}
