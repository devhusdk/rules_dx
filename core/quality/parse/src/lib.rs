extern crate alloc;

pub mod action;
pub mod clippy_fixes;
pub mod delegated;
pub mod entry;
pub mod outcome;
pub mod session;

#[cfg(test)]
mod result_tests;
#[cfg(test)]
mod tests;

use alloc::borrow::Cow;
use core::str;
use quality_adapter::dart_guard::dart_guard;
use quality_adapter::dockerfile_guard::dockerfile_guard;
use quality_adapter::make_guard::make_guard;
use quality_adapter::parsers::actionlint::parse_actionlint;
use quality_adapter::parsers::ansible_lint::{forced_error, parse_ansible_lint};
use quality_adapter::parsers::avro::{avdl_imports, parse_avro};
use quality_adapter::parsers::bicep::{
    bicep_build_compile_error, bicep_syntax_error, parse_bicep_format, parse_bicep_lint,
};
use quality_adapter::parsers::buf::{parse_buf_breaking, parse_buf_format, parse_buf_lint};
use quality_adapter::parsers::buildifier::parse_buildifier;
use quality_adapter::parsers::capnp::parse_capnp;
use quality_adapter::parsers::cfn_lint::parse_cfn_lint;
use quality_adapter::parsers::checkmake::parse_checkmake;
use quality_adapter::parsers::clang_format::parse_clang_format;
use quality_adapter::parsers::cmakelint::parse_cmakelint;
use quality_adapter::parsers::container_structure_test::parse_container_structure_test;
use quality_adapter::parsers::credo::parse_credo;
use quality_adapter::parsers::csharpier::parse_csharpier;
use quality_adapter::parsers::cue::{VetFiles, parse_cue, parse_cue_vet};
use quality_adapter::parsers::dart_analyze::{DartAnalyzeView, parse_dart_analyze};
use quality_adapter::parsers::dart_format::parse_dart_format;
use quality_adapter::parsers::deadnix::parse_deadnix;
use quality_adapter::parsers::detekt::{detekt_took_config, parse_detekt};
use quality_adapter::parsers::dialyzer::parse_dialyzer;
use quality_adapter::parsers::dscanner::parse_dscanner;
use quality_adapter::parsers::elvis::parse_elvis;
use quality_adapter::parsers::erlfmt::parse_erlfmt;
use quality_adapter::parsers::fantomas::parse_fantomas;
use quality_adapter::parsers::flatc::parse_flatc;
use quality_adapter::parsers::fortitude::parse_fortitude;
use quality_adapter::parsers::fsharplint::parse_fsharplint;
use quality_adapter::parsers::gersemi::parse_gersemi;
use quality_adapter::parsers::gofumpt::parse_gofumpt;
use quality_adapter::parsers::google_java_format::parse_google_java_format;
use quality_adapter::parsers::hadolint::parse_hadolint;
use quality_adapter::parsers::helm::{
    Chart, parse_helm_lint, parse_helm_template_error, split_rendered,
};
use quality_adapter::parsers::hlint::parse_hlint;
use quality_adapter::parsers::jsonnet_lint::parse_jsonnet_lint;
use quality_adapter::parsers::jsonnetfmt::parse_jsonnetfmt;
use quality_adapter::parsers::keep_sorted::parse_keep_sorted_lint;
use quality_adapter::parsers::ktfmt::parse_ktfmt;
use quality_adapter::parsers::kubeconform::{KubeconformTarget, parse_kubeconform};
use quality_adapter::parsers::mbake::parse_mbake;
use quality_adapter::parsers::mix_format::parse_mix_format;
use quality_adapter::parsers::modfmt::parse_modfmt;
use quality_adapter::parsers::nixfmt::parse_nixfmt;
use quality_adapter::parsers::opa::{parse_opa_check, parse_opa_fmt};
use quality_adapter::parsers::ormolu::parse_ormolu;
use quality_adapter::parsers::pkl::{parse_pkl, parse_pkl_eval};
use quality_adapter::parsers::pkl_lsp::parse_pkl_lsp;
use quality_adapter::parsers::pmd::parse_pmd;
use quality_adapter::parsers::qmlformat::parse_qmlformat;
use quality_adapter::parsers::qmllint::{QmllintView, parse_qmllint};
use quality_adapter::parsers::redocly::parse_redocly;
use quality_adapter::parsers::regal::parse_regal;
use quality_adapter::parsers::rustfmt::{UNFORMATTABLE, parse_rustfmt};
use quality_adapter::parsers::sarif::parse_sarif;
use quality_adapter::parsers::scalafix::{parse_scalafix, ran_no_rules};
use quality_adapter::parsers::scalafmt::parse_scalafmt;
use quality_adapter::parsers::spotbugs::parse_spotbugs;
use quality_adapter::parsers::sqlfluff::parse_sqlfluff;
use quality_adapter::parsers::staticcheck::parse_staticcheck;
use quality_adapter::parsers::swift_format::parse_swift_format;
use quality_adapter::parsers::swift_lint::parse_swift_lint;
use quality_adapter::parsers::swiftlint::parse_swiftlint;
use quality_adapter::parsers::terraform::parse_terraform;
use quality_adapter::parsers::terraform_validate::{
    parse_terraform_init, parse_terraform_validate,
};
use quality_adapter::parsers::tflint::parse_tflint;
use quality_adapter::parsers::thrift::parse_thrift;
use quality_adapter::parsers::topiary::parse_topiary;
use quality_adapter::parsers::trivy_config::{Reported, parse_trivy_files, parse_trivy_report};
use quality_adapter::parsers::trivy_image_config::parse_trivy_image_config;
use quality_adapter::parsers::weeder::parse_weeder;
use quality_adapter::parsers::zanuda::parse_zanuda;
use quality_adapter::parsers::zig_ast_check::parse_zig_ast_check;
use quality_adapter::parsers::zig_fmt::parse_zig_fmt;
use quality_adapter::parsers::zizmor::parse_zizmor;
use quality_adapter::perl_guard::perl_guard;
use quality_adapter::suppression_guard::{bans_ignores, suppression_guard, without_reasoned};
use quality_adapter::zig_guard::zig_guard;
use quality_adapter::{PlacementText, column_width, place_finding_with};
use quality_exec_schema::paths::lexical_normal;
use quality_exec_schema::schema::{ParseStage, Run};
use quality_exec_schema::scratch::Scratch;
use quality_exec_schema::{Root, detokenized};
use quality_finding::common::{FileFinding, ParseError, known_lexical, rubocop_shown_stderr};
use quality_finding::{ColumnEncoding, Finding, Place, TextPosition, ToolSeverity};
use quality_manifest::kubernetes_preflight::{self, Document};
use quality_manifest::problem::Problem;
use quality_manifest::rendered::join_rel;
use quality_notebook::{Notebook, NotebookError, PythonScript};
use quality_parsers_markup::asciidoctor::parse_asciidoctor;
use quality_parsers_markup::biome::{parse_biome_format, parse_biome_lint};
use quality_parsers_markup::chktex::parse_chktex;
use quality_parsers_markup::djlint::{djlint_ran, parse_djlint, parse_djlint_format};
use quality_parsers_markup::docstrfmt::parse_docstrfmt;
use quality_parsers_markup::eslint::{parse_eslint, parse_graphql_eslint};
use quality_parsers_markup::gplint::parse_gplint;
use quality_parsers_markup::latexindent::parse_latexindent;
use quality_parsers_markup::lychee::parse_lychee;
use quality_parsers_markup::markdown::parse_markdown_findings;
use quality_parsers_markup::notebook_outputs::parse_notebook_outputs;
use quality_parsers_markup::prettier::parse_prettier_check_with_sources;
use quality_parsers_markup::remark::parse_remark;
use quality_parsers_markup::schema_check::parse_schema_findings;
use quality_parsers_markup::stylelint::parse_stylelint;
use quality_parsers_markup::taplo::{parse_taplo_format_check, parse_taplo_lint};
use quality_parsers_markup::tinymist::parse_tinymist;
use quality_parsers_markup::tombi::parse_tombi;
use quality_parsers_markup::typos::parse_typos;
use quality_parsers_markup::typstyle::parse_typstyle;
use quality_parsers_markup::vale::parse_vale;
use quality_parsers_markup::xml_check::parse_xml_check;
use quality_parsers_markup::yamlfmt::parse_yamlfmt;
use quality_parsers_markup::yamllint::parse_yamllint;
use quality_parsers_scripting::jet::parse_jet;
use quality_parsers_scripting::julia_format::parse_julia_format;
use quality_parsers_scripting::julialint::parse_julialint;
use quality_parsers_scripting::luals::parse_luals;
use quality_parsers_scripting::perlcritic::parse_perlcritic;
use quality_parsers_scripting::perltidy::parse_perltidy;
use quality_parsers_scripting::phpcs::parse_phpcs;
use quality_parsers_scripting::phpstan::parse_phpstan;
use quality_parsers_scripting::psscriptanalyzer::{
    parse_psscriptanalyzer, parse_psscriptanalyzer_format,
};
use quality_parsers_scripting::pydoclint::parse_pydoclint;
use quality_parsers_scripting::rubocop::parse_rubocop;
use quality_parsers_scripting::ruff::{parse_ruff, parse_ruff_format};
use quality_parsers_scripting::selene::parse_selene;
use quality_parsers_scripting::shellcheck::parse_shellcheck;
use quality_parsers_scripting::shfmt::parse_shfmt;
use quality_parsers_scripting::sorbet::parse_sorbet;
use quality_parsers_scripting::stylua::parse_stylua;
use quality_parsers_scripting::ty::parse_ty;
use quality_plan_types::cue::{cue_module_root, cue_module_roots};
use quality_plan_types::{
    DART_OPTIONS_REL, DART_REPORT_REL, DETEKT_REPORT_REL, JET_REPORT_REL, JULIALINT_REPORT_REL,
    KUBECONFORM_DOCS_REL, LUALS_REPORT_REL, OCI_LAYOUT_DIR_REL, TOMBI_REPORT_REL,
    ZANUDA_REPORT_REL,
};
use quality_preflight::{
    api_spec_preflight, cloudformation_preflight, page_links, qml_script_preflight,
    shell_preflight, sqlfluff_preflight, terraform_preflight,
};
use quality_result::proto::Diagnostic;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub code: Option<i32>,
    pub stderr: Vec<u8>,
    pub stdout: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
pub struct Batch<'a> {
    pub argv: &'a [String],
    pub around: &'a [(&'a str, &'a str)],
    pub config: Option<&'a str>,
    pub cwd: &'a Path,
    pub docs: &'a [(&'a str, &'a [u8])],
    pub names: &'a [&'a str],
    pub recheck: bool,
    pub rels: &'a [&'a str],
    pub staged: &'a [&'a str],
    pub subject: Option<&'a str>,
    pub texts: &'a [&'a [u8]],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Execution { detail: String, tool_id: String },
    MissingFile { path: String },
    Output { detail: String, tool_id: String },
    Unplaceable { detail: String, tool_id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub failure: Failure,
    pub stderr: Vec<u8>,
}

