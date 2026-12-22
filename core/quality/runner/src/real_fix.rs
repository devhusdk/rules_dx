use std::ffi::OsStr;

use quality_commands::commands;
use quality_commands::exec::MirrorContents;

use crate::StageSpec;
use quality_commands::launch::ResolvedTool;
use quality_exec_schema::schema::{CleanReport, FILES};
use quality_finding::{FixApplicability, Suggestion};

use super::delegated::{Splice, Spliced, clippy_key, clippy_upstream_findings};
use super::{
    AppliedClippy, BTreeMap, BTreeSet, Invocation, MirrorFile, Path, PathBuf, RealBackend,
    RealTool, RunnerError, Scratch, cleaned, execution, missing_base, write_all,
};

const RUBOCOP_CRASH: &[&str] = &[
    "*An error occurred while * cop was inspecting *",
    "# error occurred:",
    "# errors occurred:",
];

const RUFF_LINT_SPEC: FixSpec = FixSpec {
    config: FixConfig::Optional,
    crash: &[],
    keep_exit_one: true,
    tool: "ruff",
};

const RUFF_FORMAT_SPEC: FixSpec = FixSpec {
    config: FixConfig::Optional,
    crash: &[],
    keep_exit_one: false,
    tool: "ruff",
};

const FIX_SPECS: &[FixSpec] = &[
    FixSpec {
        config: FixConfig::Buildifier,
        crash: &[],
        keep_exit_one: false,
        tool: "buildifier",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "taplo",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "tombi",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "google_java_format",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "ktfmt",
    },
    FixSpec {
        config: FixConfig::BiomeDir,
        crash: &[],
        keep_exit_one: false,
        tool: "biome",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "prettier",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "remark",
    },
    FixSpec {
        config: FixConfig::Required,
        crash: &[],
        keep_exit_one: true,
        tool: "eslint",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "scalafmt",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "csharpier",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "fantomas",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "buf",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "clang_format",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "gofumpt",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "qmlformat",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "cue",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "jsonnetfmt",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "latexindent",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "topiary",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "typstyle",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "dart",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "julia_format",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "zig_fmt",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "nixfmt",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "ormolu",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "bicep",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "opa",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "pkl",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "modfmt",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "terraform",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "gersemi",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "docstrfmt",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "mbake",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "stylua",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "yamlfmt",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "shfmt",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: RUBOCOP_CRASH,
        keep_exit_one: true,
        tool: "rubocop",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: true,
        tool: "djlint",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "psscriptanalyzer",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "deadnix",
    },
    FixSpec {
        config: FixConfig::None,
        crash: &[],
        keep_exit_one: false,
        tool: "keep_sorted",
    },
    FixSpec {
        config: FixConfig::Optional,
        crash: &[],
        keep_exit_one: false,
        tool: "typos",
    },
];

const SINGLE_FILE_FIXERS: &[&str] = &["opa", "latexindent", "bicep", "buf"];

enum FixConfig {
    BiomeDir,
    Buildifier,
    None,
    Optional,
    Required,
}

struct FixSpec {
    config: FixConfig,
    crash: &'static [&'static str],
    keep_exit_one: bool,
    tool: &'static str,
}

#[derive(Clone, Copy)]
pub(super) enum Route {
    AnsibleLint,
    Keep,
    MixFormat,
    Perltidy,
    Rewrite(fn(&Path, &[&Path]) -> Invocation),
    Rustfmt,
    Scalafix,
    Spec {
        format: bool,
        placeholders: &'static [&'static str],
    },
    Sqlfluff,
    SwiftFormat,
}

pub(super) enum Outcome {
    Failed(RunnerError),
    Fixed,
    Kept,
}

impl Route {
    const fn placeholder_extensions(self) -> &'static [&'static str] {
        match self {
            Self::Spec {
                placeholders,
                format: _format,
            } => placeholders,
            Self::Rustfmt => &["rs"],
            Self::Keep
            | Self::Scalafix
            | Self::AnsibleLint
            | Self::Sqlfluff
            | Self::SwiftFormat
            | Self::Perltidy
            | Self::MixFormat
            | Self::Rewrite(_) => &[],
        }
    }
}

struct SessionScratch {
    live: Vec<String>,
    placeholders: BTreeSet<String>,
    scratch: Scratch,
    tool_id: String,
}

impl SessionScratch {
    fn stage(
        &mut self,
        current: &BTreeMap<String, String>,
        targets: &[String],
    ) -> Result<(), RunnerError> {
        use core::mem;
        use std::fs;
        use std::io::ErrorKind;
        let mut mirrors = Vec::with_capacity(self.live.len() + targets.len());
        for path in mem::take(&mut self.live) {
            if targets.contains(&path) {
                continue;
            }
            if self.placeholders.contains(&path) {
                mirrors.push(MirrorFile {
                    mirror_rel: PathBuf::from(&path),
                    contents: MirrorContents::Bytes(Vec::new()),
                });
                continue;
            }
            let absolute = self.scratch.root().join(&path);
            match fs::remove_file(absolute) {
                Ok(()) => {}
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(err) => return Err(execution(&self.tool_id, format!("unstage {path}: {err}"))),
            }
        }
        for path in targets {
            let text = current
                .get(path)
                .ok_or_else(|| RunnerError::MissingFile { path: path.clone() })?;
            mirrors.push(MirrorFile {
                mirror_rel: PathBuf::from(path),
                contents: MirrorContents::Bytes(text.as_bytes().to_vec()),
            });
        }
        self.live = targets.to_vec();
        write_all(&self.scratch, &self.tool_id, &mirrors)
    }
}

pub(super) struct SplitGroup {
    pub files: Vec<String>,
    pub invocation: Invocation,
    pub merged: Option<(PathBuf, String)>,
}

