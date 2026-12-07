use quality_adapter::parsers::checkmake::parse_checkmake;
use quality_adapter::parsers::clang_syntax::parse_clang_syntax;
use quality_adapter::parsers::clang_tidy::parse_clang_tidy;
use quality_adapter::parsers::common::{FileFinding, ParseError};
use quality_adapter::parsers::deadnix::parse_deadnix;
use quality_adapter::parsers::djlint::parse_djlint;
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
use quality_adapter::parsers::qmllint::{QmllintView, parse_qmllint_report};
use quality_adapter::parsers::roslyn::{
    UNUSED_REFERENCE_RULE, parse_csc, parse_roslyn, parse_unused_references,
};
use quality_adapter::parsers::rust::{parse_clippy, parse_rustc};
use quality_adapter::parsers::staticcheck::parse_staticcheck;
use quality_adapter::parsers::swiftc::parse_swiftc;
use quality_adapter::parsers::tsc::parse_tsc;
use quality_adapter::parsers::yamllint::parse_yamllint;
use quality_adapter::parsers::zig_compile::parse_zig_compile;
use quality_adapter::parsers::{jvm_unused_deps, rust_unused_deps};
use quality_parsers_scripting::rubocop::parse_rubocop;
use quality_parsers_scripting::shellcheck::parse_shellcheck;

use quality_result::proto::{BuildDep, Diagnostic, Severity};

use super::check::ToolDef;
use super::split::SplitCheck;
use super::{PathBuf, RealBackend, RealTool, RunnerError, execution, parsed, reanchor};

