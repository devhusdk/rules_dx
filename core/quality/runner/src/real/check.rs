use quality_adapter::parsers::common::FileFinding;
use quality_adapter::parsers::cue::parse_cue_vet;
use quality_adapter::parsers::pkl::parse_pkl_eval;
use quality_adapter::parsers::terraform_validate::{
    parse_terraform_init, parse_terraform_validate,
};
use quality_adapter::parsers::zanuda::parse_zanuda;
use std::path::{Path, PathBuf};

use quality_commands::commands;

use super::{
    ChildOutput, Invocation, RealBackend, RealTool, RunnerError, Scratch, StagedScratch,
    TERRAFORM_EMPTY_MIRROR_REL, TERRAFORM_PLUGIN_DIRS_ENV, ZANUDA_SHIPPED, config_lines,
    dependency_failure, execution, parsed, spawn_argv,
};

pub(super) const TOOL_DEFS: &[&ToolDef] = &[
    &super::bicep::TOOL,
    &super::cfn_lint::TOOL,
    &super::cmakelint::TOOL,
    &super::helm::TOOL,
    &super::kubeconform::TOOL,
    &super::redocly::TOOL,
    &super::rustfmt::TOOL,
    &super::sqlfluff::TOOL,
    &super::weeder::TOOL,
];

pub(super) struct CheckCall<'a> {
    pub capability: &'a str,
    pub config: Option<&'a Path>,
    pub staged: &'a StagedScratch,
    pub tool: &'a RealTool,
    pub tool_id: &'a str,
}

pub(super) struct ToolDef {
    pub id: &'static str,
    pub run: fn(&RealBackend, &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError>,
}

impl RealBackend {
    pub(super) fn check_cue_vet(
        &self,
        tool_id: &str,
        tool: &RealTool,
        staged: &StagedScratch,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        use alloc::collections;
        use std::fs;
        let scratch = &staged.scratch;
        let modules = cue_module_roots(
            staged
                .pairs
                .iter()
                .chain(staged.resolve_pairs.iter())
                .map(|row| row.0.as_str()),
        );
        let mut groups: alloc::collections::BTreeSet<(String, String, String)> =
            collections::BTreeSet::new();
        for row in &staged.pairs {
            let ws = &row.0;
            let absolute = &row.1;
            if cue_module_file(ws) {
                continue;
            }
            let text = fs::read_to_string(absolute)
                .map_err(|err| execution(tool_id, format!("read {ws}: {err}")))?;
            groups.insert(cue_vet_group(&modules, ws, &text));
        }
        let owned_paths: Vec<String> = staged
            .pairs
            .iter()
            .map(|row| row.1.to_string_lossy().into_owned())
            .collect();
        let owned: Vec<&str> = owned_paths.iter().map(String::as_str).collect();
        let mut known_paths: Vec<String> = owned.iter().map(|path| (*path).to_owned()).collect();
        for row in &staged.resolve_pairs {
            let absolute = &row.1;
            let text = absolute.to_string_lossy().into_owned();
            if !known_paths.contains(&text) {
                known_paths.push(text);
            }
        }
        let known: Vec<&str> = known_paths.iter().map(String::as_str).collect();
        let mut findings = Vec::new();
        let mut reported = Vec::new();
        for row in &groups {
            let root = &row.0;
            let dir = &row.1;
            let package = &row.2;
            let target = PathBuf::from(cue_vet_spec(root, dir, package));
            let invocation = commands::cue_vet(&tool.binary, &[target.as_path()], root);
            let out = self.run(tool_id, tool, &invocation, scratch)?;
            let cwd = scratch.root().join(root);
            let found = parsed(
                tool_id,
                parse_cue_vet(&out.stdout, &out.stderr, out.code, &owned, &known, &cwd),
            )?;
            for item in found {
                if owned.contains(&item.file.as_str()) {
                    findings.push(item);
                } else {
                    reported.push(item.file);
                }
            }
        }
        if findings.is_empty() && !reported.is_empty() {
            return Err(dependency_failure(
                tool_id,
                "cue vet failed in dependencies before the owned files were checked",
                &staged.resolve_pairs,
                &reported,
            ));
        }
        Ok(findings)
    }

