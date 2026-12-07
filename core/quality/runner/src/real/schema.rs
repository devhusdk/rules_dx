use quality_adapter::parsers::avro::{avdl_imports, parse_avro};
use quality_adapter::parsers::buf::{parse_buf_format, parse_buf_lint};
use quality_adapter::parsers::capnp::parse_capnp;
use quality_adapter::parsers::flatc::parse_flatc;
use quality_adapter::parsers::thrift::parse_thrift;
use quality_preflight::buf_preflight;

use super::check::{CheckCall, ToolDef, without_scratch_root};
use super::{Path, PathBuf, RealBackend, RunnerError, commands, execution, parsed};
use quality_exec::schema::EXECROOT;
use std::fs;
use std::path;
use std::path::Component;
use std::path::MAIN_SEPARATOR;

pub(super) const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "buf",
        run: buf_run,
    },
    ToolDef {
        id: "capnp",
        run: |backend, call| {
            let pairs = &call.staged.pairs;
            let capability = call.capability;

            let root =
                dx_path::without_verbatim(&fs::canonicalize(call.staged.scratch.root()).map_err(
                    |err| execution(call.tool_id, format!("canonicalize scratch root: {err}")),
                )?);
            let mut findings = Vec::new();
            for pair in pairs {
                let (workspace, absolute) = (&pair.0, &pair.1);
                let invocation =
                    commands::capnp_check(&call.tool.binary, Path::new(workspace), &root);
                let out =
                    backend.run(call.tool_id, call.tool, &invocation, &call.staged.scratch)?;
                if !matches!(out.code, Some(0i32 | 1i32)) {
                    let code = out
                        .code
                        .map_or_else(|| "signal".to_owned(), |code| code.to_string());
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    return Err(execution(
                        call.tool_id,
                        format!("exit {code}: {}", stderr.trim()),
                    ));
                }
                let found = parsed(
                    call.tool_id,
                    parse_capnp(&out.stderr, out.code, &[workspace.as_str()]),
                )?;
                let scratch_prefix = format!("{}{}", root.display(), MAIN_SEPARATOR);
                for mut item in found {
                    if capability == "typecheck"
                        && !matches!(item.finding.severity, quality_adapter::ToolSeverity::Error)
                    {
                        continue;
                    }
                    item.file = absolute.to_string_lossy().into_owned();
                    item.finding.message = item.finding.message.replace(&scratch_prefix, "");
                    findings.push(item);
                }
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "flatc",
        run: |backend, call| {
            let pairs = &call.staged.pairs;
            let capability = call.capability;

            let root =
                dx_path::without_verbatim(&fs::canonicalize(call.staged.scratch.root()).map_err(
                    |err| execution(call.tool_id, format!("canonicalize scratch root: {err}")),
                )?);
            let out_dir = root.join(".dx-flatc-out");
            let mut findings = Vec::new();
            for pair in pairs {
                let (workspace, absolute) = (&pair.0, &pair.1);
                let file =
                    dx_path::without_verbatim(&fs::canonicalize(absolute).map_err(|err| {
                        execution(call.tool_id, format!("resolve {workspace}: {err}"))
                    })?);
                let invocation = commands::flatc_check(&call.tool.binary, &file, &root, &out_dir);
                let out =
                    backend.run(call.tool_id, call.tool, &invocation, &call.staged.scratch)?;
                if !matches!(out.code, Some(0i32 | 1i32)) {
                    let code = out
                        .code
                        .map_or_else(|| "signal".to_owned(), |code| code.to_string());
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    return Err(execution(
                        call.tool_id,
                        format!("exit {code}: {}", stderr.trim()),
                    ));
                }
                let name = file.to_string_lossy().into_owned();
                let report = parsed(
                    call.tool_id,
                    parse_flatc(&out.stdout, &out.stderr, out.code, &[name.as_str()]),
                )?;
                declared_input_escape(call.tool_id, workspace, &root, &report.dependencies)?;
                for mut item in report.findings {
                    if capability == "typecheck"
                        && !matches!(item.finding.severity, quality_adapter::ToolSeverity::Error)
                    {
                        continue;
                    }
                    item.file = absolute.to_string_lossy().into_owned();
                    item.finding.message = without_scratch_root(&item.finding.message, &root);
                    findings.push(item);
                }
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "thrift",
        run: |backend, call| {
            let pairs = &call.staged.pairs;
            let capability = call.capability;

            let root =
                dx_path::without_verbatim(&fs::canonicalize(call.staged.scratch.root()).map_err(
                    |err| execution(call.tool_id, format!("canonicalize scratch root: {err}")),
                )?);
            let out_dir = root.join(".dx-thrift-out");
            fs::create_dir_all(&out_dir)
                .map_err(|err| execution(call.tool_id, format!("create output dir: {err}")))?;
            let mut findings = Vec::new();
            for pair in pairs {
                let (workspace, absolute) = (&pair.0, &pair.1);
                let file =
                    dx_path::without_verbatim(&fs::canonicalize(root.join(workspace)).map_err(
                        |err| execution(call.tool_id, format!("resolve {workspace}: {err}")),
                    )?);
                let invocation = commands::thrift_check(&call.tool.binary, &file, &root, &out_dir);
                let out =
                    backend.run(call.tool_id, call.tool, &invocation, &call.staged.scratch)?;
                if !matches!(out.code, Some(0i32 | 1i32)) {
                    let code = out
                        .code
                        .map_or_else(|| "signal".to_owned(), |code| code.to_string());
                    let stderr = String::from_utf8_lossy(&out.stderr);
                    return Err(execution(
                        call.tool_id,
                        format!("exit {code}: {}", stderr.trim()),
                    ));
                }
                let name = file.to_string_lossy().into_owned();
                let report = parsed(
                    call.tool_id,
                    parse_thrift(&out.stdout, &out.stderr, out.code, &[name.as_str()]),
                )?;
                declared_input_escape(call.tool_id, workspace, &root, &report.dependencies)?;
                let scratch_prefix = format!("{}{}", root.display(), MAIN_SEPARATOR);
                for mut item in report.findings {
                    if capability == "typecheck"
                        && !matches!(item.finding.severity, quality_adapter::ToolSeverity::Error)
                    {
                        continue;
                    }
                    item.file = absolute.to_string_lossy().into_owned();
                    item.finding.message = item.finding.message.replace(&scratch_prefix, "");
                    findings.push(item);
                }
            }
            Ok(findings)
        },
    },
    ToolDef {
        id: "avro_tools",
        run: |backend, call| {
            let pairs = &call.staged.pairs;
            let resolve_pairs = &call.staged.resolve_pairs;
            let sibling_pairs = &call.staged.sibling_pairs;

            let root =
                dx_path::without_verbatim(&fs::canonicalize(call.staged.scratch.root()).map_err(
                    |err| execution(call.tool_id, format!("canonicalize scratch root: {err}")),
                )?);
            let out_dir = root.join(".dx-avro-out");
            fs::create_dir_all(&out_dir)
                .map_err(|err| execution(call.tool_id, format!("create output dir: {err}")))?;
            let mut staged: Vec<PathBuf> = pairs.iter().map(|pair| root.join(&pair.0)).collect();
            staged.extend(sibling_pairs.iter().map(|pair| pair.1.clone()));
            staged.extend(resolve_pairs.iter().map(|pair| pair.1.clone()));
            let mut findings = Vec::new();
            for pair in pairs {
                let (workspace, absolute) = (&pair.0, &pair.1);
                let file =
                    dx_path::without_verbatim(&fs::canonicalize(root.join(workspace)).map_err(
                        |err| execution(call.tool_id, format!("resolve {workspace}: {err}")),
                    )?);
                let deps: Vec<&Path> = staged
                    .iter()
                    .filter(|dep| dep.extension().is_some_and(|ext| ext == "avsc"))
                    .filter(|dep| **dep != file)
                    .map(PathBuf::as_path)
                    .collect();
                if file.extension().is_some_and(|ext| ext == "avdl") {
                    let source = fs::read_to_string(&file).map_err(|err| {
                        execution(call.tool_id, format!("read {workspace}: {err}"))
                    })?;
                    let outside = avdl_imports_outside(&source, &file, &root);
                    declared_input_escape(call.tool_id, workspace, &root, &outside)?;
                }
                let invocation = commands::avro_check(&call.tool.binary, &file, &deps, &out_dir);
                let out =
                    backend.run(call.tool_id, call.tool, &invocation, &call.staged.scratch)?;
                let name = file.to_string_lossy().into_owned();
                let found = parsed(
                    call.tool_id,
                    parse_avro(&out.stderr, out.code, &[name.as_str()]),
                )?;
                let scratch_prefix = format!("{}{}", root.display(), MAIN_SEPARATOR);
                for mut item in found {
                    item.file = absolute.to_string_lossy().into_owned();
                    item.finding.message = item.finding.message.replace(&scratch_prefix, "");
                    findings.push(item);
                }
            }
            Ok(findings)
        },
    },
];

fn buf_run(
    backend: &RealBackend,
    call: &CheckCall<'_>,
) -> Result<Vec<quality_adapter::parsers::common::FileFinding>, RunnerError> {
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

/// The base image `buf breaking` compares against. A split run names it under the exec root, which the exec action expands where it runs.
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
) -> Result<Vec<quality_adapter::parsers::common::FileFinding>, RunnerError> {
    let mut findings = Vec::new();
    for pair in &call.staged.pairs {
        let (workspace, absolute) = (&pair.0, &pair.1);
        let invocation =
            commands::buf_format_check(&call.tool.binary, &[absolute.as_path()], root, call.config);
        let out = backend.run(call.tool_id, call.tool, &invocation, &call.staged.scratch)?;
        let input = fs::read(absolute)
            .map_err(|err| execution(call.tool_id, format!("read {workspace}: {err}")))?;
        let found = parsed(
            call.tool_id,
            parse_buf_format(&out.stdout, &out.stderr, out.code, &input, workspace),
        )?;
        for mut item in found {
            item.file = absolute.to_string_lossy().into_owned();
            findings.push(item);
        }
    }
    Ok(findings)
}

fn buf_lint(
    backend: &RealBackend,
    call: &CheckCall<'_>,
    root: &Path,
) -> Result<Vec<quality_adapter::parsers::common::FileFinding>, RunnerError> {
    let pairs = &call.staged.pairs;
    let resolve_pairs = &call.staged.resolve_pairs;
    let typecheck = call.capability == "typecheck";
    let mut linted: Vec<(PathBuf, &Path)> = Vec::with_capacity(pairs.len());
    for pair in pairs {
        let (workspace, absolute) = (&pair.0, &pair.1);
        let import_copy = import_path_copy(call.tool_id, workspace, absolute, resolve_pairs)?;
        linted.push((import_copy.unwrap_or_else(|| absolute.clone()), absolute));
    }
    let targets: Vec<&Path> = linted.iter().map(|entry| entry.0.as_path()).collect();
    let owned_names: Vec<String> = targets
        .iter()
        .map(|copy| copy.to_string_lossy().into_owned())
        .collect();
    let names: Vec<&str> = owned_names.iter().map(String::as_str).collect();
    let mut owned_context: Vec<(String, &str)> = Vec::new();
    for pair in resolve_pairs {
        let (import, copy) = (&pair.0, &pair.1);
        if linted.iter().any(|entry| &entry.0 == copy) {
            continue;
        }
        owned_context.push((copy.to_string_lossy().into_owned(), import.as_str()));
        if let Ok(relative) = copy.strip_prefix(root) {
            owned_context.push((relative.to_string_lossy().into_owned(), import.as_str()));
        }
    }
    let context: Vec<(&str, &str)> = owned_context
        .iter()
        .map(|entry| (entry.0.as_str(), entry.1))
        .collect();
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
    let mut found = parsed(
        call.tool_id,
        parse_buf_lint(
            if typecheck { &out.stderr } else { &out.stdout },
            out.code,
            &names,
            &context,
        ),
    )?;
    if let Some(absolute_image) = breaking_image(call.tool_id, call.tool)?.filter(|_| !typecheck) {
        let breaking_invocation =
            commands::buf_breaking_check(&call.tool.binary, &absolute_image, root, call.config);
        let breaking_out = backend.run(
            call.tool_id,
            call.tool,
            &breaking_invocation,
            &call.staged.scratch,
        )?;
        found.extend(parsed(
            call.tool_id,
            parse_buf_lint(&breaking_out.stdout, breaking_out.code, &names, &context),
        )?);
    }
    let mut owned = Vec::with_capacity(found.len());
    for mut item in found {
        if let Some(linted_pair) = linted
            .iter()
            .find(|candidate| candidate.0.to_string_lossy() == item.file)
        {
            item.file = linted_pair.1.to_string_lossy().into_owned();
        }
        owned.push(item);
    }
    Ok(owned)
}

fn lexical_normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                let _unused = out.pop();
            }
            other @ (Component::Prefix(_) | Component::RootDir | Component::Normal(_)) => {
                out.push(other.as_os_str());
            }
        }
    }
    out
}