pub(super) const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "clippy",
        run: |backend, call| {
            backend.check_clippy_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "rustc",
        run: |backend, call| {
            backend.check_rustc_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "roslyn",
        run: |backend, call| {
            backend.check_roslyn_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "csc",
        run: |backend, call| {
            backend.check_csc_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "fsc",
        run: |backend, call| {
            backend.check_fsc_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "erlc",
        run: |backend, call| {
            backend.check_erlc_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "elixirc",
        run: |backend, call| {
            backend.check_elixirc_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "clang_syntax",
        run: |backend, call| {
            backend.check_clang_syntax_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "flang",
        run: |backend, call| {
            backend.check_compile_log_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "ghc",
        run: |backend, call| {
            backend.check_compile_log_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "ldc",
        run: |backend, call| {
            backend.check_compile_log_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "ocaml",
        run: |backend, call| {
            backend.check_compile_log_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "swiftc",
        run: |backend, call| {
            backend.check_compile_log_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "zig",
        run: |backend, call| {
            backend.check_compile_log_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "javac",
        run: |backend, call| {
            backend.check_jvm_log_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "kotlinc",
        run: |backend, call| {
            backend.check_jvm_log_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "scalac",
        run: |backend, call| {
            backend.check_jvm_log_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "nvcc_syntax",
        run: |backend, call| {
            backend.check_nvcc_syntax_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "errcheck",
        run: |backend, call| {
            backend.check_go_analysis_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "gotype",
        run: |backend, call| {
            backend.check_go_analysis_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "govet",
        run: |backend, call| {
            backend.check_go_analysis_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "tsc",
        run: |backend, call| {
            backend.check_tsc_delegated(call.tool_id, call.tool, &call.staged.pairs)
        },
    },
    ToolDef {
        id: "zanuda",
        run: |backend, call| {
            backend.check_zanuda(
                call.tool_id,
                call.tool,
                &call.staged.scratch,
                &call.staged.pairs,
                call.config,
            )
        },
    },
];

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: false,
        id: "clippy",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "clang_syntax",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "csc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "elixirc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "erlc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "errcheck",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "flang",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "fsc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "ghc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "gotype",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "govet",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "javac",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "kotlinc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "ldc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "nvcc_syntax",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "ocaml",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "roslyn",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "rustc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "scalac",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "swiftc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "tsc",
        invocation: None,
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "zig",
        invocation: None,
        per_file_on_failure: |_| false,
    },
];

type LogParser = fn(&[u8], Option<i32>, &[&str]) -> Result<Vec<FileFinding>, ParseError>;

struct DotnetLog {
    aspect: &'static str,
    compiler: &'static str,
    exit_prefix: &'static str,
    parse: LogParser,
    what: &'static str,
}

impl DotnetLog {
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
enum ReplayParser {
    ByDriver { gnu: LogParser, msvc: LogParser },
    One(LogParser),
}

type JvmInputs = Option<(&'static str, Vec<u8>, Vec<u8>)>;

type ScalacInputs = Option<(Vec<u8>, Vec<u8>)>;

impl RealBackend {
    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    pub(super) fn check_clang_syntax_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        self.check_compile_replay_delegated(
            tool_id,
            tool,
            pairs,
            "dx-clang-syntax",
            ReplayParser::ByDriver {
                gnu: parse_clang_syntax,
                msvc: parse_msvc_syntax,
            },
        )
    }

    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    pub(super) fn check_clang_tidy_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        use std::fs;
        let workspaces: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
        let mut findings = Vec::new();
        for path in &tool.upstream_diagnostics {
            let bytes = fs::read(path)
                .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
            findings.extend(parsed(
                tool_id,
                parse_clang_tidy(&bytes, Some(0i32), &workspaces),
            )?);
        }
        for found in &mut findings {
            let absolute = reanchor(tool_id, pairs, &found.file)?;
            found.file = absolute.to_string_lossy().into_owned();
        }
        Ok(findings)
    }

    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    pub(super) fn check_clippy_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let workspaces: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
        let mut findings = Vec::new();
        for path in &tool.upstream_diagnostics {
            let bytes = std::fs::read(path)
                .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
            findings.extend(parsed(
                tool_id,
                parse_clippy(&bytes, Some(0i32), &workspaces),
            )?);
        }
        for found in &mut findings {
            let absolute = reanchor(tool_id, pairs, &found.file)?;
            found.file = absolute.to_string_lossy().into_owned();
        }
        Ok(findings)
    }

    pub(super) fn check_compile_log_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let parse: LogParser = match tool_id {
            "flang" => parse_flang,
            "ghc" => parse_ghc,
            "ldc" => parse_ldc,
            "ocaml" => parse_ocaml_compile,
            "swiftc" => parse_swiftc,
            "zig" => parse_zig_compile,
            other => {
                return Err(execution(
                    other,
                    "no compile-check parser is registered for this tool".to_owned(),
                ));
            }
        };
        self.check_compile_replay_delegated(
            tool_id,
            tool,
            pairs,
            "dx-compile-check",
            ReplayParser::One(parse),
        )
    }

    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    fn check_compile_replay_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
        prefix: &str,
        replay: ReplayParser,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let workspaces: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
        if tool.upstream_diagnostics.is_empty() {
            return Err(execution(
                tool_id,
                format!(
                    "{tool_id} requires upstream diagnostics from a declared delegated action: direct execution without the authoritative compilation context is rejected"
                ),
            ));
        }
        let mut findings = Vec::new();
        for path in &tool.upstream_diagnostics {
            let bytes = std::fs::read(path)
                .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or_else(|| {
                    execution(
                        tool_id,
                        format!("{tool_id} log {} has no name", path.display()),
                    )
                })?;
            let key = format!("{prefix}/{stem}/exit");
            let code = tool
                .tool_files
                .iter()
                .find(|candidate| candidate.0 == key)
                .and_then(|candidate| core::str::from_utf8(&candidate.1).ok())
                .and_then(|text| text.trim().parse::<i32>().ok())
                .ok_or_else(|| {
                    execution(
                        tool_id,
                        format!(
                            "{tool_id} needs the compiler exit status for {stem}; the {tool_id} aspect did not supply it"
                        ),
                    )
                })?;
            let parse = match replay {
                ReplayParser::One(parse) => parse,
                ReplayParser::ByDriver { gnu, msvc } => {
                    let driver_key = format!("{prefix}/{stem}/driver");
                    let driver = tool
                        .tool_files
                        .iter()
                        .find(|candidate| candidate.0 == driver_key)
                        .and_then(|candidate| core::str::from_utf8(&candidate.1).ok())
                        .map(str::trim);
                    match driver {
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
            findings.extend(parsed(tool_id, parse(&bytes, Some(code), &workspaces))?);
        }
        for found in &mut findings {
            let absolute = reanchor(tool_id, pairs, &found.file)?;
            found.file = absolute.to_string_lossy().into_owned();
        }
        Ok(findings)
    }

    pub(super) fn check_csc_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        self.check_dotnet_log(tool_id, tool, pairs, &DotnetLog::csc_sarif(parse_csc))
    }

    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    fn check_dotnet_log(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
        source: &DotnetLog,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let &DotnetLog {
            aspect,
            compiler,
            exit_prefix,
            parse,
            what,
        } = source;
        let workspaces: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
        if tool.upstream_diagnostics.is_empty() {
            return Err(execution(
                tool_id,
                format!(
                    "{tool_id} needs the {what} of the target compilation; the {aspect} aspect did not supply it"
                ),
            ));
        }
        let mut pivots = Vec::with_capacity(tool.upstream_diagnostics.len());
        for path in &tool.upstream_diagnostics {
            let bytes = std::fs::read(path)
                .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
            let tfm = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or_else(|| {
                    execution(
                        tool_id,
                        format!(
                            "{tool_id} {what} {} names no target framework",
                            path.display()
                        ),
                    )
                })?;
            let key = format!("{exit_prefix}/{tfm}/exit");
            let code = tool
                .tool_files
                .iter()
                .find(|candidate| candidate.0 == key)
                .and_then(|candidate| core::str::from_utf8(&candidate.1).ok())
                .and_then(|text| text.trim().parse::<i32>().ok())
                .ok_or_else(|| {
                    execution(
                        tool_id,
                        format!(
                            "{tool_id} needs the {compiler} exit status for {tfm}; the {aspect} aspect did not supply it"
                        ),
                    )
                })?;
            let found = parsed(tool_id, (parse)(&bytes, Some(code), &workspaces))?;
            pivots.push((tfm.to_owned(), found));
        }
        let mut findings = merge_pivot_findings(pivots);
        for found in &mut findings {
            let absolute = reanchor(tool_id, pairs, &found.file)?;
            found.file = absolute.to_string_lossy().into_owned();
        }
        Ok(findings)
    }

    pub(super) fn check_elixirc_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let source = DotnetLog {
            aspect: "Elixir",
            compiler: "elixirc",
            exit_prefix: "dx-elixirc",
            parse: parse_elixirc,
            what: "elixirc output",
        };
        self.check_dotnet_log(tool_id, tool, pairs, &source)
    }

    pub(super) fn check_erlc_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let source = DotnetLog {
            aspect: "Erlang",
            compiler: "erlc",
            exit_prefix: "dx-erlc",
            parse: parse_erlc,
            what: "erlc output",
        };
        self.check_dotnet_log(tool_id, tool, pairs, &source)
    }

    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    pub(super) fn check_file_family_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let workspaces: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
        let mut findings = Vec::new();
        for path in &tool.upstream_diagnostics {
            let bytes = std::fs::read(path)
                .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
            let report = match tool_id {
                "rubocop" => parse_rubocop(
                    &bytes,
                    &[],
                    Some(0i32),
                    &workspaces,
                    std::path::Path::new(""),
                ),
                "yamllint" => parse_yamllint(&bytes, Some(0i32), &workspaces),
                "shellcheck" => parse_shellcheck(&bytes, Some(0i32), &workspaces),
                "checkmake" => parse_checkmake(&bytes, &[], Some(0i32), &workspaces, None),
                "hadolint" => parse_hadolint(&bytes, &[], Some(0i32), &workspaces),
                "deadnix" => parse_deadnix(&bytes, &[], Some(0i32), &workspaces),
                "kubeconform" => {
                    let targets: Vec<KubeconformTarget<'_>> = workspaces
                        .iter()
                        .map(|workspace| KubeconformTarget {
                            reported: workspace,
                            file: workspace,
                            documents: &[],
                        })
                        .collect();
                    let text = String::from_utf8_lossy(&bytes);
                    let failing =
                        text.contains("\"statusInvalid\"") || text.contains("\"statusError\"");
                    parse_kubeconform(&bytes, &[], Some(i32::from(failing)), &targets)
                }
                "keep_sorted" => parse_keep_sorted(&bytes, Some(0i32), &workspaces),
                "djlint" => parse_djlint(&bytes, Some(0i32), &workspaces),
                _ => {
                    return Err(execution(
                        tool_id,
                        format!("unsupported file-family delegated tool: {tool_id}"),
                    ));
                }
            };
            findings.extend(parsed(tool_id, report)?);
        }
        for found in &mut findings {
            let absolute = reanchor(tool_id, pairs, &found.file)?;
            found.file = absolute.to_string_lossy().into_owned();
        }
        Ok(findings)
    }

    pub(super) fn check_fsc_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let source = DotnetLog {
            aspect: "F#",
            compiler: "fsc",
            exit_prefix: "dx-fsc",
            parse: parse_fsc,
            what: "fsc output",
        };
        self.check_dotnet_log(tool_id, tool, pairs, &source)
    }

    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    pub(super) fn check_fsharplint_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let workspaces: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
        let mut findings = Vec::new();
        for path in &tool.upstream_diagnostics {
            let bytes = std::fs::read(path)
                .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
            findings.extend(parsed(
                tool_id,
                parse_fsharplint(&bytes, Some(0i32), &workspaces),
            )?);
        }
        for found in &mut findings {
            let absolute = reanchor(tool_id, pairs, &found.file)?;
            found.file = absolute.to_string_lossy().into_owned();
        }
        Ok(findings)
    }

    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    pub(super) fn check_go_analysis_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let workspaces: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
        let Some(path) = super::sole(&tool.upstream_diagnostics) else {
            return Err(execution(
                tool_id,
                format!(
                    "{tool_id} needs the report of the target package; the Go aspect did not supply it"
                ),
            ));
        };
        let bytes = std::fs::read(path)
            .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
        let mut findings = parsed(
            tool_id,
            match tool_id {
                "gotype" => parse_gotype("gotype", &bytes, Some(0i32), &workspaces),
                "errcheck" => parse_go_analysis("errcheck", &bytes, Some(0i32), &workspaces),
                _ => parse_go_analysis("govet", &bytes, Some(0i32), &workspaces),
            },
        )?;
        for found in &mut findings {
            let absolute = reanchor(tool_id, pairs, &found.file)?;
            found.file = absolute.to_string_lossy().into_owned();
        }
        Ok(findings)
    }

    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    pub(super) fn check_jvm_log_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let owned: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
        let name: &'static str = match tool_id {
            "javac" => "javac",
            "kotlinc" => "kotlinc",
            "scalac" => "scalac",
            other => {
                return Err(execution(
                    other,
                    "no JVM check log parser is registered for this tool".to_owned(),
                ));
            }
        };
        let is_extra = |path: &&PathBuf| {
            let text = path.to_string_lossy();
            text.ends_with(".unused_deps.jsonl") || text.ends_with(".jdeps")
        };
        let logs: Vec<&PathBuf> = tool
            .upstream_diagnostics
            .iter()
            .filter(|path| !is_extra(path))
            .collect();
        let &[path] = logs.as_slice() else {
            return Err(execution(
                tool_id,
                format!(
                    "{tool_id} needs the check log of the target; the JVM aspect did not supply it"
                ),
            ));
        };
        let bytes = std::fs::read(path)
            .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
        let mut findings = parsed(
            tool_id,
            parse_jvm_diagnostics(name, &bytes, Some(0i32), &owned),
        )?;
        for found in &mut findings {
            let absolute = reanchor(tool_id, pairs, &found.file)?;
            found.file = absolute.to_string_lossy().into_owned();
        }
        Ok(findings)
    }

    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    pub(super) fn check_nvcc_syntax_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        self.check_compile_replay_delegated(
            tool_id,
            tool,
            pairs,
            "dx-nvcc-syntax",
            ReplayParser::One(parse_nvcc_syntax),
        )
    }

    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    pub(super) fn check_qmllint_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
        view: QmllintView,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let workspaces: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
        let mut findings = Vec::new();
        for path in &tool.upstream_diagnostics {
            let bytes = std::fs::read(path)
                .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
            findings.extend(parsed(
                tool_id,
                parse_qmllint_report(&bytes, &workspaces, view),
            )?);
        }
        for found in &mut findings {
            let absolute = reanchor(tool_id, pairs, &found.file)?;
            found.file = absolute.to_string_lossy().into_owned();
        }
        Ok(findings)
    }

    pub(super) fn check_roslyn_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        self.check_dotnet_log(tool_id, tool, pairs, &DotnetLog::csc_sarif(parse_roslyn))
    }

    pub(super) fn check_rustc_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let workspaces: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
        let mut findings = Vec::new();
        for path in &tool.upstream_diagnostics {
            let bytes = std::fs::read(path)
                .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
            findings.extend(parsed(
                tool_id,
                parse_rustc(&bytes, Some(0i32), &workspaces),
            )?);
        }
        for found in &mut findings {
            let absolute = reanchor(tool_id, pairs, &found.file)?;
            found.file = absolute.to_string_lossy().into_owned();
        }
        Ok(findings)
    }

    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    pub(super) fn check_staticcheck_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let workspaces: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
        let mut findings = Vec::new();
        for path in &tool.upstream_diagnostics {
            let bytes = std::fs::read(path)
                .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
            let report = if is_unit_report(&bytes) {
                parse_go_analysis("staticcheck", &bytes, Some(0i32), &workspaces)
            } else {
                parse_staticcheck(&bytes, Some(0i32), &workspaces)
            };
            findings.extend(parsed(tool_id, report)?);
        }
        for found in &mut findings {
            let absolute = reanchor(tool_id, pairs, &found.file)?;
            found.file = absolute.to_string_lossy().into_owned();
        }
        Ok(findings)
    }

    #[expect(
        clippy::unused_self,
        reason = "same receiver shape as the sibling tool methods"
    )]
    pub(super) fn check_tsc_delegated(
        &self,
        tool_id: &str,
        tool: &RealTool,
        pairs: &[(String, PathBuf)],
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let workspaces: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
        if tool.upstream_diagnostics.is_empty() {
            return Err(execution(
                tool_id,
                "tsc needs the diagnostics of the target project; the TypeScript aspect did not supply them"
                    .to_owned(),
            ));
        }
        let codes: Vec<i32> = tool
            .tool_files
            .iter()
            .filter(|candidate| candidate.0.starts_with("dx-tsc/exit/"))
            .filter_map(|candidate| {
                core::str::from_utf8(&candidate.1)
                    .ok()
                    .and_then(|text| text.trim().parse::<i32>().ok())
            })
            .collect();
        let code = codes
            .iter()
            .copied()
            .max()
            .filter(|_| codes.len() == tool.upstream_diagnostics.len())
            .ok_or_else(|| {
                execution(
                    tool_id,
                    "tsc needs its exit status; the TypeScript aspect did not supply it".to_owned(),
                )
            })?;
        let mut bytes = Vec::new();
        for path in &tool.upstream_diagnostics {
            bytes.extend(
                std::fs::read(path)
                    .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?,
            );
        }
        let mut findings = parsed(tool_id, parse_tsc(&bytes, Some(code), &workspaces))?;
        for found in &mut findings {
            let absolute = reanchor(tool_id, pairs, &found.file)?;
            found.file = absolute.to_string_lossy().into_owned();
        }
        Ok(findings)
    }
}

pub(super) fn build_dep_diagnostics(
    tool_id: &str,
    tool: &RealTool,
) -> Result<Vec<Diagnostic>, RunnerError> {
    let (rule_id, unused) = match tool_id {
        "clippy" | "rustc" => (rust_unused_deps::RULE_ID, rust_unused(tool_id, tool)?),
        "javac" | "kotlinc" => (jvm_unused_deps::RULE_ID, jvm_unused(tool_id, tool)?),
        "scalac" => (jvm_unused_deps::RULE_ID, scalac_unused(tool_id, tool)?),
        "roslyn" => (UNUSED_REFERENCE_RULE, csharp_unused(tool_id, tool)?),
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
                dependency: item.dependency,
                ..Default::default()
            }),
            ..Default::default()
        })
        .collect();
    if matches!(tool_id, "javac" | "kotlinc" | "scalac") {
        for item in jvm_missing(tool_id, tool)? {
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
                    ..Default::default()
                }),
                ..Default::default()
            });
        }
    }
    Ok(found)
}