    pub(super) fn check_files<B, P>(
        &self,
        tool_id: &str,
        tool: &RealTool,
        scratch: &Scratch,
        pairs: &[(String, PathBuf)],
        build: B,
        parse: P,
    ) -> Result<Vec<FileFinding>, RunnerError>
    where
        B: Fn(&[&Path]) -> Result<Invocation, RunnerError>,
        P: Fn(&ChildOutput, &[&str]) -> Result<Vec<FileFinding>, RunnerError>,
    {
        let refs: Vec<&Path> = pairs.iter().map(|row| row.1.as_path()).collect();
        let names: Vec<String> = pairs
            .iter()
            .map(|row| row.1.to_string_lossy().into_owned())
            .collect();
        let strs: Vec<&str> = names.iter().map(String::as_str).collect();
        let batches = match (commands::transport_for(tool_id), self.replay.as_ref()) {
            (commands::ArgTransport::Batched, Some(replay)) => {
                replay.borrow().batches(tool_id, scratch.root(), &refs)?
            }
            (commands::ArgTransport::Batched, None) => {
                commands::plan_invocation_batches(&refs, |batch| {
                    let invocation = build(batch)?;
                    Ok(Invocation {
                        argv: spawn_argv(tool_id, &invocation),
                        cwd_rel: invocation.cwd_rel,
                    })
                })?
            }
            (commands::ArgTransport::Single, _) => vec![refs.clone()],
        };
        let total = batches.len();
        let mut offset = 0usize;
        let mut merged: Vec<FileFinding> = Vec::new();
        for (index, batch) in batches.iter().enumerate() {
            let Some(batch_names) = strs.get(offset..offset + batch.len()) else {
                return Err(execution(tool_id, "batch out of range".to_owned()));
            };
            offset += batch.len();
            let report = build(batch.as_slice())
                .and_then(|invocation| self.run(tool_id, tool, &invocation, scratch))
                .and_then(|out| parse(&out, batch_names))
                .map_err(|err| in_batch(err, index + 1, total))?;
            merged.extend(report);
        }
        merged.sort_by(|left, right| {
            (
                left.file.as_str(),
                left.finding.start.line,
                left.finding.start.column,
                left.finding.rule_id.as_str(),
                left.finding.message.as_str(),
            )
                .cmp(&(
                    right.file.as_str(),
                    right.finding.start.line,
                    right.finding.start.column,
                    right.finding.rule_id.as_str(),
                    right.finding.message.as_str(),
                ))
        });
        Ok(merged)
    }

    pub(super) fn check_pkl_eval(
        &self,
        tool_id: &str,
        tool: &RealTool,
        staged: &StagedScratch,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        use std::fs;
        let scratch = &staged.scratch;
        let owned_paths: Vec<String> = staged
            .pairs
            .iter()
            .map(|row| row.1.to_string_lossy().into_owned())
            .collect();
        let owned: Vec<&str> = owned_paths.iter().map(String::as_str).collect();
        let mut known_paths: Vec<String> = owned.iter().map(|path| (*path).to_owned()).collect();
        for row in &staged.resolve_pairs {
            let absolute = &row.1;
            let text = absolute.to_string_lossy().into_owned();
            if !known_paths.contains(&text) {
                known_paths.push(text);
            }
        }
        let known: Vec<&str> = known_paths.iter().map(String::as_str).collect();
        let mut findings: Vec<FileFinding> = Vec::new();
        let mut reported = Vec::new();
        for row in &staged.pairs {
            let ws = &row.0;
            let absolute = &row.1;
            let text = fs::read_to_string(absolute)
                .map_err(|err| execution(tool_id, format!("read {ws}: {err}")))?;
            let load_only = pkl_load_only(&text);
            let invocation = commands::pkl_eval(&tool.binary, absolute, scratch.root(), load_only);
            let out = self.run(tool_id, tool, &invocation, scratch)?;
            let found = parsed(
                tool_id,
                parse_pkl_eval(&out.stdout, &out.stderr, out.code, &known),
            )?;
            for item in found {
                if owned.contains(&item.file.as_str()) {
                    if !findings.contains(&item) {
                        findings.push(item);
                    }
                } else {
                    reported.push(item.file);
                }
            }
        }
        if findings.is_empty() && !reported.is_empty() {
            return Err(dependency_failure(
                tool_id,
                "pkl eval failed in dependencies before the owned files were checked",
                &staged.resolve_pairs,
                &reported,
            ));
        }
        Ok(findings)
    }

