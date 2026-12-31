use super::{Batch, Failure, failure, place};
use crate::clippy_fixes::ClippyFixes;
use quality_adapter::dockerfile_guard::dockerfile_guard;
use quality_adapter::make_guard::make_guard;
use quality_adapter::parsers::checkmake::parse_checkmake;
use quality_adapter::parsers::clang_syntax::parse_clang_syntax;
use quality_adapter::parsers::clang_tidy::parse_clang_tidy;
use quality_adapter::parsers::elixirc::parse_elixirc;
use quality_adapter::parsers::erlc::parse_erlc;
use quality_adapter::parsers::flang::parse_flang;
use quality_adapter::parsers::fsc::parse_fsc;
use quality_adapter::parsers::fsharplint::parse_fsharplint;
use quality_adapter::parsers::ghc::parse_ghc;
use quality_adapter::parsers::go_analysis::{parse_go_analysis, parse_gotype};
use quality_adapter::parsers::hadolint::parse_hadolint;
use quality_adapter::parsers::jvm_diagnostics::parse_jvm_diagnostics;
use quality_adapter::parsers::keep_sorted::parse_keep_sorted;
use quality_adapter::parsers::kubeconform::{KubeconformTarget, parse_kubeconform};
use quality_adapter::parsers::ldc::parse_ldc;
use quality_adapter::parsers::msvc_syntax::parse_msvc_syntax;
use quality_adapter::parsers::nvcc_syntax::parse_nvcc_syntax;
use quality_adapter::parsers::ocaml_compile::parse_ocaml_compile;
use quality_adapter::parsers::perlc::parse_perlc;
use quality_adapter::parsers::qmllint::{QmllintView, parse_qmllint_report};
use quality_adapter::parsers::roslyn::{
    UNUSED_REFERENCE_RULE, parse_csc, parse_roslyn, parse_unused_references,
};
use quality_adapter::parsers::rust::{parse_clippy, parse_rustc, parse_unplaced};
use quality_adapter::parsers::rust_unused_deps::UnusedDependency;
use quality_adapter::parsers::staticcheck::parse_staticcheck;
use quality_adapter::parsers::swiftc::parse_swiftc;
use quality_adapter::parsers::zig_compile::parse_zig_compile;
use quality_adapter::parsers::{jvm_unused_deps, rust_unused_deps};
use quality_exec_schema::schema::UpstreamReports;
use quality_exec_schema::scratch::Scratch;
use quality_finding::ToolSeverity;
use quality_finding::common::{FileFinding, ParseError};
use quality_manifest::kubernetes_preflight::{self, Document};
use quality_parsers_markup::djlint::parse_djlint;
use quality_parsers_markup::tsc::parse_tsc;
use quality_parsers_markup::yamllint::parse_yamllint;
use quality_parsers_scripting::shellcheck::parse_shellcheck;
use quality_result::proto::{BuildDep, Diagnostic, Severity};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

type LogParser = fn(&[u8], Option<i32>, &[&str]) -> Result<Vec<FileFinding>, ParseError>;

#[derive(Debug)]
struct Report {
    bytes: Vec<u8>,
    path: PathBuf,
}

#[derive(Debug)]
pub struct Upstream<'files> {
    reports: Vec<Report>,
    tool_files: &'files [(String, Vec<u8>)],
}

struct PivotLog {
    aspect: &'static str,
    compiler: &'static str,
    exit_prefix: &'static str,
    parse: LogParser,
    what: &'static str,
}

impl PivotLog {
    fn csc_sarif(parse: LogParser) -> Self {
        Self {
            aspect: "C#",
            compiler: "csc",
            exit_prefix: "dx-roslyn",
            parse,
            what: "SARIF log",
        }
    }
}

#[derive(Clone, Copy)]
enum CompileParser {
    ByDriver { gnu: LogParser, msvc: LogParser },
    One(LogParser),
}

fn execution(tool_id: &str, detail: String) -> Failure {
    Failure::Execution {
        detail,
        tool_id: tool_id.to_owned(),
    }
}

fn parsed<T>(tool_id: &str, result: Result<T, ParseError>) -> Result<T, Failure> {
    result.map_err(|err| failure(tool_id, err))
}

