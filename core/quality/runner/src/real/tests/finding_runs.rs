use crate::real::REAL_TOOLS;
use crate::real::tool_env::check_results;
use alloc::collections::BTreeSet;
use quality_adapter::parsers::ansible_lint::parse_ansible_lint;
use quality_adapter::parsers::bicep::parse_bicep_lint;
use quality_adapter::parsers::buf::{parse_buf_breaking, parse_buf_lint};
use quality_adapter::parsers::cfn_lint::parse_cfn_lint;
use quality_adapter::parsers::checkmake::parse_checkmake;
use quality_adapter::parsers::clang_format::parse_clang_format;
use quality_adapter::parsers::cmakelint::parse_cmakelint;
use quality_adapter::parsers::credo::parse_credo;
use quality_adapter::parsers::csharpier::parse_csharpier;
use quality_adapter::parsers::cue::{VetFiles, parse_cue, parse_cue_vet};
use quality_adapter::parsers::dart_analyze::{DartAnalyzeView, parse_dart_analyze};
use quality_adapter::parsers::dart_format::parse_dart_format;
use quality_adapter::parsers::detekt::parse_detekt;
use quality_adapter::parsers::dialyzer::parse_dialyzer;
use quality_adapter::parsers::elvis::parse_elvis;
use quality_adapter::parsers::erlfmt::parse_erlfmt;
use quality_adapter::parsers::fantomas::parse_fantomas;
use quality_adapter::parsers::gersemi::parse_gersemi;
use quality_adapter::parsers::google_java_format::parse_google_java_format;
use quality_adapter::parsers::hadolint::parse_hadolint;
use quality_adapter::parsers::helm::{Chart, parse_helm_lint};
use quality_adapter::parsers::hlint::parse_hlint;
use quality_adapter::parsers::jsonnet_lint::parse_jsonnet_lint;
use quality_adapter::parsers::jsonnetfmt::parse_jsonnetfmt;
use quality_adapter::parsers::keep_sorted::parse_keep_sorted_lint;
use quality_adapter::parsers::ktfmt::parse_ktfmt;
use quality_adapter::parsers::kubeconform::{KubeconformTarget, parse_kubeconform};
use quality_adapter::parsers::mbake::parse_mbake;
use quality_adapter::parsers::mix_format::parse_mix_format;
use quality_adapter::parsers::nixfmt::parse_nixfmt;
use quality_adapter::parsers::opa::{parse_opa_check, parse_opa_fmt};
use quality_adapter::parsers::ormolu::parse_ormolu;
use quality_adapter::parsers::pkl::parse_pkl;
use quality_adapter::parsers::pkl_lsp::parse_pkl_lsp;
use quality_adapter::parsers::pmd::parse_pmd;
use quality_adapter::parsers::qmllint::{QmllintView, parse_qmllint};
use quality_adapter::parsers::redocly::parse_redocly;
use quality_adapter::parsers::regal::parse_regal;
use quality_adapter::parsers::rustfmt::parse_rustfmt;
use quality_adapter::parsers::sarif::parse_sarif;
use quality_adapter::parsers::scalafix::parse_scalafix;
use quality_adapter::parsers::scalafmt::parse_scalafmt;
use quality_adapter::parsers::sqlfluff::parse_sqlfluff;
use quality_adapter::parsers::staticcheck::parse_staticcheck;
use quality_adapter::parsers::swiftlint::parse_swiftlint;
use quality_adapter::parsers::terraform::parse_terraform;
use quality_adapter::parsers::terraform_validate::{
    parse_terraform_init, parse_terraform_validate,
};
use quality_adapter::parsers::tflint::parse_tflint;
use quality_adapter::parsers::weeder::parse_weeder;
use quality_adapter::parsers::zizmor::parse_zizmor;
use quality_exec_schema::schema::Results;
use quality_exec_schema::spawn::Output;
use quality_finding::ColumnEncoding;
use quality_finding::common::{FileFinding, ParseError};
use quality_parsers_markup::biome::{parse_biome_format, parse_biome_lint};
use quality_parsers_markup::chktex::parse_chktex;
use quality_parsers_markup::djlint::{parse_djlint, parse_djlint_format};
use quality_parsers_markup::docstrfmt::parse_docstrfmt;
use quality_parsers_markup::eslint::{parse_eslint, parse_graphql_eslint};
use quality_parsers_markup::gplint::parse_gplint;
use quality_parsers_markup::lychee::parse_lychee;
use quality_parsers_markup::prettier::parse_prettier_check_with_sources;
use quality_parsers_markup::remark::parse_remark;
use quality_parsers_markup::stylelint::parse_stylelint;
use quality_parsers_markup::taplo::{parse_taplo_format_check, parse_taplo_lint};
use quality_parsers_markup::typos::parse_typos;
use quality_parsers_markup::vale::parse_vale;
use quality_parsers_markup::yamlfmt::parse_yamlfmt;
use quality_parsers_markup::yamllint::parse_yamllint;
use quality_parsers_scripting::julia_format::parse_julia_format;
use quality_parsers_scripting::perlcritic::parse_perlcritic;
use quality_parsers_scripting::perltidy::parse_perltidy;
use quality_parsers_scripting::phpcs::parse_phpcs;
use quality_parsers_scripting::phpstan::parse_phpstan;
use quality_parsers_scripting::pydoclint::parse_pydoclint;
use quality_parsers_scripting::rubocop::parse_rubocop;
use quality_parsers_scripting::shfmt::parse_shfmt;
use quality_parsers_scripting::sorbet::parse_sorbet;
use quality_parsers_scripting::stylua::parse_stylua;
use quality_parsers_scripting::ty::parse_ty;
use std::path::Path;

type Found = Result<Vec<FileFinding>, ParseError>;
type OneStream = fn(&[u8], Option<i32>, &[&str]) -> Found;
type TwoStreams = fn(&[u8], &[u8], Option<i32>, &[&str]) -> Found;

enum Parse {
    Both(TwoStreams),
    Stderr(OneStream),
    Stdout(OneStream),
    With(fn(&Run) -> Found),
}

pub(super) fn results_of(command: &str) -> Results {
    let (tool, subcommand) = command.split_once(' ').unwrap_or((command, ""));
    check_results(tool, subcommand)
}

struct Run {
    code: i32,
    files: &'static [&'static str],
    parse: Parse,
    stderr: &'static str,
    stdout: &'static str,
    tool: &'static str,
}

impl Run {
    fn findings(&self) -> Found {
        let (stdout, stderr) = (self.stdout.as_bytes(), self.stderr.as_bytes());
        match self.parse {
            Parse::Both(parse) => parse(stdout, stderr, Some(self.code), self.files),
            Parse::Stderr(parse) => parse(stderr, Some(self.code), self.files),
            Parse::Stdout(parse) => parse(stdout, Some(self.code), self.files),
            Parse::With(parse) => parse(self),
        }
    }
}

fn cue_fmt(run: &Run) -> Found {
    parse_cue(
        run.stdout.as_bytes(),
        run.stderr.as_bytes(),
        Some(run.code),
        run.files,
        Path::new("/s"),
    )
}

fn cue_vet(run: &Run) -> Found {
    let files = VetFiles {
        known: &["/s/a.cue", "/s/lib/v.cue"],
        module: "/s/a.cue",
        owned: run.files,
        package: "/s/a.cue",
    };
    parse_cue_vet(
        run.stdout.as_bytes(),
        run.stderr.as_bytes(),
        Some(run.code),
        &files,
        Path::new("/s"),
    )
}