    pub(super) fn check_terraform_validate(
        &self,
        tool_id: &str,
        tool: &RealTool,
        staged: &StagedScratch,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        use std::env;
        use std::fs;
        let scratch = &staged.scratch;
        let cwd =
            env::current_dir().map_err(|err| execution(tool_id, format!("current dir: {err}")))?;
        let (mirrors, stand_in) = terraform_mirrors(tool, &cwd, scratch.root());
        if stand_in {
            for empty in &mirrors {
                fs::create_dir_all(empty)
                    .map_err(|err| execution(tool_id, format!("empty mirror: {err}")))?;
            }
        }
        let mirror_refs: Vec<&Path> = mirrors.iter().map(PathBuf::as_path).collect();
        let owned: Vec<String> = staged
            .pairs
            .iter()
            .map(|row| row.1.to_string_lossy().into_owned())
            .collect();
        let mut known_paths = owned.clone();
        for row in &staged.resolve_pairs {
            let absolute = &row.1;
            let text = absolute.to_string_lossy().into_owned();
            if !known_paths.contains(&text) {
                known_paths.push(text);
            }
        }
        let known: Vec<&str> = known_paths.iter().map(String::as_str).collect();
        let sources: Vec<(String, PathBuf)> = staged
            .pairs
            .iter()
            .filter(|row| {
                let ws = &row.0;
                super::has_extension(ws, "tf") || ws.ends_with(".tf.json")
            })
            .cloned()
            .collect();
        let mut findings: Vec<FileFinding> = Vec::new();
        let mut reported = Vec::new();
        for (dir, members) in group_by_parent(scratch.root(), &sources) {
            let abs_dir = if dir == "." {
                scratch.root().to_path_buf()
            } else {
                scratch.root().join(&dir)
            };
            let Some(first) = members.first().map(|member| &member.2) else {
                continue;
            };
            let refused = super::config_tools::terraform_init_problems(
                self, tool_id, tool, scratch, &abs_dir, &owned, first,
            )?;
            if !refused.is_empty() {
                for item in refused {
                    if !findings.contains(&item) {
                        findings.push(item);
                    }
                }
                continue;
            }
            let init = commands::terraform_init(&tool.binary, &abs_dir, &mirror_refs);
            let out = self.run(tool_id, tool, &init, scratch)?;
            let mut found = parsed(
                tool_id,
                parse_terraform_init(&out.stdout, &out.stderr, out.code, &abs_dir, &known),
            )?;
            if found.is_empty() {
                let validate = commands::terraform_validate(&tool.binary, &abs_dir);
                let validated = self.run(tool_id, tool, &validate, scratch)?;
                found = parsed(
                    tool_id,
                    parse_terraform_validate(&validated.stdout, validated.code, &abs_dir, &known),
                )?;
            }
            for item in found {
                if owned.contains(&item.file) {
                    if !findings.contains(&item) {
                        findings.push(item);
                    }
                } else {
                    reported.push(item.file);
                }
            }
        }
        if findings.is_empty() && !reported.is_empty() {
            return Err(dependency_failure(
                tool_id,
                "terraform reported errors in dependencies before the owned files were checked",
                &staged.resolve_pairs,
                &reported,
            ));
        }
        Ok(findings)
    }