fn rust_unused(
    tool_id: &str,
    tool: &RealTool,
) -> Result<Vec<rust_unused_deps::UnusedDependency>, RunnerError> {
    use std::fs;
    let mut stream = Vec::new();
    for path in &tool.upstream_diagnostics {
        stream.extend(
            fs::read(path)
                .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?,
        );
        stream.push(b'\n');
    }
    parsed(
        tool_id,
        rust_unused_deps::parse_unused_dependencies(&stream),
    )
}

fn jvm_unused(
    tool_id: &str,
    tool: &RealTool,
) -> Result<Vec<rust_unused_deps::UnusedDependency>, RunnerError> {
    let Some((name, map, jdeps)) = jvm_inputs(tool_id, tool)? else {
        return Ok(Vec::new());
    };
    parsed(
        tool_id,
        jvm_unused_deps::parse_unused_dependencies(name, &map, &jdeps),
    )
}

fn jvm_missing(
    tool_id: &str,
    tool: &RealTool,
) -> Result<Vec<jvm_unused_deps::MissingDependency>, RunnerError> {
    if tool_id == "scalac" {
        let Some((map, log)) = scalac_inputs(tool_id, tool)? else {
            return Ok(Vec::new());
        };
        return parsed(
            tool_id,
            jvm_unused_deps::parse_scalac_missing_dependencies(&map, &log),
        );
    }
    let Some((name, map, jdeps)) = jvm_inputs(tool_id, tool)? else {
        return Ok(Vec::new());
    };
    parsed(
        tool_id,
        jvm_unused_deps::parse_missing_dependencies(name, &map, &jdeps),
    )
}

