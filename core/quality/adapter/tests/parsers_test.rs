#[cfg(test)]
mod tests {
    use std::path::Path;

    use quality_adapter::parsers::{
        actionlint, ansible_lint, avro, bicep, buf, buildifier, capnp, cfn_lint, checkmake,
        clang_format, clang_syntax, clang_tidy, cmakelint, container_structure_test, credo,
        csharpier, cue, dart_analyze, dart_format, deadnix, detekt, dialyzer, elixirc, elvis, erlc,
        erlfmt, fantomas, flang, flatc, fortitude, fsc, fsharplint, gersemi, ghc, go_analysis,
        gofumpt, google_java_format, hadolint, helm, hlint, jsonnet_lint, jsonnetfmt,
        jvm_diagnostics, jvm_unused_deps, keep_sorted, ktfmt, kubeconform, ldc, mbake, mix_format,
        modfmt, msvc_syntax, nixfmt, nvcc_syntax, ocaml_compile, opa, ormolu, pkl, pkl_lsp, pmd,
        qmlformat, qmllint, redocly, regal, roslyn, rust, rust_unused_deps, rustfmt, sarif,
        scalafix, scalafmt, spotbugs, sqlfluff, staticcheck, swift_format, swift_lint, swiftc,
        swiftlint, terraform, terraform_validate, tflint, thrift, topiary, trivy_config,
        trivy_image_config, weeder, zanuda, zig_ast_check, zig_compile, zig_fmt, zizmor,
    };
    use quality_adapter::{PlaceError, place_finding};
    use quality_finding::ColumnEncoding;
    use quality_finding::common::{FileFinding, ParseError};
    use quality_parsers_markup::{
        asciidoctor, biome, chktex, djlint, docstrfmt, eslint, gplint, latexindent, lychee,
        markdown, notebook_outputs, prettier, remark, stylelint, taplo, tinymist, tombi, tsc,
        typos, typstyle, vale, xml_check, yamlfmt, yamllint,
    };
    use quality_parsers_scripting::{
        jet, julia_format, julialint, luals, perlcritic, perltidy, phpcs, phpstan,
        psscriptanalyzer, pydoclint, rubocop, ruff, selene, shellcheck, shfmt, sorbet, stylua, ty,
    };

    const FUZZ_FILES: &[&str] = &[
        "/s/a.ts",
        "/s/a.java",
        "/s/a.js",
        "/s/a.bzl",
        "/s/x.toml",
        "/s/x.rs",
        "/s/a.py",
        "/s/x.proto",
        "/s/Hello.java",
        "/s/dirty.toml",
        "/s/a.c",
        "/s/a.cc",
        "/s/a.h",
        "/s/a.cs",
        "/s/a.fs",
        "/s/a.go",
        "/s/a.scala",
        "/s/a.kt",
        "/s/a.kts",
        "/s/a.rb",
        "/s/a.ex",
        "/s/a.exs",
        "/s/a.sh",
        "/s/a.ps1",
        "/s/a.qml",
        "/s/a.yaml",
        "/s/a.yml",
        "/s/a.tf",
        "/s/a.cue",
        "/s/a.libsonnet",
        "/s/a.pkl",
        "/s/a.css",
        "/s/a.html",
        "/s/a.txt",
        "/s/a.pp",
        "/s/a.mdx",
        "/s/a.fbs",
    ];

