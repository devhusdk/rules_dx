use std::io::BufRead;
use std::path::Path;

use serde_json::Value;

const TEST_OUTPUT_START: &str = "==================== Test output for ";
const SIGNATURES: &[&str] = &["remote cache", "does not exist remotely", "cachenotfound"];
const BULK_TRANSFER: &str = "multiple errors during bulk transfer:";
const MESSAGE_STARTS: &[&str] = &[
    "ERROR:",
    "WARNING:",
    "INFO:",
    "DEBUG:",
    "FATAL:",
    "FAILED:",
    "Target ",
    "Loading:",
    "Analyzing:",
];

pub fn stream_has_cache_error(path: &Path) -> std::io::Result<bool> {
    let reader = std::io::BufReader::new(std::fs::File::open(path)?);
    Ok(has_cache_error(reader))
}

pub fn has_cache_error(reader: impl BufRead) -> bool {
    let mut text = String::new();
    for line in crate::readable_lines(reader) {
        if !line.contains("\"progress\"") {
            continue;
        }
        let Ok(event) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(chunk) = event.pointer("/progress/stderr").and_then(Value::as_str) {
            text.push_str(chunk);
        }
    }
    error_messages(&text).any(|message| is_cache_error(&message))
}

fn error_messages(text: &str) -> impl Iterator<Item = String> {
    let mut lines = bazel_lines(text).peekable();
    std::iter::from_fn(move || {
        let mut message = lines.by_ref().find_map(error_text)?;
        if message.trim_end().ends_with(BULK_TRANSFER) {
            while let Some(line) = lines.next_if(|line| !starts_message(line)) {
                message.push('\n');
                message.push_str(&line.to_ascii_lowercase());
            }
        }
        Some(message)
    })
}

fn starts_message(line: &str) -> bool {
    let line = line.trim_start();
    line.is_empty()
        || MESSAGE_STARTS.iter().any(|start| line.starts_with(start))
        || line
            .strip_prefix('[')
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

fn bazel_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut in_test_output = false;
    text.lines().filter(move |line| {
        if line.starts_with(TEST_OUTPUT_START) {
            in_test_output = true;
            return false;
        }
        if in_test_output {
            if line.len() >= 40 && line.bytes().all(|byte| byte == b'=') {
                in_test_output = false;
            }
            return false;
        }
        true
    })
}

fn error_text(line: &str) -> Option<String> {
    line.trim_start()
        .strip_prefix("ERROR:")
        .map(str::to_ascii_lowercase)
}

fn is_cache_error(message: &str) -> bool {
    SIGNATURES
        .iter()
        .any(|signature| message.contains(signature))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(stderr: &str) -> String {
        let event = serde_json::json!({"id": {"progress": {}}, "progress": {"stderr": stderr}});
        format!("{event}\n")
    }

    fn found(stderr: &str) -> bool {
        has_cache_error(stream(stderr).as_bytes())
    }


    #[test]
    fn error_lines_naming_the_remote_cache_count() {
        assert!(found("ERROR: Remote Cache: connection refused\n"));
        assert!(found(
            "INFO: x\nERROR: /w/BUILD:1:1: Compiling x failed: Remote Cache: gone\n"
        ));
        assert!(found(
            "ERROR: Failed to fetch file with hash 'ab' because it does not exist remotely.\n"
        ));
    }

    #[test]
    fn other_lines_do_not() {
        assert!(!found(""));
        assert!(!found("INFO: Remote Cache hit rate 90%\n"));
        assert!(!found("ERROR: /w/BUILD:1:1: Compiling x failed\n"));
        assert!(!has_cache_error(&b"not json\n{\"id\":{}}\n"[..]));
    }

    #[test]
    fn test_output_is_skipped() {
        let eq = "=".repeat(80);
        let noisy = format!(
            "{TEST_OUTPUT_START}//a:t\nERROR: Remote Cache: from the test\n{eq}\nINFO: done\n"
        );
        assert!(!found(&noisy));
        let after = format!("{noisy}ERROR: Remote Cache: real\n");
        assert!(found(&after));
    }

    #[test]
    fn chunks_join_across_events() {
        let mut text = stream("ERROR: Remote ");
        text.push_str(&stream("Cache: down\n"));
        assert!(has_cache_error(text.as_bytes()));
    }

    #[test]
    fn missing_file_is_not_found() {
        let error = stream_has_cache_error(Path::new("/nonexistent/bep.json")).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn a_non_utf8_line_does_not_hide_a_later_cache_error() {
        let mut bytes = b"\xff\xfe\n".to_vec();
        bytes.extend_from_slice(stream("ERROR: remote cache down\n").as_bytes());
        assert!(has_cache_error(bytes.as_slice()));
    }

    #[test]
    fn a_bulk_transfer_does_not_absorb_later_messages() {
        let text = stream(
            "ERROR: /w/BUILD:1:1: Compiling a.c failed: Failed to fetch blobs because of a remote cache error.: Multiple errors during bulk transfer:\nMissing digest: ab/1 for bazel-out/a.o\n[3 / 9] Compiling b.c (No such file or directory)\nINFO: x (No such file or directory)\n",
        );
        assert!(has_cache_error(text.as_bytes()));
        let unrelated = stream(
            "ERROR: /w/BUILD:1:1: Compiling a.c failed: Multiple errors during bulk transfer:\nINFO: remote cache is fine\n",
        );
        assert!(!has_cache_error(unrelated.as_bytes()));
    }
}