    pub(super) fn check_zanuda(
        &self,
        tool_id: &str,
        tool: &RealTool,
        scratch: &Scratch,
        pairs: &[(String, PathBuf)],
        config: Option<&Path>,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        use std::fs;
        let enabled = config_lines(tool_id, config, ZANUDA_SHIPPED)?;
        let known = config_lines(tool_id, None, ZANUDA_SHIPPED)?;
        let disabled: Vec<&str> = known
            .iter()
            .filter(|lint| !enabled.contains(lint))
            .map(String::as_str)
            .collect();
        let mut lines = Vec::with_capacity(pairs.len());
        for row in pairs {
            let workspace = &row.0;
            let absolute = &row.1;
            let kind = if super::has_extension(workspace, "mli") {
                ("intf", "cmti")
            } else {
                ("impl", "cmt")
            };
            let rel = format!("dx-zanuda/{}/{workspace}.{}", kind.0, kind.1);
            if !tool.tool_files.iter().any(|entry| entry.0 == rel) {
                return Err(execution(
                    tool_id,
                    format!(
                        "no .{} for {workspace}; was it compiled with -no-bin-annot?",
                        kind.1
                    ),
                ));
            }
            lines.push(format!(
                "{}\t{}\t{}",
                kind.0,
                absolute.display(),
                scratch.root().join(&rel).display()
            ));
        }
        if lines.is_empty() {
            return Ok(Vec::new());
        }
        let dir = scratch.root().join("dx-zanuda");
        fs::create_dir_all(&dir)
            .map_err(|err| execution(tool_id, format!("create {}: {err}", dir.display())))?;
        let list = dir.join("list.tsv");
        let report = dir.join("out.jsonl");
        fs::write(&list, format!("{}\n", lines.join("\n")))
            .map_err(|err| execution(tool_id, format!("write {}: {err}", list.display())))?;
        let invocation = commands::zanuda_check(&tool.binary, &list, &report, &disabled);
        let out = self.run(tool_id, tool, &invocation, scratch)?;
        if out.code != Some(0i32) {
            let tail = String::from_utf8_lossy(&out.stderr);
            return Err(execution(
                tool_id,
                format!(
                    "exit {}: {}",
                    out.code
                        .map_or_else(|| "by signal".to_owned(), |ch| ch.to_string()),
                    tail.trim()
                ),
            ));
        }
        let bytes = std::fs::read(&report)
            .map_err(|err| execution(tool_id, format!("read {}: {err}", report.display())))?;
        let names: Vec<String> = pairs
            .iter()
            .map(|row| row.1.to_string_lossy().into_owned())
            .collect();
        let strs: Vec<&str> = names.iter().map(String::as_str).collect();
        parsed(tool_id, parse_zanuda(&bytes, out.code, &strs))
    }

    pub(super) fn run_check(
        &self,
        tool_id: &str,
        tool: &RealTool,
        capability: &str,
        staged: &StagedScratch,
    ) -> Result<Vec<FileFinding>, RunnerError> {
        let scratch = &staged.scratch;
        let config = self.config_abs(tool_id, tool, scratch)?;
        if let Some(def) = all_tool_defs().find(|def| def.id == tool_id) {
            let call = CheckCall {
                capability,
                config: config.as_deref(),
                staged,
                tool,
                tool_id,
            };
            return (def.run)(self, &call);
        }
        Err(execution(
            tool_id,
            format!("unsupported real tool: {tool_id}"),
        ))
    }
}

pub(super) type DirGroups = alloc::collections::BTreeMap<String, Vec<(String, String, String)>>;

pub(super) fn all_tool_defs() -> impl Iterator<Item = &'static ToolDef> {
    TOOL_DEFS
        .iter()
        .copied()
        .chain(super::config_tools::TOOLS.iter())
        .chain(super::delegated::TOOLS.iter())
        .chain(super::native::TOOLS.iter())
        .chain(super::python::TOOLS.iter())
        .chain(super::jvm::TOOLS.iter())
        .chain(super::schema::TOOLS.iter())
        .chain(super::scripting::TOOLS.iter())
        .chain(super::single_run::TOOLS.iter())
        .chain(super::web::TOOLS.iter())
}

