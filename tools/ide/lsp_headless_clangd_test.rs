#[cfg(test)]
mod tests {
    use core::time::Duration;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use dx_lsp::*;

    const CPP_HEADER: &str = "inline int generated_helper(int value) {\n    return value * 2;\n}\n";

    const CPP_MAIN: &str = "#include \"probe_generated.h\"\n\nint main() {\n    int value = generated_helper(21);\n    int broken = value + unknown_identifier;\n    return broken;\n}\n";

    struct CppFixture {
        _scratch: dx_test_scratch::TempDir,
        directory: PathBuf,
        header_uri: String,
        main_uri: String,
        root: PathBuf,
    }

    fn stage_cpp(tag: &str, clang: &Path) -> CppFixture {
        let root_tmp = dx_test_scratch::tempdir(tag);
        let root = real_path(root_tmp.path()).expect("resolve fixture root");
        let gen_dir = root.join("gen");
        let header = gen_dir.join("probe_generated.h");
        write_text(&header, CPP_HEADER).expect("write fixture");
        let main = root.join("main.cc");
        write_text(&main, CPP_MAIN).expect("write fixture");
        let entry = cc_context::Entry {
            directory: root.to_string_lossy().into_owned(),
            file: main.to_string_lossy().into_owned(),
            arguments: vec![
                clang.to_string_lossy().into_owned(),
                "-c".to_owned(),
                main.to_string_lossy().into_owned(),
                "-o".to_owned(),
                root.join("main.o").to_string_lossy().into_owned(),
                "-I".to_owned(),
                gen_dir.to_string_lossy().into_owned(),
                "-std=c++17".to_owned(),
            ],
        };
        let database = serde_json::to_string_pretty(&[entry]).expect("compile commands serialize");
        write_text(
            &root.join(cc_context::DATABASE_FILE),
            &format!("{database}\n"),
        )
        .expect("write fixture");
        CppFixture {
            _scratch: root_tmp,
            directory: root.clone(),
            header_uri: file_uri(&header),
            main_uri: file_uri(&main),
            root,
        }
    }

    #[test]
    fn clangd_reports_diagnostic_and_definition_for_generated_sources() {
        let clang = dx_testing::env_file("DX_LSP_CLANG");
        let clangd = dx_testing::env_file("DX_LSP_CLANGD");
        let fixture = stage_cpp("lsp-clangd", &clang);
        let vars = scoped_env(&fixture.root).expect("scoped env");
        let _context = require_context(&fixture.directory, cc_context::DATABASE_FILE)
            .expect("generated context exists");
        let dir_arg = format!("--compile-commands-dir={}", fixture.directory.display());
        let mut session =
            Session::spawn(&clangd, &[dir_arg.as_str()], &vars).expect("clangd starts");
        let deadline = Instant::now() + dx_test_wait::time_left();
        session
            .initialize(&file_uri(&fixture.directory), "clangd initialize", deadline)
            .expect("clangd initializes");
        session
            .notify(
                "textDocument/didOpen",
                serde_json::json!({
                    "textDocument": {
                        "uri": fixture.main_uri,
                        "languageId": "cpp",
                        "version": 1i32,
                        "text": CPP_MAIN,
                    },
                }),
            )
            .expect("clangd opens the fixture");
        let diagnostics = session
            .wait_diagnostics(&fixture.main_uri, "clangd diagnostics", deadline)
            .expect("clangd publishes the semantic diagnostic");
        let items = diagnostics.as_array().expect("diagnostics array");
        let offset = CPP_MAIN
            .find("unknown_identifier")
            .expect("fixture holds the error");
        let (error_line, _) =
            offset_to_position(CPP_MAIN, offset).expect("error offset is in the fixture");
        let hit = items
            .iter()
            .find(|item| {
                item.get("code") == Some(&serde_json::json!("undeclared_var_use"))
                    && item
                        .get("message")
                        .and_then(serde_json::Value::as_str)
                        .is_some_and(|message| message.contains("unknown_identifier"))
            })
            .unwrap_or_else(|| panic!("undeclared identifier diagnostic, saw {diagnostics}"));
        assert_eq!(
            hit.pointer("/range/start/line"),
            Some(&serde_json::json!(error_line)),
            "diagnostic lands on the error line"
        );
        let result = definition_uri(
            &mut session,
            &fixture.main_uri,
            CPP_MAIN,
            "generated_helper(21)",
            "clangd definition",
            deadline,
        )
        .expect("clangd answers definition");
        let target =
            first_location(&result, "generated helper definition").expect("definition location");
        let target_uri = target
            .get("uri")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_else(|| panic!("definition uri, saw {target}"));
        assert!(
            same_file_uri(target_uri, &fixture.header_uri),
            "definition lands in the generated header {}, saw {target_uri}",
            fixture.header_uri
        );
        session.shutdown().expect("clangd exits cleanly");
    }

