#[cfg(test)]
mod tests {
    use std::path::Path;

    use quality_adapter::parsers::{
        actionlint, ansible_lint, avro, bicep, buf, buildifier, capnp, cfn_lint, checkmake,
        clang_format, clang_syntax, clang_tidy, cmakelint, container_structure_test, credo,
        csharpier, cue, dart_analyze, dart_format, deadnix, detekt, dialyzer, dscanner, elixirc,
        elvis, erlc, erlfmt, fantomas, flang, flatc, fortitude, fsc, fsharplint, gersemi, ghc,
        go_analysis, gofumpt, google_java_format, hadolint, helm, hlint, jsonnet_lint, jsonnetfmt,
        jvm_diagnostics, jvm_unused_deps, keep_sorted, ktfmt, kubeconform, ldc, mbake, mix_format,
        modfmt, msvc_syntax, nixfmt, nvcc_syntax, ocaml_compile, opa, ormolu, perlc, pkl, pkl_lsp,
        pmd, qmlformat, qmllint, redocly, regal, roslyn, rust, rust_unused_deps, rustfmt, sarif,
        scalafix, scalafmt, spotbugs, sqlfluff, staticcheck, swift_format, swift_lint, swiftc,
        swiftlint, terraform, terraform_validate, tflint, thrift, topiary, trivy_config,
        trivy_image_config, weeder, zanuda, zig_ast_check, zig_compile, zig_fmt, zizmor,
    };
    use quality_adapter::{PlaceError, place_finding};
    use quality_finding::common::{FileFinding, ParseError};
    use quality_finding::{ColumnEncoding, ToolSeverity};
    use quality_parsers_markup::{
        asciidoctor, biome, chktex, djlint, docstrfmt, eslint, gplint, latexindent, lychee,
        markdown, notebook_outputs, prettier, remark, schema_check, stylelint, taplo, tinymist,
        tombi, tsc, typos, typstyle, vale, xml_check, yamlfmt, yamllint,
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

    const ANALYZER_RESULT: &[u8] = br#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"T"}},"results":[{"ruleId":"r","level":"error","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/a.java"},"region":{"startLine":1,"startColumn":1}}}]}]}]}"#;
    const DEPENDENCY_WARNING: &[u8] = b"path:1:1: E100 message\n";

    const FUZZ_SEEDS: &[&[u8]] = &[
        b"",
        b"{}\n",
        b"[]\n",
        b"null\n",
        b"not json",
        b"/s/a.ts(1,1): error TS1234: msg\n",
        br#"{"version":"2.1.0","runs":[]}"#,
        ANALYZER_RESULT,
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
        DEPENDENCY_WARNING,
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

    type Parse = fn(&[u8], Option<i32>, &[&str]) -> Result<Vec<FileFinding>, ParseError>;
    type ParseWithoutExit = fn(&[u8], &[&str]) -> Result<Vec<FileFinding>, ParseError>;

    const PARSERS: &[(&str, Parse)] = &[
        ("biome_lint", |input, code, files| {
            biome::parse_biome_lint(input, code, files)
        }),
        ("biome_format", |input, code, files| {
            biome::parse_biome_format(input, code, files)
        }),
        ("buf_lint", |input, code, files| {
            buf::parse_buf_lint(input, code, files, &[])
        }),
        ("buf_breaking", |input, code, files| {
            buf::parse_buf_breaking(input, code, files, &[])
        }),
        ("buf_format", |input, code, files| {
            buf::parse_buf_format(
                input,
                b"",
                code,
                input,
                files.first().copied().unwrap_or("x.proto"),
            )
        }),
        ("dscanner", |input, code, files| {
            dscanner::parse_dscanner(input, code, files)
        }),
        ("clang_format", |input, code, files| {
            clang_format::parse_clang_format(input, code, files)
        }),
        ("clang_syntax", |input, code, files| {
            clang_syntax::parse_clang_syntax(input, code, files)
        }),
        ("clang_tidy", |input, code, files| {
            clang_tidy::parse_clang_tidy(input, code, files)
        }),
        ("csharpier", |input, code, files| {
            csharpier::parse_csharpier(input, code, files)
        }),
        ("cue", |input, code, files| {
            cue::parse_cue(input, input, code, files, Path::new("/"))
        }),
        ("djlint", |input, code, files| {
            djlint::parse_djlint(input, code, files)
        }),
        ("djlint_format", |input, code, files| {
            djlint::parse_djlint_format(input, code, files)
        }),
        ("go_analysis", |input, code, files| {
            go_analysis::parse_go_analysis("govet", input, code, files)
        }),
        ("gotype", |input, code, files| {
            go_analysis::parse_gotype("gotype", input, code, files)
        }),
        ("eslint", |input, code, files| {
            eslint::parse_eslint(input, code, files, None)
        }),
        ("graphql_eslint", |input, code, files| {
            eslint::parse_graphql_eslint(input, code, files)
        }),
        ("redocly", |input, code, files| {
            let root = files.first().copied().unwrap_or("/scratch/openapi.yaml");
            redocly::parse_redocly(input, code, root, Path::new("/"), files)
        }),
        ("fantomas", |input, code, files| {
            fantomas::parse_fantomas(input, code, files, Path::new("/scratch"))
        }),
        ("flatc", |input, code, files| {
            let both = flatc::parse_flatc(input, input, code, files)?;
            Ok(both.findings)
        }),
        ("avro", |input, code, files| {
            avro::parse_avro(input, code, files)
        }),
        ("thrift", |input, code, files| {
            let both = thrift::parse_thrift(input, input, code, files)?;
            Ok(both.findings)
        }),
        ("topiary", |input, code, files| {
            topiary::parse_topiary(input, code, files)
        }),
        ("fortitude", |input, code, files| {
            fortitude::parse_fortitude(input, code, files)
        }),
        ("fsc", |input, code, files| {
            fsc::parse_fsc(input, code, files)
        }),
        ("fsharplint", |input, code, files| {
            fsharplint::parse_fsharplint(input, code, files)
        }),
        ("gofumpt", |input, code, files| {
            gofumpt::parse_gofumpt(input, code, files)
        }),
        ("google_java_format", |input, code, files| {
            google_java_format::parse_google_java_format(input, code, files)
        }),
        ("helm", |input, code, files| {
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
        }),
        ("julialint", |input, code, files| {
            julialint::parse_julialint(input, code, files)
        }),
        ("jsonnet_lint", |input, code, files| {
            jsonnet_lint::parse_jsonnet_lint(input, input, code, files)
        }),
        ("jsonnetfmt", |input, code, files| {
            jsonnetfmt::parse_jsonnetfmt(input, input, code, files)
        }),
        ("keep_sorted", |input, code, files| {
            keep_sorted::parse_keep_sorted(input, code, files)
        }),
        ("keep_sorted_lint", |input, code, files| {
            keep_sorted::parse_keep_sorted_lint(input, code, files)
        }),
        ("ktfmt", |input, code, files| {
            ktfmt::parse_ktfmt(input, code, files)
        }),
        ("lychee", |input, code, files| {
            lychee::parse_lychee(input, input, code, files)
        }),
        ("markdown_findings", |input, code, files| {
            markdown::parse_markdown_findings(input, code, files)
        }),
        ("schema_findings", |input, code, files| {
            schema_check::parse_schema_findings(input, code, files)
        }),
        ("notebook_outputs", |input, code, files| {
            notebook_outputs::parse_notebook_outputs(input, code, files)
        }),
        ("modfmt", |input, code, files| {
            modfmt::parse_modfmt(input, code, files)
        }),
        ("nixfmt", |input, code, files| {
            nixfmt::parse_nixfmt(input, input, code, files)
        }),
        ("msvc_syntax", |input, code, files| {
            msvc_syntax::parse_msvc_syntax(input, code, files)
        }),
        ("nvcc_syntax", |input, code, files| {
            nvcc_syntax::parse_nvcc_syntax(input, code, files)
        }),
        ("ormolu", |input, code, files| {
            ormolu::parse_ormolu(input, input, code, files)
        }),
        ("cue_vet", |input, code, files| {
            let first = files.first().copied().unwrap_or_default();
            let vetted = cue::VetFiles {
                known: files,
                module: first,
                owned: files,
                package: first,
            };
            cue::parse_cue_vet(input, input, code, &vetted, Path::new("/"))
        }),
        ("bicep_lint", |input, code, files| {
            bicep::parse_bicep_lint(input, code, files)
        }),
        ("bicep_format", |input, code, files| {
            bicep::parse_bicep_format(
                input,
                b"",
                code,
                input,
                files.first().copied().unwrap_or(""),
            )
        }),
        ("ocaml_compile", |input, code, files| {
            ocaml_compile::parse_ocaml_compile(input, code, files)
        }),
        ("opa_fmt", |input, code, files| {
            opa::parse_opa_fmt(
                input,
                input,
                code,
                input,
                files.first().copied().unwrap_or(""),
            )
        }),
        ("opa_check", |input, code, files| {
            opa::parse_opa_check(input, input, code, files)
        }),
        ("perlcritic", |input, code, files| {
            perlcritic::parse_perlcritic(input, code, files)
        }),
        ("perltidy", |input, code, files| {
            perltidy::parse_perltidy(
                input,
                input,
                code,
                input,
                files.first().copied().unwrap_or(""),
            )
        }),
        ("pkl_eval", |input, code, files| {
            let module = files.first().copied().unwrap_or("");
            pkl::parse_pkl_eval(input, input, code, module, files)
        }),
        ("pkl_lsp", |input, code, files| {
            pkl_lsp::parse_pkl_lsp(input, code, files)
        }),
        ("pkl", |input, code, files| {
            pkl::parse_pkl(input, input, code, files)
        }),
        ("phpcs", |input, code, files| {
            phpcs::parse_phpcs(input, code, files)
        }),
        ("phpstan", |input, code, files| {
            phpstan::parse_phpstan(input, input, code, files)
        }),
        ("pmd", |input, code, files| {
            pmd::parse_pmd(input, code, files)
        }),
        ("prettier_check", |input, code, files| {
            prettier::parse_prettier_check_with_sources(input, code, files, |_| None)
        }),
        ("psscriptanalyzer", |input, code, files| {
            psscriptanalyzer::parse_psscriptanalyzer(input, code, files)
        }),
        ("psscriptanalyzer_format", |input, code, files| {
            psscriptanalyzer::parse_psscriptanalyzer_format(input, code, files)
        }),
        ("pydoclint", |input, code, files| {
            pydoclint::parse_pydoclint(input, code, files)
        }),
        ("qmlformat", |input, code, files| {
            qmlformat::parse_qmlformat(input, code, b"", files.first().copied().unwrap_or(""))
        }),
        ("detekt", |input, code, files| {
            detekt::parse_detekt(input, code, files)
        }),
        ("credo", |input, code, files| {
            credo::parse_credo(input, b"dx-credo: {\"invalid\":[]}\n", code, files)
        }),
        ("elvis", |input, code, files| {
            elvis::parse_elvis(input, b"", code, files)
        }),
        ("flang", |input, code, files| {
            flang::parse_flang(input, code, files)
        }),
        ("ghc", |input, code, files| {
            ghc::parse_ghc(input, code, files)
        }),
        ("perlc", |input, code, files| {
            perlc::parse_perlc(input, code, files)
        }),
        ("erlc", |input, code, files| {
            erlc::parse_erlc(input, code, files)
        }),
        ("elixirc", |input, code, files| {
            elixirc::parse_elixirc(input, code, files)
        }),
        ("ldc", |input, code, files| {
            ldc::parse_ldc(input, code, files)
        }),
        ("dialyzer", |input, code, files| {
            dialyzer::parse_dialyzer(input, code, files)
        }),
        ("erlfmt", |input, code, files| {
            erlfmt::parse_erlfmt(b"", input, code, files)
        }),
        ("mix_format", |input, code, files| {
            mix_format::parse_mix_format(b"", input, code, files, Path::new("/"))
        }),
        ("dart_format", |input, code, files| {
            dart_format::parse_dart_format(input, input, code, files)
        }),
        ("dart_analyze", |input, code, files| {
            dart_analyze::parse_dart_analyze(
                input,
                code,
                files,
                "/s/analysis_options.yaml",
                dart_analyze::DartAnalyzeView::Lint,
            )
        }),
        ("julia_format", |input, code, files| {
            julia_format::parse_julia_format(input, input, code, files)
        }),
        ("zanuda", |input, code, files| {
            zanuda::parse_zanuda(input, input, code, files)
        }),
        ("zig_compile", |input, code, files| {
            zig_compile::parse_zig_compile(input, code, files)
        }),
        ("zig_ast_check", |input, code, files| {
            zig_ast_check::parse_zig_ast_check(input, input, code, files)
        }),
        ("swift_format", |input, code, files| {
            swift_format::parse_swift_format(
                input,
                input,
                code,
                input,
                files.first().copied().unwrap_or(""),
            )
        }),
        ("swiftc", |input, code, files| {
            swiftc::parse_swiftc(input, code, files)
        }),
        ("swift_lint", |input, code, files| {
            swift_lint::parse_swift_lint(input, input, code, files)
        }),
        ("swiftlint", |input, code, files| {
            swiftlint::parse_swiftlint(input, b"", code, files)
        }),
        ("zig_fmt", |input, code, files| {
            zig_fmt::parse_zig_fmt(input, input, code, files)
        }),
        ("qmllint", |input, code, files| {
            let lint = qmllint::parse_qmllint(input, code, files, qmllint::QmllintView::Lint);
            let types = qmllint::parse_qmllint(input, code, files, qmllint::QmllintView::Typecheck);
            let mut found = lint?;
            found.extend(types?);
            Ok(found)
        }),
        ("csc", |input, code, files| {
            roslyn::parse_csc(input, code, files)
        }),
        ("jvm_diagnostics", |input, code, files| {
            jvm_diagnostics::parse_jvm_diagnostics("javac", input, code, files)
        }),
        ("roslyn", |input, code, files| {
            roslyn::parse_roslyn(input, code, files)
        }),
        ("deadnix", |input, code, files| {
            deadnix::parse_deadnix(input, input, code, files)
        }),
        ("ansible_lint", |input, code, files| {
            ansible_lint::parse_ansible_lint(input, input, code, files)
        }),
        ("capnp", |input, code, files| {
            capnp::parse_capnp(input, code, files)
        }),
        ("cfn_lint", |input, code, files| {
            cfn_lint::parse_cfn_lint(input, input, code, files)
        }),
        ("kubeconform", |input, code, files| {
            let targets: Vec<kubeconform::KubeconformTarget<'_>> = files
                .iter()
                .map(|file| kubeconform::KubeconformTarget {
                    reported: file,
                    file,
                    documents: &[],
                })
                .collect();
            kubeconform::parse_kubeconform(input, input, code, &targets)
        }),
        ("checkmake", |input, code, files| {
            checkmake::parse_checkmake(input, input, code, files, None)
        }),
        ("cmakelint", |input, code, files| {
            cmakelint::parse_cmakelint(input, input, code, files)
        }),
        ("gplint", |input, code, files| {
            gplint::parse_gplint(input, code, files)
        }),
        ("docstrfmt", |input, code, files| {
            docstrfmt::parse_docstrfmt(input, input, code, files)
        }),
        ("mbake", |input, code, files| {
            mbake::parse_mbake(input, input, code, files)
        }),
        ("gersemi", |input, code, files| {
            gersemi::parse_gersemi(input, input, code, files)
        }),
        ("trivy_config", |input, code, files| {
            trivy_config::parse_trivy_files(input, input, code, files)
        }),
        ("container_structure_test", |input, code, files| {
            let file = files.first().copied().unwrap_or("BUILD.bazel");
            container_structure_test::parse_container_structure_test(
                input, input, code, "image", file,
            )
        }),
        ("trivy_image_config", |input, code, files| {
            let file = files.first().copied().unwrap_or("BUILD.bazel");
            trivy_image_config::parse_trivy_image_config(input, input, code, "image", "image", file)
        }),
        ("tflint", |input, code, files| {
            tflint::parse_tflint(input, code, files)
        }),
        ("actionlint", |input, code, files| {
            actionlint::parse_actionlint(input, input, code, files, Path::new(""))
        }),
        ("zizmor", |input, code, files| {
            zizmor::parse_zizmor(input, input, code, files)
        }),
        ("hadolint", |input, code, files| {
            hadolint::parse_hadolint(input, input, code, files)
        }),
        ("weeder", |input, code, files| {
            weeder::parse_weeder(input, input, code, files)
        }),
        ("hlint", |input, code, files| {
            hlint::parse_hlint(input, input, code, files)
        }),
        ("rubocop", |input, code, files| {
            rubocop::parse_rubocop(input, input, code, files, Path::new(""))
        }),
        ("ruff", |input, code, files| {
            ruff::parse_ruff(input, code, files, &[])
        }),
        ("ruff_format", |input, code, files| {
            ruff::parse_ruff_format(input, code, files, &[])
        }),
        ("clippy", |input, code, files| {
            rust::parse_clippy(input, code, files)
        }),
        ("rustc", |input, code, files| {
            rust::parse_rustc(input, code, files)
        }),
        ("rustfmt", |input, code, files| {
            rustfmt::parse_rustfmt(input, input, code, files)
        }),
        ("sarif", |input, code, files| {
            sarif::parse_sarif("fuzz", input, code, files, ColumnEncoding::Utf16)
        }),
        ("scalafix", |input, code, files| {
            scalafix::parse_scalafix(input, b"", code, files)
        }),
        ("scalafmt", |input, code, files| {
            scalafmt::parse_scalafmt(input, b"", code, files, Path::new("/"))
        }),
        ("shellcheck", |input, code, files| {
            shellcheck::parse_shellcheck(input, code, files)
        }),
        ("selene", |input, code, files| {
            selene::parse_selene(input, code, files)
        }),
        ("sorbet", |input, code, files| {
            sorbet::parse_sorbet(input, code, files)
        }),
        ("shfmt", |input, code, files| {
            shfmt::parse_shfmt(input, b"", code, files)
        }),
        ("spotbugs", |input, code, files| {
            spotbugs::parse_spotbugs(input, code, files)
        }),
        ("sqlfluff", |input, code, files| {
            sqlfluff::parse_sqlfluff(input, input, code, files)
        }),
        ("staticcheck", |input, code, files| {
            staticcheck::parse_staticcheck(input, code, files)
        }),
        ("regal", |input, code, files| {
            regal::parse_regal(input, input, code, files)
        }),
        ("remark", |input, code, files| {
            remark::parse_remark(input, input, code, files)
        }),
        ("stylelint", |input, code, files| {
            stylelint::parse_stylelint(input, code, files)
        }),
        ("stylua", |input, code, files| {
            stylua::parse_stylua(input, input, code, files)
        }),
        ("taplo_lint", |input, code, files| {
            taplo::parse_taplo_lint(input, code, files)
        }),
        ("taplo_format_check", |input, code, files| {
            taplo::parse_taplo_format_check(input, code, files)
        }),
        ("terraform", |input, code, files| {
            terraform::parse_terraform(input, input, code, files, Path::new("/"))
        }),
        ("terraform_init", |input, code, files| {
            terraform_validate::parse_terraform_init(input, input, code, Path::new("/"), files)
        }),
        ("terraform_validate", |input, code, files| {
            terraform_validate::parse_terraform_validate(input, code, Path::new("/"), files)
        }),
        ("tsc", |input, code, files| {
            tsc::parse_tsc(input, code, files, &[])
        }),
        ("ty", |input, code, files| ty::parse_ty(input, code, files)),
        ("chktex", |input, code, files| {
            chktex::parse_chktex(input, input, code, files)
        }),
        ("latexindent", |input, code, files| {
            latexindent::parse_latexindent(input, input, code, files)
        }),
        ("asciidoctor", |input, code, files| {
            asciidoctor::parse_asciidoctor(input, code, files[0])
        }),
        ("tinymist", |input, code, files| {
            tinymist::parse_tinymist(input, input, code, files)
        }),
        ("tombi", |input, code, files| {
            tombi::parse_tombi(input, input, code, files, Path::new("/"))
        }),
        ("typos", |input, code, files| {
            typos::parse_typos(input, code, files)
        }),
        ("typstyle", |input, code, files| {
            typstyle::parse_typstyle(input, input, code, files, Path::new("/"))
        }),
        ("vale", |input, code, files| {
            vale::parse_vale(input, code, files)
        }),
        ("xml_check", |input, code, files| {
            xml_check::parse_xml_check(input, code, files)
        }),
        ("yamlfmt", |input, code, files| {
            yamlfmt::parse_yamlfmt(input, code, files)
        }),
        ("yamllint", |input, code, files| {
            yamllint::parse_yamllint(input, code, files)
        }),
    ];

    const PARSERS_WITHOUT_EXIT: &[(&str, ParseWithoutExit)] = &[
        ("jet", |input, files| jet::parse_jet(input, files)),
        ("luals", |input, files| luals::parse_luals(input, files)),
        ("buildifier", |input, files| {
            buildifier::parse_buildifier(input, input, files)
        }),
        ("jvm_unused_dependencies", |input, _| {
            jvm_unused_deps::parse_unused_dependencies("javac", input, input, Some(input))
                .map(|_| Vec::new())
        }),
        ("jvm_missing_dependencies", |input, _| {
            jvm_unused_deps::parse_missing_dependencies("javac", input, input, input)
                .map(|_| Vec::new())
        }),
        ("scalac_unused_dependencies", |input, _| {
            jvm_unused_deps::parse_scalac_unused_dependencies(input, input).map(|_| Vec::new())
        }),
        ("scalac_missing_dependencies", |input, _| {
            jvm_unused_deps::parse_scalac_missing_dependencies(input, input).map(|_| Vec::new())
        }),
        ("rust_unused_dependencies", |input, _| {
            rust_unused_deps::parse_unused_dependencies(input).map(|_| Vec::new())
        }),
    ];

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
        let trivy_report = br#"{"Results":[{"Target":"0/a.tf","Misconfigurations":[{"ID":"X","Title":"m","Severity":"LOW","CauseMetadata":{"StartLine":3,"EndLine":2}}]}]}"#;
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
            trivy_config::parse_trivy_files(trivy_report, b"", Some(0i32), &files),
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
        let missing = jvm_unused_deps::parse_missing_dependencies(
            "javac",
            map.as_bytes(),
            &jdeps,
            br#"{"tool":"javac","exit":0,"diagnostics":[]}"#,
        )
        .unwrap();
        let labels: Vec<&str> = missing.iter().map(|dep| dep.label.as_str()).collect();
        assert_eq!(labels, ["@m//:gson"]);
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
            let coded = PARSERS.iter().flat_map(|(name, parse)| {
                [None, Some(0i32), Some(1i32), Some(2i32)]
                    .map(|code| (*name, parse(&input, code, FUZZ_FILES)))
            });
            let codeless = PARSERS_WITHOUT_EXIT
                .iter()
                .map(|(name, parse)| (*name, parse(&input, FUZZ_FILES)));
            for (name, parsed) in coded.chain(codeless) {
                if let Err(error) = parsed {
                    assert!(
                        !error.to_string().is_empty(),
                        "{name} produced an empty error for {input:?}"
                    );
                }
            }
        }
    }