pub(super) struct SplitFix {
    pub accept: Vec<i32>,
    pub batch_budget: usize,
    pub cell_sources: bool,
    pub clean_report: CleanReport,
    pub crash: Vec<String>,
    pub groups: Vec<SplitGroup>,
    pub invocation: Invocation,
    pub match_newlines: bool,
    pub outputs_only: bool,
    pub placeholders: Vec<String>,
    pub quiet_stderr: bool,
}

#[derive(Clone, Copy)]
pub(super) struct FixFiles<'fix> {
    pub batch: &'fix [&'fix Path],
    pub dirs: Option<&'fix str>,
    pub names: &'fix [String],
    pub staged: Option<&'fix [&'fix str]>,
}

struct FixCall<'call> {
    backend: &'call RealBackend,
    route: Route,
    tool: &'call RealTool,
    tool_id: &'call str,
}

pub(super) struct FixSession<'session> {
    backend: &'session RealBackend,
    capability: &'session str,
    known: &'session BTreeSet<String>,
    scratches: BTreeMap<usize, SessionScratch>,
    suggested: BTreeSet<String>,
}

impl<'session> FixSession<'session> {
    pub(super) fn close(self) -> Result<(), RunnerError> {
        let mut first = Ok(());
        for (_, session) in self.scratches {
            let closed = cleaned(&session.tool_id, session.scratch, ());
            if first.is_ok() {
                first = closed;
            }
        }
        first
    }