const RUNS: &[Run] = &[
    Run {
        tool: "ansible_lint",
        parse: Parse::Both(parse_ansible_lint),
        code: 2,
        files: &["/scratch/a.yml", "/scratch/b.yml"],
        stdout: r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"ansible-lint"}},"originalUriBaseIds":{"SRCROOT":{"uri":"file:///scratch/"}},"results":[{"ruleId":"name[missing]","level":"error","message":{"text":"msg"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"a.yml","uriBaseId":"SRCROOT"},"region":{"startLine":3}}}]},{"ruleId":"fqcn[action-core]","level":"error","message":{"text":"msg"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"b.yml","uriBaseId":"SRCROOT"},"region":{"startLine":3}}}]}]}]}"#,
        stderr: "",
    },
    Run {
        tool: "ast_grep",
        parse: Parse::With(|run| {
            parse_sarif(
                "ast_grep",
                run.stdout.as_bytes(),
                Some(run.code),
                run.files,
                ColumnEncoding::Utf8,
            )
        }),
        code: 1,
        files: &["C:/src/a.cs"],
        stdout: r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"t"}},"results":[{"ruleId":"R","message":{"text":"m"},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"src/a.cs"},"region":{"startLine":3}}}]}]}]}"#,
        stderr: "",
    },
    Run {
        tool: "biome",
        parse: Parse::Stdout(parse_biome_format),
        code: 1,
        files: &["/s/fmt.js"],
        stdout: r#"{"summary":{"changed":0,"unchanged":1},"diagnostics":[{"severity":"error","message":"Formatter would have printed the following content:","category":"format","location":{"path":"/s/fmt.js","start":{"line":0,"column":0},"end":{"line":0,"column":0}}}],"command":"format"}"#,
        stderr: "",
    },
    Run {
        tool: "biome",
        parse: Parse::Stdout(parse_biome_lint),
        code: 1,
        files: &["/s/dirty.js"],
        stdout: r#"{"summary":{"changed":0,"unchanged":1},"diagnostics":[{"severity":"warning","message":"This variable unusedVar is unused.","category":"lint/correctness/noUnusedVariables","location":{"path":"/s/dirty.js","start":{"line":1,"column":7},"end":{"line":1,"column":16}}}],"command":"lint"}"#,
        stderr: "",
    },
    Run {
        tool: "bicep lint",
        parse: Parse::Stdout(parse_bicep_lint),
        code: 1,
        files: &["/s/br.bicep"],
        stdout: r#"{"$schema": "https://schemastore.azurewebsites.net/schemas/json/sarif-2.1.0.json", "version": "2.1.0", "runs": [{"tool": {"driver": {"name": "bicep"}}, "results": [{"ruleId": "BCP033", "level": "error", "message": {"text": "Expected a value of type \"string\" but the provided value is of type \"1\". [https://aka.ms/bicep/core-diagnostics#BCP033]"}, "locations": [{"physicalLocation": {"artifactLocation": {"uri": "file:///s/br.bicep"}, "region": {"startLine": 1, "charOffset": 19}}}]}], "columnKind": "utf16CodeUnits"}]}"#,
        stderr: "",
    },
    Run {
        tool: "buf",
        parse: Parse::With(|run| {
            parse_buf_breaking(run.stdout.as_bytes(), Some(run.code), run.files, &[])
        }),
        code: 100,
        files: &["/s/order/v1/order.proto"],
        stdout: r#"{"end_column":1,"end_line":1,"message":"Previously present field \"2\" with name \"name\" on message \"Order\" was deleted.","path":"/s/order/v1/order.proto","start_column":1,"start_line":1,"type":"FIELD_NO_DELETE"}"#,
        stderr: "",
    },
    Run {
        tool: "buf",
        parse: Parse::With(|run| {
            parse_buf_lint(run.stdout.as_bytes(), Some(run.code), run.files, &[])
        }),
        code: 100,
        files: &["/s/item/v1/item.proto"],
        stdout: r#"{"path": "/s/item/v1/item.proto", "start_line": 5, "start_column": 19, "type": "COMPILE", "message": "syntax error: unexpected '{'"}"#,
        stderr: "",
    },
    Run {
        tool: "cfn_lint",
        parse: Parse::Both(parse_cfn_lint),
        code: 2,
        files: &["/scratch/uni.yaml"],
        stdout: r#"[{"Filename":"/scratch/uni.yaml","Id":"23584b27-be70-3723-528b-937186cd238c","Level":"Error","Location":{"End":{"ColumnNumber":19,"LineNumber":6},"Path":null,"Start":{"ColumnNumber":18,"LineNumber":6}},"Message":"did not find expected key","Rule":{"Id":"E0000"}}]"#,
        stderr: "",
    },
    Run {
        tool: "cfn_lint",
        parse: Parse::Both(parse_cfn_lint),
        code: 4,
        files: &["/scratch/warn.yaml"],
        stdout: r#"[{"Filename":"/scratch/warn.yaml","Id":"d65377d7-c0bb-ccaa-e2e6-3e2b33db0252","Level":"Warning","Location":{"End":{"ColumnNumber":9,"LineNumber":3},"Path":["Parameters","Unused"],"Start":{"ColumnNumber":3,"LineNumber":3}},"Message":"Parameter Unused not used.","Rule":{"Id":"W2001"}}]"#,
        stderr: "",
    },
    Run {
        tool: "cfn_lint",
        parse: Parse::Both(parse_cfn_lint),
        code: 6,
        files: &["/scratch/err.yaml", "/scratch/warn.yaml"],
        stdout: r#"[{"Filename":"/scratch/err.yaml","Id":"7020632d-c87f-0e1b-508e-f56cf783d086","Level":"Error","Location":{"End":{"ColumnNumber":12,"LineNumber":7},"Path":["Resources","Bucket","Properties","Bogus"],"Start":{"ColumnNumber":7,"LineNumber":7}},"Message":"Additional properties are not allowed ('Bogus' was unexpected)","Rule":{"Id":"E3002"}},{"Filename":"/scratch/warn.yaml","Id":"d65377d7-c0bb-ccaa-e2e6-3e2b33db0252","Level":"Warning","Location":{"End":{"ColumnNumber":9,"LineNumber":3},"Path":["Parameters","Unused"],"Start":{"ColumnNumber":3,"LineNumber":3}},"Message":"Parameter Unused not used.","Rule":{"Id":"W2001"}}]"#,
        stderr: "",
    },
    Run {
        tool: "cfn_lint",
        parse: Parse::Both(parse_cfn_lint),
        code: 8,
        files: &["/scratch/warn.yaml"],
        stdout: r#"[{"Filename":"/scratch/warn.yaml","Id":"d65377d7-c0bb-ccaa-e2e6-3e2b33db0252","Level":"Informational","Location":{"End":{"ColumnNumber":9,"LineNumber":3},"Path":["Parameters","Unused"],"Start":{"ColumnNumber":3,"LineNumber":3}},"Message":"Parameter Unused not used.","Rule":{"Id":"W2001"}}]"#,
        stderr: "",
    },
    Run {
        tool: "checkmake",
        parse: Parse::With(|run| {
            parse_checkmake(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                run.files,
                Some("/scratch/dx-checkmake-default/checkmake.ini"),
            )
        }),
        code: 1,
        files: &["Makefile", "sub/GNUmakefile", "bad.mk"],
        stdout: "",
        stderr: "2026/10/28 00:28:58 Using configuration file: \"/scratch/dx-checkmake-default/checkmake.ini\"\n2026/10/28 00:28:58 Parsed configuration:\n\nError: failed to parse \"bad.mk\": Error opening the provided filepath 'bad.mk'\n",
    },
    Run {
        tool: "checkmake",
        parse: Parse::With(|run| {
            parse_checkmake(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                run.files,
                Some("/scratch/dx-checkmake-default/checkmake.ini"),
            )
        }),
        code: 1,
        files: &["Makefile", "sub/GNUmakefile", "bad.mk"],
        stdout: r#"[{"rule":"minphony","violation":"Required target \"all\" must be declared PHONY.","file_name":"Makefile","line_number":1},{"rule":"minphony","violation":"Required target \"test\" is missing from the Makefile.","file_name":"sub/GNUmakefile","line_number":-1}]"#,
        stderr: "2026/10/28 00:28:58 Using configuration file: \"/scratch/dx-checkmake-default/checkmake.ini\"\n2026/10/28 00:28:58 Parsed configuration:\n\nError: violations found (2)\n",
    },
    Run {
        tool: "chktex",
        parse: Parse::Both(parse_chktex),
        code: 2,
        files: &["/s/doc/a.tex"],
        stdout: "/s/doc/a.tex:3:5:2:Warning:24:Delete this space: it is odd.\n",
        stderr: "",
    },
    Run {
        tool: "chktex",
        parse: Parse::Both(parse_chktex),
        code: 3,
        files: &["/s/doc/a.tex"],
        stdout: "/s/doc/a.tex:3:5:2:Warning:24:Delete this space: it is odd.\n/s/doc/a.tex:1:1:0:Error:11:Bad thing\n",
        stderr: "",
    },
    Run {
        tool: "clang_format",
        parse: Parse::Stderr(parse_clang_format),
        code: 1,
        files: &["cc/tests/fixtures/clang_format/Sample.c"],
        stdout: "",
        stderr: "cc/tests/fixtures/clang_format/Sample.c:1:11: error: code should be clang-formatted [-Wclang-format-violations]\nint greet( const char*name){return 0;}\n          ^\n",
    },
    Run {
        tool: "cmakelint",
        parse: Parse::Both(parse_cmakelint),
        code: 1,
        files: &["CMakeLists.txt", "sub/a.cmake", "w:x/b.cmake"],
        stdout: "w:x/b.cmake:3: m [a/b]\n",
        stderr: "Total Errors: 1\n",
    },
    Run {
        tool: "credo",
        parse: Parse::Both(parse_credo),
        code: 1,
        files: &["lib/a.ex", "lib/b.ex"],
        stdout: r#"{"issues":[]}"#,
        stderr: "info: x\ndx-credo: {\"invalid\":[{\"path\":\"lib/b.ex\",\"line\":2,\"column\":8,\"message\":\"missing terminator: )\"}]}\n",
    },
    Run {
        tool: "csharpier",
        parse: Parse::Stderr(parse_csharpier),
        code: 1,
        files: &["csharpier/Sample.cs"],
        stdout: "",
        stderr: "Error ./csharpier/Sample.cs - Was not formatted.\n",
    },
    Run {
        tool: "cue fmt",
        parse: Parse::With(cue_fmt),
        code: 1,
        files: &["/s/d.cue"],
        stdout: "diff d.cue.orig d.cue\n--- d.cue.orig\n+++ d.cue\n@@ -1,2 +1,3 @@\n package p\n-a:   1\n+\n+a: 1\n",
        stderr: "",
    },
    Run {
        tool: "cue fmt",
        parse: Parse::With(cue_fmt),
        code: 1,
        files: &["/s/b.cue"],
        stdout: "",
        stderr: "expected '}', found 'EOF':\n    ./b.cue:2:6\n",
    },
    Run {
        tool: "cue fmt",
        parse: Parse::With(cue_fmt),
        code: 1,
        files: &["/s/lib/a.cue"],
        stdout: "",
        stderr: "no language version declared in module.cue\n",
    },
    Run {
        tool: "cue fmt",
        parse: Parse::With(cue_fmt),
        code: 1,
        files: &["/s/lib/a.cue"],
        stdout: "",
        stderr: "invalid module file /s/cue.mod/module.cue: malformed module path \"example.com/A B@v0\": invalid char 'A'\n",
    },
    Run {
        tool: "cue vet",
        parse: Parse::With(cue_vet),
        code: 1,
        files: &["/s/a.cue"],
        stdout: "",
        stderr: "a: conflicting values 2 and 1:\n    ./lib/v.cue:2:4\n    ./lib/v.cue:2:8\n",
    },
    Run {
        tool: "cue vet",
        parse: Parse::With(cue_vet),
        code: 1,
        files: &["/s/a.cue"],
        stdout: "",
        stderr: "#T.l: structural cycle\n",
    },
    Run {
        tool: "cue vet",
        parse: Parse::With(cue_vet),
        code: 1,
        files: &["/s/a.cue"],
        stdout: "",
        stderr: "bar: 2 errors in empty disjunction\n",
    },
    Run {
        tool: "cue vet",
        parse: Parse::With(cue_vet),
        code: 1,
        files: &["/s/a.cue"],
        stdout: "",
        stderr: "no language version declared in module.cue; run 'cue mod fix'\n",
    },
    Run {
        tool: "dart",
        parse: Parse::With(|run| {
            parse_dart_analyze(
                run.stdout.as_bytes(),
                Some(run.code),
                run.files,
                "/s/analysis_options.yaml",
                DartAnalyzeView::Lint,
            )
        }),
        code: 2,
        files: &["/s/lib/a.dart"],
        stdout: r#"{"version":1,"diagnostics":[{"code":"c","severity":"WARNING","type":"HINT","location":{"file":"/s/lib/a.dart","range":{"start":{"offset":3,"line":2,"column":5},"end":{"offset":4,"line":2,"column":6}}},"problemMessage":"bad.","correctionMessage":"Fix it."}]}"#,
        stderr: "",
    },
    Run {
        tool: "dart",
        parse: Parse::With(|run| {
            parse_dart_analyze(
                run.stdout.as_bytes(),
                Some(run.code),
                run.files,
                "/s/analysis_options.yaml",
                DartAnalyzeView::Typecheck,
            )
        }),
        code: 3,
        files: &["/s/lib/a.dart"],
        stdout: r#"{"version":1,"diagnostics":[{"code":"c","severity":"ERROR","type":"COMPILE_TIME_ERROR","location":{"file":"/s/lib/a.dart","range":{"start":{"offset":3,"line":2,"column":5},"end":{"offset":4,"line":2,"column":6}}},"problemMessage":"bad.","correctionMessage":"Fix it."}]}"#,
        stderr: "",
    },
    Run {
        tool: "dart",
        parse: Parse::Both(parse_dart_format),
        code: 1,
        files: &["D:/w/dirty.dart"],
        stdout: "Changed d:/w/dirty.dart\nFormatted 1 files (1 changed) in 0.01 seconds.\n",
        stderr: "",
    },
    Run {
        tool: "dart",
        parse: Parse::Both(parse_dart_format),
        code: 65,
        files: &["D:\\w\\bad.dart"],
        stdout: "Formatted 0 files (0 changed) in 0.00 seconds.\n",
        stderr: "line 2, column 1 of d:/w/bad.dart: Expected an identifier.\n",
    },
    Run {
        tool: "detekt",
        parse: Parse::Stdout(parse_detekt),
        code: 2,
        files: &["src/A.kt"],
        stdout: "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<checkstyle version=\"4.3\">\n<file name=\"/scratch/src/A.kt\">\n\t<error line=\"3\" column=\"13\" severity=\"info\" message=\"Private function `unused` is unused.\" source=\"detekt.UnusedPrivateMember\" />\n</file>\n</checkstyle>\n",
        stderr: "",
    },
    Run {
        tool: "dialyzer",
        parse: Parse::Stdout(parse_dialyzer),
        code: 2,
        files: &["and.erl"],
        stdout: "  Proceeding with analysis...\nUnknown types:\n  foo:t/0 (and.erl:3:14)\n done in 0m0.05s\n",
        stderr: "",
    },
    Run {
        tool: "djlint",
        parse: Parse::Stdout(parse_djlint),
        code: 1,
        files: &["/s/a/page.html", "/s/b/page.html"],
        stdout: "a/page.html:1:1: H001 x\n",
        stderr: "",
    },
    Run {
        tool: "djlint",
        parse: Parse::Stdout(parse_djlint_format),
        code: 1,
        files: &["/s/templates/base.html", "/s/templates/page.html"],
        stdout: "Checking 2/2 files\n\n\ntemplates/page.html\n───\n@@ -1,3 +1,3 @@\n\n <div>\n-<p>hi</p>\n+    <p>hi</p>\n </div>\n\n1 file would be updated.\n\n",
        stderr: "",
    },
    Run {
        tool: "docstrfmt",
        parse: Parse::Both(parse_docstrfmt),
        code: 1,
        files: &["/w/a.rst", "/w/b.rst", "/w/sp ace/c.rst"],
        stdout: "",
        stderr: "File '/w/a.rst' could be reformatted.\nFile '/w/sp ace/c.rst' could be reformatted.\n2 out of 3 files could be reformatted.\nDone! 🎉\n",
    },
    Run {
        tool: "elvis",
        parse: Parse::Both(parse_elvis),
        code: 1,
        files: &["a.erl"],
        stdout: "a.erl:3:r:At line 3, column 4\n",
        stderr: "",
    },
    Run {
        tool: "erlfmt",
        parse: Parse::Both(parse_erlfmt),
        code: 1,
        files: &["src/dirty.erl", "src/clean.erl"],
        stdout: "",
        stderr: "Checking formatting...\n[warn] src/dirty.erl\n[warn] Code style issues found in the above file(s). Forgot to run erlfmt?\n",
    },
    Run {
        tool: "erlfmt",
        parse: Parse::Both(parse_erlfmt),
        code: 4,
        files: &["src/bad.erl", "src/dirty.erl"],
        stdout: "",
        stderr: "src/bad.erl:7: bad attribute\n",
    },
    Run {
        tool: "eslint",
        parse: Parse::Stdout(|stdout, code, files| parse_eslint(stdout, code, files, None)),
        code: 1,
        files: &["/s/a.js"],
        stdout: r#"[{"filePath":"/s/a.js","messages":[{"ruleId":"no-undef","severity":2,"message":"m","line":1,"column":17,"endLine":1,"endColumn":27}]}]"#,
        stderr: "",
    },
    Run {
        tool: "fantomas",
        parse: Parse::With(|run| {
            parse_fantomas(
                run.stdout.as_bytes(),
                Some(run.code),
                run.files,
                Path::new("/scratch"),
            )
        }),
        code: 1,
        files: &["a.fs"],
        stdout: r#"{"files": [{"path": "a.fs", "status": "error", "message": "bad"}]}"#,
        stderr: "",
    },
    Run {
        tool: "fantomas",
        parse: Parse::With(|run| {
            parse_fantomas(
                run.stdout.as_bytes(),
                Some(run.code),
                run.files,
                Path::new("/scratch"),
            )
        }),
        code: 99,
        files: &["core/Sample.fs"],
        stdout: r#"{"files": [{"path": "/scratch/core/Sample.fs", "status": "needs-formatting"}]}"#,
        stderr: "",
    },
    Run {
        tool: "gersemi",
        parse: Parse::Both(parse_gersemi),
        code: 1,
        files: &[
            "/w/a.cmake",
            "/w/b.cmake",
            "/w/bad.cmake",
            "/w/sp ace/c.cmake",
        ],
        stdout: "--- /w/b.cmake\n+++ /w/b.cmake\n@@ -1,3 +1,3 @@\n-project(  foo )\n+project(foo)\n",
        stderr: "/w/b.cmake would be reformatted\n",
    },
    Run {
        tool: "gersemi",
        parse: Parse::Both(parse_gersemi),
        code: 123,
        files: &[
            "/w/a.cmake",
            "/w/b.cmake",
            "/w/bad.cmake",
            "/w/sp ace/c.cmake",
        ],
        stdout: "",
        stderr: "/w/bad.cmake: 3:2: unbalanced parentheses\n\n ^\n\n",
    },
    Run {
        tool: "google_java_format",
        parse: Parse::Stdout(parse_google_java_format),
        code: 1,
        files: &["/s/Dirty.java"],
        stdout: "/s/Dirty.java\n",
        stderr: "",
    },
    Run {
        tool: "gplint",
        parse: Parse::Stdout(parse_gplint),
        code: 1,
        files: &["/s/a.feature"],
        stdout: r#"[{"filePath":"/s/a.feature","errors":[{"level":2,"message":"m","rule":"no-duplicate-tags","line":1,"column":9}]}]"#,
        stderr: "",
    },
    Run {
        tool: "graphql_eslint",
        parse: Parse::Stdout(parse_graphql_eslint),
        code: 1,
        files: &["/s/api/bad.graphql"],
        stdout: r#"[{"filePath":"/s/api/bad.graphql","messages":[{"ruleId":null,"fatal":true,"severity":2,"message":"Parsing error: [graphql-eslint] Syntax Error: Expected Name, found \"{\".","line":2,"column":15}],"errorCount":1}]"#,
        stderr: "",
    },
    Run {
        tool: "hadolint",
        parse: Parse::Both(parse_hadolint),
        code: 1,
        files: &["sub2/Dockerfile"],
        stdout: r#"[{"code":"DL1000","column":4,"file":"sub2/Dockerfile","level":"error","line":2,"message":"missing whitespace"}]"#,
        stderr: "",
    },
    Run {
        tool: "helm lint",
        parse: Parse::With(|run| {
            let chart = Chart {
                dir: "/s/c",
                files: run.files,
                values: &[],
            };
            parse_helm_lint(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                &chart,
            )
        }),
        code: 1,
        files: &["/s/c/Chart.yaml", "/s/c/templates/cm.yaml"],
        stdout: "==> Linting /s/c\n[ERROR] templates/: parse error at (c/templates/cm.yaml:1): function \"nofunc\" not defined\n\n",
        stderr: "Error: 1 chart(s) linted, 1 chart(s) failed\n",
    },
    Run {
        tool: "helm lint",
        parse: Parse::With(|run| {
            let chart = Chart {
                dir: "/s/demo",
                files: run.files,
                values: &[],
            };
            parse_helm_lint(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                &chart,
            )
        }),
        code: 1,
        files: &["/s/demo/Chart.yaml", "/s/demo/templates/cm.yaml"],
        stdout: "==> Linting /s/demo\n[ERROR] templates/: parse error at (demo/charts/dep/templates/only_in_dep.yaml:1): function \"nofunc\" not defined\n\n",
        stderr: "Error: 1 chart(s) linted, 1 chart(s) failed\n",
    },
    Run {
        tool: "helm lint",
        parse: Parse::With(|run| {
            let chart = Chart {
                dir: "/s/c",
                files: run.files,
                values: &[("v/bad.yaml", "/s/v/bad.yaml")],
            };
            parse_helm_lint(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                &chart,
            )
        }),
        code: 1,
        files: &["/s/c/Chart.yaml", "/s/c/templates/x.yaml"],
        stdout: "",
        stderr: "Error: failed to parse /s/v/bad.yaml: cannot unmarshal yaml document: error converting YAML to JSON: yaml: line 1: did not find expected node content\n",
    },
    Run {
        tool: "hlint",
        parse: Parse::Both(parse_hlint),
        code: 1,
        files: &["/s/haskell/A.hs", "/s/haskell/B.hs"],
        stdout: r#"[{"module":[],"decl":[],"severity":"Error","hint":"Parse error: on input `='","file":"/s/haskell/B.hs","startLine":3,"startColumn":11,"endLine":3,"endColumn":12,"from":"  x\n","to":null,"note":[],"refactorings":"[]"}]"#,
        stderr: "",
    },
    Run {
        tool: "jsonnet_lint",
        parse: Parse::Both(parse_jsonnet_lint),
        code: 2,
        files: &["/s/jsonnet/a.jsonnet", "/s/jsonnet/lib.libsonnet"],
        stdout: "",
        stderr: "/s/jsonnet/a.jsonnet:2:1 Unexpected end of file\n\n\n\n\nProblems found!\n",
    },
    Run {
        tool: "jsonnetfmt",
        parse: Parse::Both(parse_jsonnetfmt),
        code: 1,
        files: &["/s/jsonnet/Sample.jsonnet", "/s/jsonnet/lib.libsonnet"],
        stdout: "",
        stderr: " Unexpected end of file\n",
    },
    Run {
        tool: "jsonnetfmt",
        parse: Parse::Both(parse_jsonnetfmt),
        code: 1,
        files: &["/s/a", "/s/a.b"],
        stdout: "",
        stderr: "/s/a.b:2:1 Unexpected\n",
    },
    Run {
        tool: "jsonnetfmt",
        parse: Parse::Both(parse_jsonnetfmt),
        code: 2,
        files: &["/s/jsonnet/Sample.jsonnet", "/s/jsonnet/lib.libsonnet"],
        stdout: "/s/jsonnet/Sample.jsonnet\n",
        stderr: "",
    },
    Run {
        tool: "julia_format",
        parse: Parse::Both(parse_julia_format),
        code: 1,
        files: &["src/dirty.jl", "src/clean.jl"],
        stdout: "src/dirty.jl\n",
        stderr: "",
    },
    Run {
        tool: "keep_sorted",
        parse: Parse::Stdout(parse_keep_sorted_lint),
        code: 1,
        files: &["notes.txt"],
        stdout: "[\n  {\n    \"path\": \"notes.txt\",\n    \"lines\": {\n      \"start\": 2,\n      \"end\": 4\n    },\n    \"message\": \"These lines are out of order.\",\n    \"fixes\": [\n      {\n        \"replacements\": [\n          {\n            \"lines\": {\n              \"start\": 2,\n              \"end\": 4\n            },\n            \"new_content\": \"a\\nb\\nc\\n\"\n          }\n        ]\n      }\n    ]\n  }\n]\n",
        stderr: "",
    },
    Run {
        tool: "ktfmt",
        parse: Parse::Stdout(parse_ktfmt),
        code: 1,
        files: &["/s/Dirty.kt"],
        stdout: "/s/Dirty.kt\n",
        stderr: "",
    },
    Run {
        tool: "kubeconform",
        parse: Parse::With(|run| {
            parse_kubeconform(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                &[KubeconformTarget {
                    documents: &[],
                    file: "k8s/m.yaml",
                    reported: "k8s/m.yaml",
                }],
            )
        }),
        code: 1,
        files: &["k8s/m.yaml"],
        stdout: r#"{"filename":"k8s/m.yaml","kind":"Service","name":"b","version":"v1","status":"statusInvalid","msg":"x","validationErrors":[{"path":"/spec/ports","msg":"expected array, but got string"}]}"#,
        stderr: "",
    },
    Run {
        tool: "lychee",
        parse: Parse::Both(parse_lychee),
        code: 2,
        files: &["/s/README.md"],
        stdout: r#"{"total":1,"errors":1,"success_map":{},"error_map":{"/s/README.md":[{"url":"file:///s/docs/missing.md","status":{"text":"File not found. Check if file exists and path is correct","details":"x"},"span":{"line":4,"column":1}}]},"timeout_map":{},"excluded_map":{}}"#,
        stderr: "",
    },
    Run {
        tool: "mbake",
        parse: Parse::Both(parse_mbake),
        code: 1,
        files: &["/w/Makefile", "/w/b.mk", "/w/sp ace/c.mk"],
        stdout: "/w/Makefile:1: Warning: Consider adding .PHONY declaration for targets: foo\nWould reformat: /w/Makefile\nWould reformat: /w/sp ace/c.mk\n\nSummary: Processed 3 files\n✓ Files would be reformatted\n",
        stderr: "",
    },
    Run {
        tool: "mbake",
        parse: Parse::Both(parse_mbake),
        code: 2,
        files: &["/w/Makefile"],
        stdout: "/w/Makefile:5: Error: Duplicate target 'all' defined at lines 2 and 5. Second definition will override the first.\n",
        stderr: "",
    },
    Run {
        tool: "mix_format",
        parse: Parse::With(|run| {
            parse_mix_format(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                run.files,
                Path::new("/s"),
            )
        }),
        code: 1,
        files: &["/s/lib/d.ex"],
        stdout: "",
        stderr: "mix format failed for file: lib/d.ex\n",
    },
    Run {
        tool: "nixfmt",
        parse: Parse::Both(parse_nixfmt),
        code: 1,
        files: &["/s/d.nix"],
        stdout: "",
        stderr: "/s/d.nix: not formatted\n",
    },
    Run {
        tool: "nixfmt",
        parse: Parse::Both(parse_nixfmt),
        code: 1,
        files: &["/s/b.nix"],
        stdout: "",
        stderr: "/s/b.nix:2:1:\n  |\n2 | <empty line>\n  | ^\nunexpected end of input\nexpecting expression\n\n",
    },
    Run {
        tool: "opa",
        parse: Parse::Both(parse_opa_check),
        code: 1,
        files: &["/s/a.rego", "/s/b.rego"],
        stdout: "",
        stderr: r#"{"errors":[{"message":"empty module","code":"rego_parse_error","location":{"file":"/s/a.rego","row":0,"col":0}}]}"#,
    },
    Run {
        tool: "opa",
        parse: Parse::With(|run| {
            parse_opa_fmt(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                b"# c\n",
                run.files[0],
            )
        }),
        code: 2,
        files: &["/s/a.rego"],
        stdout: "",
        stderr: "failed to format Rego source file: /s/a.rego:0: rego_parse_error: empty module\n",
    },
    Run {
        tool: "ormolu",
        parse: Parse::Both(parse_ormolu),
        code: 100,
        files: &["/s/a.hs", "/s/b.hs"],
        stdout: "",
        stderr: "/s/a.hs\n@@ -1,4 +1,5 @@\n  module B where\n- main::IO()\n- main   =   putStrLn    \"héllo\"\n\n+ main :: IO ()\n+ main = putStrLn \"héllo\"\n+\n",
    },
    Run {
        tool: "ormolu",
        parse: Parse::Both(parse_ormolu),
        code: 102,
        files: &["/s/a.hs", "/s/b.hs"],
        stdout: "",
        stderr: "/s/b.hs:2:8\n  The GHC parser (in Haddock mode) failed:\n  [GHC-58481] parse error on input `='\n/s/a.hs\n@@ -1,2 +1,2 @@\n  module A where\n- a   = 1\n+ a = 1\n\n",
    },
    Run {
        tool: "ormolu",
        parse: Parse::Both(parse_ormolu),
        code: 11,
        files: &["/s/a.hs", "/s/b.hs"],
        stdout: "",
        stderr: "/s/a.hs\n  Comment missing in the output: -- x\n\n  The comments of the output do not correspond to the comments of\n  the input.\n  Please, consider reporting the bug.\n  To format anyway, use --unsafe.\n",
    },
    Run {
        tool: "ormolu",
        parse: Parse::Both(parse_ormolu),
        code: 3,
        files: &["/s/a.hs", "/s/b.hs"],
        stdout: "",
        stderr: "/s/b.hs:(2,8)-(3,4): error:\n  The GHC parser failed:\n  parse error on input `='\n",
    },
    Run {
        tool: "ormolu",
        parse: Parse::Both(parse_ormolu),
        code: 5,
        files: &["/s/a.hs", "/s/b.hs"],
        stdout: "",
        stderr: "/s/a.hs\n@@ -1,2 +1,2 @@\n  module A where\n- a   = 1\n+ a = 1\n\n  AST of input and AST of formatted code differ.\n    at /s/a.hs:2:1-5\n  Please, consider reporting the bug.\n  To format anyway, use --unsafe.\n",
    },
    Run {
        tool: "ormolu",
        parse: Parse::Both(parse_ormolu),
        code: 6,
        files: &["/s/a.hs", "/s/b.hs"],
        stdout: "",
        stderr: "/s/a.hs\n@@ -1,2 +1,2 @@\n  module A where\n- a   = 1\n+ a = 1\n\n  Formatting is not idempotent.\n  Please, consider reporting the bug.\n",
    },
    Run {
        tool: "perlcritic",
        parse: Parse::Stdout(parse_perlcritic),
        code: 2,
        files: &["/s/a.pl", "/s/b.pl"],
        stdout: "dx\t/s/b.pl\t1\t1\t5\tP::Q\ta:\tb\n",
        stderr: "",
    },
    Run {
        tool: "perltidy",
        parse: Parse::With(|run| {
            parse_perltidy(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                run.stdout.as_bytes(),
                run.files[0],
            )
        }),
        code: 2,
        files: &["/s/a.pm"],
        stdout: "sub f { my $x = (1;\n",
        stderr: "/s/a.pm: Begin Error Output Stream\n/s/a.pm:1: final indentation level: 2\n/s/a.pm:1: Formatting will be skipped because level error '2' exceeds -maxle=1; use -maxle=-1 to force formatting\n/s/a.pm: \n/s/a.pm: Final nesting depth of '{'s is 1\n/s/a.pm:1: To save a full .LOG file rerun with -g\n",
    },
    Run {
        tool: "phpcs",
        parse: Parse::Stdout(parse_phpcs),
        code: 1,
        files: &["/s/a.php"],
        stdout: r#"{"totals":{"errors":1,"warnings":1,"fixable":1},"files":{"/s/a.php":{"errors":1,"warnings":1,"messages":[{"message":"Line exceeds 120 characters","source":"Generic.Files.LineLength.TooLong","severity":5,"fixable":false,"type":"WARNING","line":9,"column":121},{"message":"Missing blank line after opening tag","source":"PSR12.Files.OpenTag.NotAlone","severity":5,"fixable":true,"type":"ERROR","line":2,"column":1}]}}}"#,
        stderr: "",
    },
    Run {
        tool: "phpcs",
        parse: Parse::Stdout(parse_phpcs),
        code: 2,
        files: &["/s/a.php"],
        stdout: r#"{"totals":{"errors":1,"warnings":0,"fixable":0},"files":{"/s/a.php":{"errors":1,"warnings":0,"messages":[{"message":"boom","source":"Internal.NoCodeFound","severity":5,"fixable":false,"type":"ERROR","line":1,"column":1}]}}}"#,
        stderr: "",
    },
    Run {
        tool: "phpcs",
        parse: Parse::Stdout(parse_phpcs),
        code: 3,
        files: &["/s/a.php"],
        stdout: r#"{"totals":{"errors":1,"warnings":1,"fixable":1},"files":{"/s/a.php":{"errors":1,"warnings":1,"messages":[{"message":"Line exceeds 120 characters","source":"Generic.Files.LineLength.TooLong","severity":5,"fixable":false,"type":"WARNING","line":9,"column":121},{"message":"Missing blank line after opening tag","source":"PSR12.Files.OpenTag.NotAlone","severity":5,"fixable":true,"type":"ERROR","line":2,"column":1}]}}}"#,
        stderr: "",
    },
    Run {
        tool: "phpstan",
        parse: Parse::Both(parse_phpstan),
        code: 1,
        files: &["/s/a.php"],
        stdout: r#"{"totals":{"errors":0,"file_errors":2},"files":{"/s/a.php":{"errors":2,"messages":[{"message":"Public method A::f() is never used","line":3,"identifier":"public.method.unused"},{"message":"bad","line":4,"identifier":"x.y"}]}},"errors":[]}"#,
        stderr: "",
    },
    Run {
        tool: "pkl",
        parse: Parse::Both(parse_pkl),
        code: 1,
        files: &["/s/main.pkl", "/s/lib/a.pkl", "/s/bad.pkl", "/s/open.pkl"],
        stdout: "",
        stderr: "Could not format `/s/bad.pkl`: Unexpected end of file. at (4:29)\nAn error occurred during formatting.\n",
    },
    Run {
        tool: "pkl",
        parse: Parse::Both(parse_pkl),
        code: 11,
        files: &["/s/main.pkl", "/s/lib/a.pkl", "/s/bad.pkl", "/s/open.pkl"],
        stdout: "/s/main.pkl\n/s/lib/a.pkl\n",
        stderr: "",
    },
    Run {
        tool: "pkl_lsp",
        parse: Parse::Stdout(parse_pkl_lsp),
        code: 1,
        files: &["/s/pkl/a.pkl", "/s/pkl/b.pkl"],
        stdout: "{\"file\":\"/s/pkl/a.pkl\",\"line\":3,\"col\":5,\"severity\":2,\"code\":\"unused\",\"message\":\"Unused local\"}\n{\"file\":\"/s/pkl/b.pkl\",\"line\":3,\"col\":5,\"severity\":1,\"code\":\"unused\",\"message\":\"Unused local\"}\n",
        stderr: "",
    },
    Run {
        tool: "pmd",
        parse: Parse::Stdout(parse_pmd),
        code: 4,
        files: &["/s/Dirty.java"],
        stdout: r#"{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"PMD"}},"results":[{"ruleId":"UnusedLocalVariable","level":"warning","message":{"text":"Avoid unused variables."},"locations":[{"physicalLocation":{"artifactLocation":{"uri":"/s/Dirty.java"},"region":{"startLine":4,"startColumn":9,"endLine":4,"endColumn":12}}}]}]}]}"#,
        stderr: "",
    },
    Run {
        tool: "prettier",
        parse: Parse::With(|run| {
            parse_prettier_check_with_sources(
                run.stderr.as_bytes(),
                Some(run.code),
                run.files,
                |_| None,
            )
        }),
        code: 1,
        files: &["src/a.js"],
        stdout: "",
        stderr: "[warn] src/a.js\n\n",
    },
    Run {
        tool: "prettier",
        parse: Parse::With(|run| {
            parse_prettier_check_with_sources(
                run.stderr.as_bytes(),
                Some(run.code),
                run.files,
                |_| None,
            )
        }),
        code: 2,
        files: &["x.graphql"],
        stdout: "",
        stderr: "[error] x.graphql: SyntaxError: Expected Name, found <EOF>. (1:17)\n",
    },
    Run {
        tool: "pydoclint",
        parse: Parse::Stderr(parse_pydoclint),
        code: 1,
        files: &["/s/a.py"],
        stdout: "",
        stderr: "/s/a.py\n\n    4: DOC101: msg\n\n",
    },
    Run {
        tool: "qmllint",
        parse: Parse::With(|run| {
            parse_qmllint(
                run.stdout.as_bytes(),
                Some(run.code),
                run.files,
                QmllintView::Lint,
            )
        }),
        code: -1,
        files: &["warn.qml"],
        stdout: r#"{"files":[{"filename":"warn.qml","success":false,"warnings":[{"charOffset":49,"column":28,"id":"unqualified","length":3,"line":3,"message":"Unqualified access","suggestions":[{"charOffset":49,"column":28,"documentEdits":[{"filename":"warn.qml","location":{"charOffset":49,"column":28,"length":3,"line":3},"replacement":"top"}],"isAutoApplicable":false,"length":3,"line":3,"message":"Did you mean \"top\"?"}],"type":"warning"}]}],"revision":6}"#,
        stderr: "",
    },
    Run {
        tool: "qmllint",
        parse: Parse::With(|run| {
            parse_qmllint(
                run.stdout.as_bytes(),
                Some(run.code),
                run.files,
                QmllintView::Typecheck,
            )
        }),
        code: 255,
        files: &["a.qml"],
        stdout: r#"{"files":[{"filename":"a.qml","success":false,"warnings":[{"id":"import","message":"Type warnings occurred while evaluating file:","suggestions":[],"type":"warning"}]}],"revision":6}"#,
        stderr: "",
    },
    Run {
        tool: "redocly",
        parse: Parse::With(|run| {
            parse_redocly(
                run.stdout.as_bytes(),
                Some(run.code),
                run.files[0],
                Path::new("/s"),
                run.files,
            )
        }),
        code: 1,
        files: &["/s/api/openapi.yaml", "/s/api/schemas/pet.yaml"],
        stdout: r##"{"totals":{"errors":1,"warnings":0,"ignored":0},"version":"2.71.1","problems":[{"ruleId":"struct","severity":"error","message":"bad struct","location":[{"source":{"ref":"api/schemas/pet.yaml"},"pointer":"#/x","reportOnKey":false,"start":{"line":4,"col":11},"end":{"line":4,"col":11}}],"suggest":[]}]}"##,
        stderr: "",
    },
    Run {
        tool: "regal",
        parse: Parse::Both(parse_regal),
        code: 2,
        files: &["a.rego", "p/b.rego"],
        stdout: r#"{"violations":[{"title":"use-assignment-operator","description":"Prefer := for assignment","category":"style","level":"warning","location":{"file":"a.rego","row":4,"col":2}}],"summary":{"files_scanned":2,"files_failed":1,"rules_skipped":0,"num_violations":1}}"#,
        stderr: "",
    },
    Run {
        tool: "regal",
        parse: Parse::Both(parse_regal),
        code: 3,
        files: &["a.rego", "p/b.rego"],
        stdout: r#"{"violations":[{"title":"use-assignment-operator","description":"Prefer := for assignment","category":"style","level":"error","location":{"file":"p/b.rego","row":4,"col":2}}],"summary":{"files_scanned":2,"files_failed":1,"rules_skipped":0,"num_violations":1}}"#,
        stderr: "",
    },
    Run {
        tool: "remark",
        parse: Parse::Both(parse_remark),
        code: 1,
        files: &["/s/docs/a.mdx", "/s/docs/b.mdx"],
        stdout: r#"[{"file":"/s/docs/a.mdx","formatted":false},{"file":"/s/docs/b.mdx","formatted":true}]"#,
        stderr: "",
    },
    Run {
        tool: "remark",
        parse: Parse::Both(parse_remark),
        code: 2,
        files: &["/s/docs/a.mdx"],
        stdout: "[]\n",
        stderr: "/s/docs/a.mdx:5:1: Expected a closing tag for `<Chart>` (5:1-5:25)\n",
    },
    Run {
        tool: "rubocop",
        parse: Parse::With(|run| {
            parse_rubocop(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                run.files,
                Path::new(""),
            )
        }),
        code: 1,
        files: &["Sample.rb"],
        stdout: r#"{"files": [{"path": "Sample.rb", "offenses": [{"severity": "info", "message": "Note", "cop_name": "Style/Note", "location": {"line": 1, "column": 2}}]}]}"#,
        stderr: "",
    },
    Run {
        tool: "rustfmt",
        parse: Parse::Both(parse_rustfmt),
        code: 1,
        files: &["/s/src/lib.rs", "/s/shared/util.rs"],
        stdout: "Diff in /s/src/../shared/util.rs:1:\n",
        stderr: "",
    },
    Run {
        tool: "scalafix",
        parse: Parse::Both(parse_scalafix),
        code: 32,
        files: &["/s/app/V.scala"],
        stdout: "--- /s/app/V.scala\n+++ <expected fix>\n@@ -2,2 +2,3 @@\n a\n+inserted\n b\n",
        stderr: "",
    },
    Run {
        tool: "scalafix",
        parse: Parse::Both(parse_scalafix),
        code: 64,
        files: &["/s/app/V.scala"],
        stdout: "/s/app/V.scala:3:3: error: [DisableSyntax.regex] first line\n  second line\n  third line\n  var x = 1\n  ^^^\n/s/app/V.scala:4:3: warning: [DisableSyntax.null] null\n  val y = null\n  ^^^^\n",
        stderr: "",
    },
    Run {
        tool: "scalafix",
        parse: Parse::Both(parse_scalafix),
        code: 96,
        files: &["/s/app/V.scala"],
        stdout: "/s/app/V.scala:3:3: error: [DisableSyntax.var] mutable state should be avoided\n  var x = 1\n  ^^^\n/s/app/V.scala:4:19: warning: [DisableSyntax.null] null should be avoided, consider using Option instead\n  val y: String = null\n                  ^^^^\n--- /s/app/V.scala\n+++ <expected fix>\n@@ -3,5 +3,5 @@\n \n object Helper {\n   def suffix(): String = \" world\"\n-  def n = List(1)\n+  def n: List[Int] = List(1)\n }\n",
        stderr: "",
    },
    Run {
        tool: "scalafmt",
        parse: Parse::With(|run| {
            parse_scalafmt(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                run.files,
                Path::new("/tmp/dx-scratch"),
            )
        }),
        code: 1,
        files: &[
            "/tmp/dx-scratch/app/Dirty.scala",
            "/tmp/dx-scratch/app/Other.scala",
        ],
        stdout: "app/Dirty.scala\napp/Other.scala\n",
        stderr: "",
    },
    Run {
        tool: "shfmt",
        parse: Parse::Both(parse_shfmt),
        code: 1,
        files: &["/s/d.sh"],
        stdout: "diff /s/d.sh.orig /s/d.sh\n--- /s/d.sh.orig\n+++ /s/d.sh\n@@ -1,1 +1,1 @@\n-echo   a\n+echo a\n",
        stderr: "",
    },
    Run {
        tool: "sorbet",
        parse: Parse::Stdout(parse_sorbet),
        code: 100,
        files: &["/s/a b.rb"],
        stdout: "/s/a b.rb:2: plain message\nErrors: 1\n",
        stderr: "",
    },
    Run {
        tool: "sqlfluff",
        parse: Parse::Both(parse_sqlfluff),
        code: 1,
        files: &["/s/sql/a.sql", "/s/sql/b.sql"],
        stdout: r#"[{"filepath":"/s/sql/a.sql","violations":[{"start_line_no":1,"start_line_pos":0,"code":"TMP","description":"Failed to parse Jinja syntax. Correct the syntax or select an alternative templater.","name":"","warning":false,"fixes":[]}]},{"filepath":"/s/sql/b.sql","violations":[]}]"#,
        stderr: "",
    },
    Run {
        tool: "staticcheck",
        parse: Parse::Stdout(parse_staticcheck),
        code: 1,
        files: &["app/main.go"],
        stdout: r#"{"code": "SA4017", "severity": "error", "location": {"file": "app/main.go", "line": 1, "column": 9}, "message": "Sprintf doesn't have side effects and its return value is ignored"}"#,
        stderr: "",
    },
    Run {
        tool: "stylelint",
        parse: Parse::Stdout(parse_stylelint),
        code: 2,
        files: &["/s/a.css"],
        stdout: r#"[{"source":"/s/a.css","warnings":[{"line":1,"column":4,"rule":"r","text":"m","severity":"error"}]}]"#,
        stderr: "",
    },
    Run {
        tool: "stylua",
        parse: Parse::Both(parse_stylua),
        code: 1,
        files: &["/s/d.lua"],
        stdout: r#"{"file":"/s/d.lua","mismatches":[{"expected":"local x = 1\n","expected_end_line":0,"expected_start_line":0,"original":"local  x=1\n","original_end_line":0,"original_start_line":0}]}"#,
        stderr: "",
    },
    Run {
        tool: "swiftlint",
        parse: Parse::Both(parse_swiftlint),
        code: 2,
        files: &["/s/a.swift"],
        stdout: r#"[{"character":8,"file":"/s/a.swift","line":2,"reason":"Comparing two identical operands is likely a mistake","rule_id":"identical_operands","severity":"Error","type":"Identical Operands"}]"#,
        stderr: "",
    },
    Run {
        tool: "taplo",
        parse: Parse::Stderr(parse_taplo_format_check),
        code: 1,
        files: &["/s/fmt.toml"],
        stdout: "",
        stderr: " INFO collect\nERROR taplo:format_files: the file is not properly formatted path=\"/s/fmt.toml\"\n",
    },
    Run {
        tool: "taplo",
        parse: Parse::Stderr(parse_taplo_lint),
        code: 1,
        files: &["/s/dirty.toml"],
        stdout: "",
        stderr: " INFO taplo:lint_files:collect_files: found files\nerror: invalid TOML\n  ┌─ /s/dirty.toml:2:5\n  │  \n2 │   b = \n  │ ╭────^\n3 │ │ \n  │ ╰^ expected value\n\nERROR taplo:lint_files: invalid file error=syntax errors found path=\"/s/dirty.toml\"\nERROR operation failed error=some files were not valid\n",
    },
    Run {
        tool: "terraform fmt",
        parse: Parse::With(|run| {
            parse_terraform(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                run.files,
                Path::new("/tmp/dx-scratch"),
            )
        }),
        code: 2,
        files: &[
            "/tmp/dx-scratch/sub/main.tf",
            "/tmp/dx-scratch/sub/Other.tf",
        ],
        stdout: "",
        stderr: "Error: Invalid expression\n\n  on sub/main.tf line 2, in resource \"a\" \"my line 5\":\n   2:   a = \n\n",
    },
    Run {
        tool: "terraform fmt",
        parse: Parse::With(|run| {
            parse_terraform(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                run.files,
                Path::new("/tmp/dx-scratch"),
            )
        }),
        code: 3,
        files: &[
            "/tmp/dx-scratch/sub/main.tf",
            "/tmp/dx-scratch/sub/Other.tf",
        ],
        stdout: "sub/main.tf\nsub/Other.tf\n",
        stderr: "",
    },
    Run {
        tool: "terraform init",
        parse: Parse::With(|run| {
            parse_terraform_init(
                run.stdout.as_bytes(),
                run.stderr.as_bytes(),
                Some(run.code),
                Path::new("/s/i"),
                run.files,
            )
        }),
        code: 1,
        files: &["/s/i/main.tf"],
        stdout: r#"{"@level":"info","@message":"Terraform 1.17.1","@module":"terraform.ui","@timestamp":"2026-12-22T18:00:52.412202+01:00","terraform":"1.17.1","type":"version","ui":"1.3"}
{"@level":"error","@message":"Error: Invalid expression","@module":"terraform.ui","@timestamp":"2026-12-22T18:00:52.416176+01:00","diagnostic":{"severity":"error","summary":"Invalid expression","detail":"Expected the start of an expression, but found an invalid expression token.","range":{"filename":"main.tf","start":{"line":2,"column":10,"byte":24},"end":{"line":3,"column":1,"byte":25}},"snippet":{"context":"variable \"a\"","code":"  type = \n}","start_line":2,"highlight_start_offset":9,"highlight_end_offset":10,"values":[]}},"type":"diagnostic"}
"#,
        stderr: "",
    },
    Run {
        tool: "terraform validate",
        parse: Parse::With(|run| {
            parse_terraform_validate(
                run.stdout.as_bytes(),
                Some(run.code),
                Path::new("/s/v"),
                run.files,
            )
        }),
        code: 1,
        files: &["/s/v/main.tf"],
        stdout: r#"{"format_version": "1.0", "valid": false, "error_count": 1, "warning_count": 0, "diagnostics": [{"severity": "error", "summary": "Reference to undeclared input variable", "detail": "An input variable with the name \"nope\" has not been declared. This variable can be declared with a variable \"nope\" {} block.", "range": {"filename": "main.tf", "start": {"line": 2, "column": 11, "byte": 23}, "end": {"line": 2, "column": 19, "byte": 31}}, "snippet": {"context": "output \"a\"", "code": "  value = var.nope", "start_line": 2, "highlight_start_offset": 10, "highlight_end_offset": 18, "values": []}}]}"#,
        stderr: "",
    },
    Run {
        tool: "tflint",
        parse: Parse::Stdout(parse_tflint),
        code: 1,
        files: &["infra/a/main.tf", "infra/a/vars.tf"],
        stdout: r#"{"issues":[],"errors":[{"summary":"Unclosed configuration block","message":"no closing brace","severity":"error","range":{"filename":"infra/a/main.tf","start":{"line":1,"column":18},"end":{"line":1,"column":19}}}]}"#,
        stderr: "",
    },
    Run {
        tool: "tflint",
        parse: Parse::Stdout(parse_tflint),
        code: 2,
        files: &["infra/a/main.tf", "infra/a/vars.tf"],
        stdout: r#"{"issues":[{"rule":{"name":"terraform_typed_variables","severity":"info","link":"x"},"message":"`z` variable has no type","range":{"filename":"infra/a/vars.tf","start":{"line":3,"column":1},"end":{"line":3,"column":13}},"callers":[],"fixable":false,"fixed":false}],"errors":[]}"#,
        stderr: "",
    },
    Run {
        tool: "ty",
        parse: Parse::Stdout(parse_ty),
        code: 1,
        files: &["find.py"],
        stdout: "find.py:1:10: error[invalid-assignment] Object of type `Literal[\"a\"]` is not assignable to `int`\nFound 1 diagnostic\n",
        stderr: "",
    },
    Run {
        tool: "typos",
        parse: Parse::Stdout(parse_typos),
        code: 2,
        files: &["docs/recieve.md"],
        stdout: r#"{"type":"typo","path":"docs/recieve.md","byte_offset":0,"typo":"receive","corrections":["receive"]}"#,
        stderr: "",
    },
    Run {
        tool: "vale",
        parse: Parse::Stdout(parse_vale),
        code: 1,
        files: &["/s/x.md"],
        stdout: "{\n            \"/s/x.md\": [\n                {\"Span\": [1, 2], \"Check\": \"T.W\", \"Message\": \"w\", \"Severity\": \"warning\", \"Line\": 1},\n                {\"Span\": [1, 2], \"Check\": \"T.S\", \"Message\": \"s\", \"Severity\": \"suggestion\", \"Line\": 2}\n            ]\n        }",
        stderr: "",
    },
    Run {
        tool: "weeder",
        parse: Parse::Both(parse_weeder),
        code: 228,
        files: &["/s/src/Lib.hs", "/s/src/Main.hs"],
        stdout: "lib-0.1-inplace: /s/src/Lib.hs:7:1: orphan\n",
        stderr: "",
    },
    Run {
        tool: "yamlfmt",
        parse: Parse::Stderr(parse_yamlfmt),
        code: 1,
        files: &["Sample.yaml", "Other.yaml"],
        stdout: "",
        stderr: "The following files had formatting differences:\n\nSample.yaml\nOther.yaml\n",
    },
    Run {
        tool: "yamllint",
        parse: Parse::Stdout(parse_yamllint),
        code: 1,
        files: &["a.yaml"],
        stdout: r#"a.yaml:0:1: [error] missing document end "..." (document-end)"#,
        stderr: "",
    },
    Run {
        tool: "zizmor",
        parse: Parse::Both(parse_zizmor),
        code: 13,
        files: &[".github/workflows/ci.yml"],
        stdout: r#"[{"ident":"unpinned-uses","desc":"unpinned action reference","url":"https://docs.zizmor.sh/audits/#unpinned-uses","determinations":{"confidence":"High","severity":"Medium"},"locations":[{"symbolic":{"key":{"Local":{"verbatim_path":".github/workflows/ci.yml"}},"annotation":"action is not pinned","kind":"Primary"},"concrete":{"location":{"start_point":{"row":8,"column":14},"end_point":{"row":8,"column":35}},"feature":"actions/checkout@v4","comments":[]}}],"ignored":false}]"#,
        stderr: "",
    },
];

#[test]
fn a_run_whose_output_becomes_findings_is_not_a_crash() {
    let wrong: Vec<String> = RUNS
        .iter()
        .filter_map(|run| {
            let out = Output {
                exit: Ok(run.code),
                stderr: run.stderr.into(),
                stdout: run.stdout.into(),
            };
            let files: Vec<String> = run.files.iter().map(|&file| file.to_owned()).collect();
            let accepted = results_of(run.tool).exit_code("check", &out, &files);
            let found = run.findings().map(|findings| findings.len());
            (accepted != Ok(run.code) || !matches!(found, Ok(1..))).then(|| {
                format!(
                    "{} exit {}: exec {accepted:?}, parser {found:?}",
                    run.tool, run.code
                )
            })
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn every_tool_with_its_own_result_rule_has_a_run() {
    let covered: BTreeSet<&str> = RUNS
        .iter()
        .filter_map(|run| run.tool.split(' ').next())
        .collect();
    let default = results_of("");
    let missing: Vec<&str> = REAL_TOOLS
        .iter()
        .copied()
        .filter(|tool| {
            let results = results_of(tool);
            results != default && results.codes != [0i32]
        })
        .filter(|tool| !covered.contains(tool))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}