    const NAMES_ONLY_FINDINGS_OF_ANOTHER_CHECK: &[(&str, &[u8])] =
        &[("csc", ANALYZER_RESULT), ("dialyzer", DEPENDENCY_WARNING)];

    #[test]
    fn a_failed_run_is_never_a_clean_result() {
        let mut silent: Vec<(&str, &[u8])> = Vec::new();
        for (name, parse) in PARSERS {
            for seed in FUZZ_SEEDS {
                let clean = [
                    None,
                    Some(1i32),
                    Some(2i32),
                    Some(3i32),
                    Some(101i32),
                    Some(127i32),
                ]
                .into_iter()
                .any(|code| parse(seed, code, FUZZ_FILES).is_ok_and(|found| found.is_empty()));
                if clean {
                    silent.push((name, seed));
                }
            }
        }
        silent.sort_unstable();
        assert_eq!(silent, NAMES_ONLY_FINDINGS_OF_ANOTHER_CHECK);
    }

    struct RealRun {
        code: i32,
        file: &'static str,
        name: &'static str,
        output: &'static str,
        parse: Parse,
        text: &'static str,
        want: &'static [(&'static str, ToolSeverity, &'static str)],
    }

    const REAL_RUNS: &[RealRun] = &[
        RealRun {
            code: 1i32,
            file: "w.yml",
            name: "actionlint",
            output: r#"[{"message":"undefined variable \"foo\"","filepath":"w.yml","line":1,"column":26,"kind":"expression","end_column":29},{"message":"unexpected key \"foo\" for step","filepath":"w.yml","line":2,"column":16,"kind":"syntax-check","end_column":14}]"#,
            parse: |out, code, files| {
                actionlint::parse_actionlint(out, b"", code, files, Path::new("/w"))
            },
            text: "- run: echo \"é😀\" ${{ foo.bar }}\n- {name: \"é😀\", foo: 1, run: ls}\n",
            want: &[
                ("expression", ToolSeverity::Error, "foo.bar }}"),
                ("syntax-check", ToolSeverity::Error, "foo: 1, run: ls}"),
            ],
        },
        RealRun {
            code: 1i32,
            file: "a.js",
            name: "biome",
            output: r#"{"summary":{"errors":1,"warnings":0,"infos":0},"diagnostics":[{"severity":"error","message":"This is an unexpected use of the debugger statement.","category":"lint/suspicious/noDebugger","location":{"path":"a.js","start":{"line":1,"column":15},"end":{"line":1,"column":24}}}],"command":"lint"}"#,
            parse: |out, code, files| biome::parse_biome_lint(out, code, files),
            text: "var a = \"é😀\"; debugger;\n",
            want: &[(
                "lint/suspicious/noDebugger",
                ToolSeverity::Error,
                "debugger;",
            )],
        },
        RealRun {
            code: 0i32,
            file: "BUILD",
            name: "buildifier",
            output: r#"{"success":false,"files":[{"filename":"BUILD","formatted":true,"valid":true,"warnings":[{"start":{"line":1,"column":15},"end":{"line":1,"column":20},"category":"integer-division","actionable":true,"autoFixable":true,"message":"The \"/\" operator for integer division is deprecated in favor of \"//\".","url":"https://github.com/bazel-contrib/buildtools/blob/main/WARNINGS.md#integer-division"}]}]}"#,
            parse: |out, _code, files| buildifier::parse_buildifier(out, b"", files),
            text: "a = \"é😀\"; b = 1 / 2\n",
            want: &[("integer-division", ToolSeverity::Warning, "1 / 2")],
        },
        RealRun {
            code: 0i32,
            file: "BUILD",
            name: "buildifier syntax error",
            output: "BUILD:1:11: syntax error near b\n",
            parse: |out, _code, files| {
                buildifier::parse_buildifier(
                br#"{"success":false,"files":[{"filename":"BUILD","formatted":false,"valid":false,"warnings":[]}]}"#,
                out,
                files,
            )
            },
            text: "a = \"é😀\" b c\n",
            want: &[("", ToolSeverity::Error, " c")],
        },
        RealRun {
            code: 1i32,
            file: "a.cue",
            name: "cue",
            output: "b: reference \"c\" not found:\n    ./a.cue:1:17\n",
            parse: |out, code, files| cue::parse_cue(b"", out, code, files, Path::new("/w")),
            text: "a: \"é😀\", b: c\n",
            want: &[("", ToolSeverity::Error, "c")],
        },
        RealRun {
            code: 1i32,
            file: "a.f90",
            name: "fortitude",
            output: r#"[{"code":"S082","name":"multiple-statements-per-line","severity":"error","end_location":{"column":16,"row":1},"filename":"/w/a.f90","fix":null,"location":{"column":15,"row":1},"message":"multiple statements per line","url":"https://fortitude.readthedocs.io//en/stable/rules/multiple-statements-per-line"}]"#,
            parse: |out, code, files| fortitude::parse_fortitude(out, code, files),
            text: "print *, \"é😀\" ; print *,\"x\"\n",
            want: &[("S082", ToolSeverity::Error, ";")],
        },
        RealRun {
            code: 2i32,
            file: "a.jsonnet",
            name: "jsonnet-lint",
            output: "a.jsonnet:1:21-26 Unused variable: c\n\nlocal a = \"é😀\", c = 1; a\n\n\nProblems found!\n",
            parse: |out, code, files| jsonnet_lint::parse_jsonnet_lint(b"", out, code, files),
            text: "local a = \"é😀\", c = 1; a\n",
            want: &[("", ToolSeverity::Error, "c = 1; a")],
        },
        RealRun {
            code: 1i32,
            file: "a.jsonnet",
            name: "jsonnetfmt",
            output: "a.jsonnet:1:15-16 Expected a comma before next field\n",
            parse: |out, code, files| jsonnetfmt::parse_jsonnetfmt(b"", out, code, files),
            text: "{ a: \"é😀\" b }\n",
            want: &[("", ToolSeverity::Error, "b }")],
        },
        RealRun {
            code: 1i32,
            file: "a.rego",
            name: "opa check",
            output: r#"{"errors":[{"message":"var c is unsafe","code":"rego_unsafe_var_error","location":{"file":"a.rego","row":1,"col":13}}]}"#,
            parse: |out, code, files| opa::parse_opa_check(b"", out, code, files),
            text: "b := {\"é😀\": c}\n",
            want: &[("rego_unsafe_var_error", ToolSeverity::Error, "c}")],
        },
        RealRun {
            code: 1i32,
            file: "a.pkl",
            name: "pkl format",
            output: "Could not format `a.pkl`: Invalid token at position. Expected a class, typealias, method, or property. at (1:11 - 1:12)\nAn error occurred during formatting.\n",
            parse: |out, code, files| pkl::parse_pkl(b"", out, code, files),
            text: "a = \"é😀\" ] c\n",
            want: &[("", ToolSeverity::Error, "] c")],
        },
        RealRun {
            code: 1i32,
            file: "a.pkl",
            name: "pkl eval",
            output: "–– Pkl Error ––\nCannot find property `bar`.\n\n1 | a = \"é😀\" + bar\n                ^^^\nat a#a (file:///w/a.pkl, line 1)\n",
            parse: |out, code, files| pkl::parse_pkl_eval(b"", out, code, "/w/a.pkl", files),
            text: "a = \"é😀\" + bar\n",
            want: &[("", ToolSeverity::Error, "bar")],
        },
        RealRun {
            code: 1i32,
            file: "a.py",
            name: "ruff",
            output: r#"[{"cell":null,"code":"F401","end_location":{"column":20,"row":1},"filename":"/w/a.py","fix":null,"location":{"column":18,"row":1},"message":"`os` imported but unused","name":"unused-import","noqa_row":1,"severity":"error","url":"https://docs.astral.sh/ruff/rules/unused-import"}]"#,
            parse: |out, code, files| ruff::parse_ruff(out, code, files, &[]),
            text: "a = \"é😀\"; import os\n",
            want: &[("F401", ToolSeverity::Error, "os")],
        },
        RealRun {
            code: 1i32,
            file: "a.sh",
            name: "shellcheck",
            output: "a.sh:1:11: note: Double quote to prevent globbing and word splitting. [SC2086]\n",
            parse: |out, code, files| shellcheck::parse_shellcheck(out, code, files),
            text: "echo \"é😀\" $1\n",
            want: &[("SC2086", ToolSeverity::Warning, "$1")],
        },
        RealRun {
            code: 0i32,
            file: "a.lua",
            name: "stylua syntax error",
            output: r#"[{"filename":"a.lua","location":{"end":20,"end_column":17,"end_line":1,"start":19,"start_column":16,"start_line":1},"message":"unexpected token `=`: unexpected token, this needs to be a statement","type":"parse_error"}]"#,
            parse: |out, code, files| stylua::parse_stylua(b"", out, code, files),
            text: "local a = \"é😀\" = 1\n",
            want: &[("parse_error", ToolSeverity::Error, "= 1")],
        },
        RealRun {
            code: 1i32,
            file: "a.toml",
            name: "taplo",
            output: "error: invalid TOML\n  ┌─ /w/a.toml:1:10\n  │\n1 │ a = \"é😀\" x\n  │           ^ expected new line\n\n",
            parse: |out, code, files| taplo::parse_taplo_lint(out, code, files),
            text: "a = \"é😀\" x\n",
            want: &[("", ToolSeverity::Error, "x")],
        },
        RealRun {
            code: 1i32,
            file: "a.tf",
            name: "tflint",
            output: r#"{"issues":[],"errors":[{"summary":"Invalid single-argument block definition","message":"A single-line block definition must end with a closing brace immediately after its single argument definition.","severity":"error","range":{"filename":"a.tf","start":{"line":1,"column":19},"end":{"line":1,"column":20}}}]}"#,
            parse: |out, code, files| tflint::parse_tflint(out, code, files),
            text: "locals { a = \"é😀\" b }\n",
            want: &[("tflint-diagnostic", ToolSeverity::Error, "b")],
        },
        RealRun {
            code: 1i32,
            file: "a.typ",
            name: "tinymist",
            output: "/w/a.typ:1:16: error: unknown variable: foo\n",
            parse: |out, code, files| tinymist::parse_tinymist(b"", out, code, files),
            text: "#let a = \"é😀\"; #foo\n",
            want: &[("tinymist/lint", ToolSeverity::Error, "foo")],
        },
        RealRun {
            code: 1i32,
            file: "a.toml",
            name: "tombi",
            output: r#"[{"path":"a.toml","level":"error","code":"syntax/expected-line-break","message":"expected line break","range":{"start":{"line":1,"column":10},"end":{"line":1,"column":11}}}]"#,
            parse: |out, code, files| {
                tombi::parse_tombi(
                    out,
                    b"1 file failed to be linted\n",
                    code,
                    files,
                    Path::new(""),
                )
            },
            text: "a = \"é😀\" x\n",
            want: &[("syntax/expected-line-break", ToolSeverity::Error, "x")],
        },
        RealRun {
            code: 1i32,
            file: "a.py",
            name: "ty",
            output: "a.py:1:15: error[unresolved-reference] Name `foo` used when not defined\nFound 1 diagnostic\n",
            parse: |out, code, files| ty::parse_ty(out, code, files),
            text: "a = \"é😀\"; b = foo\n",
            want: &[("unresolved-reference", ToolSeverity::Error, "foo")],
        },
        RealRun {
            code: 2i32,
            file: "a.txt",
            name: "typos",
            output: r#"{"type":"typo","path":"a.txt","line_num":1,"byte_offset":9,"typo":"colour","corrections":["color"]}"#,
            parse: |out, code, files| typos::parse_typos(out, code, files),
            text: "x é😀 colour\n",
            want: &[("", ToolSeverity::Warning, "colour")],
        },
        RealRun {
            code: 1i32,
            file: "a.bicep",
            name: "bicep",
            output: r#"{"$schema":"https://schemastore.azurewebsites.net/schemas/json/sarif-2.1.0-rtm.6.json","version":"2.1.0","runs":[{"tool":{"driver":{"name":"bicep"}},"results":[{"ruleId":"BCP019","level":"error","message":{"text":"Expected a new line character at this location."},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"file:///w/a.bicep"},"region":{"startLine":1,"charOffset":36}}}]}],"columnKind":"utf16CodeUnits"}]}"#,
            parse: |out, code, files| bicep::parse_bicep_lint(out, code, files),
            text: "param q string = '/*é😀*/' /*é😀*/ var x = 1\n",
            want: &[("BCP019", ToolSeverity::Error, "var x = 1")],
        },
        RealRun {
            code: 100i32,
            file: "a.proto",
            name: "buf",
            output: r#"{"path":"a.proto","start_line":1,"start_column":12,"end_line":1,"end_column":13,"type":"FIELD_LOWER_SNAKE_CASE","message":"Field name \"B\" should be lower_snake_case, such as \"b\"."}"#,
            parse: |out, code, files| buf::parse_buf_lint(out, code, files, &[]),
            text: "\tstring B = 1;\n",
            want: &[("FIELD_LOWER_SNAKE_CASE", ToolSeverity::Error, "B")],
        },
        RealRun {
            code: 100i32,
            file: "a.proto",
            name: "buf unknown type",
            output: r#"{"path":"a.proto","start_line":1,"start_column":24,"end_line":1,"end_column":28,"type":"COMPILE","message":"cannot find `Nope` in this scope"}"#,
            parse: |out, code, files| buf::parse_buf_lint(out, code, files, &[]),
            text: "message a { /* 漢b */ Nope b = 1; }\n",
            want: &[("COMPILE", ToolSeverity::Error, "Nope")],
        },
        RealRun {
            code: 2i32,
            file: "cf.yaml",
            name: "cfn-lint",
            output: r#"[{"Filename":"cf.yaml","Id":"2ddaf713-2b08-7f04-7a57-01d8d1c95d04","Level":"Error","Location":{"End":{"ColumnNumber":72,"LineNumber":2},"Path":["Resources","B","Properties","Bucket"],"Start":{"ColumnNumber":66,"LineNumber":2}},"Message":"Additional properties are not allowed ('Bucket' was unexpected)","ParentId":null,"Rule":{"Id":"E3002"}}]"#,
            parse: |out, code, files| cfn_lint::parse_cfn_lint(out, b"", code, files),
            text: "Resources:\n  B: {Type: \"AWS::S3::Bucket\", Metadata: {a: \"é😀\"}, Properties: {Bucket: x}}\n",
            want: &[("E3002", ToolSeverity::Error, "Bucket")],
        },
        RealRun {
            code: 1i32,
            file: "a.html",
            name: "djlint",
            output: "a.html:1:9: H013 Img tag should have an alt attribute.\n",
            parse: |out, code, files| djlint::parse_djlint(out, code, files),
            text: "<p>é😀</p><img src=\"/x\">\n",
            want: &[("H013", ToolSeverity::Warning, r#"<img src="/x">"#)],
        },
        RealRun {
            code: 1i32,
            file: "a.sql",
            name: "sqlfluff",
            output: r#"[{"filepath":"a.sql","violations":[{"start_line_no":1,"start_line_pos":15,"code":"CP01","description":"Keywords must be consistently upper case.","name":"capitalisation.keywords","warning":false,"start_file_pos":14,"end_line_no":1,"end_line_pos":19,"end_file_pos":18}]}]"#,
            parse: |out, code, files| sqlfluff::parse_sqlfluff(out, b"", code, files),
            text: "SELECT 'é😀',a from t\n",
            want: &[("CP01", ToolSeverity::Error, "from")],
        },
        RealRun {
            code: 1i32,
            file: "a.yaml",
            name: "yamllint",
            output: "a.yaml:1:9: [warning] too few spaces before comment: expected 2 (comments)\na.yaml:1:10: [error] missing starting space in comment (comments)\n",
            parse: |out, code, files| yamllint::parse_yamllint(out, code, files),
            text: "a: \"é😀\" #x\n",
            want: &[
                ("comments", ToolSeverity::Warning, "#x"),
                ("comments", ToolSeverity::Error, "x"),
            ],
        },
        RealRun {
            code: 2i32,
            file: "a.css",
            name: "stylelint",
            output: r##"[{"source":"/w/a.css","deprecations":[],"invalidOptionWarnings":[],"parseErrors":[],"errored":true,"warnings":[{"line":1,"column":28,"endLine":1,"endColumn":32,"rule":"declaration-property-value-no-unknown","severity":"error","text":"Unknown value \"#ZZZ\" for property \"color\" (declaration-property-value-no-unknown)"}]}]"##,
            parse: |out, code, files| stylelint::parse_stylelint(out, code, files),
            text: "a { content: \"é😀\"; color: #ZZZ; }\n",
            want: &[(
                "declaration-property-value-no-unknown",
                ToolSeverity::Error,
                "#ZZZ; }",
            )],
        },
        RealRun {
            code: 2i32,
            file: "a.ts",
            name: "tsc",
            output: "a.ts(1,27): error TS1109: Expression expected.\n",
            parse: |out, code, files| tsc::parse_tsc(out, code, files, &[]),
            text: "const a = \"é😀\"; let 1x = ;\n",
            want: &[("TS1109", ToolSeverity::Error, ";")],
        },
        RealRun {
            code: 2i32,
            file: "a.css",
            name: "prettier css",
            output: "[error] a.css: SyntaxError: CssSyntaxError: Unexpected } (1:17)\n[error] > 1 | a { b: \"é😀\"; } }\n[error]     |                 ^\n[error]   2 |\n",
            parse: |out, code, files| {
                prettier::parse_prettier_check_with_sources(out, code, files, |_| None)
            },
            text: "a { b: \"é😀\"; } }\n",
            want: &[("", ToolSeverity::Error, "}")],
        },
        RealRun {
            code: 2i32,
            file: "a.astro",
            name: "prettier astro",
            output: "[error] a.astro: SyntaxError: Expected a semicolon or an implicit semicolon after a statement, but found none (1:15)\n[error] > 1 | const a = \"😀b\" const\n[error]     |               ^\n[error]   2 |\n",
            parse: |out, code, files| {
                prettier::parse_prettier_check_with_sources(out, code, files, |_| None)
            },
            text: "const a = \"😀b\" const\n",
            want: &[("", ToolSeverity::Error, " const")],
        },
        RealRun {
            code: 2i32,
            file: "a.svelte",
            name: "prettier svelte",
            output: "[error] a.svelte: expected_whitespace: Expected whitespace\n[error] https://svelte.dev/e/expected_whitespace\n[error] 1: <p>é😀</p>{#if}\n[error]                  ^\n",
            parse: |out, code, files| {
                prettier::parse_prettier_check_with_sources(out, code, files, |_| {
                    Some("<p>é😀</p>{#if}\n".to_owned())
                })
            },
            text: "<p>é😀</p>{#if}\n",
            want: &[("", ToolSeverity::Error, "}")],
        },
        RealRun {
            code: 2i32,
            file: "a.pl",
            name: "perlcritic",
            output: "dx\ta.pl\t1\t20\t5\tBuiltinFunctions::ProhibitStringyEval\tExpression form of \"eval\"\n",
            parse: |out, code, files| perlcritic::parse_perlcritic(out, code, files),
            text: "\tmy $x = \"é😀\"; eval \"$x\";\n",
            want: &[(
                "BuiltinFunctions::ProhibitStringyEval",
                ToolSeverity::Error,
                r#"eval "$x";"#,
            )],
        },
        RealRun {
            code: 2i32,
            file: "a.mdx",
            name: "remark",
            output: "a.mdx:1:14: Unexpected end of file in expression, expected a corresponding closing brace for `{`\n",
            parse: |out, code, files| remark::parse_remark(b"[]\n", out, code, files),
            text: "é😀 <a b={ />\n",
            want: &[("syntax", ToolSeverity::Error, "")],
        },
    ];

    #[test]
    fn real_output_names_the_rule_and_the_text_it_is_about() {
        for run in REAL_RUNS {
            for text in [run.text.to_owned(), run.text.replace('\n', "\r\n")] {
                let absolute = format!("/w/{}", run.file);
                let files = if run.output.contains(&absolute) {
                    [absolute.as_str()]
                } else {
                    [run.file]
                };
                let found = (run.parse)(run.output.as_bytes(), Some(run.code), &files)
                    .unwrap_or_else(|error| panic!("{}: {error}", run.name));
                let shown: Vec<(&str, ToolSeverity, &str)> = found
                    .iter()
                    .map(|found| {
                        assert_eq!(found.file, files[0], "{}", run.name);
                        let placed = place_finding(&found.finding, &found.file, &text)
                            .unwrap_or_else(|error| panic!("{}: {error:?}", run.name));
                        let start = placed
                            .start_byte
                            .map_or(0, |at| usize::try_from(at).expect("offset"));
                        let rest = text[start..].lines().next().unwrap_or("");
                        let end = placed
                            .end_byte
                            .map_or(start, |at| usize::try_from(at).expect("offset"));
                        let marked = if end > start { &text[start..end] } else { rest };
                        (
                            found.finding.rule_id.as_str(),
                            found.finding.severity,
                            marked,
                        )
                    })
                    .collect();
                assert_eq!(shown, run.want, "{}", run.name);
            }
        }
    }

    struct Levels {
        code: i32,
        name: &'static str,
        output: &'static str,
        parse: Parse,
        want: &'static [&'static str],
    }

    const LEVELS: &[Levels] = &[
        Levels {
            code: 0i32,
            name: "biome",
            output: r#"{"summary":{},"diagnostics":[{"severity":"warning","message":"m","category":"lint/a","location":{"path":"a","start":{"line":1,"column":2},"end":{"line":3,"column":4}}},{"severity":"info","message":"m","category":"lint/b","location":{"path":"a","start":{"line":5,"column":6},"end":{"line":7,"column":8}}}],"command":"lint"}"#,
            parse: |out, code, files| biome::parse_biome_lint(out, code, files),
            want: &["lint/a Warning 1:2-3:4", "lint/b Info 5:6-7:8"],
        },
        Levels {
            code: 0i32,
            name: "chktex",
            output: "a:3:5:1:Message:9:one\na:4:6:0:Message:8:two\n",
            parse: |out, code, files| chktex::parse_chktex(out, b"", code, files),
            want: &["9 Warning 3:5-3:6", "8 Warning 4:6"],
        },
        Levels {
            code: 1i32,
            name: "csharpier",
            output: "Error a - Was not formatted due to syntax errors.\n  (4,10): error CS1519: Invalid token\n",
            parse: |out, code, files| csharpier::parse_csharpier(out, code, files),
            want: &["CS1519 Error 4:10"],
        },
        Levels {
            code: 2i32,
            name: "detekt",
            output: "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"4.3\">\n<file name=\"/s/a\">\n\t<error line=\"3\" column=\"13\" severity=\"error\" message=\"m\" source=\"detekt.A\" />\n\t<error line=\"4\" column=\"2\" severity=\"warning\" message=\"m\" source=\"detekt.B\" />\n</file>\n</checkstyle>\n",
            parse: |out, code, files| detekt::parse_detekt(out, code, files),
            want: &["A Error 3:13-3:13", "B Warning 4:2-4:2"],
        },
        Levels {
            code: 1i32,
            name: "fortitude",
            output: r#"[{"code":"C1","name":"n","severity":"warning","end_location":{"column":3,"row":2},"filename":"a","fix":null,"location":{"column":1,"row":2},"message":"m","url":null},{"code":"C2","name":"n","severity":"info","end_location":{"column":6,"row":5},"filename":"a","fix":null,"location":{"column":4,"row":5},"message":"m","url":null}]"#,
            parse: |out, code, files| fortitude::parse_fortitude(out, code, files),
            want: &["C1 Warning 2:1-2:3", "C2 Info 5:4-5:6"],
        },
        Levels {
            code: 0i32,
            name: "fsharplint",
            output: "{\"path\": \"a\", \"rule\": \"FL0036\", \"message\": \"m\", \"startLine\": 3, \"startColumn\": 6, \"endLine\": 4, \"endColumn\": 23}\n",
            parse: |out, code, files| fsharplint::parse_fsharplint(out, code, files),
            want: &["FL0036 Warning 3:6-4:23"],
        },
        Levels {
            code: 1i32,
            name: "gplint",
            output: r#"[{"filePath":"a","errors":[{"level":2,"message":"m","rule":"r1","line":1,"column":2},{"level":1,"message":"m","rule":"r2","line":3,"column":4}]}]"#,
            parse: |out, code, files| gplint::parse_gplint(out, code, files),
            want: &["r1 Error 1:2", "r2 Warning 3:4"],
        },
        Levels {
            code: 1i32,
            name: "julia_format",
            output: "a:2:11: error: premature end of input\n",
            parse: |out, code, files| julia_format::parse_julia_format(b"", out, code, files),
            want: &["syntax Error 2:11"],
        },
        Levels {
            code: 0i32,
            name: "julialint",
            output: r#"{"v":1,"file":"a","line":4,"col":12,"severity":"warning","rule":"r","message":"m"}"#,
            parse: |out, code, files| julialint::parse_julialint(out, code, files),
            want: &["julialint/r Warning 4:12"],
        },
        Levels {
            code: 1i32,
            name: "keep_sorted",
            output: "a:4: block is not sorted\n",
            parse: |out, code, files| keep_sorted::parse_keep_sorted(out, code, files),
            want: &[" Warning 4:1"],
        },
        Levels {
            code: 1i32,
            name: "notebook_outputs",
            output: r#"{"path":"a","cell":2,"line":9,"column":4,"rule":"cell-outputs","message":"m"}"#,
            parse: |out, code, files| notebook_outputs::parse_notebook_outputs(out, code, files),
            want: &["cell-outputs Error 9:4"],
        },
        Levels {
            code: 1i32,
            name: "pkl_lsp",
            output: "{\"file\":\"a\",\"line\":3,\"col\":5,\"severity\":3,\"code\":\"c\",\"message\":\"m\"}\n{\"file\":\"a\",\"line\":4,\"col\":6,\"severity\":4,\"code\":\"d\",\"message\":\"m\"}\n",
            parse: |out, code, files| pkl_lsp::parse_pkl_lsp(out, code, files),
            want: &["c Info 3:5", "d Info 4:6"],
        },
        Levels {
            code: 0i32,
            name: "psscriptanalyzer",
            output: r#"{"analyzer":"1.25.0","files":[{"path":"a","diagnostics":[{"rule":"R1","severity":"Information","line":4,"column":1,"message":"m"},{"rule":"R2","severity":"Error","line":5,"column":2,"message":"m"}]}]}"#,
            parse: |out, code, files| psscriptanalyzer::parse_psscriptanalyzer(out, code, files),
            want: &["R1 Info 4:1", "R2 Error 5:2"],
        },
        Levels {
            code: 1i32,
            name: "selene",
            output: concat!(
                r#"{"type":"Diagnostic","severity":"Note","code":"c","message":"m","primary_label":{"filename":"a","span":{"start":0,"start_line":2,"start_column":4,"end":3,"end_line":2,"end_column":7},"message":""},"notes":[],"secondary_labels":[]}"#,
                "\n",
                r#"{"type":"Diagnostic","severity":"Help","code":"c","message":"m","primary_label":{"filename":"a","span":{"start":0,"start_line":3,"start_column":4,"end":3,"end_line":3,"end_column":7},"message":""},"notes":[],"secondary_labels":[]}"#,
                "\n"
            ),
            parse: |out, code, files| selene::parse_selene(out, code, files),
            want: &["c Info 3:5-3:8", "c Info 4:5-4:8"],
        },
        Levels {
            code: 2i32,
            name: "stylelint",
            output: r#"[{"source":"a","warnings":[{"line":2,"column":5,"rule":"r1","text":"m","severity":"error"},{"line":3,"column":6,"rule":"r2","text":"m","severity":"warning"}]}]"#,
            parse: |out, code, files| stylelint::parse_stylelint(out, code, files),
            want: &["r1 Error 2:5", "r2 Warning 3:6"],
        },
        Levels {
            code: 1i32,
            name: "tinymist",
            output: "a:2:0: error: m\na:3:1: hint: m\n",
            parse: |out, code, files| tinymist::parse_tinymist(b"", out, code, files),
            want: &["tinymist/lint Error 2:1", "tinymist/lint Info 3:2"],
        },
        Levels {
            code: 1i32,
            name: "ty",
            output: "a:2:3: error[r1] m\na:4:5: warning[r2] m\nFound 2 diagnostics\n",
            parse: |out, code, files| ty::parse_ty(out, code, files),
            want: &["r1 Error 2:3", "r2 Warning 4:5"],
        },
    ];

    #[test]
    fn every_level_of_a_tool_keeps_its_meaning_and_place() {
        for run in LEVELS {
            let found = (run.parse)(run.output.as_bytes(), Some(run.code), &["a"])
                .unwrap_or_else(|error| panic!("{}: {error}", run.name));
            let shown: Vec<String> = found
                .iter()
                .map(|FileFinding { finding, .. }| {
                    let end = finding
                        .end
                        .map_or_else(String::new, |end| format!("-{}:{}", end.line, end.column));
                    format!(
                        "{} {:?} {}:{}{end}",
                        finding.rule_id, finding.severity, finding.start.line, finding.start.column
                    )
                })
                .collect();
            assert_eq!(shown, run.want, "{}", run.name);
        }
    }

    const CLEAN_REPORTS_OF_A_FAILED_RUN: &[(&str, i32, &str, Parse)] = &[
        (
            "stylelint",
            78i32,
            r#"[{"source":"a","warnings":[]}]"#,
            |out, code, files| stylelint::parse_stylelint(out, code, files),
        ),
        (
            "gplint",
            1i32,
            r#"[{"filePath":"a","errors":[]}]"#,
            |out, code, files| gplint::parse_gplint(out, code, files),
        ),
        (
            "biome",
            1i32,
            r#"{"summary":{},"diagnostics":[],"command":"lint"}"#,
            |out, code, files| biome::parse_biome_lint(out, code, files),
        ),
        (
            "phpstan",
            1i32,
            r#"{"totals":{},"files":[],"errors":[]}"#,
            |out, code, files| phpstan::parse_phpstan(out, b"", code, files),
        ),
        (
            "psscriptanalyzer",
            1i32,
            r#"{"analyzer":"1.25.0","files":[{"path":"a","diagnostics":[]}]}"#,
            |out, code, files| psscriptanalyzer::parse_psscriptanalyzer(out, code, files),
        ),
        ("fortitude", 1i32, "[]", |out, code, files| {
            fortitude::parse_fortitude(out, code, files)
        }),
        (
            "yamlfmt",
            1i32,
            "The following files had formatting differences:\n\n",
            |out, code, files| yamlfmt::parse_yamlfmt(out, code, files),
        ),
        (
            "deadnix",
            1i32,
            r#"{"file":"a","results":[]}"#,
            |out, code, files| deadnix::parse_deadnix(out, b"", code, files),
        ),
        ("keep_sorted_lint", 1i32, "[]", |out, code, files| {
            keep_sorted::parse_keep_sorted_lint(out, code, files)
        }),
        (
            "ansible_lint",
            2i32,
            r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"ansible-lint"}},"results":[]}]}"#,
            |out, code, files| ansible_lint::parse_ansible_lint(out, b"", code, files),
        ),
        ("ty", 1i32, "All checks passed!\n", |out, code, files| {
            ty::parse_ty(out, code, files)
        }),
        ("capnp", 1i32, "", |out, code, files| {
            capnp::parse_capnp(out, code, files)
        }),
        (
            "eslint",
            1i32,
            r#"[{"filePath":"a","messages":[]}]"#,
            |out, code, files| eslint::parse_eslint(out, code, files, None),
        ),
    ];

    #[test]
    fn a_clean_report_of_a_failed_run_is_an_error() {
        for (name, own_code, report, parse) in CLEAN_REPORTS_OF_A_FAILED_RUN {
            for code in [Some(*own_code), Some(101i32), None] {
                let result = parse(report.as_bytes(), code, &["a"]);
                assert!(result.is_err(), "{name} {code:?}: {result:?}");
            }
        }
    }
}