pub(super) fn without_scratch_url(message: &str, root: &Path) -> String {
    let normalized = root.to_string_lossy().replace('\\', "/");
    let trimmed = normalized.trim_start_matches('/');
    message.replace(&format!("file:///{trimmed}/"), "")
}

pub(super) fn without_scratch_root(message: &str, root: &Path) -> String {
    let native = format!("{}{}", root.display(), std::path::MAIN_SEPARATOR);
    let forward = native.replace('\\', "/");
    message.replace(&native, "").replace(&forward, "")
}

pub(super) fn in_file(err: RunnerError, name: &str) -> RunnerError {
    match err {
        RunnerError::ToolExecution { tool_id, detail } => RunnerError::ToolExecution {
            tool_id,
            detail: format!("{name}: {detail}"),
        },
        RunnerError::ToolOutput { tool_id, detail } => RunnerError::ToolOutput {
            tool_id,
            detail: format!("{name}: {detail}"),
        },
        other @ (RunnerError::EmptyProducer
        | RunnerError::UnknownCapability { .. }
        | RunnerError::EmptyStages
        | RunnerError::EmptyToolId { .. }
        | RunnerError::UnknownTool { .. }
        | RunnerError::EmptyClassIds { .. }
        | RunnerError::EmptyStageSources { .. }
        | RunnerError::DuplicateFile { .. }
        | RunnerError::InvalidUtf8 { .. }
        | RunnerError::MissingFile { .. }
        | RunnerError::UnplaceableFinding { .. }) => other,
    }
}

fn in_batch(err: RunnerError, index: usize, total: usize) -> RunnerError {
    if total <= 1 {
        return err;
    }
    match err {
        RunnerError::ToolExecution { tool_id, detail } => RunnerError::ToolExecution {
            tool_id,
            detail: format!("batch {index}/{total}: {detail}"),
        },
        RunnerError::ToolOutput { tool_id, detail } => RunnerError::ToolOutput {
            tool_id,
            detail: format!("batch {index}/{total}: {detail}"),
        },
        other @ (RunnerError::EmptyProducer
        | RunnerError::UnknownCapability { .. }
        | RunnerError::EmptyStages
        | RunnerError::EmptyToolId { .. }
        | RunnerError::UnknownTool { .. }
        | RunnerError::EmptyClassIds { .. }
        | RunnerError::EmptyStageSources { .. }
        | RunnerError::DuplicateFile { .. }
        | RunnerError::InvalidUtf8 { .. }
        | RunnerError::MissingFile { .. }
        | RunnerError::UnplaceableFinding { .. }) => other,
    }
}

pub(super) fn group_by_parent(root: &Path, pairs: &[(String, PathBuf)]) -> DirGroups {
    let mut groups = DirGroups::new();
    for row in pairs {
        let absolute = &row.1;
        let rel = absolute.strip_prefix(root).unwrap_or(absolute);
        let dir = rel
            .parent()
            .map(|dir| dir.to_string_lossy().replace('\\', "/"))
            .filter(|dir| !dir.is_empty())
            .unwrap_or_else(|| ".".to_owned());
        let name = rel
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let joined = if dir == "." {
            name.clone()
        } else {
            format!("{dir}/{name}")
        };
        groups.entry(dir).or_default().push((
            name,
            joined,
            absolute.to_string_lossy().into_owned(),
        ));
    }
    for members in groups.values_mut() {
        members.sort();
    }
    groups
}

/// The module roots, as workspace directories, that the named files declare with a `cue.mod/module.cue`.
pub(super) fn cue_module_roots<'name>(names: impl Iterator<Item = &'name str>) -> Vec<String> {
    names
        .filter_map(|ws| {
            if ws == "cue.mod/module.cue" {
                Some(String::new())
            } else {
                ws.strip_suffix("/cue.mod/module.cue").map(str::to_owned)
            }
        })
        .collect()
}

/// Whether the file belongs to a module's `cue.mod` tree, which cue vet never takes as a package of its own.
pub(super) fn cue_module_file(ws: &str) -> bool {
    ws.starts_with("cue.mod/") || ws.contains("/cue.mod/")
}

