//! Crate root.

#[cfg(test)]
mod tests {
    use core::time::Duration;
    use std::path::PathBuf;
    use std::time::Instant;

    use dx_lsp::*;
    use std::env;
    use std::fs;

    const RUST_LIB: &str = "mod typed;\n\n#[cfg(feature = \"dx_probe\")]\npub fn feature_helper(value: i32) -> i32 {\n    value * 2\n}\n\npub fn base_helper(value: i32) -> i32 {\n    value + 1\n}\n\npub fn describe(value: i32) -> i32 {\n    let stepped = base_helper(value);\n    #[cfg(feature = \"dx_probe\")]\n    let stepped = feature_helper(stepped);\n    stepped\n}\n";

    const RUST_TYPED: &str =
        "pub fn typed() -> i32 {\n    let mismatch: i32 = \"not an integer\";\n    mismatch\n}\n";

    const RUST_BROKEN: &str = "fn broken( {\n    let x =\n}\n";

    struct RustFixture {
        _scratch: dx_test_scratch::TempDir,
        broken_uri: String,
        lib_text: String,
        lib_uri: String,
        root: PathBuf,
        typed_uri: String,
    }

    fn toolchain_pick(variable: &str, suffix: &str) -> PathBuf {
        let rels = env::var(variable)
            .unwrap_or_else(|_| panic!("{variable} must list managed toolchain files"));
        let mut found = Vec::new();
        for rel in rels.split_whitespace() {
            let path = dx_testing::resolve_runfiles(rel);
            if path.ends_with(suffix) {
                found.push(path);
            }
        }
        assert!(
            found.len() == 1,
            "{variable} must carry exactly one {suffix}, saw {}",
            found.len()
        );
        found.pop().expect("exactly one match")
    }

    fn stage_rust(tag: &str, feature: bool) -> RustFixture {
        let root_tmp = dx_test_scratch::scratch(tag).unwrap();
        let root = root_tmp.path().to_path_buf();
        let src = root.join("src");
        let lib = src.join("lib.rs");
        write_text(&lib, RUST_LIB).expect("write fixture");
        let typed = src.join("typed.rs");
        write_text(&typed, RUST_TYPED).expect("write fixture");
        let broken = src.join("broken.rs");
        write_text(&broken, RUST_BROKEN).expect("write fixture");
        let cfg: Vec<&str> = if feature {
            vec!["feature=\"dx_probe\""]
        } else {
            Vec::new()
        };
        let project = serde_json::json!({
            "crates": [{
                "display_name": "dx_probe",
                "root_module": lib.to_string_lossy(),
                "edition": "2021",
                "deps": [],
                "cfg": cfg,
                "is_workspace_member": true,
            }],
        });
        let rendered = serde_json::to_string_pretty(&project).expect("rust project serializes");
        write_text(&root.join("rust-project.json"), &format!("{rendered}\n"))
            .expect("write fixture");
        RustFixture {
            _scratch: root_tmp,
            broken_uri: file_uri(&broken),
            lib_text: RUST_LIB.to_owned(),
            lib_uri: file_uri(&lib),
            root,
            typed_uri: file_uri(&typed),
        }
    }

    #[test]
    fn rust_project_definition_resolves_through_selected_features() {
        let analyzer = toolchain_pick("DX_LSP_TOOLCHAIN_FILES", "bin/rust-analyzer");
        let fixture = stage_rust("lsp-rust-feature", true);
        let vars = scoped_env(&fixture.root).expect("scoped env");
        let _context =
            require_context(&fixture.root, "rust-project.json").expect("generated context exists");
        let mut session = Session::spawn(&analyzer, &[], &vars).expect("rust-analyzer starts");
        let deadline = Instant::now() + Duration::from_secs(240);
        session
            .initialize(
                &file_uri(&fixture.root),
                "rust-analyzer initialize",
                deadline,
            )
            .expect("rust-analyzer initializes");
        session
            .notify(
                "textDocument/didOpen",
                serde_json::json!({
                    "textDocument": {
                        "uri": fixture.lib_uri,
                        "languageId": "rust",
                        "version": 1i32,
                        "text": fixture.lib_text,
                    },
                }),
            )
            .expect("rust-analyzer opens the fixture");
        let result = quiescent_definition(
            &mut session,
            &fixture.lib_uri,
            &fixture.lib_text,
            "base_helper(value)",
            "rust-analyzer definition",
            deadline,
        )
        .expect("rust-analyzer answers definition");
        let target =
            first_location(&result, "base helper definition").expect("definition location");
        assert_eq!(
            target.get("uri").and_then(serde_json::Value::as_str),
            Some(fixture.lib_uri.as_str()),
            "definition resolves through the project context"
        );
        let offset = fixture
            .lib_text
            .find("feature_helper(stepped)")
            .expect("fixture holds the feature use");
        let (line, character) = offset_to_position(&fixture.lib_text, offset + 2)
            .expect("feature use offset is in the fixture");
        let id = session
            .request(
                "textDocument/hover",
                serde_json::json!({
                    "textDocument": {"uri": fixture.lib_uri},
                    "position": {"line": line, "character": character},
                }),
            )
            .expect("hover sends");
        let response = session
            .wait_response(id, "rust-analyzer hover", deadline)
            .expect("rust-analyzer answers hover");
        let hover = ok_result(&response).expect("hover answers");
        let text = hover
            .pointer("/contents/value")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_else(|| panic!("hover text, saw {hover}"));
        assert!(
            text.contains("dx_probe") && text.contains("feature_helper"),
            "hover carries the project identity: {text}"
        );
        session.shutdown().expect("rust-analyzer exits cleanly");
    }

