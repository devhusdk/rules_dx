#[cfg(test)]
mod tests {
    use std::path::Path;

    use dx_testing::{env_file, read_json};

    fn is_test(path: &str) -> bool {
        path.split('/').any(|part| {
            matches!(part, "testdata" | "tests")
                || part.ends_with("_test.bzl")
                || part.ends_with("_tests.bzl")
        })
    }

    fn holds_hash(text: &str) -> bool {
        let hex = text
            .split(|letter: char| !letter.is_ascii_alphanumeric())
            .any(|word| {
                matches!(word.len(), 64 | 96 | 128)
                    && word.bytes().all(|byte| byte.is_ascii_hexdigit())
            });
        let integrity = ["sha256-", "sha384-", "sha512-"].iter().any(|algorithm| {
            text.split(algorithm).skip(1).any(|rest| {
                rest.bytes()
                    .take_while(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
                    .count()
                    >= 43
            })
        });
        hex || integrity
    }

    #[test]
    fn a_download_hash_is_recognised() {
        for hash in [
            format!("sha256 = \"{}\"", "0a".repeat(32)),
            format!("(\"go.zip\", \"{}\")", "F9".repeat(64)),
            format!("sha256-{}=", "Az+/".repeat(11)),
            format!("sha512-{}==", "b".repeat(86)),
        ] {
            assert!(holds_hash(&hash), "{hash}");
        }
        for other in [
            format!("commit = \"{}\"", "0a".repeat(20)),
            format!("name = \"{}\"", "xy".repeat(32)),
            "integrity.startswith(\"sha256-\")".to_owned(),
        ] {
            assert!(!holds_hash(&other), "{other}");
        }
    }

    #[test]
    fn no_bzl_file_holds_a_download_hash() {
        let snapshot = read_json(&env_file("DX_SOURCES_JSON")).expect("read the source snapshot");
        let files = snapshot
            .as_object()
            .expect("the snapshot maps paths to texts");
        let sources: Vec<_> = files
            .iter()
            .filter(|&(path, _)| {
                Path::new(path)
                    .extension()
                    .is_some_and(|extension| extension == "bzl")
                    && !is_test(path)
            })
            .collect();
        assert!(!sources.is_empty(), "the snapshot holds no .bzl file");
        let written: Vec<&str> = sources
            .into_iter()
            .filter(|&(_, text)| holds_hash(text.as_str().expect("a snapshot entry is text")))
            .map(|(path, _)| path.as_str())
            .collect();
        assert!(
            written.is_empty(),
            "these files hold a download hash, which dx update cannot see; move it to a pins.json:\n{}",
            written.join("\n")
        );
    }
}