#[inline]
#[must_use]
pub fn failure(tool_id: &str, err: ParseError) -> Failure {
    match err {
        ParseError::Incomplete { .. } => Failure::Execution {
            detail: err.to_string(),
            tool_id: tool_id.to_owned(),
        },
        other @ (ParseError::Json { .. }
        | ParseError::Shape { .. }
        | ParseError::UnknownFile { .. }
        | ParseError::ValeConfig { .. }) => Failure::Output {
            detail: other.to_string(),
            tool_id: tool_id.to_owned(),
        },
    }
}

struct Reading {
    explained: bool,
    kept: Vec<FileFinding>,
}

impl Reading {
    fn explained(kept: Vec<FileFinding>) -> Self {
        Self {
            explained: true,
            kept,
        }
    }

    fn kept_from(reported: usize, kept: Vec<FileFinding>) -> Self {
        Self {
            explained: reported > 0,
            kept,
        }
    }

    fn all(kept: Vec<FileFinding>) -> Self {
        Self::kept_from(kept.len(), kept)
    }

    fn accept(self, tool_id: &str, out: &Output) -> Result<Vec<FileFinding>, Failure> {
        if !self.explained && out.code != Some(0i32) {
            return Err(exit_failure(tool_id, "no findings explain ", out));
        }
        Ok(self.kept)
    }
}

#[inline]
pub fn parse_output(
    tool_id: &str,
    parser: &str,
    out: &Output,
    batch: &Batch<'_>,
) -> Result<Vec<FileFinding>, Failure> {
    let reading = match parser {
        "ast_grep" => ast_grep(tool_id, out, batch),
        "bicep" => bicep_lint(tool_id, out, batch),
        "bicep_build" => bicep_build(tool_id, out, batch),
        "bicep_syntax" => bicep_syntax(tool_id, out, batch),
        "buf_breaking" | "buf_build" | "buf_lint" => {
            buf(tool_id, parser, out, batch).map(Reading::explained)
        }
        "buildifier" | "buildifier_format" => buildifier(tool_id, parser, out, batch),
        "capnp" | "capnp_errors" | "flatc" | "flatc_errors" | "thrift" | "thrift_errors" => {
            schema(tool_id, parser, out, batch)
        }
        "rustfmt" => rustfmt(tool_id, out, batch),
        "scalafix" if batch.recheck && ran_no_rules(&out.stdout) => {
            Ok(Reading::explained(Vec::new()))
        }
        "ansible_lint"
        | "dart_lint"
        | "dart_summaries_lint"
        | "dart_summaries_typecheck"
        | "dart_typecheck"
        | "dialyzer"
        | "phpstan"
        | "qmllint"
        | "qmllint_typecheck"
        | "sorbet"
        | "spotbugs"
        | "swift_lint"
        | "weeder" => every_finding(tool_id, parser, out, batch).map(Reading::explained),
        _ => every_finding(tool_id, parser, out, batch).map(Reading::all),
    }?;
    reading.accept(tool_id, out)
}

fn every_finding(
    tool_id: &str,
    parser: &str,
    out: &Output,
    batch: &Batch<'_>,
) -> Result<Vec<FileFinding>, Failure> {
    let names = batch.names;
    let cwd = batch.cwd;
    let found = match parser {
        "actionlint" => parse_actionlint(&out.stdout, &out.stderr, out.code, names, cwd),
        "asciidoctor" => {
            return each_file(tool_id, batch, |name| {
                parse_asciidoctor(&out.stderr, out.code, name)
            });
        }
        "ansible_lint" => ansible_lint(out, batch),
        "avro_tools" => return avro(tool_id, out, batch),
        "bicep_format" => {
            let (name, text) = sole_input(tool_id, batch)?;
            parse_bicep_format(&out.stdout, &out.stderr, out.code, text, name)
        }
        "biome" | "biome_format" => return biome(tool_id, parser, out, batch),
        "buf_format" => {
            let (name, text) = sole_input(tool_id, batch)?;
            parse_buf_format(&out.stdout, &out.stderr, out.code, text, name)
        }
        "cfn_lint" => parse_cfn_lint(&out.stdout, &out.stderr, out.code, names),
        "checkmake" => {
            let inputs = inputs(tool_id, batch)?;
            parse_checkmake(&out.stdout, &out.stderr, out.code, names, batch.config).map(
                |mut found| {
                    for (name, text) in inputs {
                        found.extend(make_guard(name, &String::from_utf8_lossy(text)));
                    }
                    found
                },
            )
        }
        "chktex" => {
            return each_file(tool_id, batch, |name| {
                parse_chktex(&out.stdout, &out.stderr, out.code, &[name])
            });
        }
        "clang_format" => parse_clang_format(&out.stderr, out.code, names),
        "cmakelint" => parse_cmakelint(&out.stdout, &out.stderr, out.code, names),
        "credo" => {
            return scratch_relative(tool_id, batch, false, |shown| {
                parse_credo(&out.stdout, &out.stderr, out.code, shown)
            });
        }
        "csharpier" => parse_csharpier(&out.stderr, out.code, names),
        "cue" => parse_cue(&out.stdout, &out.stderr, out.code, names, cwd),
        "container_structure_test" => parse_container_structure_test(
            &out.stdout,
            &out.stderr,
            out.code,
            batch.subject.unwrap_or_default(),
            names.first().copied().unwrap_or_default(),
        ),
        "cue_vet" => return cue_vet(tool_id, out, batch),
        "dart_format" => parse_dart_format(&out.stdout, &out.stderr, out.code, names),
        "dart_lint" | "dart_summaries_lint" | "dart_summaries_typecheck" | "dart_typecheck" => {
            return dart(tool_id, parser, out, batch);
        }
        "deadnix" => parse_deadnix(&out.stdout, &out.stderr, out.code, names),
        "detekt" => {
            detekt_took_config(&out.stdout, out.code).map_err(|err| failure(tool_id, err))?;
            let report = report(tool_id, out, batch, DETEKT_REPORT_REL)?;
            parse_detekt(&report, out.code, names)
        }
        "dialyzer" => {
            return by_rel(tool_id, batch, |rels| {
                parse_dialyzer(&out.stdout, out.code, rels)
            });
        }
        "djlint" => {
            return each_file(tool_id, batch, |name| {
                djlint_ran(&out.stderr)?;
                parse_djlint(&out.stdout, out.code, &[name])
            });
        }
        "djlint_format" => {
            return each_file(tool_id, batch, |name| {
                djlint_ran(&out.stderr)?;
                parse_djlint_format(&out.stdout, out.code, &[name])
            });
        }
        "docstrfmt" => parse_docstrfmt(&out.stdout, &out.stderr, out.code, names),
        "dscanner" => parse_dscanner(&out.stdout, out.code, names),
        "elvis" => {
            return scratch_relative(tool_id, batch, true, |shown| {
                parse_elvis(&out.stdout, &out.stderr, out.code, shown)
            });
        }
        "erlfmt" => parse_erlfmt(&out.stdout, &out.stderr, out.code, names),
        "eslint" => {
            let config = batch.config.map(|config| {
                let path = Path::new(config);
                path.strip_prefix(cwd)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .replace(MAIN_SEPARATOR, "/")
            });
            parse_eslint(&out.stdout, out.code, names, config.as_deref())
        }
        "fantomas" => {
            return by_rel(tool_id, batch, |rels| {
                parse_fantomas(&out.stdout, out.code, rels, cwd)
            });
        }
        "fortitude" => parse_fortitude(&out.stdout, out.code, names),
        "fsharplint" => parse_fsharplint(&out.stdout, out.code, names),
        "gplint" => return gplint(tool_id, out, batch),
        "gersemi" => parse_gersemi(&out.stdout, &out.stderr, out.code, names),
        "gofumpt" => parse_gofumpt(&out.stdout, out.code, names),
        "google_java_format" => {
            every_file_parsed(tool_id, out)?;
            parse_google_java_format(&out.stdout, out.code, names)
        }
        "graphql_eslint" => {
            exited_cleanly(tool_id, out)?;
            parse_graphql_eslint(&out.stdout, out.code, names)
        }
        "hadolint" => {
            let inputs = inputs(tool_id, batch)?;
            parse_hadolint(&out.stdout, &out.stderr, out.code, names).map(|mut found| {
                for (name, text) in inputs {
                    found.extend(dockerfile_guard(name, &String::from_utf8_lossy(text)));
                }
                found
            })
        }
        "hlint" => parse_hlint(&out.stdout, &out.stderr, out.code, names),
        "jet" => {
            let report = report(tool_id, out, batch, JET_REPORT_REL)?;
            parse_jet(&report, names)
        }
        "jsonnet_lint" => parse_jsonnet_lint(&out.stdout, &out.stderr, out.code, names),
        "jsonnetfmt" => parse_jsonnetfmt(&out.stdout, &out.stderr, out.code, names),
        "julia_format" => parse_julia_format(&out.stdout, &out.stderr, out.code, names),
        "julialint" => {
            let report = report(tool_id, out, batch, JULIALINT_REPORT_REL)?;
            parse_julialint(&report, out.code, names)
        }
        "keep_sorted" => parse_keep_sorted_lint(&out.stdout, out.code, names),
        "ktfmt" => {
            every_file_parsed(tool_id, out)?;
            parse_ktfmt(&out.stdout, out.code, names)
        }
        "kubeconform" => return kubeconform(tool_id, out, batch),
        "latexindent" => {
            return each_file(tool_id, batch, |name| {
                parse_latexindent(&out.stdout, &out.stderr, out.code, &[name])
            });
        }
        "luals" => {
            let report = report(tool_id, out, batch, LUALS_REPORT_REL)?;
            parse_luals(&report, names)
        }
        "lychee" => return lychee(tool_id, out, batch),
        "markdown_check" => {
            return by_rel(tool_id, batch, |rels| {
                parse_markdown_findings(&out.stdout, out.code, rels)
            });
        }
        "schema_check" => {
            return by_rel(tool_id, batch, |rels| {
                parse_schema_findings(&out.stdout, out.code, rels)
            });
        }
        "mbake" => parse_mbake(&out.stdout, &out.stderr, out.code, names),
        "mix_format" => parse_mix_format(&out.stdout, &out.stderr, out.code, names, cwd),
        "modfmt" => parse_modfmt(&out.stdout, out.code, names),
        "nixfmt" => parse_nixfmt(&out.stdout, &out.stderr, out.code, names),
        "notebook_outputs" => parse_notebook_outputs(&out.stdout, out.code, names),
        "opa" => {
            let (name, text) = sole_input(tool_id, batch)?;
            parse_opa_fmt(&out.stdout, &out.stderr, out.code, text, name)
        }
        "opa_check" => parse_opa_check(&out.stdout, &out.stderr, out.code, &known(batch)),
        "ormolu" => {
            return each_file(tool_id, batch, |name| {
                parse_ormolu(&out.stdout, &out.stderr, out.code, &[name])
            });
        }
        "perlcritic" => {
            let inputs = inputs(tool_id, batch)?;
            parse_perlcritic(&out.stdout, out.code, names).map(|mut found| {
                for (name, text) in inputs {
                    found.extend(perl_guard(name, &String::from_utf8_lossy(text)));
                }
                found
            })
        }
        "pkl" => parse_pkl(&out.stdout, &out.stderr, out.code, names),
        "pkl_eval" => {
            let module = sole_name(tool_id, batch)?;
            parse_pkl_eval(&out.stdout, &out.stderr, out.code, module, &known(batch))
        }
        "pkl_lsp" => parse_pkl_lsp(&out.stdout, out.code, names),
        "pmd" => parse_pmd(&out.stdout, out.code, names),
        "prettier" => return prettier(tool_id, out, batch),
        "phpcs" => parse_phpcs(&out.stdout, out.code, names),
        "phpstan" => parse_phpstan(&out.stdout, &out.stderr, out.code, names),
        "perltidy" => {
            let (name, text) = sole_input(tool_id, batch)?;
            parse_perltidy(&out.stdout, &out.stderr, out.code, text, name)
        }
        "psscriptanalyzer" => parse_psscriptanalyzer(&out.stdout, out.code, names),
        "psscriptanalyzer_format" => parse_psscriptanalyzer_format(&out.stdout, out.code, names),
        "pydoclint" => parse_pydoclint(&out.stderr, out.code, names),
        "qmlformat" => {
            let (name, text) = sole_input(tool_id, batch)?;
            let stdout = if text.contains(&b'\r') {
                Cow::Borrowed(out.stdout.as_slice())
            } else {
                Cow::Owned(lf_only(&out.stdout))
            };
            parse_qmlformat(&stdout, out.code, text, name)
        }
        "qmllint" => parse_qmllint(&out.stdout, out.code, names, QmllintView::Lint),
        "qmllint_typecheck" => parse_qmllint(&out.stdout, out.code, names, QmllintView::Typecheck),
        "redocly" => return redocly(tool_id, out, batch),
        "remark" => parse_remark(&out.stdout, &out.stderr, out.code, names),
        "regal" => {
            return scratch_relative(tool_id, batch, true, |shown| {
                parse_regal(&out.stdout, &out.stderr, out.code, shown)
            });
        }
        "rubocop" => parse_rubocop(&out.stdout, &out.stderr, out.code, names, cwd),
        "ruff" | "ruff_format" => return ruff(tool_id, parser, out, batch),
        "scalafix" => parse_scalafix(&out.stdout, &out.stderr, out.code, names),
        "scalafmt" => parse_scalafmt(&out.stdout, &out.stderr, out.code, names, cwd),
        "selene" => parse_selene(&out.stdout, out.code, names),
        "shellcheck" => parse_shellcheck(&out.stdout, out.code, names),
        "shfmt" => parse_shfmt(&out.stdout, &out.stderr, out.code, names),
        "sorbet" => parse_sorbet(&out.stderr, out.code, names),
        "spotbugs" => parse_spotbugs(&out.stdout, out.code, names),
        "sqlfluff" => {
            for (name, text) in inputs(tool_id, batch)? {
                sqlfluff_preflight::check_inline_config(text).map_err(|err| {
                    Failure::Execution {
                        detail: format!("{err} (in {name})"),
                        tool_id: tool_id.to_owned(),
                    }
                })?;
            }
            parse_sqlfluff(&out.stdout, &out.stderr, out.code, names)
        }
        "staticcheck" => parse_staticcheck(&out.stdout, out.code, names),
        "stylelint" => {
            let report = if out.stdout.is_empty() {
                &out.stderr
            } else {
                &out.stdout
            };
            parse_stylelint(report, out.code, names)
        }
        "stylua" => parse_stylua(&out.stdout, &out.stderr, out.code, names),
        "swift_format" => {
            let (name, text) = sole_input(tool_id, batch)?;
            parse_swift_format(&out.stdout, &out.stderr, out.code, text, name)
        }
        "swift_lint" => parse_swift_lint(&out.stdout, &out.stderr, out.code, names),
        "swiftlint" => parse_swiftlint(&out.stdout, &out.stderr, out.code, names),
        "taplo" => parse_taplo_lint(&out.stderr, out.code, names),
        "taplo_format" => parse_taplo_format_check(&out.stderr, out.code, names),
        "terraform" => parse_terraform(&out.stdout, &out.stderr, out.code, names, cwd),
        "terraform_init" => parse_terraform_init(
            &out.stdout,
            &out.stderr,
            out.code,
            checked_dir(batch),
            &known(batch),
        ),
        "terraform_preflight" => return terraform_preflight(tool_id, out, batch),
        "terraform_validate" => {
            parse_terraform_validate(&out.stdout, out.code, checked_dir(batch), &known(batch))
        }
        "tflint" => {
            return scratch_relative(tool_id, batch, true, |shown| {
                parse_tflint(&out.stdout, out.code, shown)
            });
        }
        "tinymist" => parse_tinymist(&out.stdout, &out.stderr, out.code, batch.staged),
        "tombi" => {
            let report = written(tool_id, batch, TOMBI_REPORT_REL, |err| {
                format!(
                    "no diagnostics file (exit {:?}): {err}: {}",
                    out.code,
                    String::from_utf8_lossy(&out.stderr).trim()
                )
            })?;
            parse_tombi(&report, &out.stderr, out.code, names, config_dir(batch))
        }
        "topiary" => parse_topiary(&out.stdout, out.code, names),
        "trivy_config_arm" => return trivy_arm(tool_id, out, batch),
        "trivy_config_chart" => return trivy_chart(tool_id, out, batch),
        "trivy_config_files" => parse_trivy_files(&out.stdout, &out.stderr, out.code, names),
        "trivy_config_terraform" => return trivy_terraform(tool_id, out, batch),
        "trivy_image_config" => parse_trivy_image_config(
            &out.stdout,
            &out.stderr,
            out.code,
            OCI_LAYOUT_DIR_REL,
            batch.subject.unwrap_or_default(),
            names.first().copied().unwrap_or_default(),
        ),
        "ty" => return ty(tool_id, out, batch),
        "typos" => {
            return scratch_relative(tool_id, batch, false, |files| {
                parse_typos(&out.stdout, out.code, files)
            });
        }
        "typstyle" => parse_typstyle(&out.stdout, &out.stderr, out.code, names, cwd),
        "vale" => parse_vale(vale_report(out), out.code, names),
        "weeder" => {
            return by_rel(tool_id, batch, |rels| {
                parse_weeder(&out.stdout, &out.stderr, out.code, rels)
            });
        }
        "xml_check" => parse_xml_check(&out.stdout, out.code, names),
        "yamlfmt" => {
            return scratch_relative(tool_id, batch, false, |files| {
                parse_yamlfmt(&out.stderr, out.code, files)
            });
        }
        "yamllint" => {
            return scratch_relative(tool_id, batch, false, |files| {
                parse_yamllint(&out.stdout, out.code, files)
            });
        }
        "zanuda" => {
            let report = report(tool_id, out, batch, ZANUDA_REPORT_REL)?;
            parse_zanuda(&report, &out.stderr, out.code, names)
        }
        "zig_ast_check" => {
            let (name, text) = sole_input(tool_id, batch)?;
            let mut found = each_file(tool_id, batch, |only| {
                parse_zig_ast_check(&out.stdout, &out.stderr, out.code, &[only])
            })?;
            if let Ok(source) = str::from_utf8(text) {
                found.extend(zig_guard(name, source));
            }
            return Ok(found);
        }
        "zig_fmt" => parse_zig_fmt(&out.stdout, &out.stderr, out.code, names),
        "zizmor" => parse_zizmor(&out.stdout, &out.stderr, out.code, names),
        other => {
            return Err(Failure::Output {
                detail: format!("no parser named {other}"),
                tool_id: tool_id.to_owned(),
            });
        }
    };
    found.map_err(|err| failure(tool_id, err))
}