impl<'files> Upstream<'files> {
    #[inline]
    pub fn read(
        tool_id: &str,
        paths: &[PathBuf],
        tool_files: &'files [(String, Vec<u8>)],
    ) -> Result<Self, Failure> {
        let reports = paths
            .iter()
            .map(|path| {
                fs::read(path)
                    .map(|bytes| Report {
                        bytes,
                        path: path.clone(),
                    })
                    .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            reports,
            tool_files,
        })
    }

    fn each(
        &self,
        tool_id: &str,
        parse: impl Fn(&[u8]) -> Result<Vec<FileFinding>, ParseError>,
    ) -> Result<Vec<FileFinding>, Failure> {
        let mut findings = Vec::new();
        for report in &self.reports {
            findings.extend(parsed(tool_id, parse(&report.bytes))?);
        }
        Ok(findings)
    }

    fn joined(&self) -> Vec<u8> {
        let mut stream = Vec::new();
        for report in &self.reports {
            stream.extend_from_slice(&report.bytes);
            stream.push(b'\n');
        }
        stream
    }

    fn ending(&self, suffix: &str) -> Option<&Report> {
        self.reports
            .iter()
            .find(|report| report.path.to_string_lossy().ends_with(suffix))
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.tool_files
            .iter()
            .find(|candidate| candidate.0 == key)
            .and_then(|candidate| core::str::from_utf8(&candidate.1).ok())
            .map(str::trim)
    }

    fn exit(&self, prefix: &str, stem: &str) -> Option<i32> {
        self.text(&format!("{prefix}/{stem}/exit"))?.parse().ok()
    }
}

impl Report {
    fn stem(&self) -> Option<&str> {
        self.path.file_stem()?.to_str()
    }
}