fn declared_input_escape(
    tool_id: &str,
    source: &str,
    root: &Path,
    dependencies: &[String],
) -> Result<(), RunnerError> {
    let clean_root = dx_path::without_verbatim(root);
    for dependency in dependencies {
        let normal = lexical_normal(Path::new(dependency));
        let inside = fs::canonicalize(&normal)
            .map(|real| dx_path::without_verbatim(&real))
            .is_ok_and(|real| real.starts_with(&clean_root));
        if !inside {
            return Err(execution(
                tool_id,
                format!("include '{dependency}' is outside the declared inputs of {source}"),
            ));
        }
    }
    Ok(())
}

fn avdl_imports_outside(source: &str, file: &Path, root: &Path) -> Vec<String> {
    let dir = file.parent().unwrap_or(root);
    avdl_imports(source)
        .into_iter()
        .map(|import| lexical_normal(&dir.join(import)))
        .filter(|path| !path.starts_with(root))
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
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

/// The staged copy of the import that has the checked file's name and bytes, preferring the one whose path the file's workspace path ends with.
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

#[cfg(test)]
mod declared_input_tests {
    use super::{avdl_imports_outside, declared_input_escape};
    use std::fs;

    #[test]
    fn dependencies_inside_the_root_pass_and_escapes_fail() {
        let dir = tempfile::tempdir().expect("scratch");
        let root = fs::canonicalize(dir.path()).expect("root");
        fs::create_dir_all(root.join("root/pkg")).expect("pkg");
        fs::write(root.join("root/pkg/a.fbs"), "table A {}").expect("a");
        fs::write(root.join("outside.fbs"), "table O {}").expect("outside");
        let inner = root.join("root");
        let ok = vec![inner.join("pkg/a.fbs").to_string_lossy().into_owned()];
        declared_input_escape("flatc", "pkg/a.fbs", &inner, &ok).expect("inside");
        let up = vec![
            inner
                .join("pkg/../../outside.fbs")
                .to_string_lossy()
                .into_owned(),
        ];
        let err = declared_input_escape("flatc", "pkg/a.fbs", &inner, &up).expect_err("escape");
        assert!(
            err.to_string()
                .contains("is outside the declared inputs of pkg/a.fbs")
        );
        let missing = vec![inner.join("pkg/none.fbs").to_string_lossy().into_owned()];
        assert!(declared_input_escape("flatc", "pkg/a.fbs", &inner, &missing).is_err());
    }

    #[test]
    fn avdl_imports_outside_the_root_fail() {
        let dir = tempfile::tempdir().expect("scratch");
        let root = fs::canonicalize(dir.path()).expect("root");
        fs::create_dir_all(root.join("pkg")).expect("pkg");
        let file = root.join("pkg/a.avdl");
        let source = "protocol P { import schema \"b.avsc\"; import schema \"../../outside.avsc\"; import idl \"/etc/hosts\"; }";
        let outside = avdl_imports_outside(source, &file, &root);
        assert_eq!(outside.len(), 2, "{outside:?}");
        let err =
            declared_input_escape("avro_tools", "pkg/a.avdl", &root, &outside).expect_err("escape");
        assert!(
            err.to_string()
                .contains("is outside the declared inputs of pkg/a.avdl")
        );
        assert_eq!(
            avdl_imports_outside("import schema \"b.avsc\";", &file, &root),
            Vec::<String>::new()
        );
    }

    #[test]
    fn thrift_absolute_and_parent_includes_outside_the_root_fail() {
        let dir = tempfile::tempdir().expect("scratch");
        let root = fs::canonicalize(dir.path()).expect("root");
        fs::create_dir_all(root.join("root/pkg")).expect("pkg");
        fs::write(root.join("root/pkg/a.thrift"), "struct A {}").expect("a");
        fs::write(root.join("outside.thrift"), "struct O {}").expect("outside");
        let inner = root.join("root");
        let own = vec![inner.join("pkg/a.thrift").to_string_lossy().into_owned()];
        declared_input_escape("thrift", "pkg/a.thrift", &inner, &own).expect("inside");
        let absolute = vec![root.join("outside.thrift").to_string_lossy().into_owned()];
        let err = declared_input_escape("thrift", "pkg/a.thrift", &inner, &absolute)
            .expect_err("absolute include escapes");
        assert!(
            err.to_string()
                .contains("is outside the declared inputs of pkg/a.thrift")
        );
        let parent = vec![
            inner
                .join("pkg/../../outside.thrift")
                .to_string_lossy()
                .into_owned(),
        ];
        assert!(declared_input_escape("thrift", "pkg/a.thrift", &inner, &parent).is_err());
    }
}