fn jvm_inputs(tool_id: &str, tool: &RealTool) -> Result<JvmInputs, RunnerError> {
    use std::fs;
    let name = if tool_id == "javac" {
        "javac"
    } else {
        "kotlinc"
    };
    let find = |suffix: &str| {
        tool.upstream_diagnostics
            .iter()
            .find(|path| path.to_string_lossy().ends_with(suffix))
    };
    let (Some(map), Some(jdeps)) = (find(".unused_deps.jsonl"), find(".jdeps")) else {
        return Ok(None);
    };
    let read = |path: &PathBuf| {
        fs::read(path).map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))
    };
    Ok(Some((name, read(map)?, read(jdeps)?)))
}

fn scalac_unused(
    tool_id: &str,
    tool: &RealTool,
) -> Result<Vec<rust_unused_deps::UnusedDependency>, RunnerError> {
    let Some((map, log)) = scalac_inputs(tool_id, tool)? else {
        return Ok(Vec::new());
    };
    parsed(
        tool_id,
        jvm_unused_deps::parse_scalac_unused_dependencies(&map, &log),
    )
}

fn scalac_inputs(tool_id: &str, tool: &RealTool) -> Result<ScalacInputs, RunnerError> {
    use std::fs;
    let Some(map) = tool
        .upstream_diagnostics
        .iter()
        .find(|path| path.to_string_lossy().ends_with(".unused_deps.jsonl"))
    else {
        return Ok(None);
    };
    let Some(log) = tool
        .upstream_diagnostics
        .iter()
        .find(|path| !path.to_string_lossy().ends_with(".unused_deps.jsonl"))
    else {
        return Ok(None);
    };
    let read = |path: &PathBuf| {
        fs::read(path).map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))
    };
    Ok(Some((read(map)?, read(log)?)))
}

fn csharp_unused(
    tool_id: &str,
    tool: &RealTool,
) -> Result<Vec<rust_unused_deps::UnusedDependency>, RunnerError> {
    use std::fs;
    let mut common: Option<Vec<rust_unused_deps::UnusedDependency>> = None;
    for path in &tool.upstream_diagnostics {
        let Some(tfm) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let key = format!("dx-roslyn/{tfm}/deps.json");
        let Some(entry) = tool.tool_files.iter().find(|candidate| candidate.0 == key) else {
            continue;
        };
        let sarif = fs::read(path)
            .map_err(|err| execution(tool_id, format!("upstream diagnostics: {err}")))?;
        let unused = parsed(tool_id, parse_unused_references(&sarif, &entry.1))?;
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

pub(super) fn merge_pivot_findings(pivots: Vec<(String, Vec<FileFinding>)>) -> Vec<FileFinding> {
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
