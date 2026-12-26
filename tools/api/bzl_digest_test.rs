#[cfg(test)]
mod tests {
    use bzl_sources::{Sources, parse, snapshot};
    use starlark_syntax::syntax::ast::{AstExpr, AstLiteral, ExprP};
    use std::collections::BTreeSet;
    use std::path::Path;

    const GENERATED: [&str; 3] = [
        "core/pins/",
        "core/pins_data.bzl",
        "core/quality_pins_data.bzl",
    ];

    const EXCEPTIONS: [(&str, &str); 9] = [
        (
            "cli/prebuilt/pins.bzl",
            "the release job writes the digests of the dx binaries here",
        ),
        (
            "cli/tests/entrypoint/repos.bzl",
            "ids of a setup the test makes up, not downloads",
        ),
        (
            "core/modules/toolchain_indexes.bzl",
            "patches/shipped_index_test.py compares it with the copy the rules_py patch ships",
        ),
        (
            "core/modules/versions.bzl",
            "versions_contract_tests compares it with MODULE.bazel and the pnpm lock, which take literals only",
        ),
        (
            "core/quality/testdata/runner_matrix_file_family.bzl",
            "image digests in the files the linters read",
        ),
        (
            "deploy/private/release/inventory_tests.bzl",
            "digest of a file the test builds",
        ),
        (
            "patches/llvm/tests/prebuilt_runtimes_key_test.bzl",
            "published SHA-256 test vectors",
        ),
        ("php/tests/hub_tests.bzl", "lock entry the test makes up"),
        (
            "tools/prebuilt/pin_tests.bzl",
            "published SHA-256 test vector",
        ),
    ];

    const INTEGRITIES: [(&str, usize); 3] = [("sha256-", 44), ("sha384-", 64), ("sha512-", 88)];

    fn holds_digest(text: &str) -> bool {
        let hex = text
            .split(|letter: char| !letter.is_ascii_alphanumeric())
            .any(|word| word.len() == 64 && word.bytes().all(|byte| byte.is_ascii_hexdigit()));
        hex || INTEGRITIES.iter().any(|&(prefix, length)| {
            text.split(prefix).skip(1).any(|rest| {
                let base64 = |letter: char| {
                    letter.is_ascii_alphanumeric() || matches!(letter, '+' | '/' | '=')
                };
                rest.chars().take_while(|&letter| base64(letter)).count() >= length
            })
        })
    }

    fn names_digest(expr: &AstExpr) -> bool {
        if let ExprP::Literal(AstLiteral::String(ref literal)) = expr.node {
            return holds_digest(&literal.node);
        }
        let mut found = false;
        expr.visit_expr(|child| found = found || names_digest(child));
        found
    }

    fn with_digest(sources: &Sources) -> BTreeSet<&str> {
        sources
            .iter()
            .filter(|entry| {
                Path::new(entry.0)
                    .extension()
                    .is_some_and(|ext| ext == "bzl")
            })
            .filter(|entry| !GENERATED.iter().any(|prefix| entry.0.starts_with(prefix)))
            .filter(|entry| {
                let mut found = false;
                parse(entry.0, entry.1)
                    .statement()
                    .visit_expr(|expr| found = found || names_digest(expr));
                found
            })
            .map(|entry| entry.0.as_str())
            .collect()
    }

    #[test]
    fn download_digests_live_in_pins_json() {
        let sources = snapshot("DX_SOURCES_JSON");
        let found = with_digest(&sources);
        let excepted: BTreeSet<&str> = EXCEPTIONS.iter().map(|entry| entry.0).collect();
        let misplaced: Vec<&&str> = found.difference(&excepted).collect();
        assert!(
            misplaced.is_empty(),
            "`dx update` does not see a digest in a .bzl file; move it to the pins.json of its directory and read it from core/pins: {misplaced:?}"
        );
        let stale: Vec<&&str> = excepted
            .difference(&found)
            .filter(|path| **path != "cli/prebuilt/pins.bzl")
            .collect();
        assert!(
            stale.is_empty(),
            "these files hold no digest any more; remove them from EXCEPTIONS: {stale:?}"
        );
    }

    #[test]
    fn a_digest_is_found_in_every_expression() {
        let hex = "0f".repeat(32);
        let integrity = format!("sha256-{}abc=", "Ab+/".repeat(10));
        let sources: Sources = [
            ("a/BUILD.bazel", format!("X = \"{hex}\"\n")),
            ("a/call.bzl", format!("def f():\n    g(h = [\"{hex}\"])\n")),
            (
                "a/dict.bzl",
                format!("X = {{\"a\": {{\"b\": \"{hex}\"}}}}\n"),
            ),
            ("a/integrity.bzl", format!("X = \"{integrity}\"\n")),
            ("a/long.bzl", format!("X = \"{hex}0\"\n")),
            ("a/prefix.bzl", "X = \"sha256-\" + y\n".to_owned()),
            ("a/url.bzl", format!("X = \"https://a.b/{hex}/c.zip\"\n")),
            ("core/pins/dx_a.bzl", format!("X = \"{hex}\"\n")),
        ]
        .map(|(path, text)| (path.to_owned(), text))
        .into();
        let found: Vec<&str> = with_digest(&sources).into_iter().collect();
        assert_eq!(
            found,
            ["a/call.bzl", "a/dict.bzl", "a/integrity.bzl", "a/url.bzl"]
        );
    }
}