    #[test]
    fn rust_project_hides_feature_gated_items_without_the_feature() {
        let analyzer = toolchain_pick("DX_LSP_TOOLCHAIN_FILES", "bin/rust-analyzer");
        let fixture = stage_rust("lsp-rust-no-feature", false);
        let vars = scoped_env(&fixture.root).expect("scoped env");
        let _context =
            require_context(&fixture.root, "rust-project.json").expect("generated context exists");
        let mut session = Session::spawn(&analyzer, &[], &vars).expect("rust-analyzer starts");
        let deadline = Instant::now() + Duration::from_secs(240);
        session
            .initialize(
                &file_uri(&fixture.root),
                "rust-analyzer initialize",
                deadline,
            )
            .expect("rust-analyzer initializes");
        session
            .notify(
                "textDocument/didOpen",
                serde_json::json!({
                    "textDocument": {
                        "uri": fixture.lib_uri,
                        "languageId": "rust",
                        "version": 1i32,
                        "text": fixture.lib_text,
                    },
                }),
            )
            .expect("rust-analyzer opens the fixture");
        let result = quiescent_definition(
            &mut session,
            &fixture.lib_uri,
            &fixture.lib_text,
            "base_helper(value)",
            "rust-analyzer definition",
            deadline,
        )
        .expect("rust-analyzer answers definition");
        let target =
            first_location(&result, "base helper definition").expect("definition location");
        assert_eq!(
            target.get("uri").and_then(serde_json::Value::as_str),
            Some(fixture.lib_uri.as_str()),
            "ungated items still resolve"
        );
        let gated = definition_uri(
            &mut session,
            &fixture.lib_uri,
            &fixture.lib_text,
            "feature_helper(stepped)",
            "rust-analyzer gated definition",
            deadline,
        )
        .expect("rust-analyzer answers gated definition");
        assert!(
            gated == serde_json::Value::Null || gated == serde_json::json!([]),
            "without the feature the gated item hides: {gated}"
        );
        session.shutdown().expect("rust-analyzer exits cleanly");
    }

    #[test]
    fn rust_project_syntax_diagnostic_publishes_without_check_runner() {
        let analyzer = toolchain_pick("DX_LSP_TOOLCHAIN_FILES", "bin/rust-analyzer");
        let fixture = stage_rust("lsp-rust-syntax", true);
        let vars = scoped_env(&fixture.root).expect("scoped env");
        let _context =
            require_context(&fixture.root, "rust-project.json").expect("generated context exists");
        let mut session = Session::spawn(&analyzer, &[], &vars).expect("rust-analyzer starts");
        let deadline = Instant::now() + Duration::from_secs(240);
        session
            .initialize(
                &file_uri(&fixture.root),
                "rust-analyzer initialize",
                deadline,
            )
            .expect("rust-analyzer initializes");
        let broken = fs::read_to_string(fixture.root.join("src").join("broken.rs"))
            .expect("broken fixture reads");
        session
            .notify(
                "textDocument/didOpen",
                serde_json::json!({
                    "textDocument": {
                        "uri": fixture.broken_uri,
                        "languageId": "rust",
                        "version": 1i32,
                        "text": broken,
                    },
                }),
            )
            .expect("rust-analyzer opens the broken file");
        let diagnostics = session
            .wait_diagnostics(&fixture.broken_uri, "rust-analyzer syntax", deadline)
            .expect("rust-analyzer publishes syntax diagnostics");
        let items = diagnostics.as_array().expect("diagnostics array");
        assert!(
            items
                .iter()
                .any(|item| { item.get("code") == Some(&serde_json::json!("syntax-error")) }),
            "syntax error diagnostic, saw {diagnostics}"
        );
        session
            .notify(
                "textDocument/didOpen",
                serde_json::json!({
                    "textDocument": {
                        "uri": fixture.typed_uri,
                        "languageId": "rust",
                        "version": 1i32,
                        "text": RUST_TYPED,
                    },
                }),
            )
            .expect("rust-analyzer opens the typed file");
        let published = session
            .wait_publication(
                &fixture.typed_uri,
                false,
                "native type diagnostics",
                deadline,
            )
            .expect("rust-analyzer publishes the typed file");
        assert_eq!(
            published.get("diagnostics"),
            Some(&serde_json::json!([])),
            "without a check runner there are no native type diagnostics: {published}"
        );
        session.shutdown().expect("rust-analyzer exits cleanly");
    }

    #[test]
    fn rust_project_malformed_json_is_explicit() {
        let analyzer = toolchain_pick("DX_LSP_TOOLCHAIN_FILES", "bin/rust-analyzer");
        let fixture = stage_rust("lsp-rust-malformed", true);
        write_text(&fixture.root.join("rust-project.json"), "{not json").expect("write fixture");
        let vars = scoped_env(&fixture.root).expect("scoped env");
        let mut session = Session::spawn(&analyzer, &[], &vars).expect("rust-analyzer starts");
        let deadline = Instant::now() + Duration::from_secs(240);
        session
            .initialize(
                &file_uri(&fixture.root),
                "rust-analyzer initialize",
                deadline,
            )
            .expect("rust-analyzer initializes");
        let _stderr = session
            .wait_stderr(
                "Failed to deserialize json file",
                "malformed project must be reported on stderr",
                deadline,
            )
            .expect("rust-analyzer reports the malformed project");
        let published = session
            .publications(&fixture.lib_uri)
            .expect("server messages read");
        assert!(
            published.iter().all(|params| params
                .get("diagnostics")
                .and_then(serde_json::Value::as_array)
                .is_none_or(Vec::is_empty)),
            "a malformed project publishes no diagnostics: {published:?}"
        );
        session.shutdown().expect("server stays usable");
    }
}
