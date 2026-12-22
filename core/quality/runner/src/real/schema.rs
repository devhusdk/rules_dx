use quality_preflight::buf_preflight;

use super::check::{CheckCall, ToolDef};
use super::{
    ChildOutput, FileFinding, Path, PathBuf, RealBackend, RunnerError, StagedPair, commands,
    execution, parse_child_in, parse_known,
};
use quality_exec_schema::schema::EXECROOT;
use std::fs;
use std::path;

pub(super) const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "buf",
        run: buf_run,
    },
    ToolDef {
        id: "capnp",
        run: |backend, call| {
            let root = canonical_root(call)?;
            let mut findings = Vec::new();
            for pair in &call.staged.pairs {
                let (workspace, absolute) = (&pair.0, &pair.1);
                let invocation =
                    commands::capnp_check(&call.tool.binary, Path::new(workspace), &root);
                let out =
                    backend.run(call.tool_id, call.tool, &invocation, &call.staged.scratch)?;
                let name = absolute.to_string_lossy();
                findings.extend(checked(call, out, &name, workspace, &root)?);
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "flatc",
        run: |backend, call| {
            let root = canonical_root(call)?;
            let out_dir = root.join(".dx-flatc-out");
            let mut findings = Vec::new();
            for pair in &call.staged.pairs {
                let (workspace, absolute) = (&pair.0, &pair.1);
                let file =
                    dx_path_core::without_verbatim(&fs::canonicalize(absolute).map_err(|err| {
                        execution(call.tool_id, format!("resolve {workspace}: {err}"))
                    })?);
                let invocation = commands::flatc_check(&call.tool.binary, &file, &root, &out_dir);
                let out =
                    backend.run(call.tool_id, call.tool, &invocation, &call.staged.scratch)?;
                let name = file.to_string_lossy();
                for mut item in checked(call, out, &name, workspace, &root)? {
                    item.file = absolute.to_string_lossy().into_owned();
                    findings.push(item);
                }
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "thrift",
        run: |backend, call| {
            let root = canonical_root(call)?;
            let out_dir = root.join(".dx-thrift-out");
            fs::create_dir_all(&out_dir)
                .map_err(|err| execution(call.tool_id, format!("create output dir: {err}")))?;
            let mut findings = Vec::new();
            for pair in &call.staged.pairs {
                let (workspace, absolute) = (&pair.0, &pair.1);
                let file = dx_path_core::without_verbatim(
                    &fs::canonicalize(root.join(workspace)).map_err(|err| {
                        execution(call.tool_id, format!("resolve {workspace}: {err}"))
                    })?,
                );
                let invocation = commands::thrift_check(&call.tool.binary, &file, &root, &out_dir);
                let out =
                    backend.run(call.tool_id, call.tool, &invocation, &call.staged.scratch)?;
                let name = file.to_string_lossy();
                for mut item in checked(call, out, &name, workspace, &root)? {
                    item.file = absolute.to_string_lossy().into_owned();
                    findings.push(item);
                }
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "avro_tools",
        run: |backend, call| {
            let staged = call.staged;
            let out_dir = staged.scratch.root().join(".dx-avro-out");
            fs::create_dir_all(&out_dir)
                .map_err(|err| execution(call.tool_id, format!("create output dir: {err}")))?;
            let schemas: Vec<&Path> = staged
                .pairs
                .iter()
                .chain(&staged.sibling_pairs)
                .chain(&staged.resolve_pairs)
                .map(|pair| pair.1.as_path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "avsc"))
                .collect();
            let mut findings = Vec::new();
            for pair in &staged.pairs {
                let deps: Vec<&Path> = schemas
                    .iter()
                    .copied()
                    .filter(|dep| *dep != pair.1.as_path())
                    .collect();
                let invocation = commands::avro_check(&call.tool.binary, &pair.1, &deps, &out_dir);
                let out = backend.run(call.tool_id, call.tool, &invocation, &staged.scratch)?;
                findings.extend(parse_known(call, "avro_tools", out, &[pair])?);
            }
            Ok(findings)
        },
    },
];

fn canonical_root(call: &CheckCall<'_>) -> Result<PathBuf, RunnerError> {
    let root = fs::canonicalize(call.staged.scratch.root())
        .map_err(|err| execution(call.tool_id, format!("canonicalize scratch root: {err}")))?;
    Ok(dx_path_core::without_verbatim(&root))
}

pub(super) fn schema_parser(tool_id: &str, capability: &str) -> String {
    if capability == "typecheck" {
        format!("{tool_id}_errors")
    } else {
        tool_id.to_owned()
    }
}

fn checked(
    call: &CheckCall<'_>,
    out: ChildOutput,
    name: &str,
    workspace: &str,
    root: &Path,
) -> Result<Vec<FileFinding>, RunnerError> {
    parse_child_in(
        call.tool_id,
        &schema_parser(call.tool_id, call.capability),
        out,
        &quality_parse::Batch {
            around: &[],
            config: None,
            cwd: root,
            docs: &[],
            names: &[name],
            rels: &[workspace],
            staged: &[name],
            subject: None,
            texts: &[],
        },
    )
}

fn buf_run(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let cwd_rel = RealBackend::cwd_rel(call.tool_id, call.tool.config_rel.as_deref());
    let root = call.staged.scratch.root().join(&cwd_rel);
    let config = call
        .config
        .map(Path::to_path_buf)
        .or_else(|| Some(root.join("buf.yaml")).filter(|path| path.is_file()));
    if let Some(config_path) = config {
        let text = fs::read_to_string(&config_path)
            .map_err(|err| execution(call.tool_id, format!("read config: {err}")))?;
        check_buf_config(call.tool_id, &text)?;
    }
    if call.capability == "format" {
        buf_format(backend, call, &root)
    } else {
        buf_lint(backend, call, &root)
    }
}

pub(super) fn check_buf_config(tool_id: &str, text: &str) -> Result<(), RunnerError> {
    buf_preflight::check_config(text).map_err(|err| execution(tool_id, err))
}

pub(super) fn breaking_image(
    tool_id: &str,
    tool: &super::RealTool,
) -> Result<Option<PathBuf>, RunnerError> {
    let Some(image) = tool
        .extra_env
        .iter()
        .find(|entry| entry.0 == "DX_BUF_BREAKING_AGAINST")
        .map(|entry| entry.1.as_str())
    else {
        return Ok(None);
    };
    if image.starts_with(EXECROOT) {
        return Ok(Some(PathBuf::from(image)));
    }
    path::absolute(image)
        .map(Some)
        .map_err(|err| execution(tool_id, format!("resolve base image {image}: {err}")))
}

fn buf_format(
    backend: &RealBackend,
    call: &CheckCall<'_>,
    root: &Path,
) -> Result<Vec<FileFinding>, RunnerError> {
    let mut findings = Vec::new();
    for pair in &call.staged.pairs {
        let invocation =
            commands::buf_format_check(&call.tool.binary, &[pair.1.as_path()], root, call.config);
        let out = backend.run(call.tool_id, call.tool, &invocation, &call.staged.scratch)?;
        findings.extend(parse_known(call, "buf_format", out, &[pair])?);
    }
    Ok(findings)
}

fn buf_lint(
    backend: &RealBackend,
    call: &CheckCall<'_>,
    root: &Path,
) -> Result<Vec<FileFinding>, RunnerError> {
    let checked: Vec<&StagedPair> = call.staged.pairs.iter().collect();
    let typecheck = call.capability == "typecheck";
    let mut linted: Vec<PathBuf> = Vec::with_capacity(checked.len());
    for pair in &checked {
        let copy = import_path_copy(call.tool_id, &pair.0, &pair.1, &call.staged.resolve_pairs)?;
        linted.push(copy.unwrap_or_else(|| pair.1.clone()));
    }
    let targets: Vec<&Path> = linted.iter().map(PathBuf::as_path).collect();
    let image_dir = call.staged.scratch.root().join(".dx-buf-out");
    fs::create_dir_all(&image_dir)
        .map_err(|err| execution(call.tool_id, format!("create output dir: {err}")))?;
    let invocation = if typecheck {
        commands::buf_build_check(
            &call.tool.binary,
            &targets,
            root,
            call.config,
            &image_dir.join("image.binpb"),
        )
    } else {
        commands::buf_lint_check(&call.tool.binary, &targets, root, call.config)
    };
    let out = backend.run(call.tool_id, call.tool, &invocation, &call.staged.scratch)?;
    let parser = if typecheck { "buf_build" } else { "buf_lint" };
    let mut found = parse_known(call, parser, out, &checked)?;
    if let Some(image) = breaking_image(call.tool_id, call.tool)?.filter(|_| !typecheck) {
        let breaking = commands::buf_breaking_check(&call.tool.binary, &image, root, call.config);
        let breaking_out = backend.run(call.tool_id, call.tool, &breaking, &call.staged.scratch)?;
        found.extend(parse_known(call, "buf_breaking", breaking_out, &checked)?);
    }
    Ok(found)
}

fn import_path_copy(
    tool_id: &str,
    workspace: &str,
    absolute: &Path,
    resolve_pairs: &[(String, PathBuf)],
) -> Result<Option<PathBuf>, RunnerError> {
    let bytes =
        fs::read(absolute).map_err(|err| execution(tool_id, format!("read {workspace}: {err}")))?;
    let name = Path::new(workspace).file_name();
    let mut candidates = Vec::with_capacity(resolve_pairs.len());
    for pair in resolve_pairs {
        if Path::new(&pair.0).file_name() != name {
            continue;
        }
        let other = fs::read(&pair.1)
            .map_err(|err| execution(tool_id, format!("read {}: {err}", pair.0)))?;
        candidates.push((pair.0.as_str(), pair.1.as_path(), other));
    }
    Ok(matching_import(workspace, &bytes, &candidates))
}

pub(super) fn matching_import(
    workspace: &str,
    bytes: &[u8],
    candidates: &[(&str, &Path, Vec<u8>)],
) -> Option<PathBuf> {
    let name = Path::new(workspace).file_name();
    let same: Vec<&(&str, &Path, Vec<u8>)> = candidates
        .iter()
        .filter(|candidate| Path::new(candidate.0).file_name() == name && candidate.2 == bytes)
        .collect();
    same.iter()
        .find(|candidate| workspace.ends_with(candidate.0))
        .or_else(|| same.first())
        .map(|candidate| candidate.1.to_path_buf())
}