fn config_dir<'a>(batch: &Batch<'a>) -> &'a Path {
    batch
        .config
        .and_then(|config| Path::new(config).parent())
        .unwrap_or(batch.cwd)
}

fn biome(
    tool_id: &str,
    parser: &str,
    out: &Output,
    batch: &Batch<'_>,
) -> Result<Vec<FileFinding>, Failure> {
    let cwd = config_dir(batch);
    let shown: Vec<Cow<'_, str>> = batch
        .names
        .iter()
        .map(|name| {
            Path::new(name)
                .strip_prefix(cwd)
                .map_or(Cow::Borrowed(*name), |rel| rel.to_string_lossy())
        })
        .collect();
    let shown_strs: Vec<&str> = shown.iter().map(AsRef::as_ref).collect();
    let report = if parser == "biome_format" {
        parse_biome_format(&out.stdout, out.code, &shown_strs)
    } else {
        parse_biome_lint(&out.stdout, out.code, &shown_strs)
    };
    let mut found = report.map_err(|err| failure(tool_id, err))?;
    for each in &mut found {
        each.file = renamed(tool_id, &shown_strs, batch.names, &each.file)?.to_owned();
    }
    Ok(found)
}

fn buildifier(
    tool_id: &str,
    parser: &str,
    out: &Output,
    batch: &Batch<'_>,
) -> Result<Reading, Failure> {
    let texts = inputs(tool_id, batch)?;
    let reported = parse_buildifier(&out.stdout, &out.stderr, batch.names)
        .map_err(|err| failure(tool_id, err))?;
    let reported_count = reported.len();
    let mut kept = Vec::with_capacity(reported_count);
    for mut found in reported {
        if found.finding.severity == ToolSeverity::Error {
            if let Some((_, text)) = texts.iter().find(|(name, _)| *name == found.file) {
                let source = String::from_utf8_lossy(text);
                let placement =
                    PlacementText::new(&source).map_err(|err| Failure::Unplaceable {
                        detail: format!("{}: {err}", found.file),
                        tool_id: tool_id.to_owned(),
                    })?;
                clamp_to_text(&mut found.finding, &source, &placement);
            }
            kept.push(found);
        } else if (parser == "buildifier_format") == found.finding.rule_id.is_empty() {
            kept.push(found);
        }
    }
    Ok(Reading::kept_from(reported_count, kept))
}

fn clamp_to_text(finding: &mut Finding, text: &str, placement: &PlacementText<'_>) {
    let Place::Range { start, .. } = finding.place() else {
        return;
    };
    let encoding = finding.encoding;
    if placement
        .line_col_to_byte(start.line, start.column, encoding)
        .is_some()
    {
        return;
    }
    let lines = u64::try_from(text.split_inclusive('\n').count().max(1)).unwrap_or(u64::MAX);
    let last = text.split_inclusive('\n').next_back().unwrap_or("");
    let body = last.strip_suffix('\n').unwrap_or(last);
    finding.start.line = lines;
    finding.start.column = column_width(body, encoding) + 1;
}

fn clamp_to_line(finding: &mut Finding, text: &str, placement: &PlacementText<'_>) {
    let Place::Range { start, .. } = finding.place() else {
        return;
    };
    let encoding = finding.encoding;
    if placement
        .line_col_to_byte(start.line, start.column, encoding)
        .is_some()
    {
        return;
    }
    let line = usize::try_from(start.line - 1)
        .ok()
        .and_then(|index| text.lines().nth(index));
    if let Some(line) = line {
        finding.start.column = column_width(line, encoding) + 1;
    }
}