    pub(super) fn fix(
        &mut self,
        index: usize,
        stage: &StageSpec,
        current: &BTreeMap<String, String>,
        targets: &[String],
    ) -> Result<BTreeMap<String, String>, RunnerError> {
        let tool_id = stage.tool_id.as_str();
        let backend = self.backend;
        let tool = backend.tool(tool_id)?;
        if tool_id == "clippy" && self.capability != "typecheck" {
            return self.apply_clippy_suggestions(tool, current, targets);
        }
        let route = fix_route(tool_id, tool, self.capability)?;
        if matches!(route, Route::Keep) || targets.is_empty() {
            return targets
                .iter()
                .map(|path| Ok((path.clone(), text_of(current, path)?)))
                .collect();
        }
        if !self.scratches.contains_key(&index) {
            let created = self.open(tool_id, tool, route, stage)?;
            let _unused = self.scratches.insert(index, created);
        }
        let Some(session) = self.scratches.get_mut(&index) else {
            return Err(execution(tool_id, "fix scratch missing".to_owned()));
        };
        let mut absolute = Vec::with_capacity(targets.len());
        for path in targets {
            absolute.push(
                session
                    .scratch
                    .resolve(Path::new(path))
                    .map_err(|err| execution(tool_id, format!("scratch file: {err}")))?,
            );
        }
        let names: Vec<String> = stage
            .source_paths
            .iter()
            .chain(&session.placeholders)
            .map(|rel| {
                session
                    .scratch
                    .root()
                    .join(rel)
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        let refs: Vec<&Path> = absolute.iter().map(PathBuf::as_path).collect();
        if matches!(route, Route::Scalafix) {
            RealBackend::extract_scalafix_semanticdb(tool_id, tool, &session.scratch)?;
        }
        let batches = if SINGLE_FILE_FIXERS.contains(&tool_id) {
            refs.iter().map(|file| vec![*file]).collect()
        } else {
            commands::plan_invocation_batches(&refs, |batch| {
                let files = FixFiles {
                    batch,
                    dirs: None,
                    names: &[],
                    staged: None,
                };
                backend.fix_invocation(route, tool_id, tool, files, &session.scratch)
            })?
        };
        let call = FixCall {
            backend,
            route,
            tool,
            tool_id,
        };
        run_batches(&call, session, current, targets, batches, &names)
    }

    fn apply_clippy_suggestions(
        &mut self,
        tool: &RealTool,
        current: &BTreeMap<String, String>,
        targets: &[String],
    ) -> Result<BTreeMap<String, String>, RunnerError> {
        let pending: Vec<&str> = targets
            .iter()
            .filter(|path| !self.suggested.contains(*path))
            .map(String::as_str)
            .collect();
        let mut by_path: BTreeMap<String, Vec<(AppliedClippy, Suggestion)>> = BTreeMap::new();
        if !pending.is_empty() {
            for found in clippy_upstream_findings("clippy", tool, &pending)? {
                let key = clippy_key(&found);
                by_path.entry(found.file).or_default().extend(
                    found
                        .finding
                        .suggestions
                        .into_iter()
                        .map(|item| (key.clone(), item)),
                );
            }
        }
        let unsafe_fixes = self.backend.unsafe_fixes;
        let mut fixed = BTreeMap::new();
        for path in targets {
            let text = text_of(current, path)?;
            let next = match by_path.remove(path) {
                Some(suggestions) => {
                    let (next, applied, edits) =
                        splice_suggestions(&text, suggestions, unsafe_fixes);
                    let mut record = self.backend.clippy_fixes.borrow_mut();
                    record.applied.extend(applied);
                    if !edits.is_empty() {
                        let _unused = record.spliced.insert(
                            path.clone(),
                            Spliced {
                                after: next.clone(),
                                before: text,
                                edits,
                            },
                        );
                    }
                    next
                }
                None => text,
            };
            if pending.contains(&path.as_str()) {
                let _unused = self.suggested.insert(path.clone());
            }
            let _unused = fixed.insert(path.clone(), next);
        }
        Ok(fixed)
    }

    pub(super) const fn new(
        backend: &'session RealBackend,
        capability: &'session str,
        known: &'session BTreeSet<String>,
    ) -> Self {
        Self {
            backend,
            capability,
            known,
            scratches: BTreeMap::new(),
            suggested: BTreeSet::new(),
        }
    }

    fn open(
        &self,
        tool_id: &str,
        tool: &RealTool,
        route: Route,
        stage: &StageSpec,
    ) -> Result<SessionScratch, RunnerError> {
        let scratch = self.backend.fresh_scratch(tool_id)?;
        let mut candidates = self.known.clone();
        candidates.extend(stage.source_paths.iter().cloned());
        let placeholders: BTreeSet<String> =
            placeholders_except(&[], &candidates, route.placeholder_extensions())
                .into_keys()
                .collect();
        let mut mirrors: Vec<MirrorFile> = placeholders
            .iter()
            .map(|path| MirrorFile {
                mirror_rel: PathBuf::from(path),
                contents: MirrorContents::Bytes(Vec::new()),
            })
            .collect();
        let reserved: Vec<MirrorFile> = stage
            .source_paths
            .iter()
            .map(|path| MirrorFile {
                mirror_rel: PathBuf::from(path),
                contents: MirrorContents::Bytes(Vec::new()),
            })
            .chain(mirrors.iter().cloned())
            .collect();
        mirrors.extend(RealBackend::mirror_tool_files(
            tool_id,
            tool,
            &reserved,
            scratch.root(),
        ));
        write_all(&scratch, tool_id, &mirrors)?;
        Ok(SessionScratch {
            live: Vec::new(),
            placeholders,
            scratch,
            tool_id: tool_id.to_owned(),
        })
    }
}

impl RealBackend {
    fn ansible_fix_invocation(
        &self,
        tool_id: &str,
        tool: &RealTool,
        refs: &[&Path],
        scratch: &Scratch,
    ) -> Result<Invocation, RunnerError> {
        let config = Self::config_abs(tool_id, tool, scratch)?;
        let collections = Self::ansible_collection_dirs(tool_id, tool, scratch)?;
        let collection_refs: Vec<&Path> = collections.iter().map(PathBuf::as_path).collect();
        let context = commands::AnsibleLintContext {
            config: config.as_deref(),
            collections: &collection_refs,
            project_dir: scratch.root(),
        };
        Ok(commands::ansible_lint_fix(
            &tool.binary,
            refs,
            &context,
            self.unsafe_fixes,
        ))
    }

    #[cfg(test)]
    pub(crate) fn apply_fix(
        &self,
        tool_id: &str,
        path: &str,
        text: &str,
        capability: &str,
    ) -> Result<String, RunnerError> {
        self.apply_fix_in_context(tool_id, path, text, capability, &BTreeSet::new())
    }

    #[cfg(test)]
    pub(crate) fn apply_fix_in_context(
        &self,
        tool_id: &str,
        path: &str,
        text: &str,
        capability: &str,
        known: &BTreeSet<String>,
    ) -> Result<String, RunnerError> {
        let stage = StageSpec {
            class_ids: Vec::new(),
            source_paths: vec![path.to_owned()],
            tool_id: tool_id.to_owned(),
        };
        let current = BTreeMap::from([(path.to_owned(), text.to_owned())]);
        let mut session = FixSession::new(self, capability, known);
        let mut fixed = session.fix(0, &stage, &current, &stage.source_paths)?;
        session.close()?;
        fixed.remove(path).ok_or_else(|| RunnerError::MissingFile {
            path: path.to_owned(),
        })
    }

    fn build_fix_invocation(
        &self,
        spec: &FixSpec,
        tool_id: &str,
        tool: &RealTool,
        files: FixFiles<'_>,
        scratch: &Scratch,
        format: bool,
    ) -> Result<Invocation, RunnerError> {
        let refs = files.batch;
        match spec.config {
            FixConfig::Buildifier => {
                let cwd_rel = Self::cwd_rel(tool_id, tool.config_rel.as_deref());
                Ok(commands::buildifier_fix(
                    &tool.binary,
                    refs,
                    tool.config_rel.as_ref().map(|_| cwd_rel.as_str()),
                ))
            }
            FixConfig::BiomeDir => {
                let config_dir = Self::biome_config_dir(tool, scratch)?;
                let mut invocation = if format {
                    commands::biome_format_fix(&tool.binary, refs, &config_dir)
                } else {
                    commands::biome_lint_fix(&tool.binary, refs, &config_dir, self.unsafe_fixes)
                };
                invocation.cwd_rel = Self::cwd_rel(tool_id, tool.config_rel.as_deref());
                Ok(invocation)
            }
            FixConfig::Required => {
                let config = Self::config_abs(tool_id, tool, scratch)?;
                let Some(cfg) = config.as_deref() else {
                    return Err(missing_base(tool_id));
                };
                match tool_id {
                    "eslint" => {
                        let launch = ResolvedTool::direct(tool_id, &tool.binary);
                        commands::eslint_fix(&launch, refs, cfg)
                            .map_err(|err| execution(tool_id, err.to_string()))
                    }
                    _ => Err(execution(
                        tool_id,
                        format!("unsupported real tool: {tool_id}"),
                    )),
                }
            }
            FixConfig::Optional => {
                let config = Self::config_abs(tool_id, tool, scratch)?;
                self.optional_fix_invocation(
                    tool_id,
                    tool,
                    files,
                    scratch,
                    config.as_deref(),
                    format,
                )
            }
            FixConfig::None => Self::plain_fix_invocation(tool_id, tool, refs, scratch),
        }
    }

    fn fix_invocation(
        &self,
        route: Route,
        tool_id: &str,
        tool: &RealTool,
        files: FixFiles<'_>,
        scratch: &Scratch,
    ) -> Result<Invocation, RunnerError> {
        let refs = files.batch;
        match route {
            Route::Keep => Err(execution(tool_id, format!("{tool_id} has no fixer"))),
            Route::Spec { format, .. } => {
                let Some(spec) = fix_spec(tool_id, format) else {
                    return Err(execution(
                        tool_id,
                        format!("unsupported real tool: {tool_id}"),
                    ));
                };
                self.build_fix_invocation(spec, tool_id, tool, files, scratch, format)
            }
            Route::Rustfmt => Self::rustfmt_fix_invocation(tool, refs, scratch),
            Route::Scalafix => {
                let Some(config) = Self::config_abs(tool_id, tool, scratch)? else {
                    return Err(missing_base(tool_id));
                };
                let staged = files
                    .staged
                    .map_or_else(|| super::staging::staged_names(tool), <[&str]>::to_vec);
                let classpath =
                    super::staging::scalafix_classpath(&staged, scratch.root()).classpath;
                let jars: Vec<&Path> = classpath.iter().map(PathBuf::as_path).collect();
                let context = commands::ScalafixContext {
                    config: &config,
                    sourceroot: scratch.root(),
                    classpath: &jars,
                };
                commands::scalafix_fix(&tool.binary, refs, &context)
                    .map_err(|err| execution(tool_id, err.to_string()))
            }
            Route::AnsibleLint => self.ansible_fix_invocation(tool_id, tool, refs, scratch),
            Route::Sqlfluff => {
                let Some(config) = Self::config_abs(tool_id, tool, scratch)? else {
                    return Err(missing_base(tool_id));
                };
                Ok(commands::sqlfluff_format_fix(
                    &tool.binary,
                    refs,
                    &config,
                    "ansi",
                ))
            }
            Route::SwiftFormat => {
                let config = Self::config_abs(tool_id, tool, scratch)?;
                Ok(commands::swift_format_fix(
                    &tool.binary,
                    refs,
                    config.as_deref(),
                ))
            }
            Route::MixFormat => {
                let config = Self::config_abs(tool_id, tool, scratch)?;
                Ok(commands::mix_format_fix(
                    &tool.binary,
                    refs,
                    config.as_deref(),
                ))
            }
            Route::Perltidy => {
                let config = Self::config_abs(tool_id, tool, scratch)?;
                Ok(commands::perltidy_fix(
                    &tool.binary,
                    refs,
                    config.as_deref(),
                ))
            }
            Route::Rewrite(fix) => Ok(fix(&tool.binary, refs)),
        }
    }

    fn optional_fix_invocation(
        &self,
        tool_id: &str,
        tool: &RealTool,
        files: FixFiles<'_>,
        scratch: &Scratch,
        config: Option<&Path>,
        format: bool,
    ) -> Result<Invocation, RunnerError> {
        let refs = files.batch;
        match tool_id {
            "taplo" => Ok(commands::taplo_format(&tool.binary, refs, config, false)),
            "tombi" => Ok(commands::tombi_fix(
                &tool.binary,
                refs,
                &Self::cwd_rel(tool_id, tool.config_rel.as_deref()),
            )),
            "ruff" => {
                let cwd_rel = Self::cwd_rel(tool_id, tool.config_rel.as_deref());
                Ok(if format {
                    commands::ruff_format_fix(&tool.binary, refs, config, files.dirs, &cwd_rel)
                } else {
                    commands::ruff_fix(
                        &tool.binary,
                        refs,
                        config,
                        files.dirs,
                        &cwd_rel,
                        self.unsafe_fixes,
                    )
                })
            }
            "typos" => Ok(commands::typos_fix(&tool.binary, refs, config)),
            "scalafmt" => Ok(commands::scalafmt_fix(&tool.binary, refs, config)),
            "latexindent" => match refs {
                &[file] => Ok(commands::latexindent_fix(
                    &tool.binary,
                    file,
                    &Self::latexindent_cruft(scratch.root()),
                    config,
                )),
                _ => Err(execution(
                    tool_id,
                    "latexindent fixes one file at a time".to_owned(),
                )),
            },
            "gersemi" => match config {
                Some(config) => Ok(commands::gersemi_fix(&tool.binary, refs, config)),
                None => Err(execution(tool_id, "gersemi needs a config path".to_owned())),
            },
            _ => self.optional_fix_more(tool_id, tool, refs, config, format),
        }
    }

    fn optional_fix_more(
        &self,
        tool_id: &str,
        tool: &RealTool,
        refs: &[&Path],
        config: Option<&Path>,
        format: bool,
    ) -> Result<Invocation, RunnerError> {
        match tool_id {
            "docstrfmt" => match config {
                Some(config) => Ok(commands::docstrfmt_fix(&tool.binary, refs, config)),
                None => Err(execution(
                    tool_id,
                    "docstrfmt needs a config path".to_owned(),
                )),
            },
            "mbake" => match config {
                Some(config) => Ok(commands::mbake_fix(&tool.binary, refs, config)),
                None => Err(execution(tool_id, "mbake needs a config path".to_owned())),
            },
            "stylua" => Ok(commands::stylua_fix(&tool.binary, refs, config)),
            "yamlfmt" => Ok(commands::yamlfmt_fix(
                &tool.binary,
                refs,
                config,
                super::yamlfmt_document_start(tool),
            )),
            "djlint" => Ok(commands::djlint_format_fix(&tool.binary, refs, config)),
            "psscriptanalyzer" => Ok(commands::psscriptanalyzer_format_fix(
                &tool.binary,
                refs,
                config,
            )),
            "rubocop" => Ok(if format {
                commands::rubocop_format_fix(&tool.binary, refs, config)
            } else {
                commands::rubocop_lint_fix(&tool.binary, refs, config, self.unsafe_fixes)
            }),
            "csharpier" => Ok(commands::csharpier_fix(&tool.binary, refs, config)),
            "qmlformat" => Ok(commands::qmlformat_fix(&tool.binary, refs, config)),
            "prettier" => {
                let launch = ResolvedTool::direct(tool_id, &tool.binary);
                commands::prettier_fix(&launch, refs, config)
                    .map_err(|err| execution(tool_id, err.to_string()))
            }
            "remark" => {
                let launch = ResolvedTool::direct(tool_id, &tool.binary);
                commands::remark_fix(&launch, refs, config)
                    .map_err(|err| execution(tool_id, err.to_string()))
            }
            "clang_format" => Ok(commands::clang_format_fix(&tool.binary, refs, config)),
            _ => Err(execution(
                tool_id,
                format!("unsupported real tool: {tool_id}"),
            )),
        }
    }

    fn plain_fix_invocation(
        tool_id: &str,
        tool: &RealTool,
        refs: &[&Path],
        scratch: &Scratch,
    ) -> Result<Invocation, RunnerError> {
        match tool_id {
            "google_java_format" => Ok(commands::google_java_format_fix(&tool.binary, refs)),
            "ktfmt" => Ok(commands::ktfmt_fix(&tool.binary, refs)),
            "fantomas" => Ok(commands::fantomas_fix(&tool.binary, refs)),
            "bicep" => match refs {
                &[file] => Ok(commands::bicep_format_fix(&tool.binary, file)),
                _ => Err(execution(
                    tool_id,
                    "bicep fixes one file at a time".to_owned(),
                )),
            },
            "buf" => Ok(commands::buf_format_fix(&tool.binary, refs, scratch.root())),
            "gofumpt" => Ok(commands::gofumpt_fix(
                &tool.binary,
                refs,
                Self::gofumpt_lang(tool)?,
            )),
            "cue" => Ok(commands::cue_fix(&tool.binary, refs)),
            "jsonnetfmt" => Ok(commands::jsonnetfmt_fix(&tool.binary, refs)),
            "nixfmt" => Ok(commands::nixfmt_fix(&tool.binary, refs)),
            "ormolu" => Ok(commands::ormolu_fix(&tool.binary, refs)),
            "topiary" => Ok(commands::topiary_fix(&tool.binary, refs)),
            "typstyle" => Ok(commands::typstyle_fix(&tool.binary, refs)),
            "opa" => match refs {
                &[file] => Ok(commands::opa_fmt_fix(&tool.binary, file)),
                _ => Err(execution(
                    tool_id,
                    "opa fixes one file at a time".to_owned(),
                )),
            },
            "pkl" => Ok(commands::pkl_fix(&tool.binary, refs)),
            "dart" => Ok(commands::dart_format_fix(&tool.binary, refs)),
            "julia_format" => Ok(commands::julia_format_fix(&tool.binary, refs)),
            "zig_fmt" => Ok(commands::zig_fmt_fix(&tool.binary, refs)),
            "modfmt" => Ok(commands::modfmt_fix(&tool.binary, refs)),
            "terraform" => Ok(commands::terraform_fix(&tool.binary, refs)),
            "shfmt" => Ok(commands::shfmt_fix(&tool.binary, refs)),
            "keep_sorted" => Ok(commands::keep_sorted_fix(&tool.binary, refs)),
            "deadnix" => Ok(commands::deadnix_fix(&tool.binary, refs)),
            _ => Err(execution(
                tool_id,
                format!("unsupported real tool: {tool_id}"),
            )),
        }
    }

    pub(super) fn reread_fixed(tool_id: &str, absolute: &Path) -> Result<String, RunnerError> {
        use std::fs;
        let fixed = fs::read(absolute)
            .map_err(|err| execution(tool_id, format!("re-read fixed file: {err}")))?;
        String::from_utf8(fixed).map_err(|err| RunnerError::ToolOutput {
            detail: format!("fixed file is not UTF-8: {err}"),
            tool_id: tool_id.to_owned(),
        })
    }

    pub(super) fn settle(
        tool_id: &str,
        path: &str,
        before: &str,
        fixed: String,
    ) -> Result<String, RunnerError> {
        if keeps_source_newlines(tool_id) && !before.contains('\r') {
            return Ok(fixed.replace("\r\n", "\n"));
        }
        if !super::has_extension(path, "ipynb") {
            return Ok(fixed);
        }
        if tool_id == "notebook_outputs" {
            let want = quality_notebook::strip_outputs(before)
                .map_err(|err| execution(tool_id, format!("{path}: {err}")))?;
            if fixed != want {
                return Err(execution(
                    tool_id,
                    format!("{path}: rewrite changed more than outputs and execution counts"),
                ));
            }
            return Ok(fixed);
        }
        if !splices_cells(tool_id) {
            return Err(execution(
                tool_id,
                format!("{path}: only ruff may rewrite a notebook"),
            ));
        }
        quality_notebook::splice_sources(before, &fixed)
            .map_err(|err| execution(tool_id, format!("{path}: {err}")))
    }

    fn spawn_fix(
        &self,
        route: Route,
        tool_id: &str,
        tool: &RealTool,
        files: FixFiles<'_>,
        scratch: &Scratch,
        names: &[String],
    ) -> Result<Outcome, RunnerError> {
        let run = || {
            let invocation = self.fix_invocation(route, tool_id, tool, files, scratch)?;
            self.run(tool_id, tool, &invocation, scratch)
        };
        Ok(match route {
            Route::Sqlfluff => self.spawn_sqlfluff_fix(tool_id, tool, files.batch, scratch)?,
            Route::Keep => {
                let _unused = run()?;
                Outcome::Kept
            }
            Route::Spec { format, .. } => {
                let out = run()?;
                let crash = fix_spec(tool_id, format)
                    .and_then(|spec| quality_exec_schema::crash_line(spec.crash, &out.stderr));
                let keep_exit_one =
                    fix_spec(tool_id, format).is_some_and(|spec| spec.keep_exit_one);
                if let Some(crash) = crash {
                    Outcome::Failed(execution(tool_id, format!("cop crashed: {crash}")))
                } else if out.code != Some(0) && !(keep_exit_one && out.code == Some(1)) {
                    Outcome::Kept
                } else {
                    Outcome::Fixed
                }
            }
            Route::Rustfmt => super::rustfmt::fix_outcome(scratch.root(), names, &run()?),
            Route::Scalafix => {
                if matches!(run()?.code, Some(0 | 64)) {
                    Outcome::Fixed
                } else {
                    Outcome::Kept
                }
            }
            Route::AnsibleLint => {
                if matches!(run()?.code, Some(0 | 2 | 8)) {
                    Outcome::Fixed
                } else {
                    Outcome::Kept
                }
            }
            Route::Rewrite(_) if tool_id == "notebook_outputs" => {
                let out = run()?;
                if out.code == Some(0) {
                    Outcome::Fixed
                } else {
                    Outcome::Failed(execution(
                        tool_id,
                        format!(
                            "quality_notebook exited {:?}: {}",
                            out.code,
                            String::from_utf8_lossy(&out.stderr).trim()
                        ),
                    ))
                }
            }
            Route::SwiftFormat | Route::Perltidy => {
                if run()?.code == Some(0) {
                    Outcome::Fixed
                } else {
                    Outcome::Kept
                }
            }
            Route::Rewrite(_) | Route::MixFormat => {
                let out = run()?;
                if out.code == Some(0) && out.stderr.is_empty() {
                    Outcome::Fixed
                } else {
                    Outcome::Kept
                }
            }
        })
    }

    fn spawn_sqlfluff_fix(
        &self,
        tool_id: &str,
        tool: &RealTool,
        refs: &[&Path],
        scratch: &Scratch,
    ) -> Result<Outcome, RunnerError> {
        use quality_preflight::sqlfluff_preflight;
        use std::fs;
        let Some(config) = Self::config_abs(tool_id, tool, scratch)? else {
            return Err(missing_base(tool_id));
        };
        let runs = super::sqlfluff::plan_sqlfluff(tool_id, tool, scratch, &config, refs)?;
        for file in refs {
            if let Ok(text) = fs::read_to_string(file) {
                sqlfluff_preflight::check_inline_config(&text)
                    .map_err(|err| execution(tool_id, format!("{err} (in {})", file.display())))?;
            }
        }
        let mut fixed = true;
        for run in &runs {
            let files: Vec<&Path> = run.files.iter().map(PathBuf::as_path).collect();
            let invocation =
                commands::sqlfluff_format_fix(&tool.binary, &files, &run.config, run.dialect);
            let out = self.run(tool_id, tool, &invocation, scratch)?;
            fixed &= matches!(out.code, Some(0i32 | 1i32));
        }
        Ok(if fixed { Outcome::Fixed } else { Outcome::Kept })
    }
}

#[cfg(test)]
pub(super) fn placeholders(
    path: &str,
    known: &BTreeSet<String>,
    extensions: &[&str],
) -> BTreeMap<String, String> {
    placeholders_except(&[path.to_owned()], known, extensions)
}

fn placeholders_except(
    staged: &[String],
    known: &BTreeSet<String>,
    extensions: &[&str],
) -> BTreeMap<String, String> {
    known
        .iter()
        .filter(|candidate| !staged.contains(candidate))
        .filter(|candidate| {
            Path::new(candidate.as_str())
                .extension()
                .and_then(OsStr::to_str)
                .is_some_and(|ext| extensions.contains(&ext))
        })
        .map(|candidate| (candidate.clone(), String::new()))
        .collect()
}

fn splice_suggestions(
    text: &str,
    mut suggestions: Vec<(AppliedClippy, Suggestion)>,
    unsafe_fixes: bool,
) -> (String, BTreeSet<AppliedClippy>, Vec<Splice>) {
    suggestions.sort_by_key(|(_, item)| (item.start, item.end));
    let mut skipped: BTreeSet<AppliedClippy> = BTreeSet::new();
    let mut spliced: BTreeSet<AppliedClippy> = BTreeSet::new();
    let mut edits = Vec::new();
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let mut last: Option<Suggestion> = None;
    for (key, item) in suggestions {
        if !unsafe_fixes && item.applicability != FixApplicability::Safe {
            let _unused = skipped.insert(key);
            continue;
        }
        if last.as_ref() == Some(&item) {
            let _unused = spliced.insert(key);
            continue;
        }
        let (Ok(start), Ok(end)) = (usize::try_from(item.start), usize::try_from(item.end)) else {
            let _unused = skipped.insert(key);
            continue;
        };
        let Ok(replacement) = core::str::from_utf8(&item.replacement) else {
            let _unused = skipped.insert(key);
            continue;
        };
        if start < cursor || text.get(start..end).is_none() {
            let _unused = skipped.insert(key);
            continue;
        }
        out.push_str(text.get(cursor..start).unwrap_or_default());
        out.push_str(replacement);
        edits.push(Splice {
            end,
            replacement: replacement.len(),
            start,
        });
        cursor = end;
        let _unused = spliced.insert(key);
        last = Some(item);
    }
    out.push_str(text.get(cursor..).unwrap_or_default());
    let applied = spliced.difference(&skipped).cloned().collect();
    (out, applied, edits)
}

fn fix_spec(tool_id: &str, format: bool) -> Option<&'static FixSpec> {
    if tool_id == "ruff" {
        return Some(if format {
            &RUFF_FORMAT_SPEC
        } else {
            &RUFF_LINT_SPEC
        });
    }
    FIX_SPECS.iter().find(|spec| spec.tool == tool_id)
}

fn keeps_unchanged(tool_id: &str) -> bool {
    matches!(
        tool_id,
        "vale"
            | "markdown_check"
            | "rustc"
            | "ty"
            | "pydoclint"
            | "clippy"
            | "roslyn"
            | "csc"
            | "fsc"
            | "fsharplint"
            | "fortitude"
            | "dscanner"
            | "pkl_lsp"
            | "perlcritic"
            | "jsonnet_lint"
            | "pmd"
            | "spotbugs"
            | "qmllint"
            | "clang_tidy"
            | "staticcheck"
            | "govet"
            | "gplint"
            | "errcheck"
            | "stylelint"
            | "yamllint"
            | "shellcheck"
            | "hadolint"
            | "hlint"
            | "redocly"
            | "kubeconform"
            | "helm"
            | "capnp"
            | "checkmake"
            | "flatc"
            | "tflint"
            | "cfn_lint"
            | "chktex"
            | "cmakelint"
            | "credo"
            | "dialyzer"
            | "elvis"
            | "elixirc"
            | "erlc"
            | "gotype"
            | "jet"
            | "julialint"
            | "luals"
            | "phpcs"
            | "phpstan"
            | "regal"
            | "sorbet"
            | "tsc"
            | "javac"
            | "kotlinc"
            | "scalac"
            | "flang"
            | "ghc"
            | "ldc"
            | "ocaml"
            | "swiftc"
            | "zig"
            | "zig_ast_check"
            | "swift_lint"
            | "swiftlint"
            | "xml_check"
            | "selene"
            | "zanuda"
            | "thrift"
            | "avro_tools"
            | "asciidoctor"
            | "tinymist"
            | "detekt"
            | "lychee"
            | "actionlint"
            | "zizmor"
            | "trivy_config"
            | "trivy_image_config"
            | "container_structure_test"
            | "weeder"
    )
}

fn fix_route(tool_id: &str, tool: &RealTool, capability: &str) -> Result<Route, RunnerError> {
    if capability == "typecheck" {
        return Ok(Route::Keep);
    }
    let spec = |format: bool| -> Result<Route, RunnerError> {
        match fix_spec(tool_id, format) {
            Some(_) => Ok(Route::Spec {
                format,
                placeholders: &[],
            }),
            None => Err(execution(
                tool_id,
                format!("unsupported real tool: {tool_id}"),
            )),
        }
    };
    match tool_id {
        _ if keeps_unchanged(tool_id) => Ok(Route::Keep),
        "graphql_eslint" => match tool.config_rel {
            Some(_) => Ok(Route::Keep),
            None => Err(missing_base(tool_id)),
        },
        "rubocop" | "biome" => spec(capability == "format"),
        "bicep" | "buf" | "djlint" | "psscriptanalyzer" | "prettier" | "remark" | "opa" => {
            if capability == "format" {
                spec(true)
            } else {
                Ok(Route::Keep)
            }
        }
        "dart" => {
            if capability == "format" {
                spec(false)
            } else {
                Ok(Route::Keep)
            }
        }
        "rustfmt" => Ok(Route::Rustfmt),
        "notebook_outputs" => Ok(Route::Rewrite(commands::notebook_outputs_fix)),
        "ruff" => Ok(Route::Spec {
            format: capability == "format",
            placeholders: &["py", "pyi"],
        }),
        "sqlfluff" if capability != "format" => Ok(Route::Keep),
        "sqlfluff" => Ok(Route::Sqlfluff),
        "scalafix" => Ok(Route::Scalafix),
        "ansible_lint" => Ok(Route::AnsibleLint),
        "erlfmt" => Ok(Route::Rewrite(commands::erlfmt_fix)),
        "perltidy" => Ok(Route::Perltidy),
        "swift_format" => Ok(Route::SwiftFormat),
        "mix_format" => Ok(Route::MixFormat),
        "keep_sorted" => {
            if tool.upstream_diagnostics.is_empty() {
                spec(false)
            } else {
                Ok(Route::Keep)
            }
        }
        _ => spec(false),
    }
}

pub(super) fn splices_cells(tool_id: &str) -> bool {
    tool_id == "ruff"
}

fn run_batches(
    call: &FixCall<'_>,
    session: &mut SessionScratch,
    current: &BTreeMap<String, String>,
    targets: &[String],
    batches: Vec<Vec<&Path>>,
    names: &[String],
) -> Result<BTreeMap<String, String>, RunnerError> {
    use core::slice;
    let FixCall {
        backend,
        route,
        tool,
        tool_id,
    } = *call;
    let mut fixed = BTreeMap::new();
    let mut offset = 0;
    for batch in batches {
        let Some(batch_targets) = targets.get(offset..offset + batch.len()) else {
            return Err(execution(tool_id, "fix batch out of range".to_owned()));
        };
        offset += batch.len();
        session.stage(current, batch_targets)?;
        let files = FixFiles {
            batch: &batch,
            dirs: None,
            names: &[],
            staged: None,
        };
        let outcome = backend.spawn_fix(route, tool_id, tool, files, &session.scratch, names)?;
        match outcome {
            Outcome::Fixed => {
                for (path, file) in batch_targets.iter().zip(&batch) {
                    let reread = RealBackend::reread_fixed(tool_id, file)?;
                    let before = text_of(current, path)?;
                    let _unused = fixed.insert(
                        path.clone(),
                        RealBackend::settle(tool_id, path, &before, reread)?,
                    );
                }
            }
            Outcome::Kept if batch.len() == 1 => {
                for path in batch_targets {
                    let _unused = fixed.insert(path.clone(), text_of(current, path)?);
                }
            }
            Outcome::Failed(err) if batch.len() == 1 => return Err(err),
            Outcome::Kept | Outcome::Failed(_) => {
                for (path, file) in batch_targets.iter().zip(&batch) {
                    session.stage(current, slice::from_ref(path))?;
                    let alone = [*file];
                    let text = match backend.spawn_fix(
                        route,
                        tool_id,
                        tool,
                        FixFiles {
                            batch: &alone,
                            dirs: None,
                            names: &[],
                            staged: None,
                        },
                        &session.scratch,
                        names,
                    )? {
                        Outcome::Fixed => {
                            let reread = RealBackend::reread_fixed(tool_id, file)?;
                            RealBackend::settle(tool_id, path, &text_of(current, path)?, reread)?
                        }
                        Outcome::Kept => text_of(current, path)?,
                        Outcome::Failed(err) => return Err(err),
                    };
                    let _unused = fixed.insert(path.clone(), text);
                }
            }
        }
    }
    Ok(fixed)
}

pub(super) fn keeps_source_newlines(tool_id: &str) -> bool {
    tool_id == "latexindent"
}

fn sqlfluff_split_fix(
    tool_id: &str,
    tool: &RealTool,
    names: &[String],
    scratch: &Scratch,
) -> Result<Option<SplitFix>, RunnerError> {
    let Some(config) = RealBackend::config_abs(tool_id, tool, scratch)? else {
        return Err(missing_base(tool_id));
    };
    let staged: Vec<PathBuf> = names
        .iter()
        .map(|name| super::explicit_steps::staged_path(scratch.root(), name))
        .collect();
    let refs: Vec<&Path> = staged.iter().map(PathBuf::as_path).collect();
    let runs = super::sqlfluff::plan_sqlfluff(tool_id, tool, scratch, &config, &refs)?;
    let mut groups = Vec::with_capacity(runs.len());
    for run in runs {
        let mut taken = Vec::with_capacity(run.files.len());
        for file in &run.files {
            let rel = file.strip_prefix(scratch.root()).map_err(|err| {
                execution(
                    tool_id,
                    format!("{} is outside the scratch: {err}", file.display()),
                )
            })?;
            taken.push(rel.to_string_lossy().replace('\\', "/"));
        }
        groups.push(SplitGroup {
            files: taken,
            invocation: commands::sqlfluff_format_fix(
                &tool.binary,
                &[Path::new(FILES)],
                &run.config,
                run.dialect,
            ),
            merged: run.merged.map(|text| (run.config.clone(), text)),
        });
    }
    let Some(first) = groups.first() else {
        return Ok(None);
    };
    let invocation = first.invocation.clone();
    let batch_budget = invocation
        .argv
        .first()
        .map_or(0, |program| commands::argv_budget(program));
    Ok(Some(SplitFix {
        accept: vec![0i32, 1i32],
        batch_budget,
        cell_sources: false,
        clean_report: CleanReport::None,
        crash: Vec::new(),
        groups,
        invocation,
        match_newlines: false,
        outputs_only: false,
        placeholders: Vec::new(),
        quiet_stderr: false,
    }))
}

fn clean_report(tool_id: &str, capability: &str) -> CleanReport {
    match (tool_id, capability) {
        ("eslint", _) => CleanReport::MessageList,
        ("buildifier", _) | ("psscriptanalyzer", "format") => CleanReport::FileStates,
        ("keep_sorted" | "typos", "lint") | ("clang_format" | "rustfmt" | "taplo", "format") => {
            CleanReport::Blank
        }
        _ => CleanReport::None,
    }
}

pub(super) fn split_fix(
    backend: &RealBackend,
    tool_id: &str,
    tool: &RealTool,
    capability: &str,
    files: FixFiles<'_>,
    known: &BTreeSet<String>,
    scratch: &Scratch,
) -> Result<Option<SplitFix>, RunnerError> {
    let route = fix_route(tool_id, tool, capability)?;
    let (accept, crash, extensions, quiet_stderr) = match route {
        Route::Keep => return Ok(None),
        Route::Rustfmt => (vec![0i32], &[][..], route.placeholder_extensions(), false),
        Route::Rewrite(_) if tool_id == "notebook_outputs" => {
            (vec![0i32], &[][..], route.placeholder_extensions(), false)
        }
        Route::Spec {
            format,
            placeholders,
        } => match fix_spec(tool_id, format) {
            Some(spec) if spec.keep_exit_one => (vec![0i32, 1i32], spec.crash, placeholders, false),
            Some(spec) => (vec![0i32], spec.crash, placeholders, false),
            None => {
                return Err(execution(
                    tool_id,
                    format!("{tool_id} fixes have no split plan"),
                ));
            }
        },
        Route::Scalafix => (vec![0i32, 64i32], &[][..], &[][..], false),
        Route::AnsibleLint => (vec![0i32, 2i32, 8i32], &[][..], &[][..], false),
        Route::SwiftFormat | Route::Perltidy => (vec![0i32], &[][..], &[][..], false),
        Route::MixFormat | Route::Rewrite(_) => (vec![0i32], &[][..], &[][..], true),
        Route::Sqlfluff => return sqlfluff_split_fix(tool_id, tool, files.names, scratch),
    };
    let invocation = backend.fix_invocation(route, tool_id, tool, files, scratch)?;
    let batch_budget = if SINGLE_FILE_FIXERS.contains(&tool_id) {
        0
    } else {
        invocation
            .argv
            .first()
            .map_or(0, |program| commands::argv_budget(program))
    };
    Ok(Some(SplitFix {
        accept,
        batch_budget,
        cell_sources: splices_cells(tool_id),
        clean_report: clean_report(tool_id, capability),
        crash: crash.iter().map(|&line| line.to_owned()).collect(),
        groups: Vec::new(),
        invocation,
        match_newlines: keeps_source_newlines(tool_id),
        outputs_only: tool_id == "notebook_outputs",
        placeholders: placeholders_except(&[], known, extensions)
            .into_keys()
            .collect(),
        quiet_stderr,
    }))
}

fn text_of(current: &BTreeMap<String, String>, path: &String) -> Result<String, RunnerError> {
    current
        .get(path)
        .cloned()
        .ok_or_else(|| RunnerError::MissingFile { path: path.clone() })
}