    const FUZZ_SEEDS: &[&[u8]] = &[
        b"",
        b"{}\n",
        b"[]\n",
        b"null\n",
        b"not json",
        b"/s/a.ts(1,1): error TS1234: msg\n",
        br#"{"version":"2.1.0","runs":[]}"#,
        br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"T"}},"results":[{"ruleId":"r","level":"error","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/a.java"},"region":{"startLine":1,"startColumn":1}}}]}]}]}"#,
        br#"[{"filePath":"/s/a.js","messages":[{"ruleId":"x","severity":2,"message":"m","line":1,"column":1}]}]"#,
        br#"{"success":false,"files":[{"filename":"/s/a.bzl","formatted":false,"valid":true,"warnings":[]}]}"#,
        br#"{"path":"/s/x.proto","start_line":1,"start_column":1,"type":"T","message":"m"}"#,
        br#"{"diagnostics":[{"severity":"error","message":"m","category":"c","location":{"path":"/s/a.js","start":{"line":1,"column":1},"end":{"line":1,"column":2}}}],"command":"lint"}"#,
        br#"{"files":[{"path":"/s/a.fs","status":"needs-formatting"}]}"#,
        br#"[{"type":"error","symbol":"s","message":"m","message-id":"E1","line":1,"column":0,"path":"/s/a.py"}]"#,
        br#"{"files":[{"path":"/s/a.rb","offenses":[{"message":"m","severity":"convention","cop_name":"c","location":{"line":1,"column":1}}]}]}"#,
        br#"[{"code":"S1000","severity":"warning","location":{"file":"/s/a.go","line":1,"column":1},"message":"m"}]"#,
        br#"[{"source":"/s/a.css","warnings":[{"line":1,"column":2,"rule":"r","text":"m","severity":"error"}]}]"#,
        br#"[{"file":"/s/a.mdx","formatted":false}]"#,
        b"/s/a.mdx:5:1: Expected a closing tag\n",
        br#"{"diagnostics":[{"file":"/s/a.qml","line":1,"message":"m"}]}"#,
        br#"{"path":"/s/a.scala","line":1,"column":1,"rule":"r","message":"m","severity":"error"}"#,
        b"path:1:1: E100 message\n",
        b"\nerror:\n  /s/a.fbs:1: 19: error: msg\n\n",
        b"\nerror:\n  /s/a.fbs(1, 19): error: msg\n",
        b"/s/o/a_generated.h: \\\n /s/a.fbs\n",
        b"error: bad\n  \xe2\x94\x8c\xe2\x94\x80 /s/x.toml:1:5\n",
        b"Diff in /s/x.rs:1:\n-fn  main(){}\n+fn main() {}\n",
        b"--- a/x.py\n+++ b/x.py\n@@ -1 +1 @@\n-a\n+b\n",
        b"--- /dev/null\n+++ b/x.py\n@@ -0,0 +1 @@\n+a\n",
        b"/s/a.c:4:3: warning: msg [readability-else-after-return]\n",
        b"/s/a.c:4:3: note: msg\n",
        b"/s/a.go:10:5: unchecked error\n",
        b"/s/a.bzl:3: out of order\n",
        b"/s/a.py:1:1: E501 line too long\n",
        b"/s/a.py:1:1: C901 too complex\n",
        b"/s/a.yaml:3:1: msg here\n",
        b"/s/a.sh:1:1: msg here\n",
        b"/s/a.ps1:1:1: [Rule.Name] msg\n",
        b"/s/a.py\n    4: DOC101: msg\n",
        b"/s/a.py\n",
        b"/s/Hello.java:3: error: [DeadException] msg\n1 error\n",
        b"/s/a.c\n",
        b"./a.cs\n",
        b"<results version=\"2\"><errors><error id=\"a\" severity=\"error\" msg=\"m\"><location file=\"/s/a.c\" line=\"1\"/></error></errors></results>",
        b"<results version=\"2\"></results>",
        b"{\n",
        b"\xff\xfe\x00",
    ];

    const FUZZ_PARSERS: &[(&str, FuzzFn)] = &[
        ("prettier_check", fuzz_prettier_check),
        ("dart_format", fuzz_dart_format),
        ("markdown_findings", fuzz_markdown_findings),
        ("notebook_outputs", fuzz_notebook_outputs),
        ("jvm_unused_dependencies", fuzz_jvm_unused_dependencies),
        ("jvm_missing_dependencies", fuzz_jvm_missing_dependencies),
        (
            "scalac_unused_dependencies",
            fuzz_scalac_unused_dependencies,
        ),
        (
            "scalac_missing_dependencies",
            fuzz_scalac_missing_dependencies,
        ),
        ("rust_unused_dependencies", fuzz_rust_unused_dependencies),
        ("biome_lint", fuzz_biome_lint),
        ("biome_format", fuzz_biome_format),
        ("buf_lint", fuzz_buf_lint),
        ("buf_format", fuzz_buf_format),
        ("checkmake", fuzz_checkmake),
        ("gersemi", fuzz_gersemi),
        ("cmakelint", fuzz_cmakelint),
        ("tflint", fuzz_tflint),
        ("trivy_config", fuzz_trivy_config),
        ("container_structure_test", fuzz_container_structure_test),
        ("trivy_image_config", fuzz_trivy_image_config),
        ("thrift", fuzz_thrift),
        ("avro", fuzz_avro),
        ("topiary", fuzz_topiary),
        ("clang_format", fuzz_clang_format),
        ("clang_syntax", fuzz_clang_syntax),
        ("clang_tidy", fuzz_clang_tidy),
        ("csharpier", fuzz_csharpier),
        ("credo", fuzz_credo),
        ("cue", fuzz_cue),
        ("cue_vet", fuzz_cue_vet),
        ("deadnix", fuzz_deadnix),
        ("detekt", fuzz_detekt),
        ("djlint", fuzz_djlint),
        ("djlint_format", fuzz_djlint_format),
        ("dialyzer", fuzz_dialyzer),
        ("flang", fuzz_flang),
        ("ghc", fuzz_ghc),
        ("ldc", fuzz_ldc),
        ("erlc", fuzz_erlc),
        ("elixirc", fuzz_elixirc),
        ("elvis", fuzz_elvis),
        ("erlfmt", fuzz_erlfmt),
        ("go_analysis", fuzz_go_analysis),
        ("gotype", fuzz_gotype),
        ("eslint", fuzz_eslint),
        ("fantomas", fuzz_fantomas),
        ("flatc", fuzz_flatc),
        ("fortitude", fuzz_fortitude),
        ("fsc", fuzz_fsc),
        ("fsharplint", fuzz_fsharplint),
        ("gofumpt", fuzz_gofumpt),
        ("google_java_format", fuzz_google_java_format),
        ("graphql_eslint", fuzz_graphql_eslint),
        ("gplint", fuzz_gplint),
        ("actionlint", fuzz_actionlint),
        ("zizmor", fuzz_zizmor),
        ("hadolint", fuzz_hadolint),
        ("helm", fuzz_helm),
        ("hlint", fuzz_hlint),
        ("weeder", fuzz_weeder),
        ("jet", fuzz_jet),
        ("jsonnet_lint", fuzz_jsonnet_lint),
        ("jsonnetfmt", fuzz_jsonnetfmt),
        ("dart", fuzz_dart_format),
        ("dart_analyze", fuzz_dart_analyze),
        ("julia_format", fuzz_julia_format),
        ("julialint", fuzz_julialint),
        ("keep_sorted", fuzz_keep_sorted),
        ("keep_sorted_lint", fuzz_keep_sorted_lint),
        ("ansible_lint", fuzz_ansible_lint),
        ("capnp", fuzz_capnp),
        ("cfn_lint", fuzz_cfn_lint),
        ("kubeconform", fuzz_kubeconform),
        ("asciidoctor", fuzz_asciidoctor),
        ("chktex", fuzz_chktex),
        ("latexindent", fuzz_latexindent),
        ("docstrfmt", fuzz_docstrfmt),
        ("mbake", fuzz_mbake),
        ("ktfmt", fuzz_ktfmt),
        ("luals", fuzz_luals),
        ("lychee", fuzz_lychee),
        ("parse_markdown_findings", fuzz_markdown_findings),
        ("parse_notebook_outputs", fuzz_notebook_outputs),
        ("mix_format", fuzz_mix_format),
        ("modfmt", fuzz_modfmt),
        ("nixfmt", fuzz_nixfmt),
        ("msvc_syntax", fuzz_msvc_syntax),
        ("nvcc_syntax", fuzz_nvcc_syntax),
        ("ormolu", fuzz_ormolu),
        ("bicep_lint", fuzz_bicep_lint),
        ("bicep_format", fuzz_bicep_format),
        ("ocaml_compile", fuzz_ocaml_compile),
        ("opa_fmt", fuzz_opa_fmt),
        ("opa_check", fuzz_opa_check),
        ("perlcritic", fuzz_perlcritic),
        ("perltidy", fuzz_perltidy),
        ("pkl", fuzz_pkl),
        ("pkl_eval", fuzz_pkl_eval),
        ("pkl_lsp", fuzz_pkl_lsp),
        ("phpcs", fuzz_phpcs),
        ("phpstan", fuzz_phpstan),
        ("pmd", fuzz_pmd),
        ("parse_prettier_check", fuzz_prettier_check),
        ("psscriptanalyzer", fuzz_psscriptanalyzer),
        ("psscriptanalyzer_format", fuzz_psscriptanalyzer_format),
        ("pydoclint", fuzz_pydoclint),
        ("qmlformat", fuzz_qmlformat),
        ("qmllint", fuzz_qmllint),
        ("redocly", fuzz_redocly),
        ("regal", fuzz_regal),
        ("remark", fuzz_remark),
        ("csc", fuzz_csc),
        ("jvm_diagnostics", fuzz_jvm_diagnostics),
        ("roslyn", fuzz_roslyn),
        ("rubocop", fuzz_rubocop),
        ("ruff", fuzz_ruff),
        ("ruff_format", fuzz_ruff_format),
        ("clippy", fuzz_clippy),
        ("rustc", fuzz_rustc),
        ("buildifier", fuzz_buildifier),
        ("rustfmt", fuzz_rustfmt),
        ("sarif", fuzz_sarif),
        ("scalafix", fuzz_scalafix),
        ("scalafmt", fuzz_scalafmt),
        ("selene", fuzz_selene),
        ("shellcheck", fuzz_shellcheck),
        ("shfmt", fuzz_shfmt),
        ("sorbet", fuzz_sorbet),
        ("spotbugs", fuzz_spotbugs),
        ("sqlfluff", fuzz_sqlfluff),
        ("staticcheck", fuzz_staticcheck),
        ("stylelint", fuzz_stylelint),
        ("stylua", fuzz_stylua),
        ("swift_format", fuzz_swift_format),
        ("swift_lint", fuzz_swift_lint),
        ("swiftc", fuzz_swiftc),
        ("swiftlint", fuzz_swiftlint),
        ("taplo_lint", fuzz_taplo_lint),
        ("taplo_format_check", fuzz_taplo_format_check),
        ("terraform", fuzz_terraform),
        ("terraform_init", fuzz_terraform_init),
        ("terraform_validate", fuzz_terraform_validate),
        ("tinymist", fuzz_tinymist),
        ("tombi", fuzz_tombi),
        ("tsc", fuzz_tsc),
        ("ty", fuzz_ty),
        ("typos", fuzz_typos),
        ("typstyle", fuzz_typstyle),
        ("vale", fuzz_vale),
        ("xml_check", fuzz_xml_check),
        ("yamlfmt", fuzz_yamlfmt),
        ("yamllint", fuzz_yamllint),
        ("zanuda", fuzz_zanuda),
        ("zig_ast_check", fuzz_zig_ast_check),
        ("zig_compile", fuzz_zig_compile),
        ("zig_fmt", fuzz_zig_fmt),
    ];

    type FuzzFn = fn(&[u8], Option<i32>, &[&str]) -> Result<Vec<FileFinding>, ParseError>;

    #[test]
    fn every_sarif_consumer_rejects_a_failed_invocation() {
        let failed = br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"t"}},"results":[],"invocations":[{"executionSuccessful":false,"toolConfigurationNotifications":[{"level":"error","message":{"text":"missing class"}}]}]}]}"#;
        let files = ["/s/a.java"];
        let results = [
            pmd::parse_pmd(failed, Some(0i32), &files),
            spotbugs::parse_spotbugs(failed, Some(0i32), &files),
            roslyn::parse_roslyn(failed, Some(0i32), &files),
        ];
        for result in results {
            let err = result.expect_err("incomplete");
            let message = err.to_string();
            let ParseError::Incomplete { detail, tool } = err else {
                panic!("{message}");
            };
            assert!(detail.contains("missing class"), "{tool}: {detail}");
        }
    }

    #[test]
    fn a_range_that_ends_before_it_starts_is_an_error() {
        let range = r#""range":{"filename":"a.tf","start":{"line":3,"column":5},"end":{"line":3,"column":2}}"#;
        let tflint_report = format!(
            r#"{{"issues":[{{"rule":{{"name":"r","severity":"warning"}},"message":"m",{range}}}],"errors":[]}}"#
        );
        let validate_report = format!(
            r#"{{"format_version":"1.0","valid":false,"error_count":1,"warning_count":0,"diagnostics":[{{"severity":"error","summary":"m","detail":"",{range}}}]}}"#
        );
        let deadnix_report = br#"{"file":"a.tf","results":[{"line":3,"column":5,"endColumn":2,"message":"Unused let binding: a"}]}"#;
        let trivy_report = br#"{"Results":[{"Target":"a.tf","Misconfigurations":[{"ID":"X","Title":"m","Severity":"LOW","CauseMetadata":{"StartLine":3,"EndLine":2}}]}]}"#;
        let files = ["a.tf"];
        for parsed in [
            tflint::parse_tflint(tflint_report.as_bytes(), Some(2i32), &files),
            terraform_validate::parse_terraform_validate(
                validate_report.as_bytes(),
                Some(1i32),
                Path::new(""),
                &files,
            ),
            deadnix::parse_deadnix(deadnix_report, b"", Some(1i32), &files),
            trivy_config::parse_trivy_source(trivy_report, b"", Some(0i32), "a.tf"),
        ] {
            let findings = parsed.expect("parsed");
            let finding = &findings.first().expect("a finding").finding;
            assert_eq!(
                place_finding(finding, "a.tf", "one\ntwo\nthree\n").expect_err("inverted"),
                PlaceError::InvertedRange,
                "{}",
                finding.tool_id
            );
        }
    }

    fn below(state: &mut u64, bound: usize) -> usize {
        let limit = u64::try_from(bound).expect("bound fits in u64");
        let value = xorshift(state)
            .checked_rem(limit)
            .expect("bound is not zero");
        usize::try_from(value).expect("value below a usize bound")
    }

    fn xorshift(state: &mut u64) -> u64 {
        let mut x = *state;
        x ^= x << 13u32;
        x ^= x >> 7u32;
        x ^= x << 17u32;
        *state = x;
        x
    }

    fn fuzz_biome_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        biome::parse_biome_lint(input, code, files)
    }

    fn fuzz_biome_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        biome::parse_biome_format(input, code, files)
    }

    fn fuzz_buf_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        buf::parse_buf_lint(input, code, files, &[])
    }

    fn fuzz_buf_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        buf::parse_buf_format(
            input,
            b"",
            code,
            input,
            files.first().copied().unwrap_or("x.proto"),
        )
    }

    fn fuzz_clang_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        clang_format::parse_clang_format(input, code, files)
    }

    fn fuzz_clang_syntax(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        clang_syntax::parse_clang_syntax(input, code, files)
    }

    fn fuzz_clang_tidy(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        clang_tidy::parse_clang_tidy(input, code, files)
    }

    fn fuzz_csharpier(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        csharpier::parse_csharpier(input, code, files)
    }

    fn fuzz_cue(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        cue::parse_cue(input, input, code, files, Path::new("/"))
    }

    fn fuzz_djlint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        djlint::parse_djlint(input, code, files)
    }

    fn fuzz_djlint_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        djlint::parse_djlint_format(input, code, files)
    }

    fn fuzz_go_analysis(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        go_analysis::parse_go_analysis("govet", input, code, files)
    }

    fn fuzz_gotype(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        go_analysis::parse_gotype("gotype", input, code, files)
    }

    fn fuzz_eslint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        eslint::parse_eslint(input, code, files)
    }

    fn fuzz_graphql_eslint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        eslint::parse_graphql_eslint(input, code, files)
    }

    fn fuzz_redocly(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let root = files.first().copied().unwrap_or("/scratch/openapi.yaml");
        redocly::parse_redocly(input, code, root, Path::new("/"), files)
    }

    fn fuzz_fantomas(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        fantomas::parse_fantomas(input, code, files, Path::new("/scratch"))
    }

    fn fuzz_flatc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let both = flatc::parse_flatc(input, input, code, files)?;
        Ok(both.findings)
    }

    fn fuzz_avro(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        avro::parse_avro(input, code, files)
    }

    fn fuzz_thrift(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let both = thrift::parse_thrift(input, input, code, files)?;
        Ok(both.findings)
    }

    fn fuzz_topiary(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        topiary::parse_topiary(input, code, files)
    }

    fn fuzz_fortitude(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        fortitude::parse_fortitude(input, code, files)
    }

    fn fuzz_fsc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        fsc::parse_fsc(input, code, files)
    }

    fn fuzz_fsharplint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        fsharplint::parse_fsharplint(input, code, files)
    }

    fn fuzz_gofumpt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        gofumpt::parse_gofumpt(input, code, files)
    }

    fn fuzz_google_java_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        google_java_format::parse_google_java_format(input, code, files)
    }

    fn fuzz_helm(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let values: Vec<(&str, &str)> = files.iter().map(|file| (*file, *file)).collect();
        let chart = helm::Chart {
            dir: "",
            files,
            values: &values,
        };
        drop(helm::split_rendered(input));
        let linted = helm::parse_helm_lint(input, input, code, &chart);
        drop(helm::parse_helm_template_error(
            input,
            &chart,
            linted.as_deref().unwrap_or_default(),
        ));
        linted
    }

    fn fuzz_jet(
        input: &[u8],
        _code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        jet::parse_jet(input, files)
    }

    fn fuzz_julialint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        julialint::parse_julialint(input, code, files)
    }

    fn fuzz_jsonnet_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        jsonnet_lint::parse_jsonnet_lint(input, input, code, files)
    }

    fn fuzz_jsonnetfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        jsonnetfmt::parse_jsonnetfmt(input, input, code, files)
    }

    fn fuzz_keep_sorted(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        keep_sorted::parse_keep_sorted(input, code, files)
    }

    fn fuzz_keep_sorted_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        keep_sorted::parse_keep_sorted_lint(input, code, files)
    }

    fn fuzz_ktfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        ktfmt::parse_ktfmt(input, code, files)
    }

    fn fuzz_lychee(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        lychee::parse_lychee(input, input, code, files)
    }

    fn fuzz_luals(
        input: &[u8],
        _code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        luals::parse_luals(input, files)
    }

    fn fuzz_markdown_findings(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        markdown::parse_markdown_findings(input, code, files)
    }

    fn fuzz_notebook_outputs(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        notebook_outputs::parse_notebook_outputs(input, code, files)
    }

    fn fuzz_modfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        modfmt::parse_modfmt(input, code, files)
    }

    fn fuzz_nixfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        nixfmt::parse_nixfmt(input, input, code, files)
    }

    fn fuzz_msvc_syntax(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        msvc_syntax::parse_msvc_syntax(input, code, files)
    }

    fn fuzz_nvcc_syntax(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        nvcc_syntax::parse_nvcc_syntax(input, code, files)
    }

    fn fuzz_ormolu(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        ormolu::parse_ormolu(input, input, code, files)
    }

    fn fuzz_cue_vet(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let first = files.first().copied().unwrap_or_default();
        let vetted = cue::VetFiles {
            known: files,
            module: first,
            owned: files,
            package: first,
        };
        cue::parse_cue_vet(input, input, code, &vetted, Path::new("/"))
    }

    fn fuzz_bicep_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        bicep::parse_bicep_lint(input, code, files)
    }

    fn fuzz_bicep_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        bicep::parse_bicep_format(
            input,
            b"",
            code,
            input,
            files.first().copied().unwrap_or(""),
        )
    }

    fn fuzz_ocaml_compile(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        ocaml_compile::parse_ocaml_compile(input, code, files)
    }

    fn fuzz_opa_fmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        opa::parse_opa_fmt(
            input,
            input,
            code,
            input,
            files.first().copied().unwrap_or(""),
        )
    }

    fn fuzz_opa_check(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        opa::parse_opa_check(input, input, code, files)
    }

    fn fuzz_perlcritic(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        perlcritic::parse_perlcritic(input, code, files)
    }

    fn fuzz_perltidy(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        perltidy::parse_perltidy(
            input,
            input,
            code,
            input,
            files.first().copied().unwrap_or(""),
        )
    }

    fn fuzz_pkl_eval(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let module = files.first().copied().unwrap_or("");
        pkl::parse_pkl_eval(input, input, code, module, files)
    }

    fn fuzz_pkl_lsp(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        pkl_lsp::parse_pkl_lsp(input, code, files)
    }

    fn fuzz_pkl(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        pkl::parse_pkl(input, input, code, files)
    }

    fn fuzz_phpcs(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        phpcs::parse_phpcs(input, code, files)
    }

    fn fuzz_phpstan(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        phpstan::parse_phpstan(input, code, files)
    }

    fn fuzz_pmd(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        pmd::parse_pmd(input, code, files)
    }

    fn fuzz_prettier_check(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        prettier::parse_prettier_check_with_sources(input, code, files, |_| None)
    }

    fn fuzz_psscriptanalyzer(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        psscriptanalyzer::parse_psscriptanalyzer(input, code, files)
    }

    fn fuzz_psscriptanalyzer_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        psscriptanalyzer::parse_psscriptanalyzer_format(input, code, files)
    }

    fn fuzz_pydoclint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        pydoclint::parse_pydoclint(input, code, files)
    }

    fn fuzz_qmlformat(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        qmlformat::parse_qmlformat(input, code, b"", files.first().copied().unwrap_or(""))
    }

    fn fuzz_detekt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        detekt::parse_detekt(input, code, files)
    }

    fn fuzz_credo(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        credo::parse_credo(input, b"dx-credo: {\"invalid\":[]}\n", code, files)
    }

    fn fuzz_elvis(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        elvis::parse_elvis(input, b"", code, files)
    }

    fn fuzz_flang(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        flang::parse_flang(input, code, files)
    }

    fn fuzz_ghc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        ghc::parse_ghc(input, code, files)
    }

    fn fuzz_erlc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        erlc::parse_erlc(input, code, files)
    }

    fn fuzz_elixirc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        elixirc::parse_elixirc(input, code, files)
    }

    fn fuzz_ldc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        ldc::parse_ldc(input, code, files)
    }

    fn fuzz_dialyzer(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        dialyzer::parse_dialyzer(input, code, files)
    }

    fn fuzz_erlfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        erlfmt::parse_erlfmt(b"", input, code, files)
    }

    fn fuzz_mix_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        mix_format::parse_mix_format(b"", input, code, files, Path::new("/"))
    }

    fn fuzz_dart_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        dart_format::parse_dart_format(input, input, code, files)
    }

    fn fuzz_dart_analyze(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        dart_analyze::parse_dart_analyze(
            input,
            code,
            files,
            "/s/analysis_options.yaml",
            dart_analyze::DartAnalyzeView::Lint,
        )
    }

    fn fuzz_julia_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        julia_format::parse_julia_format(input, input, code, files)
    }

    fn fuzz_zanuda(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        zanuda::parse_zanuda(input, input, code, files)
    }

    fn fuzz_zig_compile(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        zig_compile::parse_zig_compile(input, code, files)
    }

    fn fuzz_zig_ast_check(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        zig_ast_check::parse_zig_ast_check(input, input, code, files)
    }

    fn fuzz_swift_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        swift_format::parse_swift_format(
            input,
            input,
            code,
            input,
            files.first().copied().unwrap_or(""),
        )
    }

    fn fuzz_swiftc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        swiftc::parse_swiftc(input, code, files)
    }

    fn fuzz_swift_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        swift_lint::parse_swift_lint(input, input, code, files)
    }

    fn fuzz_swiftlint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        swiftlint::parse_swiftlint(input, b"", code, files)
    }

    fn fuzz_zig_fmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        zig_fmt::parse_zig_fmt(input, input, code, files)
    }

    fn fuzz_qmllint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let lint = qmllint::parse_qmllint(input, code, files, qmllint::QmllintView::Lint);
        let types = qmllint::parse_qmllint(input, code, files, qmllint::QmllintView::Typecheck);
        let mut found = lint?;
        found.extend(types?);
        Ok(found)
    }

    fn fuzz_csc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        roslyn::parse_csc(input, code, files)
    }

    fn fuzz_jvm_diagnostics(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        jvm_diagnostics::parse_jvm_diagnostics("javac", input, code, files)
    }

    fn fuzz_roslyn(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        roslyn::parse_roslyn(input, code, files)
    }

    fn fuzz_deadnix(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        deadnix::parse_deadnix(input, input, code, files)
    }

    fn fuzz_ansible_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        ansible_lint::parse_ansible_lint(input, input, code, files)
    }

    fn fuzz_capnp(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        capnp::parse_capnp(input, code, files)
    }

    fn fuzz_cfn_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        cfn_lint::parse_cfn_lint(input, input, code, files)
    }

    fn fuzz_kubeconform(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let targets: Vec<kubeconform::KubeconformTarget<'_>> = files
            .iter()
            .map(|file| kubeconform::KubeconformTarget {
                reported: file,
                file,
                documents: &[],
            })
            .collect();
        kubeconform::parse_kubeconform(input, input, code, &targets)
    }

    fn fuzz_checkmake(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        checkmake::parse_checkmake(input, input, code, files, None)
    }

    fn fuzz_cmakelint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        cmakelint::parse_cmakelint(input, input, code, files)
    }

    fn fuzz_gplint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        gplint::parse_gplint(input, code, files)
    }

    fn fuzz_docstrfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        docstrfmt::parse_docstrfmt(input, input, code, files)
    }

    fn fuzz_mbake(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        mbake::parse_mbake(input, input, code, files)
    }

    fn fuzz_gersemi(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        gersemi::parse_gersemi(input, input, code, files)
    }

    fn fuzz_trivy_config(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let file = files.first().copied().unwrap_or("Dockerfile");
        trivy_config::parse_trivy_source(input, input, code, file)
    }

    fn fuzz_container_structure_test(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let file = files.first().copied().unwrap_or("BUILD.bazel");
        container_structure_test::parse_container_structure_test(input, input, code, "image", file)
    }

    fn fuzz_trivy_image_config(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        let file = files.first().copied().unwrap_or("BUILD.bazel");
        trivy_image_config::parse_trivy_image_config(input, input, code, "image", "image", file)
    }

    fn fuzz_tflint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        tflint::parse_tflint(input, code, files)
    }

    fn fuzz_actionlint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        actionlint::parse_actionlint(input, input, code, files, Path::new(""))
    }

    fn fuzz_zizmor(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        zizmor::parse_zizmor(input, input, code, files)
    }

    fn fuzz_hadolint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        hadolint::parse_hadolint(input, input, code, files)
    }

    fn fuzz_weeder(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        weeder::parse_weeder(input, input, code, files)
    }

    fn fuzz_hlint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        hlint::parse_hlint(input, input, code, files)
    }

    fn fuzz_rubocop(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        rubocop::parse_rubocop(input, input, code, files, Path::new(""))
    }

    fn fuzz_ruff(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        ruff::parse_ruff(input, code, files, &[])
    }

    fn fuzz_ruff_format(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        ruff::parse_ruff_format(input, code, files, &[])
    }

    fn fuzz_clippy(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        rust::parse_clippy(input, code, files)
    }

    fn fuzz_rustc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        rust::parse_rustc(input, code, files)
    }

    fn fuzz_buildifier(
        input: &[u8],
        _code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        buildifier::parse_buildifier(input, input, files)
    }

    fn fuzz_rustfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        rustfmt::parse_rustfmt(input, input, code, files)
    }

    fn fuzz_sarif(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        sarif::parse_sarif("fuzz", input, code, files, ColumnEncoding::Utf16)
    }

    fn fuzz_scalafix(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        scalafix::parse_scalafix(input, b"", code, files)
    }

    fn fuzz_scalafmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        scalafmt::parse_scalafmt(input, b"", code, files, Path::new("/"))
    }

    fn fuzz_shellcheck(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        shellcheck::parse_shellcheck(input, code, files)
    }

    fn fuzz_selene(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        selene::parse_selene(input, code, files)
    }

    fn fuzz_sorbet(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        sorbet::parse_sorbet(input, code, files)
    }

    fn fuzz_shfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        shfmt::parse_shfmt(input, b"", code, files)
    }

    fn fuzz_spotbugs(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        spotbugs::parse_spotbugs(input, code, files)
    }

    fn fuzz_sqlfluff(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        sqlfluff::parse_sqlfluff(input, input, code, files)
    }

    fn fuzz_staticcheck(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        staticcheck::parse_staticcheck(input, code, files)
    }

    fn fuzz_regal(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        regal::parse_regal(input, input, code, files)
    }

    fn fuzz_remark(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        remark::parse_remark(input, input, code, files)
    }

    fn fuzz_stylelint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        stylelint::parse_stylelint(input, code, files)
    }

    fn fuzz_stylua(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        stylua::parse_stylua(input, input, code, files)
    }

    fn fuzz_taplo_lint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        taplo::parse_taplo_lint(input, code, files)
    }

    fn fuzz_taplo_format_check(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        taplo::parse_taplo_format_check(input, code, files)
    }

    fn fuzz_terraform(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        terraform::parse_terraform(input, input, code, files, Path::new("/"))
    }

    fn fuzz_terraform_init(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        terraform_validate::parse_terraform_init(input, input, code, Path::new("/"), files)
    }

    fn fuzz_terraform_validate(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        terraform_validate::parse_terraform_validate(input, code, Path::new("/"), files)
    }

    fn fuzz_tsc(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        tsc::parse_tsc(input, code, files)
    }

    fn fuzz_ty(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        ty::parse_ty(input, code, files)
    }

    fn fuzz_chktex(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        chktex::parse_chktex(input, input, code, files)
    }

    fn fuzz_latexindent(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        latexindent::parse_latexindent(input, input, code, files)
    }

    fn fuzz_asciidoctor(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        asciidoctor::parse_asciidoctor(input, code, files[0])
    }

    fn fuzz_tinymist(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        tinymist::parse_tinymist(input, input, code, files)
    }

    fn fuzz_tombi(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        tombi::parse_tombi(input, input, code, files, Path::new("/"))
    }

    fn fuzz_typos(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        typos::parse_typos(input, code, files)
    }

    fn fuzz_typstyle(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        typstyle::parse_typstyle(input, input, code, files, Path::new("/"))
    }

    fn fuzz_vale(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        vale::parse_vale(input, code, files)
    }

    fn fuzz_xml_check(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        xml_check::parse_xml_check(input, code, files)
    }

    fn fuzz_yamlfmt(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        yamlfmt::parse_yamlfmt(input, code, files)
    }

    fn fuzz_yamllint(
        input: &[u8],
        code: Option<i32>,
        files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        yamllint::parse_yamllint(input, code, files)
    }

    fn fuzz_jvm_unused_dependencies(
        input: &[u8],
        _code: Option<i32>,
        _files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        jvm_unused_deps::parse_unused_dependencies("javac", input, input).map(|_| Vec::new())
    }

    fn jdeps_entry(path: &str, kind: u8) -> Vec<u8> {
        let mut inner = vec![0x0a, u8::try_from(path.len()).unwrap()];
        inner.extend_from_slice(path.as_bytes());
        inner.extend_from_slice(&[0x10, kind]);
        let mut entry = vec![0x0a, u8::try_from(inner.len()).unwrap()];
        entry.extend(inner);
        entry
    }

    #[test]
    fn missing_dependencies_ignore_jars_javac_only_loaded_implicitly() {
        let map = concat!(
            "{\"label\":\"//a:cli\",\"package\":\"a\",\"target\":\"cli\"}\n",
            "{\"jar\":\"out/annotations.jar\",\"label\":\"@m//:annotations\"}\n",
            "{\"jar\":\"out/gson.jar\",\"label\":\"@m//:gson\"}\n",
        );
        let mut jdeps = jdeps_entry("out/annotations.jar", 1);
        jdeps.extend(jdeps_entry("out/gson.jar", 0));
        let missing =
            jvm_unused_deps::parse_missing_dependencies("javac", map.as_bytes(), &jdeps).unwrap();
        let labels: Vec<&str> = missing.iter().map(|dep| dep.label.as_str()).collect();
        assert_eq!(labels, ["@m//:gson"]);
    }

    fn fuzz_jvm_missing_dependencies(
        input: &[u8],
        _code: Option<i32>,
        _files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        jvm_unused_deps::parse_missing_dependencies("javac", input, input).map(|_| Vec::new())
    }

    fn fuzz_scalac_unused_dependencies(
        input: &[u8],
        _code: Option<i32>,
        _files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        jvm_unused_deps::parse_scalac_unused_dependencies(input, input).map(|_| Vec::new())
    }

    fn fuzz_scalac_missing_dependencies(
        input: &[u8],
        _code: Option<i32>,
        _files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        jvm_unused_deps::parse_scalac_missing_dependencies(input, input).map(|_| Vec::new())
    }

    fn fuzz_rust_unused_dependencies(
        input: &[u8],
        _code: Option<i32>,
        _files: &[&str],
    ) -> Result<Vec<FileFinding>, ParseError> {
        rust_unused_deps::parse_unused_dependencies(input).map(|_| Vec::new())
    }

    #[test]
    fn fuzz_parsers_never_panic_on_arbitrary_bytes() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        for seed in FUZZ_SEEDS.iter().cycle().take(200) {
            let mut input = seed.to_vec();
            match below(&mut state, 3) {
                0 => {
                    let keep = below(&mut state, input.len() + 1);
                    input.truncate(keep);
                }
                1 => {
                    if !input.is_empty() {
                        let at = below(&mut state, input.len());
                        input[at] ^=
                            u8::try_from(xorshift(&mut state) & 0xFF).expect("masked to a byte");
                    }
                }
                _ => {
                    let extra = below(&mut state, 32);
                    for _ in 0..extra {
                        input.push(
                            u8::try_from(xorshift(&mut state) & 0xFF).expect("masked to a byte"),
                        );
                    }
                }
            }
            for pair in FUZZ_PARSERS {
                let name = &pair.0;
                let parse = &pair.1;
                for code in [None, Some(0i32), Some(1i32), Some(2i32)] {
                    if let Err(error) = parse(&input, code, FUZZ_FILES) {
                        assert!(
                            !error.to_string().is_empty(),
                            "{name} produced an empty error for {input:?}"
                        );
                    }
                }
            }
        }
    }
}