fn dart(
    tool_id: &str,
    parser: &str,
    out: &Output,
    batch: &Batch<'_>,
) -> Result<Vec<FileFinding>, Failure> {
    let report = if parser.starts_with("dart_summaries_") {
        written(tool_id, batch, DART_REPORT_REL, |err| {
            format!(
                "no diagnostics file (exit {:?}): {err}: {}",
                out.code,
                String::from_utf8_lossy(&out.stderr).trim()
            )
        })?
    } else {
        out.stdout.clone()
    };
    let view = if parser.ends_with("_typecheck") {
        DartAnalyzeView::Typecheck
    } else {
        DartAnalyzeView::Lint
    };
    let options = batch.cwd.join(DART_OPTIONS_REL);
    let mut found = parse_dart_analyze(
        &report,
        out.code,
        batch.names,
        &options.to_string_lossy(),
        view,
    )
    .map_err(|err| failure(tool_id, err))?;
    let scratch_prefix = format!("{}{MAIN_SEPARATOR}", batch.cwd.display());
    for each in &mut found {
        each.finding.message = each.finding.message.replace(&scratch_prefix, "");
    }
    if view == DartAnalyzeView::Lint {
        for (name, text) in inputs(tool_id, batch)? {
            found.extend(dart_guard(name, &String::from_utf8_lossy(text)));
        }
    }
    Ok(found)
}

fn exited_cleanly(tool_id: &str, out: &Output) -> Result<(), Failure> {
    if matches!(out.code, Some(0i32 | 1i32)) {
        return Ok(());
    }
    Err(exit_failure(tool_id, "", out))
}

fn every_file_parsed(tool_id: &str, out: &Output) -> Result<(), Failure> {
    if String::from_utf8_lossy(&out.stderr)
        .lines()
        .any(|line| line.contains(": error: "))
    {
        return Err(exit_failure(tool_id, "", out));
    }
    Ok(())
}