/// The module root, directory and package clause of the one cue vet that covers the file.
pub(super) fn cue_vet_group(modules: &[String], ws: &str, text: &str) -> (String, String, String) {
    let dir = ws.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
    let root = modules
        .iter()
        .filter(|root| root.is_empty() || dir == **root || dir.starts_with(&format!("{root}/")))
        .max_by_key(|root| root.len())
        .cloned()
        .unwrap_or_else(|| dir.clone());
    (root, dir, cue_package_clause(text))
}

/// The package argument of one cue vet, relative to its module root.
pub(super) fn cue_vet_spec(root: &str, dir: &str, package: &str) -> String {
    let rel = if root.is_empty() {
        dir
    } else {
        dir.strip_prefix(root)
            .map_or("", |rest| rest.trim_start_matches('/'))
    };
    let mut spec = if rel.is_empty() {
        ".".to_owned()
    } else {
        format!("./{rel}")
    };
    if !package.is_empty() {
        spec.push(':');
        spec.push_str(package);
    }
    spec
}

/// Whether a pkl module is abstract, which `pkl eval` can only load and not render.
pub(super) fn pkl_load_only(text: &str) -> bool {
    text.lines()
        .any(|line| line.trim_start().starts_with("abstract module"))
}

fn cue_package_clause(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("//") && !line.starts_with('@'))
        .and_then(|line| line.strip_prefix("package "))
        .map(|rest| {
            let code = rest.split("//").next().unwrap_or(rest);
            code.trim().to_owned()
        })
        .unwrap_or_default()
}

pub(super) fn real_launcher(path: &Path) -> PathBuf {
    match std::fs::canonicalize(path) {
        Ok(real) => dx_path::without_verbatim(&real),
        Err(_) => path.to_path_buf(),
    }
}

#[cfg(test)]
mod cue_package_clause_tests {
    use super::cue_package_clause;

    #[test]
    fn clause_ignores_comments_and_attributes() {
        assert_eq!(cue_package_clause("package app\n"), "app");
        assert_eq!(cue_package_clause("package app // main\n"), "app");
        assert_eq!(
            cue_package_clause("// hi\n@if(prod)\n@extern(embed)\n\npackage app\n"),
            "app"
        );
        assert_eq!(cue_package_clause("x: 1\n"), "");
    }
}

#[cfg(test)]
mod scratch_root_tests {
    use super::without_scratch_root;
    use std::path::Path;

    #[test]
    fn scratch_root_is_dropped_in_the_native_spelling() {
        let root = if cfg!(windows) {
            r"D:\s\dx-scratch-a"
        } else {
            "/s/dx-scratch-a"
        };
        let sep = std::path::MAIN_SEPARATOR;
        let message = format!("originally at: {root}{sep}m{sep}a.fbs:2");
        assert_eq!(
            without_scratch_root(&message, Path::new(root)),
            format!("originally at: m{sep}a.fbs:2")
        );
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_scratch_root_is_dropped_in_forward_slashes() {
        let root = Path::new(r"\\?\D:\s\dx-scratch-a");
        assert_eq!(
            without_scratch_root("at: //?/D:/s/dx-scratch-a/m/a.fbs:2", root),
            "at: m/a.fbs:2"
        );
    }
}

/// The plugin mirrors `terraform init` reads, each named under `anchor`, and whether they are the empty stand-in a module without providers needs.
pub(super) fn terraform_mirrors(
    tool: &RealTool,
    anchor: &Path,
    scratch_root: &Path,
) -> (Vec<PathBuf>, bool) {
    let mirrors: Vec<PathBuf> = tool
        .extra_env
        .iter()
        .filter(|pair| pair.0 == TERRAFORM_PLUGIN_DIRS_ENV)
        .flat_map(|pair| pair.1.split('|'))
        .filter(|entry| !entry.is_empty())
        .map(|entry| anchor.join(entry))
        .collect();
    if mirrors.is_empty() {
        (vec![scratch_root.join(TERRAFORM_EMPTY_MIRROR_REL)], true)
    } else {
        (mirrors, false)
    }
}