    #[test]
    fn clangd_missing_context_is_explicit() {
        let empty_tmp = dx_test_scratch::tempdir("lsp-clangd-empty");
        let empty = empty_tmp.path().to_path_buf();
        let err = require_context(&empty, cc_context::DATABASE_FILE)
            .expect_err("missing context must fail");
        assert!(matches!(err, Error::MissingContext(_)), "unexpected {err}");
        let bare_tmp = dx_test_scratch::tempdir("lsp-clangd-bare-tree");
        let bare = bare_tmp.path().to_path_buf();
        let main = bare.join("main.cc");
        write_text(&main, CPP_MAIN).expect("write fixture");
        let main_uri = file_uri(&main);
        let vars = scoped_env(&bare).expect("scoped env");
        let clangd = dx_testing::env_file("DX_LSP_CLANGD");
        let dir_arg = format!("--compile-commands-dir={}", empty.display());
        let mut session =
            Session::spawn(&clangd, &[dir_arg.as_str()], &vars).expect("clangd starts");
        let deadline = Instant::now() + dx_test_wait::time_left();
        session
            .initialize(&file_uri(&bare), "clangd initialize", deadline)
            .expect("clangd initializes");
        session
            .notify(
                "textDocument/didOpen",
                serde_json::json!({
                    "textDocument": {
                        "uri": main_uri,
                        "languageId": "cpp",
                        "version": 1i32,
                        "text": CPP_MAIN,
                    },
                }),
            )
            .expect("clangd opens the fixture");
        let result = definition_uri(
            &mut session,
            &main_uri,
            CPP_MAIN,
            "generated_helper(21)",
            "clangd definition without context",
            deadline,
        )
        .expect("clangd answers definition");
        assert_eq!(
            result,
            serde_json::json!([]),
            "without the generated context the cross-file fact vanishes"
        );
        session.shutdown().expect("clangd exits cleanly");
    }

    #[test]
    fn clangd_reports_server_errors_and_quiet_waits_time_out() {
        let root_tmp = dx_test_scratch::tempdir("lsp-clangd-errors");
        let root = root_tmp.path().to_path_buf();
        let never_opened = file_uri(&root.join("never-opened-dx-probe.cc"));
        let vars = scoped_env(&root).expect("scoped env");
        let clangd = dx_testing::env_file("DX_LSP_CLANGD");
        let mut session = Session::spawn(&clangd, &[], &vars).expect("clangd starts");
        let deadline = Instant::now() + dx_test_wait::time_left();
        session
            .initialize(&file_uri(&root), "clangd initialize", deadline)
            .expect("clangd initializes");
        let id = session
            .request("workspace/dxProbeDoesNotExist", serde_json::json!({}))
            .expect("request sends");
        let response = session
            .wait_response(id, "unknown method answer", deadline)
            .expect("server answers unknown method");
        let err = ok_result(&response).expect_err("unknown method must fail");
        assert!(matches!(err, Error::Server(-32601, _)), "unexpected {err}");
        let unopened_id = session
            .request(
                "textDocument/definition",
                serde_json::json!({
                    "textDocument": {"uri": never_opened},
                    "position": {"line": 0i32, "character": 0i32},
                }),
            )
            .expect("request sends");
        let unopened = session
            .wait_response(unopened_id, "unopened file answer", deadline)
            .expect("server answers wrong target");
        let unopened_err = ok_result(&unopened).expect_err("unopened file must fail");
        assert!(
            matches!(unopened_err, Error::Server(_, _)),
            "unexpected {unopened_err}"
        );
        let quiet = Instant::now() + Duration::from_millis(200);
        let quiet_err = session
            .wait_diagnostics(&never_opened, "quiet diagnostics", quiet)
            .expect_err("quiet server must time out");
        assert!(
            matches!(quiet_err, Error::Timeout(_)),
            "unexpected {quiet_err}"
        );
        session.shutdown().expect("clangd exits cleanly");
    }
}