fn exit_failure(tool_id: &str, label: &str, out: &Output) -> Failure {
    let code = out
        .code
        .map_or_else(|| "signal".to_owned(), |code| code.to_string());
    Failure::Execution {
        detail: format!(
            "{label}exit {code}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ),
        tool_id: tool_id.to_owned(),
    }
}

fn schema(
    tool_id: &str,
    parser: &str,
    out: &Output,
    batch: &Batch<'_>,
) -> Result<Reading, Failure> {
    exited_cleanly(tool_id, out)?;
    let name = sole_name(tool_id, batch)?;
    let rel = sole_rel(tool_id, batch)?;
    let (mut found, dependencies) = match parser.trim_end_matches("_errors") {
        "capnp" => {
            let imported = batch.argv.last().map_or(rel, String::as_str);
            (
                parse_capnp(&out.stderr, out.code, &[imported])
                    .map_err(|err| failure(tool_id, err))?,
                Vec::new(),
            )
        }
        "flatc" => {
            let report = parse_flatc(&out.stdout, &out.stderr, out.code, &[name])
                .map_err(|err| failure(tool_id, err))?;
            (report.findings, report.dependencies)
        }
        _ => {
            let report = parse_thrift(&out.stdout, &out.stderr, out.code, &[name])
                .map_err(|err| failure(tool_id, err))?;
            (report.findings, report.dependencies)
        }
    };
    let reported_count = found.len();
    inside_scratch(tool_id, rel, batch.cwd, &dependencies)?;
    if parser.ends_with("_errors") {
        found.retain(|each| each.finding.severity == ToolSeverity::Error);
    }
    for each in &mut found {
        name.clone_into(&mut each.file);
        each.finding.message = without_scratch_root(&each.finding.message, batch.cwd);
    }
    Ok(Reading::kept_from(reported_count, found))
}

fn inside_scratch(
    tool_id: &str,
    rel: &str,
    root: &Path,
    dependencies: &[String],
) -> Result<(), Failure> {
    dependencies
        .iter()
        .find(|dependency| !lexical_normal(Path::new(dependency)).starts_with(root))
        .map_or(Ok(()), |outside| {
            Err(Failure::Execution {
                detail: format!("include '{outside}' is outside the declared inputs of {rel}"),
                tool_id: tool_id.to_owned(),
            })
        })
}

fn avro(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Vec<FileFinding>, Failure> {
    let (name, text) = sole_input(tool_id, batch)?;
    let path = Path::new(name);
    if path.extension().is_some_and(|ext| ext == "avdl") {
        let dir = path.parent().unwrap_or(batch.cwd);
        let imports: Vec<String> = avdl_imports(&String::from_utf8_lossy(text))
            .into_iter()
            .map(|import| {
                lexical_normal(&dir.join(import))
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        inside_scratch(tool_id, sole_rel(tool_id, batch)?, batch.cwd, &imports)?;
    }
    let mut found =
        parse_avro(&out.stderr, out.code, &[name]).map_err(|err| failure(tool_id, err))?;
    for each in &mut found {
        each.finding.message = without_scratch_root(&each.finding.message, batch.cwd);
    }
    Ok(found)
}

fn buf(
    tool_id: &str,
    parser: &str,
    out: &Output,
    batch: &Batch<'_>,
) -> Result<Vec<FileFinding>, Failure> {
    let text = |rel: &str| {
        batch
            .docs
            .iter()
            .find(|entry| entry.0 == rel)
            .map(|entry| entry.1)
    };
    let owner = |import: &str| {
        let content = text(import)?;
        let base = Path::new(import).file_name();
        let same: Vec<(&str, &str)> = batch
            .rels
            .iter()
            .copied()
            .zip(batch.names.iter().copied())
            .filter(|(rel, _)| Path::new(rel).file_name() == base && text(rel) == Some(content))
            .collect();
        same.iter()
            .find(|(rel, _)| rel.ends_with(import))
            .or_else(|| same.first())
            .map(|(_, name)| *name)
    };
    let mut copies: Vec<(&str, &str)> = Vec::new();
    let mut imports: Vec<(String, &str)> = Vec::new();
    for &(name, rel) in batch.around {
        if let Some(owned) = owner(rel) {
            copies.push((name, owned));
            continue;
        }
        imports.push((name.to_owned(), rel));
        if let Ok(relative) = Path::new(name).strip_prefix(batch.cwd) {
            imports.push((relative.to_string_lossy().into_owned(), rel));
        }
    }
    let checked: Vec<&str> = batch
        .names
        .iter()
        .copied()
        .chain(copies.iter().map(|copy| copy.0))
        .collect();
    let context: Vec<(&str, &str)> = imports
        .iter()
        .map(|(name, rel)| (name.as_str(), *rel))
        .collect();
    let mut found = match parser {
        "buf_breaking" => parse_buf_breaking(&out.stdout, out.code, &checked, &context),
        "buf_build" => parse_buf_lint(&out.stderr, out.code, &checked, &context),
        _ => parse_buf_lint(&out.stdout, out.code, &checked, &context),
    }
    .map_err(|err| failure(tool_id, err))?;
    for each in &mut found {
        if let Some(copy) = copies.iter().find(|copy| copy.0 == each.file) {
            copy.1.clone_into(&mut each.file);
        }
    }
    Ok(found)
}

fn redocly(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Vec<FileFinding>, Failure> {
    let name = sole_name(tool_id, batch)?;
    let rel = sole_rel(tool_id, batch)?;
    let docs: BTreeMap<String, String> = batch
        .docs
        .iter()
        .map(|(path, bytes)| {
            (
                (*path).to_owned(),
                String::from_utf8_lossy(bytes).into_owned(),
            )
        })
        .collect();
    let problems = api_spec_preflight::check_root(rel, &docs);
    if !problems.is_empty() {
        return Ok(problems
            .into_iter()
            .map(|problem| preflight_finding(tool_id, name, problem))
            .collect());
    }
    if out.stdout.iter().all(u8::is_ascii_whitespace) || !matches!(out.code, Some(0i32 | 1i32)) {
        return Err(exit_failure(tool_id, &format!("{rel}: "), out));
    }
    parse_redocly(&out.stdout, out.code, name, batch.cwd, &known(batch))
        .map_err(|err| failure(tool_id, err))
}

fn ty(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Vec<FileFinding>, Failure> {
    let checked: Vec<(String, &str, &[u8], &str)> = inputs(tool_id, batch)?
        .into_iter()
        .zip(batch.rels)
        .map(|((name, text), rel)| {
            let shown = if is_notebook(rel) {
                format!("{rel}.py")
            } else {
                (*rel).to_owned()
            };
            (shown, name, text, *rel)
        })
        .collect();
    let shown: Vec<&str> = checked
        .iter()
        .map(|entry| entry.0.as_str())
        .chain(batch.around.iter().map(|pair| pair.1))
        .collect();
    let mut found = Vec::new();
    for mut each in parse_ty(&out.stdout, out.code, &shown).map_err(|err| failure(tool_id, err))? {
        let Some((script, name, text, rel)) = checked.iter().find(|entry| entry.0 == each.file)
        else {
            continue;
        };
        if script != rel {
            in_cell(tool_id, rel, text, &mut each.finding)?;
        }
        (*name).clone_into(&mut each.file);
        found.push(each);
    }
    Ok(found)
}

fn in_cell(tool_id: &str, rel: &str, text: &[u8], finding: &mut Finding) -> Result<(), Failure> {
    let Place::Range { end, start } = finding.place() else {
        return Ok(());
    };
    let unplaced = || Failure::Unplaceable {
        detail: format!("{rel}: finding outside a code cell"),
        tool_id: tool_id.to_owned(),
    };
    let (notebook, script) = python_script(tool_id, rel, text)?;
    let (cell, row) = script.cell_row(start.line).ok_or_else(unplaced)?;
    let place = |position: TextPosition| {
        let (end_cell, end_row) = script.cell_row(position.line).ok_or_else(unplaced)?;
        let (target_row, target_column) = if end_cell == cell {
            (end_row, position.column)
        } else {
            (u64::MAX / 2, 1)
        };
        notebook
            .locate(cell, target_row, target_column)
            .map(|(line, column)| TextPosition { column, line })
            .ok_or_else(unplaced)
    };
    finding.start = place(start)?;
    finding.end = end.map(place).transpose()?;
    finding.message = format!("cell {cell}, line {row}: {}", finding.message);
    Ok(())
}

fn on_file(mut found: FileFinding, rendered: Option<&str>) -> FileFinding {
    if let Some(path) = rendered {
        found.finding.message = format!("rendered {path}: {}", found.finding.message);
    }
    found.finding.start = TextPosition::FILE;
    found
}

#[inline]
pub fn parse_helm(
    tool_id: &str,
    lint: &Output,
    template: Option<&Output>,
    documents: Option<&[Output]>,
    batch: &Batch<'_>,
) -> Result<Vec<FileFinding>, Failure> {
    let chart_root = batch.subject.unwrap_or_default();
    let chart_yaml = join_rel(chart_root, "Chart.yaml");
    let name_of = |rel: &str| {
        batch
            .rels
            .iter()
            .zip(batch.names)
            .find(|(owned, _)| **owned == rel)
            .map(|(_, name)| *name)
    };
    let fallback = name_of(&chart_yaml).ok_or_else(|| Failure::Execution {
        detail: format!("{chart_yaml} is not among the staged files"),
        tool_id: tool_id.to_owned(),
    })?;
    let staged: Vec<(&str, &str)> = batch
        .rels
        .iter()
        .zip(batch.names)
        .map(|(rel, name)| (*rel, *name))
        .chain(batch.around.iter().map(|(name, rel)| (*rel, *name)))
        .collect();
    let chart = Chart {
        dir: chart_root,
        files: batch.rels,
        values: &staged,
    };
    let mut found = parse_helm_lint(&lint.stdout, &lint.stderr, lint.code, &chart)
        .map_err(|err| failure(tool_id, err))?;
    match template {
        None => {}
        Some(template) if template.code == Some(0i32) => found.extend(rendered_findings(
            tool_id,
            template,
            documents,
            batch.cwd,
            fallback,
            &|path| name_of(&join_rel(chart_root, path)),
        )?),
        Some(template) => {
            let failed = parse_helm_template_error(&template.stderr, &chart, &found)
                .map_err(|err| failure(tool_id, err))?;
            found.extend(failed);
        }
    }
    for each in &mut found {
        tool_id.clone_into(&mut each.finding.tool_id);
        if let Some(name) = name_of(&each.file) {
            name.clone_into(&mut each.file);
        } else if !batch.names.contains(&each.file.as_str()) {
            each.finding.message = format!("{} ({})", each.finding.message, each.file);
            fallback.clone_into(&mut each.file);
            each.finding.start = TextPosition::FILE;
        }
    }
    let failed = template
        .filter(|out| out.code != Some(0i32))
        .unwrap_or(lint);
    Reading::all(found).accept(tool_id, failed)
}

fn rendered_findings<'a>(
    tool_id: &str,
    template: &Output,
    documents: Option<&[Output]>,
    cwd: &Path,
    fallback: &'a str,
    owner: &dyn Fn(&str) -> Option<&'a str>,
) -> Result<Vec<FileFinding>, Failure> {
    const VALIDATOR: &str = "kubeconform";
    let rendered = split_rendered(&template.stdout).map_err(|err| failure(tool_id, err))?;
    let mut found = Vec::new();
    let mut together = Vec::new();
    let mut alone = Vec::new();
    for file in &rendered {
        let checked = kubernetes_preflight::check_file(&file.path, file.text.as_bytes());
        let known = owner(&file.path);
        let name = known.unwrap_or(fallback);
        let moved = known.is_none().then_some(file.path.as_str());
        found.extend(
            checked
                .problems
                .into_iter()
                .map(|problem| on_file(preflight_finding(VALIDATOR, name, problem), moved)),
        );
        if moved.is_some() {
            alone.push((moved, vec![(name, checked.documents)]));
        } else {
            together.push((name, checked.documents));
        }
    }
    let Some(documents) = documents else {
        return Ok(found);
    };
    let batches: Vec<_> = core::iter::once((None, together))
        .chain(alone)
        .filter(|(_, files)| files.iter().any(|(_, texts)| !texts.is_empty()))
        .collect();
    if batches.len() != documents.len() {
        return Err(Failure::Execution {
            detail: format!(
                "the chart renders {} document batches, but {VALIDATOR} checked {}",
                batches.len(),
                documents.len()
            ),
            tool_id: tool_id.to_owned(),
        });
    }
    for ((moved, files), out) in batches.iter().zip(documents) {
        found.extend(
            document_findings(VALIDATOR, out, cwd, files)?
                .into_iter()
                .map(|each| on_file(each, *moved)),
        );
    }
    Ok(found)
}

fn without_scratch_root(message: &str, root: &Path) -> String {
    let native = format!("{}{MAIN_SEPARATOR}", root.display());
    let forward = native.replace('\\', "/");
    message.replace(&native, "").replace(&forward, "")
}

fn gplint(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Vec<FileFinding>, Failure> {
    if out.stdout.is_empty() {
        return Err(Failure::Execution {
            detail: format!(
                "gplint printed no report (exit {:?}): {}",
                out.code,
                String::from_utf8_lossy(&out.stderr).trim()
            ),
            tool_id: tool_id.to_owned(),
        });
    }
    let mut found =
        parse_gplint(&out.stdout, out.code, batch.names).map_err(|err| failure(tool_id, err))?;
    for each in &mut found {
        for (name, rel) in batch.names.iter().zip(batch.rels) {
            each.finding.message = each.finding.message.replace(name, rel);
        }
    }
    Ok(found)
}

fn ruff(
    tool_id: &str,
    parser: &str,
    out: &Output,
    batch: &Batch<'_>,
) -> Result<Vec<FileFinding>, Failure> {
    let mut notebooks = Vec::new();
    for (name, text) in inputs(tool_id, batch)? {
        if is_notebook(name) {
            let text = str::from_utf8(text).map_err(|err| Failure::Execution {
                detail: format!("{name}: notebook is not UTF-8: {err}"),
                tool_id: tool_id.to_owned(),
            })?;
            notebooks.push((name, text));
        }
    }
    let found = if parser == "ruff_format" {
        parse_ruff_format(&out.stdout, out.code, batch.names, &notebooks)
    } else {
        parse_ruff(&out.stdout, out.code, batch.names, &notebooks)
    };
    found.map_err(|err| failure(tool_id, err))
}

fn bicep_lint(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Reading, Failure> {
    let name = sole_name(tool_id, batch)?;
    let rel = sole_rel(tool_id, batch)?;
    let known = known(batch);
    let reported =
        parse_bicep_lint(&out.stdout, out.code, &known).map_err(|err| failure(tool_id, err))?;
    let had_results = !reported.is_empty();
    let mut mine: Vec<FileFinding> = reported
        .into_iter()
        .filter(|found| found.file == name)
        .collect();
    if mine.is_empty() && had_results && out.code != Some(0i32) {
        return Err(Failure::Execution {
            detail: format!("bicep lint failed in a module that {rel} references"),
            tool_id: tool_id.to_owned(),
        });
    }
    for found in &mut mine {
        if found.finding.message.contains("has not been restored") {
            found.finding.message.push_str(BICEP_UNRESTORED_HINT);
        }
    }
    Ok(Reading::explained(mine))
}

const BICEP_UNRESTORED_HINT: &str = " (lock the module with bicep.lock in MODULE.bazel, run `dx update --apply`, and add it to deps)";

fn bicep_syntax(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Reading, Failure> {
    let name = sole_name(tool_id, batch)?;
    let rel = sole_rel(tool_id, batch)?;
    let known = known(batch);
    let linted =
        parse_bicep_lint(&out.stdout, out.code, &known).map_err(|err| failure(tool_id, err))?;
    match bicep_syntax_error(&linted, name) {
        Some(error) => {
            let shown = error.finding.start.shown_in(rel);
            Err(Failure::Execution {
                detail: format!(
                    "{shown} does not parse: {} {}",
                    error.finding.rule_id, error.finding.message
                ),
                tool_id: tool_id.to_owned(),
            })
        }
        None => Ok(Reading::kept_from(linted.len(), Vec::new())),
    }
}

fn known<'a>(batch: &Batch<'a>) -> Vec<&'a str> {
    let mut known: Vec<&str> = batch
        .staged
        .iter()
        .copied()
        .chain(batch.around.iter().map(|pair| pair.0))
        .collect();
    known.dedup();
    known
}

fn checked_dir<'a>(batch: &Batch<'a>) -> &'a Path {
    batch
        .names
        .first()
        .and_then(|name| Path::new(*name).parent())
        .unwrap_or(batch.cwd)
}

fn bicep_build(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Reading, Failure> {
    if out.code == Some(0i32) || bicep_build_compile_error(&out.stderr) {
        return Ok(Reading::explained(Vec::new()));
    }
    Err(Failure::Execution {
        detail: format!(
            "bicep build {} failed: {}",
            batch.rels.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ),
        tool_id: tool_id.to_owned(),
    })
}

fn terraform_preflight(
    tool_id: &str,
    out: &Output,
    batch: &Batch<'_>,
) -> Result<Vec<FileFinding>, Failure> {
    let execution = |detail: String| Failure::Execution {
        detail,
        tool_id: tool_id.to_owned(),
    };
    let problems = match out.code {
        Some(0) => return Ok(Vec::new()),
        Some(terraform_preflight::EXIT_PROBLEMS) => {
            terraform_preflight::parse_report(&String::from_utf8_lossy(&out.stdout))
                .map_err(execution)?
        }
        code => {
            return Err(execution(format!(
                "{} exited {code:?}: {}",
                terraform_preflight::PATH_TOOL,
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
    };
    Ok(problems
        .into_iter()
        .map(|(file, problem)| {
            let owned = batch.staged.iter().find(|name| Path::new(**name) == file);
            let (name, line, column, message) = if let Some(name) = owned {
                (*name, problem.line, problem.column, problem.message)
            } else {
                let shown = file
                    .strip_prefix(batch.cwd)
                    .unwrap_or(&file)
                    .to_string_lossy()
                    .replace('\\', "/");
                let first = batch.names.first().copied().unwrap_or_default();
                let place = terraform_preflight::shown_at(&shown, problem.line);
                let message = format!("{place}: {}", problem.message);
                (first, 0, 0, message)
            };
            preflight_finding(
                tool_id,
                name,
                Problem {
                    column,
                    line,
                    message,
                    rule: terraform_preflight::RULE_MODULE_SOURCE,
                },
            )
        })
        .collect())
}

fn trivy_reports(tool_id: &str, out: &Output) -> Result<Vec<Reported>, Failure> {
    parse_trivy_report(&out.stdout, &out.stderr, out.code).map_err(|err| failure(tool_id, err))
}

fn trivy_arm(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Vec<FileFinding>, Failure> {
    let name = sole_name(tool_id, batch)?;
    Ok(trivy_reports(tool_id, out)?
        .into_iter()
        .map(|Reported { mut found, .. }| {
            name.clone_into(&mut found.file);
            on_file(found, None)
        })
        .collect())
}

fn trivy_chart(
    tool_id: &str,
    out: &Output,
    batch: &Batch<'_>,
) -> Result<Vec<FileFinding>, Failure> {
    let chart = batch.cwd.join(batch.subject.unwrap_or_default());
    let staged_as = |target: &str| {
        batch.names.iter().copied().find(|name| {
            Path::new(name)
                .strip_prefix(&chart)
                .is_ok_and(|rel| rel == Path::new(target))
        })
    };
    trivy_reports(tool_id, out)?
        .into_iter()
        .map(|Reported { mut found, .. }| {
            let target = found.file.replace('\\', "/");
            let owner = staged_as(&target);
            let rendered = owner.is_none() && target.starts_with("charts/");
            let name = if rendered {
                staged_as("Chart.yaml")
            } else {
                owner
            }
            .ok_or_else(|| {
                failure(
                    tool_id,
                    ParseError::UnknownFile {
                        path: found.file.clone(),
                        tool: "trivy_config",
                    },
                )
            })?;
            name.clone_into(&mut found.file);
            Ok(on_file(found, rendered.then_some(target.as_str())))
        })
        .collect()
}

fn trivy_terraform(
    tool_id: &str,
    out: &Output,
    batch: &Batch<'_>,
) -> Result<Vec<FileFinding>, Failure> {
    let dir = batch
        .names
        .iter()
        .filter_map(|name| Path::new(*name).parent())
        .min_by_key(|dir| dir.components().count())
        .unwrap_or(batch.cwd);
    let known = known(batch);
    let staged_as = |file: &str| {
        known_lexical("trivy_config", &known, &dir.join(file).to_string_lossy())
            .map_err(|err| failure(tool_id, err))
    };
    let mut findings = Vec::new();
    for Reported { calls, mut found } in trivy_reports(tool_id, out)? {
        if found.file.is_empty() {
            let first = batch.names.first().copied().unwrap_or_default();
            first.clone_into(&mut found.file);
            if batch.names.len() > 1 {
                let shown = dir
                    .strip_prefix(batch.cwd)
                    .unwrap_or(dir)
                    .to_string_lossy()
                    .replace('\\', "/");
                let place = if shown.is_empty() {
                    "the workspace root"
                } else {
                    &shown
                };
                found.finding.message =
                    format!("{} (Trivy names no file in {place})", found.finding.message);
            }
            findings.push(on_file(found, None));
            continue;
        }
        if !terraform_preflight::is_terraform(Path::new(&found.file)) {
            continue;
        }
        let target = staged_as(&found.file)?;
        if batch.staged.contains(&target) {
            target.clone_into(&mut found.file);
        } else {
            let caller = calls.iter().rev().flatten().find_map(|at| {
                let name = staged_as(&at.file).ok()?;
                batch.staged.contains(&name).then_some((name, at))
            });
            let Some((name, at)) = caller else {
                for call in calls {
                    let _call = call.map_err(|err| failure(tool_id, err))?;
                }
                continue;
            };
            let path = Path::new(target);
            let shown = path
                .strip_prefix(batch.cwd)
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            let place = terraform_preflight::shown_at(&shown, found.finding.start.line);
            found.finding.message = format!("{place}: {}", found.finding.message);
            found.finding.start = at.start;
            found.finding.end = at.end;
            name.clone_into(&mut found.file);
        }
        findings.push(found);
    }
    Ok(findings)
}

fn cue_vet(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Vec<FileFinding>, Failure> {
    let (Some(package), Some(checked)) = (batch.names.first(), batch.rels.first()) else {
        return Err(Failure::Execution {
            detail: "the run checks no file".to_owned(),
            tool_id: tool_id.to_owned(),
        });
    };
    let rel_of = |name: &str| {
        let rel = Path::new(name).strip_prefix(batch.cwd).ok()?;
        Some(rel.to_string_lossy().replace('\\', "/"))
    };
    let known = known(batch);
    let rels: Vec<String> = known.iter().filter_map(|name| rel_of(name)).collect();
    let modules = cue_module_roots(rels.iter().map(String::as_str));
    let root = cue_module_root(&modules, checked);
    let module_file = join_rel(&root, "cue.mod/module.cue");
    let owned: Vec<(&str, String)> = batch
        .staged
        .iter()
        .filter_map(|name| Some((*name, rel_of(name)?)))
        .collect();
    let module = owned
        .iter()
        .find(|(_, rel)| *rel == module_file)
        .or_else(|| {
            owned
                .iter()
                .filter(|(_, rel)| cue_module_root(&modules, rel) == root)
                .min_by_key(|(_, rel)| rel.rsplit_once('/').map_or("", |(dir, _)| dir))
        })
        .map_or(*package, |(name, _)| *name);
    let files = VetFiles {
        known: &known,
        module,
        owned: batch.staged,
        package,
    };
    parse_cue_vet(
        &out.stdout,
        &out.stderr,
        out.code,
        &files,
        &batch.cwd.join(&root),
    )
    .map_err(|err| failure(tool_id, err))
}

fn ansible_lint(out: &Output, batch: &Batch<'_>) -> Result<Vec<FileFinding>, ParseError> {
    let checked: Vec<&str> = batch
        .names
        .iter()
        .copied()
        .chain(batch.around.iter().map(|pair| pair.0))
        .collect();
    let mut found = parse_ansible_lint(&out.stdout, &out.stderr, out.code, &checked)?;
    found.retain(|each| {
        batch.staged.contains(&each.file.as_str()) || forced_error(&each.finding.rule_id)
    });
    Ok(found)
}

fn reports_dependencies(parser: &str) -> bool {
    matches!(
        parser,
        "ansible_lint"
            | "cue_vet"
            | "opa_check"
            | "pkl_eval"
            | "terraform_init"
            | "terraform_validate"
            | "trivy_config_terraform"
    )
}

#[inline]
pub fn owned_findings(
    tool_id: &str,
    found: Vec<FileFinding>,
    staged: &[&str],
    around: &[(&str, &str)],
) -> Result<Vec<FileFinding>, Failure> {
    let mut owned: Vec<FileFinding> = Vec::with_capacity(found.len());
    let mut dependencies: BTreeSet<String> = BTreeSet::new();
    for each in found {
        let dependency = around
            .iter()
            .find(|pair| pair.0 == each.file && !staged.contains(&pair.0));
        if let Some((_, rel)) = dependency {
            let _unused = dependencies.insert(format!(
                "{}: {}",
                each.finding.start.shown_in(rel),
                each.finding.message
            ));
        } else if !owned.contains(&each) {
            owned.push(each);
        }
    }
    if owned.is_empty() && !dependencies.is_empty() {
        let shown: Vec<String> = dependencies.into_iter().collect();
        return Err(Failure::Execution {
            detail: format!(
                "{tool_id} failed in dependencies before the owned files were checked: {}",
                shown.join("; ")
            ),
            tool_id: tool_id.to_owned(),
        });
    }
    Ok(owned)
}

fn kubeconform(
    tool_id: &str,
    out: &Output,
    batch: &Batch<'_>,
) -> Result<Vec<FileFinding>, Failure> {
    if batch.rels.len() != batch.names.len() {
        return Err(Failure::Execution {
            detail: format!(
                "{} workspace rels for {} checked files",
                batch.rels.len(),
                batch.names.len()
            ),
            tool_id: tool_id.to_owned(),
        });
    }
    let checked: Vec<(&str, Vec<Document>)> = inputs(tool_id, batch)?
        .into_iter()
        .zip(batch.rels)
        .map(|((name, text), rel)| (name, kubernetes_preflight::check_file(rel, text).documents))
        .collect();
    document_findings(tool_id, out, batch.cwd, &checked)
}

fn document_findings(
    tool_id: &str,
    out: &Output,
    cwd: &Path,
    checked: &[(&str, Vec<Document>)],
) -> Result<Vec<FileFinding>, Failure> {
    let mut docs = cwd.to_path_buf();
    docs.extend(Path::new(KUBECONFORM_DOCS_REL).components());
    let mut written: Vec<(String, &str, &Document)> = Vec::new();
    for (name, documents) in checked {
        for document in documents {
            let path = docs.join(format!("{}.yaml", written.len()));
            written.push((path.to_string_lossy().into_owned(), name, document));
        }
    }
    let targets: Vec<KubeconformTarget<'_>> = written
        .iter()
        .map(|entry| KubeconformTarget {
            reported: &entry.0,
            file: entry.1,
            documents: core::slice::from_ref(entry.2),
        })
        .collect();
    parse_kubeconform(&out.stdout, &out.stderr, out.code, &targets)
        .map_err(|err| failure(tool_id, err))
}

fn is_notebook(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|ext| ext == "ipynb")
}

fn other_notebook(rel: &str, text: &[u8]) -> Option<Problem> {
    if !is_notebook(rel) {
        return None;
    }
    match quality_notebook::preflight(str::from_utf8(text).ok()?) {
        Err(NotebookError::Language(language)) => Some(Problem::on_file(
            "not-a-python-notebook",
            format!(
                "not checked as Python: the language of the notebook is {language:?}, and dx checks only the code of Python notebooks"
            ),
        )),
        _ => None,
    }
}

#[inline]
#[must_use]
pub fn preflight(
    tool_id: &str,
    rel: &str,
    name: &str,
    text: &[u8],
    subject: Option<&str>,
) -> Vec<FileFinding> {
    let problems = match tool_id {
        "biome" | "eslint" => qml_script_preflight::check_script(text)
            .into_iter()
            .collect(),
        "cfn_lint" => cloudformation_preflight::check_template(rel, text)
            .into_iter()
            .collect(),
        "kubeconform" => kubernetes_preflight::check_file(rel, text).problems,
        "ast_grep" | "ruff" | "ty" => other_notebook(rel, text).into_iter().collect(),
        "shfmt" => shell_preflight::check_format(rel, text, subject.unwrap_or_default()),
        "shellcheck" => shell_preflight::check_script(rel, text)
            .into_iter()
            .collect(),
        _ => Vec::new(),
    };
    problems
        .into_iter()
        .map(|problem| preflight_finding(tool_id, name, problem))
        .collect()
}

#[inline]
#[must_use]
pub fn preflight_finding(tool_id: &str, file: &str, problem: Problem) -> FileFinding {
    FileFinding {
        file: file.to_owned(),
        finding: Finding {
            tool_id: tool_id.to_owned(),
            rule_id: problem.rule.to_owned(),
            message: problem.message,
            severity: ToolSeverity::Error,
            start: TextPosition {
                line: problem.line,
                column: problem.column,
            },
            end: None,
            suggestions: Vec::new(),
            encoding: ColumnEncoding::Scalars,
            related: Vec::new(),
        },
    }
}

fn lychee(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Vec<FileFinding>, Failure> {
    let pages: Vec<(String, &str, Vec<page_links::Link>)> = batch
        .names
        .iter()
        .zip(batch.rels)
        .zip(batch.texts)
        .filter(|((_, rel), _)| page_links::lists_links(rel))
        .map(|((&name, rel), text)| {
            let links = page_links::links(rel, &String::from_utf8_lossy(text));
            (page_links::page_path(name), name, links)
        })
        .collect();
    let names: Vec<&str> = batch
        .names
        .iter()
        .copied()
        .chain(pages.iter().map(|(page, ..)| page.as_str()))
        .collect();
    let mut found = parse_lychee(&out.stdout, &out.stderr, out.code, &names)
        .map_err(|err| failure(tool_id, err))?;
    for each in &mut found {
        let Some((_, name, links)) = pages.iter().find(|(page, ..)| *page == each.file) else {
            continue;
        };
        let start = &mut each.finding.start;
        let link = start
            .line
            .checked_sub(1)
            .and_then(|at| links.get(usize::try_from(at).ok()?))
            .ok_or_else(|| {
                let detail = format!("no link {} in {name}", start.line);
                failure(tool_id, ParseError::shape("lychee", detail))
            })?;
        (start.line, start.column) = (link.line, link.column);
        (*name).clone_into(&mut each.file);
    }
    let root = batch.cwd.to_string_lossy().replace('\\', "/");
    let prefix = format!("file:///{}/", root.trim_start_matches('/'));
    for each in &mut found {
        each.finding.message = each.finding.message.replace(&prefix, "");
    }
    Ok(found)
}

fn rustfmt(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Reading, Failure> {
    let known: Vec<&str> = batch
        .staged
        .iter()
        .copied()
        .chain(batch.around.iter().map(|pair| pair.0))
        .collect();
    let reported = match parse_rustfmt(&out.stdout, &out.stderr, out.code, &known) {
        Ok(found) => found,
        Err(err) if out.code != Some(0i32) => {
            let detail = (matches!(err, ParseError::UnknownFile { .. })
                || !out.stdout.trim_ascii().is_empty())
            .then(|| err.to_string());
            return Err(rustfmt_failure(tool_id, batch.cwd, out, detail));
        }
        Err(err) => return Err(failure(tool_id, err)),
    };
    let reported_count = reported.len();
    let mut kept = Vec::new();
    for found in reported {
        if batch.staged.contains(&found.file.as_str()) {
            if !kept.contains(&found) {
                kept.push(found);
            }
        } else if found.finding.severity == ToolSeverity::Error
            && found.finding.rule_id != UNFORMATTABLE
        {
            let rel = batch
                .around
                .iter()
                .find(|pair| pair.0 == found.file)
                .map_or(found.file.as_str(), |pair| pair.1);
            return Err(Failure::Execution {
                detail: format!(
                    "rustfmt cannot parse supporting file {rel}: {}",
                    found.finding.message
                ),
                tool_id: tool_id.to_owned(),
            });
        }
    }
    Ok(Reading::kept_from(reported_count, kept))
}

#[inline]
#[must_use]
pub fn rustfmt_failure(tool_id: &str, cwd: &Path, out: &Output, detail: Option<String>) -> Failure {
    let root = cwd.to_string_lossy();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    let message = detail
        .into_iter()
        .chain(Some(stderr).filter(|text| !text.is_empty()))
        .collect::<Vec<_>>()
        .join("; ")
        .replace(&format!("{root}/"), "")
        .replace(&format!("{root}\\"), "");
    let status = out
        .code
        .map_or_else(|| "a signal".to_owned(), |code| format!("exit {code}"));
    Failure::Execution {
        detail: format!("rustfmt failed with {status}: {message}"),
        tool_id: tool_id.to_owned(),
    }
}

fn by_rel(
    tool_id: &str,
    batch: &Batch<'_>,
    parse: impl FnOnce(&[&str]) -> Result<Vec<FileFinding>, ParseError>,
) -> Result<Vec<FileFinding>, Failure> {
    let mut found = parse(batch.rels).map_err(|err| failure(tool_id, err))?;
    for each in &mut found {
        each.file = renamed(tool_id, batch.rels, batch.names, &each.file)?.to_owned();
    }
    Ok(found)
}

fn prettier(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Vec<FileFinding>, Failure> {
    let texts = inputs(tool_id, batch)?;
    by_rel(tool_id, batch, |rels| {
        parse_prettier_check_with_sources(&out.stderr, out.code, rels, |rel| {
            let at = rels.iter().position(|known| *known == rel)?;
            let (_, text) = texts.get(at)?;
            Some(String::from_utf8_lossy(text).into_owned())
        })
    })
}

fn scratch_relative(
    tool_id: &str,
    batch: &Batch<'_>,
    forward_slashes: bool,
    parse: impl FnOnce(&[&str]) -> Result<Vec<FileFinding>, ParseError>,
) -> Result<Vec<FileFinding>, Failure> {
    let shown = batch
        .names
        .iter()
        .map(|name| {
            let rel =
                Path::new(name)
                    .strip_prefix(batch.cwd)
                    .map_err(|err| Failure::Execution {
                        detail: format!("{name} is outside {}: {err}", batch.cwd.display()),
                        tool_id: tool_id.to_owned(),
                    })?;
            let text = rel.to_string_lossy();
            Ok(if forward_slashes {
                text.replace('\\', "/")
            } else {
                text.into_owned()
            })
        })
        .collect::<Result<Vec<String>, Failure>>()?;
    let shown_strs: Vec<&str> = shown.iter().map(String::as_str).collect();
    let mut found = parse(&shown_strs).map_err(|err| failure(tool_id, err))?;
    for each in &mut found {
        each.file = renamed(tool_id, &shown_strs, batch.names, &each.file)?.to_owned();
    }
    Ok(found)
}

fn renamed<'a>(
    tool_id: &str,
    from: &[&str],
    to: &[&'a str],
    file: &str,
) -> Result<&'a str, Failure> {
    from.iter()
        .position(|known| *known == file)
        .and_then(|at| to.get(at).copied())
        .ok_or_else(|| Failure::Unplaceable {
            detail: format!("finding names unstaged file: {file}"),
            tool_id: tool_id.to_owned(),
        })
}

fn report(tool_id: &str, out: &Output, batch: &Batch<'_>, rel: &str) -> Result<Vec<u8>, Failure> {
    written(tool_id, batch, rel, |err| {
        format!(
            "no report (exit {:?}): {err}: {}",
            out.code,
            String::from_utf8_lossy(&out.stderr)
                .lines()
                .next()
                .unwrap_or("")
        )
    })
}

fn written(
    tool_id: &str,
    batch: &Batch<'_>,
    rel: &str,
    missing: impl FnOnce(std::io::Error) -> String,
) -> Result<Vec<u8>, Failure> {
    fs::read(batch.cwd.join(rel)).map_err(|err| Failure::Execution {
        detail: missing(err),
        tool_id: tool_id.to_owned(),
    })
}

fn sole_name<'a>(tool_id: &str, batch: &Batch<'a>) -> Result<&'a str, Failure> {
    match *batch.names {
        [name] => Ok(name),
        _ => Err(Failure::Execution {
            detail: format!(
                "{tool_id} checks one file per run, not {}",
                batch.names.len()
            ),
            tool_id: tool_id.to_owned(),
        }),
    }
}

fn inputs<'a>(tool_id: &str, batch: &Batch<'a>) -> Result<Vec<(&'a str, &'a [u8])>, Failure> {
    if batch.texts.len() != batch.names.len() {
        return Err(Failure::Execution {
            detail: format!(
                "{} input texts for {} checked files",
                batch.texts.len(),
                batch.names.len()
            ),
            tool_id: tool_id.to_owned(),
        });
    }
    Ok(batch
        .names
        .iter()
        .copied()
        .zip(batch.texts.iter().copied())
        .collect())
}

fn ast_grep(tool_id: &str, out: &Output, batch: &Batch<'_>) -> Result<Reading, Failure> {
    let pack = batch.subject.unwrap_or_default();
    let banned = bans_ignores(pack).map_err(|err| failure(tool_id, err))?;
    let checked = inputs(tool_id, batch)?
        .into_iter()
        .zip(batch.rels)
        .map(|((name, text), rel)| {
            let source = if is_notebook(rel) {
                let script = python_script(tool_id, rel, text)?.1;
                (format!("{name}.py"), Cow::Owned(script.source))
            } else {
                (name.to_owned(), String::from_utf8_lossy(text))
            };
            Ok((source, name, text, *rel))
        })
        .collect::<Result<Vec<_>, Failure>>()?;
    let shown: Vec<&str> = checked.iter().map(|entry| entry.0.0.as_str()).collect();
    let mut found = parse_sarif(
        "ast_grep",
        &out.stdout,
        out.code,
        &shown,
        ColumnEncoding::Scalars,
    )
    .map_err(|err| failure(tool_id, err))?;
    let sources: BTreeMap<&str, _> = checked
        .iter()
        .map(|entry| (entry.0.0.as_str(), entry))
        .collect();
    for (script_name, ((_, source), ..)) in &sources {
        found.extend(suppression_guard(script_name, source, banned));
    }
    let reported_count = found.len();
    let mut kept = Vec::with_capacity(reported_count);
    for entry in found {
        let Some(((script, source), name, text, rel)) = sources.get(entry.file.as_str()).copied()
        else {
            kept.push(entry);
            continue;
        };
        let reported = if banned {
            Some(entry)
        } else {
            without_reasoned(entry, source)
        };
        let Some(mut reported) = reported else {
            continue;
        };
        if script.as_str() != *name {
            in_cell(tool_id, rel, text, &mut reported.finding)?;
        }
        (*name).clone_into(&mut reported.file);
        kept.push(reported);
    }
    Ok(Reading::kept_from(reported_count, kept))
}

fn python_script<'text>(
    tool_id: &str,
    rel: &str,
    text: &'text [u8],
) -> Result<(Notebook<'text>, PythonScript), Failure> {
    let unreadable = |detail: String| Failure::Execution {
        detail: format!("{rel}: {detail}"),
        tool_id: tool_id.to_owned(),
    };
    let source = str::from_utf8(text).map_err(|err| unreadable(err.to_string()))?;
    let notebook = Notebook::parse(source).map_err(|err| unreadable(err.to_string()))?;
    let script = notebook
        .python_script()
        .ok_or_else(|| unreadable("unreadable cell source".to_owned()))?;
    Ok((notebook, script))
}

fn sole_rel<'a>(tool_id: &str, batch: &Batch<'a>) -> Result<&'a str, Failure> {
    match *batch.rels {
        [rel] => Ok(rel),
        _ => Err(Failure::Execution {
            detail: format!("{} workspace rels for 1 checked file", batch.rels.len()),
            tool_id: tool_id.to_owned(),
        }),
    }
}

fn sole_input<'a>(tool_id: &str, batch: &Batch<'a>) -> Result<(&'a str, &'a [u8]), Failure> {
    let name = sole_name(tool_id, batch)?;
    match *batch.texts {
        [text] => Ok((name, text)),
        _ => Err(Failure::Execution {
            detail: format!("{} input texts for 1 checked file", batch.texts.len()),
            tool_id: tool_id.to_owned(),
        }),
    }
}

fn each_file(
    tool_id: &str,
    batch: &Batch<'_>,
    parse: impl FnOnce(&str) -> Result<Vec<FileFinding>, ParseError>,
) -> Result<Vec<FileFinding>, Failure> {
    let name = sole_name(tool_id, batch)?;
    parse(name).map_err(|err| match failure(tool_id, err) {
        Failure::Execution { detail, tool_id } => Failure::Execution {
            detail: format!("{name}: {detail}"),
            tool_id,
        },
        Failure::Output { detail, tool_id } => Failure::Output {
            detail: format!("{name}: {detail}"),
            tool_id,
        },
        other @ (Failure::MissingFile { .. } | Failure::Unplaceable { .. }) => other,
    })
}

fn lf_only(bytes: &[u8]) -> Vec<u8> {
    let mut kept = Vec::with_capacity(bytes.len());
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'\r' && bytes.get(index + 1) == Some(&b'\n') {
            continue;
        }
        kept.push(*byte);
    }
    kept
}

fn vale_report(out: &Output) -> &[u8] {
    let stdout_empty = out.stdout.iter().all(u8::is_ascii_whitespace)
        || (out.stdout.trim_ascii() == b"{}" && !out.stderr.iter().all(u8::is_ascii_whitespace));
    if stdout_empty {
        &out.stderr
    } else {
        &out.stdout
    }
}

#[inline]
pub fn replayed(
    tool_id: &str,
    run: &Run,
    scratch_root: &str,
    execroot: &str,
) -> Result<Output, Failure> {
    let roots = [
        Root::scratch(scratch_root),
        Root::execroot(execroot),
        Root::short_tmp(scratch_root),
    ];
    let execution = |detail: String| Failure::Execution {
        detail,
        tool_id: tool_id.to_owned(),
    };
    for (path, bytes) in &run.files {
        let target = PathBuf::from(
            String::from_utf8_lossy(&detokenized(path.as_bytes(), &roots)).into_owned(),
        );
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| execution(format!("create {}: {err}", parent.display())))?;
        }
        fs::write(&target, detokenized(bytes, &roots))
            .map_err(|err| execution(format!("restore {}: {err}", target.display())))?;
    }
    Ok(Output {
        code: run.code,
        stderr: detokenized(&run.stderr, &roots),
        stdout: detokenized(&run.stdout, &roots),
    })
}

#[inline]
pub fn place(
    tool_id: &str,
    found: &[FileFinding],
    pairs: &[(String, PathBuf)],
    files: &BTreeMap<String, String>,
) -> Result<Vec<Diagnostic>, Failure> {
    let unplaceable = |detail: String| Failure::Unplaceable {
        detail,
        tool_id: tool_id.to_owned(),
    };
    let mut by_absolute: HashMap<String, &str> = HashMap::new();
    let mut by_workspace: HashMap<&str, &str> = HashMap::new();
    let mut texts: HashMap<&str, PlacementText<'_>> = HashMap::new();
    for pair in pairs {
        let workspace = &pair.0;
        let absolute = &pair.1;
        let _unused_absolute =
            by_absolute.insert(absolute.to_string_lossy().into_owned(), workspace);
        let _unused_workspace = by_workspace.insert(workspace, workspace);
        if let Some(text) = files.get(workspace) {
            let placement = PlacementText::new(text)
                .map_err(|err| unplaceable(format!("{workspace}: {err}")))?;
            let _unused_text = texts.insert(workspace, placement);
        }
    }
    let mut diagnostics = Vec::with_capacity(found.len());
    for each in found {
        let workspace = *by_absolute
            .get(&each.file)
            .ok_or_else(|| unplaceable(format!("finding names unstaged file: {}", each.file)))?;
        let text = texts.get(workspace).ok_or_else(|| Failure::MissingFile {
            path: workspace.to_owned(),
        })?;
        let mut finding = Cow::Borrowed(&each.finding);
        if let Some(source) = files.get(workspace) {
            match tool_id {
                "actionlint" => clamp_to_line(finding.to_mut(), source, text),
                "cue" => clamp_to_text(finding.to_mut(), source, text),
                _ => {}
            }
        }
        diagnostics.push(
            place_finding_with(&finding, workspace, text, |file| {
                let name = by_workspace.get(file).or_else(|| by_absolute.get(file))?;
                Some(((*name).to_owned(), texts.get(name)?))
            })
            .map_err(|err| unplaceable(err.to_string()))?,
        );
    }
    Ok(diagnostics)
}

fn avro_checked(run: &Run) -> Option<&String> {
    run.args.iter().rev().nth(1)
}

fn stopped_by_dependency(run: &Run, runs: &[Run]) -> bool {
    let Some(own) = avro_checked(run) else {
        return false;
    };
    run.code == Some(1)
        && runs.iter().any(|other| {
            other.code == Some(1)
                && !other.args.contains(own)
                && avro_checked(other).is_some_and(|file| run.args.contains(file))
        })
}

#[inline]
pub fn diagnose(
    stage: &ParseStage,
    runs: &[Run],
    files: &BTreeMap<String, String>,
    around: &BTreeMap<&str, &[u8]>,
    scratch: &Scratch,
    execroot: &str,
) -> Result<Vec<Diagnostic>, Failed> {
    let tool_id = stage.tool.as_str();
    let quiet = |failure: Failure| Failed {
        failure,
        stderr: Vec::new(),
    };
    let execution = |detail: String| {
        quiet(Failure::Execution {
            detail,
            tool_id: tool_id.to_owned(),
        })
    };
    let root = scratch.root();
    let root_text = root
        .to_str()
        .ok_or_else(|| execution(format!("scratch root is not UTF-8: {}", root.display())))?;
    let resolved = |rel: &str| {
        scratch
            .resolve(Path::new(rel))
            .map(|absolute| (rel.to_owned(), absolute))
            .map_err(|err| execution(format!("scratch file: {err}")))
    };
    let pairs = files
        .keys()
        .map(|rel| resolved(rel))
        .collect::<Result<Vec<_>, _>>()?;
    let config = match &stage.config {
        Some(rel) => Some(
            resolved(rel)?
                .1
                .into_os_string()
                .into_string()
                .map_err(|path| {
                    execution(format!(
                        "config path is not UTF-8: {}",
                        path.to_string_lossy()
                    ))
                })?,
        ),
        None => None,
    };
    let staged_names: Vec<String> = pairs
        .iter()
        .map(|pair| pair.1.to_string_lossy().into_owned())
        .collect();
    let staged: Vec<&str> = staged_names.iter().map(String::as_str).collect();
    let docs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(rel, text)| (rel.as_str(), text.as_bytes()))
        .chain(around.iter().map(|(rel, bytes)| (*rel, *bytes)))
        .collect();
    let around_names = around
        .keys()
        .map(|rel| resolved(rel).map(|pair| pair.1.to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    let around: Vec<(&str, &str)> = around_names
        .iter()
        .zip(around.keys())
        .map(|(name, rel)| (name.as_str(), *rel))
        .collect();
    let parse_run = |run: &Run| -> Result<Vec<FileFinding>, Failed> {
        let out = replayed(tool_id, run, root_text, execroot).map_err(quiet)?;
        let parser = usize::try_from(run.step)
            .ok()
            .and_then(|step| stage.parsers.get(step))
            .ok_or_else(|| {
                quiet(Failure::Output {
                    detail: format!(
                        "capture run {:?} has no parser for step {}",
                        run.args, run.step
                    ),
                    tool_id: tool_id.to_owned(),
                })
            })?;
        let checked = run
            .batch
            .iter()
            .map(|rel| {
                pairs
                    .iter()
                    .zip(&staged)
                    .find(|(pair, _)| pair.0 == *rel)
                    .zip(files.get(rel))
                    .map(|((_, name), text)| (*name, rel.as_str(), text.as_bytes()))
                    .ok_or_else(|| {
                        execution(format!(
                            "capture run {:?} checks {rel}, which is not a file of the stage",
                            run.args
                        ))
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let names: Vec<&str> = checked.iter().map(|file| file.0).collect();
        let rels: Vec<&str> = checked.iter().map(|file| file.1).collect();
        let texts: Vec<&[u8]> = checked.iter().map(|file| file.2).collect();
        let batch = Batch {
            argv: &run.args,
            around: &around,
            config: config.as_deref(),
            cwd: root,
            docs: &docs,
            names: &names,
            recheck: run.recheck,
            rels: &rels,
            staged: &staged,
            subject: stage.subject.as_deref(),
            texts: &texts,
        };
        parse_output(tool_id, parser, &out, &batch).map_err(|failure| Failed {
            failure,
            stderr: if tool_id == "rubocop" {
                rubocop_shown_stderr(&out.stderr, root)
            } else {
                out.stderr.clone()
            },
        })
    };
    if tool_id == "helm" {
        let outputs = runs
            .iter()
            .map(|run| Ok((run.step, replayed(tool_id, run, root_text, execroot)?)))
            .collect::<Result<Vec<_>, _>>()
            .map_err(quiet)?;
        let of_step = |step: u64| {
            outputs
                .iter()
                .filter(move |output| output.0 == step)
                .map(|output| output.1.clone())
        };
        let template = of_step(1).next();
        let lint = of_step(0)
            .next()
            .filter(|_| template.is_some() || stage.parsers.len() == 1)
            .ok_or_else(|| {
                execution("the capture has no helm lint or helm template run".to_owned())
            })?;
        let documents: Option<Vec<Output>> =
            (stage.parsers.len() > 2).then(|| of_step(2).collect());
        let rels: Vec<&str> = files.keys().map(String::as_str).collect();
        let batch = Batch {
            argv: &[],
            around: &around,
            config: config.as_deref(),
            cwd: root,
            docs: &docs,
            names: &staged,
            recheck: false,
            rels: &rels,
            staged: &staged,
            subject: stage.subject.as_deref(),
            texts: &[],
        };
        let found = parse_helm(
            tool_id,
            &lint,
            template.as_ref(),
            documents.as_deref(),
            &batch,
        )
        .map_err(|failure| Failed {
            failure,
            stderr: template.as_ref().unwrap_or(&lint).stderr.clone(),
        })?;
        return place(tool_id, &found, &pairs, files).map_err(quiet);
    }
    let mut batches: Vec<(&Run, Vec<&Run>)> = Vec::new();
    let mut checked: BTreeSet<(u64, Option<&str>)> = BTreeSet::new();
    for run in runs {
        if !run.optional {
            let rels: Vec<Option<&str>> = if run.batch.is_empty() {
                vec![None]
            } else {
                run.batch.iter().map(|rel| Some(rel.as_str())).collect()
            };
            if rels.into_iter().any(|rel| !checked.insert((run.step, rel))) {
                return Err(execution(format!(
                    "capture run {:?} repeats a check of step {}",
                    run.args, run.step
                )));
            }
        }
        if stage.per_file_on_failure && run.optional {
            let (_, reruns) = batches
                .iter_mut()
                .rev()
                .find(|(batch, _)| batch.step == run.step)
                .ok_or_else(|| {
                    execution(format!(
                        "capture rerun {:?} follows no batch run of its step",
                        run.args
                    ))
                })?;
            reruns.push(run);
        } else {
            batches.push((run, Vec::new()));
        }
    }
    let mut found: Vec<FileFinding> = files
        .iter()
        .zip(&staged)
        .flat_map(|((rel, text), name)| {
            preflight(
                tool_id,
                rel,
                name,
                text.as_bytes(),
                stage.subject.as_deref(),
            )
        })
        .collect();
    for (run, reruns) in batches {
        if tool_id == "avro_tools" && stopped_by_dependency(run, runs) {
            continue;
        }
        if reruns.is_empty() {
            found.extend(parse_run(run)?);
        }
        for rerun in reruns {
            found.extend(parse_run(rerun)?);
        }
    }
    if stage
        .parsers
        .iter()
        .any(|parser| reports_dependencies(parser))
    {
        found = owned_findings(tool_id, found, &staged, &around).map_err(quiet)?;
    }
    place(tool_id, &found, &pairs, files).map_err(quiet)
}
