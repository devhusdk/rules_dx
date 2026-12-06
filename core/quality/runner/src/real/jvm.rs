use quality_adapter::commands::{self, Invocation};
use quality_adapter::parsers::csharpier::parse_csharpier;
use quality_adapter::parsers::detekt::parse_detekt;
use quality_adapter::parsers::fantomas::parse_fantomas;
use quality_adapter::parsers::fsharplint::parse_fsharplint;
use quality_adapter::parsers::google_java_format::parse_google_java_format;
use quality_adapter::parsers::ktfmt::parse_ktfmt;
use quality_adapter::parsers::pmd::parse_pmd;
use quality_adapter::parsers::scalafix::parse_scalafix;
use quality_adapter::parsers::scalafmt::parse_scalafmt;
use quality_adapter::parsers::spotbugs::parse_spotbugs;

use super::check::ToolDef;
use super::split::{SplitCheck, required_config};
use super::{Path, PathBuf, RealBackend, execution, missing_base, parsed, reanchor};
use quality_exec::schema::FILES_COMMA_JOINED;
use std::fs;

pub(super) const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "scalafmt",
        run: |backend, call| {
            let names: Vec<String> = call
                .staged
                .pairs
                .iter()
                .map(|pair| pair.1.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs.iter().map(|pair| pair.1.as_path()).collect();
            {
                let cwd_rel = RealBackend::cwd_rel(tool_id, tool.config_rel.as_deref());
                let invocation = commands::scalafmt_check(&tool.binary, &refs, call.config);
                let out = backend.run(tool_id, tool, &invocation, scratch)?;
                let cwd = scratch.root().join(&cwd_rel);
                parsed(
                    tool_id,
                    parse_scalafmt(&out.stdout, &out.stderr, out.code, &strs, &cwd),
                )
            }
        },
    },
    ToolDef {
        id: "scalafix",
        run: |backend, call| {
            let names: Vec<String> = call
                .staged
                .pairs
                .iter()
                .map(|pair| pair.1.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs.iter().map(|pair| pair.1.as_path()).collect();
            {
                let Some(cfg) = call.config else {
                    return Err(missing_base(tool_id));
                };
                // A replay reads the capture of the run that already extracted them.
                if backend.replay.is_none() {
                    RealBackend::extract_scalafix_semanticdb(tool_id, tool, scratch)?;
                }
                let classpath = super::staging::scalafix_classpath(
                    &super::staging::staged_names(tool),
                    scratch.root(),
                )
                .classpath;
                let jars: Vec<&Path> = classpath.iter().map(PathBuf::as_path).collect();
                let context = commands::ScalafixContext {
                    config: cfg,
                    sourceroot: scratch.root(),
                    classpath: &jars,
                };
                let invocation = commands::scalafix_check(&tool.binary, &refs, &context)
                    .map_err(|err| execution(tool_id, err.to_string()))?;
                let out = backend.run(tool_id, tool, &invocation, scratch)?;
                parsed(
                    tool_id,
                    parse_scalafix(&out.stdout, &out.stderr, out.code, &strs),
                )
            }
        },
    },
    ToolDef {
        id: "csharpier",
        run: |backend, call| {
            let names: Vec<String> = call
                .staged
                .pairs
                .iter()
                .map(|pair| pair.1.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs.iter().map(|pair| pair.1.as_path()).collect();
            {
                let invocation = commands::csharpier_check(&tool.binary, &refs, call.config);
                let out = backend.run(tool_id, tool, &invocation, scratch)?;
                parsed(tool_id, parse_csharpier(&out.stderr, out.code, &strs))
            }
        },
    },
    ToolDef {
        id: "fantomas",
        run: |backend, call| {
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs.iter().map(|pair| pair.1.as_path()).collect();
            {
                let invocation = commands::fantomas_check(&tool.binary, &refs);
                let out = backend.run(tool_id, tool, &invocation, scratch)?;
                let workspaces: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
                let mut findings = parsed(
                    tool_id,
                    parse_fantomas(&out.stdout, out.code, &workspaces, scratch.root()),
                )?;
                for found in &mut findings {
                    let absolute = reanchor(tool_id, pairs, &found.file)?;
                    found.file = absolute.to_string_lossy().into_owned();
                }
                Ok(findings)
            }
        },
    },
    ToolDef {
        id: "fsharplint",
        run: |backend, call| {
            let names: Vec<String> = call
                .staged
                .pairs
                .iter()
                .map(|pair| pair.1.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs.iter().map(|pair| pair.1.as_path()).collect();
            {
                if tool.upstream_diagnostics.is_empty() {
                    let inputs = RealBackend::fsharplint_context(tool_id, tool, scratch, pairs)?;
                    let compile: Vec<&Path> = inputs.compile.iter().map(PathBuf::as_path).collect();
                    let references: Vec<&Path> = inputs.refs.iter().map(PathBuf::as_path).collect();
                    let context = commands::FsharplintContext {
                        compile: &compile,
                        refs: &references,
                        defines: &inputs.defines,
                        langversion: &inputs.langversion,
                    };
                    let invocation =
                        commands::fsharplint_check(&tool.binary, &refs, &context, call.config);
                    let out = backend.run(tool_id, tool, &invocation, scratch)?;
                    parsed(tool_id, parse_fsharplint(&out.stdout, out.code, &strs))
                } else {
                    backend.check_fsharplint_delegated(tool_id, tool, pairs)
                }
            }
        },
    },
    ToolDef {
        id: "google_java_format",
        run: |backend, call| {
            let names: Vec<String> = call
                .staged
                .pairs
                .iter()
                .map(|pair| pair.1.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs.iter().map(|pair| pair.1.as_path()).collect();
            {
                let invocation = commands::google_java_format_check(&tool.binary, &refs);
                let out = backend.run(tool_id, tool, &invocation, scratch)?;
                parsed(
                    tool_id,
                    parse_google_java_format(&out.stdout, out.code, &strs),
                )
            }
        },
    },
    ToolDef {
        id: "ktfmt",
        run: |backend, call| {
            let names: Vec<String> = call
                .staged
                .pairs
                .iter()
                .map(|pair| pair.1.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs.iter().map(|pair| pair.1.as_path()).collect();
            {
                let invocation = commands::ktfmt_check(&tool.binary, &refs);
                let out = backend.run(tool_id, tool, &invocation, scratch)?;
                parsed(tool_id, parse_ktfmt(&out.stdout, out.code, &strs))
            }
        },
    },
    ToolDef {
        id: "pmd",
        run: |backend, call| {
            let names: Vec<String> = call
                .staged
                .pairs
                .iter()
                .map(|pair| pair.1.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs.iter().map(|pair| pair.1.as_path()).collect();
            {
                let Some(ruleset) = call.config else {
                    return Err(execution(tool_id, "pmd needs a ruleset".to_owned()));
                };
                let invocation = commands::pmd_check(&tool.binary, &refs, ruleset);
                let out = backend.run(tool_id, tool, &invocation, scratch)?;
                parsed(tool_id, parse_pmd(&out.stdout, out.code, &strs))
            }
        },
    },
    ToolDef {
        id: "spotbugs",
        run: |backend, call| {
            let names: Vec<String> = call
                .staged
                .pairs
                .iter()
                .map(|pair| pair.1.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            {
                let staged = |prefix: &str| -> Vec<PathBuf> {
                    tool.tool_files
                        .iter()
                        .filter(|pair| {
                            pair.0.starts_with(prefix) && super::has_extension(&pair.0, "jar")
                        })
                        .map(|pair| scratch.root().join(&pair.0))
                        .collect()
                };
                let owned = staged("dx-spotbugs/owned/");
                let auxiliary = staged("dx-spotbugs/aux/");
                let targets: Vec<&Path> = owned.iter().map(PathBuf::as_path).collect();
                let aux_refs: Vec<&Path> = auxiliary.iter().map(PathBuf::as_path).collect();
                let plugins = staged("dx-spotbugs/plugin/");
                let plugin_refs: Vec<&Path> = plugins.iter().map(PathBuf::as_path).collect();
                let invocation = commands::spotbugs_check(
                    &tool.binary,
                    &targets,
                    &aux_refs,
                    &plugin_refs,
                    tool.args.first().map_or("default", String::as_str),
                    call.config,
                )
                .map_err(|err| execution(tool_id, err.to_string()))?;
                let out = backend.run(tool_id, tool, &invocation, scratch)?;
                parsed(tool_id, parse_spotbugs(&out.stdout, out.code, &strs))
            }
        },
    },
    ToolDef {
        id: "detekt",
        run: |backend, call| {
            let names: Vec<String> = call
                .staged
                .pairs
                .iter()
                .map(|pair| pair.1.to_string_lossy().into_owned())
                .collect();
            let strs: Vec<&str> = names.iter().map(String::as_str).collect();
            let tool_id = call.tool_id;
            let tool = call.tool;
            let scratch = &call.staged.scratch;
            let pairs = &call.staged.pairs;
            let refs: Vec<&Path> = pairs.iter().map(|pair| pair.1.as_path()).collect();
            {
                let Some(cfg) = call.config else {
                    return Err(execution(tool_id, "detekt needs a config path".to_owned()));
                };
                let report = detekt_report(scratch.root());
                if let Some(work) = report.parent() {
                    fs::create_dir_all(work).map_err(|err| {
                        execution(tool_id, format!("stage detekt work dir: {err}"))
                    })?;
                }
                let classpath: Vec<PathBuf> = tool
                    .tool_files
                    .iter()
                    .filter(|pair| {
                        pair.0.starts_with(DETEKT_CLASSPATH_PREFIX)
                            && super::has_extension(&pair.0, "jar")
                    })
                    .map(|pair| scratch.root().join(&pair.0))
                    .collect();
                let invocation = detekt_invocation(
                    &tool.binary,
                    &refs,
                    cfg,
                    &report,
                    &classpath,
                    tool.args.first().map(String::as_str),
                )
                .map_err(|err| execution(tool_id, err.to_string()))?;
                let out = backend.run(tool_id, tool, &invocation, scratch)?;
                let body = fs::read(report).map_err(|err| {
                    execution(
                        tool_id,
                        format!(
                            "no report (exit {:?}): {err}: {}",
                            out.code,
                            String::from_utf8_lossy(&out.stderr)
                                .lines()
                                .next()
                                .unwrap_or("")
                        ),
                    )
                })?;
                parsed(tool_id, parse_detekt(&body, out.code, &strs))
            }
        },
    },
];

const DETEKT_REPORT_REL: &str = ".dx-detekt/report.xml";
const DETEKT_CLASSPATH_PREFIX: &str = "dx-detekt/classpath/";

fn detekt_invocation(
    binary: &Path,
    files: &[&Path],
    config: &Path,
    report: &Path,
    classpath: &[PathBuf],
    jvm_target: Option<&str>,
) -> Result<Invocation, std::env::JoinPathsError> {
    let refs: Vec<&Path> = classpath.iter().map(PathBuf::as_path).collect();
    commands::detekt_check(binary, files, config, report, &refs, jvm_target)
}

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: false,
        id: "detekt",
        invocation: Some(|input| {
            let classpath: Vec<PathBuf> = input
                .staged
                .iter()
                .filter(|name| {
                    name.starts_with(DETEKT_CLASSPATH_PREFIX) && super::has_extension(name, "jar")
                })
                .map(|name| input.scratch_root.join(name))
                .collect();
            detekt_invocation(
                &input.tool.binary,
                &[Path::new(FILES_COMMA_JOINED)],
                required_config(input, "detekt")?,
                &detekt_report(input.scratch_root),
                &classpath,
                input.tool.args.first().map(String::as_str),
            )
            .map_err(|err| execution("detekt", err.to_string()))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "csharpier",
        invocation: Some(|input| {
            Ok(commands::csharpier_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "fantomas",
        invocation: Some(|input| Ok(commands::fantomas_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "google_java_format",
        invocation: Some(|input| {
            Ok(commands::google_java_format_check(
                &input.tool.binary,
                input.refs,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "ktfmt",
        invocation: Some(|input| Ok(commands::ktfmt_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "scalafmt",
        invocation: Some(|input| {
            Ok(commands::scalafmt_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
];

pub(super) fn detekt_report(scratch_root: &Path) -> PathBuf {
    scratch_root.join(DETEKT_REPORT_REL)
}