#[inline]
pub fn diagnose(
    tool_id: &str,
    capability: &str,
    planned: &UpstreamReports,
    files: &BTreeMap<String, String>,
    scratch: &Scratch,
    clippy_fixes: &ClippyFixes,
) -> Result<Vec<Diagnostic>, Failure> {
    let tool_files = planned
        .files
        .iter()
        .map(|(rel, exec)| {
            fs::read(exec)
                .map(|bytes| (rel.clone(), bytes))
                .map_err(|err| execution(tool_id, format!("read {rel}: {err}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let paths: Vec<PathBuf> = planned.reports.iter().map(PathBuf::from).collect();
    let upstream = Upstream::read(tool_id, &paths, &tool_files)?;
    let pairs = files
        .keys()
        .map(|rel| {
            scratch
                .resolve(Path::new(rel))
                .map(|absolute| (rel.clone(), absolute))
                .map_err(|err| execution(tool_id, format!("scratch file: {err}")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let staged: Vec<String> = pairs
        .iter()
        .map(|pair| pair.1.to_string_lossy().into_owned())
        .collect();
    let names: Vec<&str> = staged.iter().map(String::as_str).collect();
    let rels: Vec<&str> = files.keys().map(String::as_str).collect();
    let texts: Vec<&[u8]> = files.values().map(String::as_bytes).collect();
    let batch = Batch {
        argv: &[],
        around: &[],
        config: None,
        cwd: scratch.root(),
        docs: &[],
        names: &names,
        recheck: false,
        rels: &rels,
        staged: &names,
        subject: None,
        texts: &texts,
    };
    let found = findings(tool_id, capability, &upstream, &batch, clippy_fixes)?;
    let mut diagnostics = place(tool_id, &found, &pairs, files)?;
    diagnostics.extend(pathless_diagnostics(tool_id, &upstream, &rels)?);
    Ok(diagnostics)
}

#[inline]
pub fn clippy(
    tool_id: &str,
    upstream: &Upstream<'_>,
    rels: &[&str],
) -> Result<Vec<FileFinding>, Failure> {
    upstream.each(tool_id, |bytes| parse_clippy(bytes, Some(0i32), rels))
}

#[inline]
pub fn findings(
    tool_id: &str,
    capability: &str,
    upstream: &Upstream<'_>,
    batch: &Batch<'_>,
    clippy_fixes: &ClippyFixes,
) -> Result<Vec<FileFinding>, Failure> {
    let rels = batch.rels;
    let compile_check = |parse: LogParser| {
        compile_logs(
            tool_id,
            upstream,
            rels,
            "dx-compile-check",
            CompileParser::One(parse),
        )
    };
    let pivots = |log: &PivotLog| pivot_logs(tool_id, upstream, rels, log);
    let mut found = match tool_id {
        "checkmake" => upstream.each(tool_id, |bytes| {
            parse_checkmake(bytes, &[], Some(0i32), rels, None)
        }),
        "clang_syntax" => compile_logs(
            tool_id,
            upstream,
            rels,
            "dx-clang-syntax",
            CompileParser::ByDriver {
                gnu: parse_clang_syntax,
                msvc: parse_msvc_syntax,
            },
        ),
        "clang_tidy" => {
            supplied(tool_id, upstream)?;
            upstream
                .each(tool_id, |bytes| parse_clang_tidy(bytes, Some(0i32), rels))
                .map(without_repeats)
        }
        "clippy" => clippy(tool_id, upstream, rels).map(|found| clippy_fixes.remaining(found)),
        "csc" => pivots(&PivotLog::csc_sarif(parse_csc)),
        "djlint" if capability != "format" => {
            upstream.each(tool_id, |bytes| parse_djlint(bytes, Some(0i32), rels))
        }
        "elixirc" => pivots(&PivotLog {
            aspect: "Elixir",
            compiler: "elixirc",
            exit_prefix: "dx-elixirc",
            parse: parse_elixirc,
            what: "elixirc output",
        }),
        "perlc" => pivots(&PivotLog {
            aspect: "Perl",
            compiler: "perl -c",
            exit_prefix: "dx-perlc",
            parse: parse_perlc,
            what: "perl -c output",
        }),
        "erlc" => pivots(&PivotLog {
            aspect: "Erlang",
            compiler: "erlc",
            exit_prefix: "dx-erlc",
            parse: parse_erlc,
            what: "erlc output",
        }),
        "errcheck" | "gotype" | "govet" => go_analysis(tool_id, upstream, rels),
        "flang" => compile_check(parse_flang),
        "fsc" => pivots(&PivotLog {
            aspect: "F#",
            compiler: "fsc",
            exit_prefix: "dx-fsc",
            parse: parse_fsc,
            what: "fsc output",
        }),
        "fsharplint" => upstream.each(tool_id, |bytes| parse_fsharplint(bytes, Some(0i32), rels)),
        "ghc" => compile_check(parse_ghc),
        "hadolint" => upstream.each(tool_id, |bytes| {
            parse_hadolint(bytes, &[], Some(0i32), rels)
        }),
        "javac" => jvm_log(tool_id, "javac", upstream, rels),
        "keep_sorted" => upstream.each(tool_id, |bytes| parse_keep_sorted(bytes, Some(0i32), rels)),
        "kotlinc" => jvm_log(tool_id, "kotlinc", upstream, rels),
        "kubeconform" => return kubeconform(tool_id, upstream, batch),
        "ldc" => compile_check(parse_ldc),
        "nvcc_syntax" => compile_logs(
            tool_id,
            upstream,
            rels,
            "dx-nvcc-syntax",
            CompileParser::One(parse_nvcc_syntax),
        ),
        "ocaml" => compile_check(parse_ocaml_compile),
        "qmllint" => {
            let view = if capability == "typecheck" {
                QmllintView::Typecheck
            } else {
                QmllintView::Lint
            };
            upstream.each(tool_id, |bytes| parse_qmllint_report(bytes, rels, view))
        }
        "roslyn" => pivots(&PivotLog::csc_sarif(parse_roslyn)),
        "rustc" => upstream.each(tool_id, |bytes| parse_rustc(bytes, Some(0i32), rels)),
        "scalac" => jvm_log(tool_id, "scalac", upstream, rels),
        "shellcheck" => upstream.each(tool_id, |bytes| parse_shellcheck(bytes, Some(0i32), rels)),
        "staticcheck" => {
            supplied(tool_id, upstream)?;
            upstream.each(tool_id, |bytes| {
                if is_unit_report(bytes) {
                    parse_go_analysis("staticcheck", bytes, Some(0i32), rels)
                } else {
                    parse_staticcheck(bytes, Some(0i32), rels)
                }
            })
        }
        "swiftc" => compile_check(parse_swiftc),
        "tsc" => tsc(tool_id, upstream, rels),
        "yamllint" => upstream.each(tool_id, |bytes| parse_yamllint(bytes, Some(0i32), rels)),
        "zig" => compile_check(parse_zig_compile),
        _ => Err(execution(
            tool_id,
            format!("{tool_id} has no delegated mode for {capability}"),
        )),
    }?;
    for each in &mut found {
        each.file = batch
            .rels
            .iter()
            .zip(batch.names)
            .find(|pair| *pair.0 == each.file)
            .map(|pair| (*pair.1).to_owned())
            .ok_or_else(|| Failure::Unplaceable {
                detail: format!("finding names unstaged file: {}", each.file),
                tool_id: tool_id.to_owned(),
            })?;
    }
    let guard: Option<fn(&str, &str) -> Vec<FileFinding>> = match tool_id {
        "checkmake" => Some(make_guard),
        "hadolint" => Some(dockerfile_guard),
        _ => None,
    };
    if let Some(guard) = guard {
        for (name, text) in batch.names.iter().zip(batch.texts) {
            found.extend(guard(name, &String::from_utf8_lossy(text)));
        }
    }
    Ok(found)
}

fn without_repeats(findings: Vec<FileFinding>) -> Vec<FileFinding> {
    let mut unique: Vec<FileFinding> = Vec::with_capacity(findings.len());
    for finding in findings {
        match unique
            .iter_mut()
            .find(|known| same_but_severity(known, &finding))
        {
            Some(known) if finding.finding.severity == ToolSeverity::Error => *known = finding,
            Some(_) => {}
            None => unique.push(finding),
        }
    }
    unique
}

fn same_but_severity(left: &FileFinding, right: &FileFinding) -> bool {
    let mut leveled = left.clone();
    leveled.finding.severity = right.finding.severity;
    leveled == *right
}

fn supplied(tool_id: &str, upstream: &Upstream<'_>) -> Result<(), Failure> {
    if upstream.reports.is_empty() {
        return Err(execution(
            tool_id,
            format!(
                "{tool_id} requires upstream diagnostics from a declared delegated action: direct execution without the authoritative compilation context is rejected"
            ),
        ));
    }
    Ok(())
}

fn compile_logs(
    tool_id: &str,
    upstream: &Upstream<'_>,
    rels: &[&str],
    prefix: &str,
    parser: CompileParser,
) -> Result<Vec<FileFinding>, Failure> {
    supplied(tool_id, upstream)?;
    let mut findings = Vec::new();
    for report in &upstream.reports {
        let stem = report.stem().ok_or_else(|| {
            execution(
                tool_id,
                format!("{tool_id} log {} has no name", report.path.display()),
            )
        })?;
        let code = upstream.exit(prefix, stem).ok_or_else(|| {
            execution(
                tool_id,
                format!(
                    "{tool_id} needs the compiler exit status for {stem}; the {tool_id} aspect did not supply it"
                ),
            )
        })?;
        let parse = match parser {
            CompileParser::One(parse) => parse,
            CompileParser::ByDriver { gnu, msvc } => {
                match upstream.text(&format!("{prefix}/{stem}/driver")) {
                    Some("gnu" | "unknown") => gnu,
                    Some("msvc") => msvc,
                    Some(other) => {
                        return Err(execution(
                            tool_id,
                            format!(
                                "{tool_id} does not know the compiler driver {other:?} for {stem}"
                            ),
                        ));
                    }
                    None => {
                        return Err(execution(
                            tool_id,
                            format!(
                                "{tool_id} needs the compiler driver for {stem}; the {tool_id} aspect did not supply it"
                            ),
                        ));
                    }
                }
            }
        };
        findings.extend(parsed(tool_id, parse(&report.bytes, Some(code), rels))?);
    }
    Ok(findings)
}

fn pivot_logs(
    tool_id: &str,
    upstream: &Upstream<'_>,
    rels: &[&str],
    log: &PivotLog,
) -> Result<Vec<FileFinding>, Failure> {
    let &PivotLog {
        aspect,
        compiler,
        exit_prefix,
        parse,
        what,
    } = log;
    if upstream.reports.is_empty() {
        return Err(execution(
            tool_id,
            format!(
                "{tool_id} needs the {what} of the target compilation; the {aspect} aspect did not supply it"
            ),
        ));
    }
    let mut pivots = Vec::with_capacity(upstream.reports.len());
    for report in &upstream.reports {
        let tfm = report.stem().ok_or_else(|| {
            execution(
                tool_id,
                format!(
                    "{tool_id} {what} {} names no target framework",
                    report.path.display()
                ),
            )
        })?;
        let code = upstream.exit(exit_prefix, tfm).ok_or_else(|| {
            execution(
                tool_id,
                format!(
                    "{tool_id} needs the {compiler} exit status for {tfm}; the {aspect} aspect did not supply it"
                ),
            )
        })?;
        let found = parsed(tool_id, parse(&report.bytes, Some(code), rels))?;
        pivots.push((tfm.to_owned(), found));
    }
    Ok(merge_pivot_findings(pivots))
}

fn go_analysis(
    tool_id: &str,
    upstream: &Upstream<'_>,
    rels: &[&str],
) -> Result<Vec<FileFinding>, Failure> {
    let [report] = upstream.reports.as_slice() else {
        return Err(execution(
            tool_id,
            format!(
                "{tool_id} needs the report of the target package; the Go aspect did not supply it"
            ),
        ));
    };
    let bytes = &report.bytes;
    parsed(
        tool_id,
        match tool_id {
            "gotype" => parse_gotype("gotype", bytes, Some(0i32), rels),
            "errcheck" => parse_go_analysis("errcheck", bytes, Some(0i32), rels),
            _ => parse_go_analysis("govet", bytes, Some(0i32), rels),
        },
    )
}

fn jvm_log(
    tool_id: &str,
    name: &'static str,
    upstream: &Upstream<'_>,
    rels: &[&str],
) -> Result<Vec<FileFinding>, Failure> {
    let logs: Vec<&Report> = upstream
        .reports
        .iter()
        .filter(|report| {
            let text = report.path.to_string_lossy();
            !(text.ends_with(".unused_deps.jsonl") || text.ends_with(".jdeps"))
        })
        .collect();
    let &[log] = logs.as_slice() else {
        return Err(execution(
            tool_id,
            format!(
                "{tool_id} needs the check log of the target; the JVM aspect did not supply it"
            ),
        ));
    };
    parsed(
        tool_id,
        parse_jvm_diagnostics(name, &log.bytes, Some(0i32), rels),
    )
}

fn kubeconform(
    tool_id: &str,
    upstream: &Upstream<'_>,
    batch: &Batch<'_>,
) -> Result<Vec<FileFinding>, Failure> {
    let documents: Vec<Vec<Document>> = batch
        .rels
        .iter()
        .zip(batch.texts)
        .map(|(rel, text)| kubernetes_preflight::check_file(rel, text).documents)
        .collect();
    let targets: Vec<KubeconformTarget<'_>> = batch
        .rels
        .iter()
        .zip(batch.names)
        .zip(&documents)
        .map(|((rel, name), split)| KubeconformTarget {
            reported: rel,
            file: name,
            documents: split,
        })
        .collect();
    upstream.each(tool_id, |bytes| {
        let text = String::from_utf8_lossy(bytes);
        let failing = text.contains("\"statusInvalid\"") || text.contains("\"statusError\"");
        parse_kubeconform(bytes, &[], Some(i32::from(failing)), &targets)
    })
}

fn tsc(tool_id: &str, upstream: &Upstream<'_>, rels: &[&str]) -> Result<Vec<FileFinding>, Failure> {
    if upstream.reports.is_empty() {
        return Err(execution(
            tool_id,
            "tsc needs the diagnostics of the target project; the TypeScript aspect did not supply them"
                .to_owned(),
        ));
    }
    let codes: Vec<i32> = upstream
        .tool_files
        .iter()
        .filter(|candidate| candidate.0.starts_with("dx-tsc/exit/"))
        .filter_map(|candidate| {
            let text = core::str::from_utf8(&candidate.1).ok()?;
            text.trim().parse::<i32>().ok()
        })
        .collect();
    let code = codes
        .iter()
        .copied()
        .max()
        .filter(|_| codes.len() == upstream.reports.len())
        .ok_or_else(|| {
            execution(
                tool_id,
                "tsc needs its exit status; the TypeScript aspect did not supply it".to_owned(),
            )
        })?;
    let mut bytes = Vec::new();
    for report in &upstream.reports {
        bytes.extend_from_slice(&report.bytes);
    }
    let dep_files: Vec<&str> = upstream
        .tool_files
        .iter()
        .filter(|candidate| candidate.0 == "dx-tsc/dep_sources")
        .map(|candidate| core::str::from_utf8(&candidate.1))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| execution(tool_id, format!("tsc dependency sources: {error}")))?
        .into_iter()
        .flat_map(str::lines)
        .collect();
    parsed(tool_id, parse_tsc(&bytes, Some(code), rels, &dep_files))
}

#[inline]
pub fn pathless_diagnostics(
    tool_id: &str,
    upstream: &Upstream<'_>,
    rels: &[&str],
) -> Result<Vec<Diagnostic>, Failure> {
    let mut found = build_dep_diagnostics(tool_id, upstream)?;
    let unplaced = match tool_id {
        "clippy" => parsed(tool_id, parse_unplaced("clippy", &upstream.joined(), rels))?,
        "rustc" => parsed(tool_id, parse_unplaced("rustc", &upstream.joined(), rels))?,
        _ => Vec::new(),
    };
    found.extend(
        unplaced
            .into_iter()
            .map(|FileFinding { file, finding }| Diagnostic {
                severity: finding.severity.proto(),
                message: format!("{}: {}", finding.start.shown_in(&file), finding.message),
                tool_id: finding.tool_id,
                rule_id: finding.rule_id,
                ..Default::default()
            }),
    );
    Ok(found)
}

fn build_dep_diagnostics(
    tool_id: &str,
    upstream: &Upstream<'_>,
) -> Result<Vec<Diagnostic>, Failure> {
    let (rule_id, unused) = match tool_id {
        "clippy" | "rustc" => (rust_unused_deps::RULE_ID, rust_unused(tool_id, upstream)?),
        "javac" | "kotlinc" => (jvm_unused_deps::RULE_ID, jvm_unused(tool_id, upstream)?),
        "scalac" => (jvm_unused_deps::RULE_ID, scalac_unused(tool_id, upstream)?),
        "roslyn" => (UNUSED_REFERENCE_RULE, csharp_unused(tool_id, upstream)?),
        _ => return Ok(Vec::new()),
    };
    let mut found: Vec<Diagnostic> = unused
        .into_iter()
        .map(|item| Diagnostic {
            severity: Severity::Warning as i32,
            message: item.message(),
            tool_id: tool_id.to_owned(),
            rule_id: rule_id.to_owned(),
            build_dep: Some(BuildDep {
                package: item.package,
                target: item.target,
                label: item.label,
                ..Default::default()
            }),
            ..Default::default()
        })
        .collect();
    if matches!(tool_id, "javac" | "kotlinc" | "scalac") {
        for item in jvm_missing(tool_id, upstream)? {
            found.push(Diagnostic {
                severity: Severity::Warning as i32,
                message: item.message(),
                tool_id: tool_id.to_owned(),
                rule_id: "missing_deps".to_owned(),
                build_dep: Some(BuildDep {
                    package: item.package,
                    target: item.target,
                    missing: true,
                    label: item.label,
                }),
                ..Default::default()
            });
        }
    }
    Ok(found)
}

fn rust_unused(tool_id: &str, upstream: &Upstream<'_>) -> Result<Vec<UnusedDependency>, Failure> {
    parsed(
        tool_id,
        rust_unused_deps::parse_unused_dependencies(&upstream.joined()),
    )
}

fn jvm_unused(tool_id: &str, upstream: &Upstream<'_>) -> Result<Vec<UnusedDependency>, Failure> {
    let Some((name, map, jdeps)) = jvm_inputs(tool_id, upstream) else {
        return Ok(Vec::new());
    };
    let log = upstream.ending(".json").map(|log| log.bytes.as_slice());
    parsed(
        tool_id,
        jvm_unused_deps::parse_unused_dependencies(name, map, jdeps, log),
    )
}

fn jvm_missing(
    tool_id: &str,
    upstream: &Upstream<'_>,
) -> Result<Vec<jvm_unused_deps::MissingDependency>, Failure> {
    if tool_id == "scalac" {
        let Some((map, log)) = scalac_inputs(upstream) else {
            return Ok(Vec::new());
        };
        return parsed(
            tool_id,
            jvm_unused_deps::parse_scalac_missing_dependencies(map, log),
        );
    }
    let Some((name, map, jdeps)) = jvm_inputs(tool_id, upstream) else {
        return Ok(Vec::new());
    };
    let Some(log) = upstream.ending(".json") else {
        return Ok(Vec::new());
    };
    parsed(
        tool_id,
        jvm_unused_deps::parse_missing_dependencies(name, map, jdeps, &log.bytes),
    )
}

fn jvm_inputs<'read>(
    tool_id: &str,
    upstream: &'read Upstream<'_>,
) -> Option<(&'static str, &'read [u8], &'read [u8])> {
    let name = if tool_id == "javac" {
        "javac"
    } else {
        "kotlinc"
    };
    let map = upstream.ending(".unused_deps.jsonl")?;
    let jdeps = upstream.ending(".jdeps")?;
    Some((name, map.bytes.as_slice(), jdeps.bytes.as_slice()))
}

fn scalac_unused(tool_id: &str, upstream: &Upstream<'_>) -> Result<Vec<UnusedDependency>, Failure> {
    let Some((map, log)) = scalac_inputs(upstream) else {
        return Ok(Vec::new());
    };
    parsed(
        tool_id,
        jvm_unused_deps::parse_scalac_unused_dependencies(map, log),
    )
}

fn scalac_inputs<'read>(upstream: &'read Upstream<'_>) -> Option<(&'read [u8], &'read [u8])> {
    let map = upstream.ending(".unused_deps.jsonl")?;
    let log = upstream.reports.iter().find(|report| {
        !report
            .path
            .to_string_lossy()
            .ends_with(".unused_deps.jsonl")
    })?;
    Some((map.bytes.as_slice(), log.bytes.as_slice()))
}

fn csharp_unused(tool_id: &str, upstream: &Upstream<'_>) -> Result<Vec<UnusedDependency>, Failure> {
    let mut common: Option<Vec<UnusedDependency>> = None;
    for report in &upstream.reports {
        let Some(tfm) = report.stem() else {
            continue;
        };
        let key = format!("dx-roslyn/{tfm}/deps.json");
        let Some(entry) = upstream
            .tool_files
            .iter()
            .find(|candidate| candidate.0 == key)
        else {
            continue;
        };
        let unused = parsed(tool_id, parse_unused_references(&report.bytes, &entry.1))?;
        common = Some(match common {
            None => unused,
            Some(kept) => kept
                .into_iter()
                .filter(|item| unused.contains(item))
                .collect(),
        });
    }
    Ok(common.unwrap_or_default())
}

fn merge_pivot_findings(pivots: Vec<(String, Vec<FileFinding>)>) -> Vec<FileFinding> {
    let total = pivots.len();
    let mut merged: Vec<(FileFinding, Vec<String>)> = Vec::new();
    for (pivot, findings) in pivots {
        for found in findings {
            let existing = merged.iter_mut().find(|candidate| {
                !candidate.1.contains(&pivot) && same_finding(&candidate.0, &found)
            });
            match existing {
                Some(candidate) => candidate.1.push(pivot.clone()),
                None => merged.push((found, vec![pivot.clone()])),
            }
        }
    }
    merged
        .into_iter()
        .map(|(mut found, mut seen_in)| {
            if seen_in.len() < total {
                seen_in.sort();
                found.finding.message =
                    format!("{} [{}]", found.finding.message, seen_in.join(", "));
            }
            found
        })
        .collect()
}

fn same_finding(left: &FileFinding, right: &FileFinding) -> bool {
    left.file == right.file
        && left.finding.start == right.finding.start
        && left.finding.rule_id == right.finding.rule_id
        && left.finding.message == right.finding.message
}

fn is_unit_report(bytes: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(bytes).is_ok_and(|value| {
        value
            .as_object()
            .is_some_and(|map| !map.contains_key("code"))
    })
}
