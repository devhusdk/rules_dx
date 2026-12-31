use std::ffi::OsStr;

use quality_commands::commands;

use quality_commands::launch::{LaunchError, ResolvedTool};
use quality_exec_schema::schema::{CleanReport, FILES};

use super::split::CheckInput;
use super::web::eslint_config;
use super::{
    BTreeSet, Invocation, Path, PathBuf, RealBackend, RunnerError, execution, missing_base,
};

const TAPLO_CRASH: &[&str] = &["*load_config: invalid configuration file*"];

const RUBOCOP_CRASH: &[&str] = &[
    "*An error occurred while * cop was inspecting *",
    "# error occurred:",
    "# errors occurred:",
];

const RUFF_FORMAT: FixSpec = FixSpec::custom("ruff", ruff).placeholders(&["py", "pyi"]);

const RUFF_LINT: FixSpec = RUFF_FORMAT.accept(&[0i32, 1i32]);

const FIX_SPECS: &[FixSpec] = &[
    FixSpec::custom("ansible_lint", ansible_lint).accept(&[0i32, 2i32, 8i32]),
    FixSpec::custom("bicep", |fix| {
        Ok(commands::bicep_format_fix(
            &fix.check.tool.binary,
            Path::new(FILES),
        ))
    })
    .format_only()
    .single_file(),
    FixSpec::custom("biome", biome),
    FixSpec::custom("buf", |fix| {
        let check = fix.check;
        Ok(commands::buf_format_fix(
            &check.tool.binary,
            check.refs,
            check.scratch_root,
        ))
    })
    .format_only()
    .single_file(),
    FixSpec::custom("buildifier", |fix| {
        let CheckInput { refs, tool, .. } = *fix.check;
        let config_dir = tool
            .config_rel
            .as_deref()
            .map(|rel| RealBackend::cwd_rel("buildifier", Some(rel)));
        Ok(commands::buildifier_fix(
            &tool.binary,
            refs,
            config_dir.as_deref(),
        ))
    }),
    FixSpec::optional("clang_format", commands::clang_format_fix),
    FixSpec::optional("csharpier", commands::csharpier_fix),
    FixSpec::plain("cue", commands::cue_fix),
    FixSpec::plain("dart", commands::dart_format_fix).format_only(),
    FixSpec::plain("deadnix", commands::deadnix_fix),
    FixSpec::optional("djlint", commands::djlint_format_fix)
        .accept(&[0i32, 1i32])
        .format_only(),
    FixSpec::required("docstrfmt", commands::docstrfmt_fix).accept(&[0i32, 1i32]),
    FixSpec::plain("erlfmt", commands::erlfmt_fix).quiet_stderr(),
    FixSpec::custom("eslint", |fix| {
        let CheckInput {
            config, refs, tool, ..
        } = *fix.check;
        let config = eslint_config(tool, config)?;
        launched("eslint", &tool.binary, |launch| {
            commands::eslint_fix(launch, refs, config)
        })
    })
    .accept(&[0i32, 1i32]),
    FixSpec::plain("fantomas", commands::fantomas_fix),
    FixSpec::required("gersemi", commands::gersemi_fix),
    FixSpec::custom("gofumpt", |fix| {
        let CheckInput { refs, tool, .. } = *fix.check;
        Ok(commands::gofumpt_fix(
            &tool.binary,
            refs,
            RealBackend::gofumpt_lang(tool)?,
        ))
    }),
    FixSpec::plain("google_java_format", commands::google_java_format_fix),
    FixSpec::plain("jsonnetfmt", commands::jsonnetfmt_fix),
    FixSpec::plain("julia_format", commands::julia_format_fix),
    FixSpec::plain("keep_sorted", commands::keep_sorted_fix),
    FixSpec::plain("ktfmt", commands::ktfmt_fix),
    FixSpec::custom("latexindent", |fix| {
        let check = fix.check;
        Ok(commands::latexindent_fix(
            &check.tool.binary,
            Path::new(FILES),
            &RealBackend::latexindent_cruft(check.scratch_root),
            check.config,
        ))
    })
    .single_file(),
    FixSpec::required("mbake", commands::mbake_fix),
    FixSpec::optional("mix_format", commands::mix_format_fix).quiet_stderr(),
    FixSpec::plain("modfmt", commands::modfmt_fix),
    FixSpec::plain("nixfmt", commands::nixfmt_fix),
    FixSpec::plain("notebook_outputs", commands::notebook_outputs_fix),
    FixSpec::custom("opa", |fix| {
        Ok(commands::opa_fmt_fix(
            &fix.check.tool.binary,
            &fix.check.tool.args,
            Path::new(FILES),
        ))
    })
    .format_only()
    .single_file(),
    FixSpec::plain("ormolu", commands::ormolu_fix),
    FixSpec::optional("perltidy", commands::perltidy_fix),
    FixSpec::plain("pkl", commands::pkl_fix),
    FixSpec::custom("prettier", |fix| {
        let CheckInput {
            config, refs, tool, ..
        } = *fix.check;
        launched("prettier", &tool.binary, |launch| {
            commands::prettier_fix(launch, refs, config)
        })
    })
    .format_only(),
    FixSpec::optional("psscriptanalyzer", commands::psscriptanalyzer_format_fix).format_only(),
    FixSpec::optional("qmlformat", commands::qmlformat_fix),
    FixSpec::custom("remark", |fix| {
        let CheckInput {
            config, refs, tool, ..
        } = *fix.check;
        launched("remark", &tool.binary, |launch| {
            commands::remark_fix(launch, refs, config)
        })
    })
    .format_only(),
    FixSpec::custom("rubocop", rubocop)
        .accept(&[0i32, 1i32])
        .crash(RUBOCOP_CRASH),
    FixSpec::custom("rustfmt", |fix| {
        let CheckInput {
            config, refs, tool, ..
        } = *fix.check;
        RealBackend::rustfmt_invocation(tool, refs, config, false)
    })
    .placeholders(&["rs"]),
    FixSpec::custom("scalafix", scalafix).accept(&[0i32, 64i32]),
    FixSpec::optional("scalafmt", commands::scalafmt_fix),
    FixSpec::plain("shfmt", commands::shfmt_fix),
    FixSpec::optional("stylua", commands::stylua_fix),
    FixSpec::optional("swift_format", commands::swift_format_fix),
    FixSpec::custom("taplo", |fix| {
        let CheckInput {
            config, refs, tool, ..
        } = *fix.check;
        Ok(commands::taplo_format(
            &tool.binary,
            refs,
            config,
            false,
            &tool.nested_dir(),
        ))
    })
    .crash(TAPLO_CRASH),
    FixSpec::plain("terraform", commands::terraform_fix),
    FixSpec::custom("tombi", |fix| {
        let CheckInput { refs, tool, .. } = *fix.check;
        Ok(commands::tombi_fix(
            &tool.binary,
            refs,
            &RealBackend::cwd_rel("tombi", tool.config_rel.as_deref()),
        ))
    }),
    FixSpec::plain("topiary", commands::topiary_fix),
    FixSpec::plain("typstyle", commands::typstyle_fix),
    FixSpec::custom("yamlfmt", |fix| {
        let CheckInput {
            config, refs, tool, ..
        } = *fix.check;
        Ok(commands::yamlfmt_fix(
            &tool.binary,
            refs,
            config,
            super::yamlfmt_document_start(tool),
        ))
    }),
    FixSpec::plain("zig_fmt", commands::zig_fmt_fix),
];

#[derive(Clone, Copy)]
pub(super) struct FixInput<'input> {
    pub check: &'input CheckInput<'input>,
    pub unsafe_fixes: bool,
}

impl FixInput<'_> {
    fn formats(&self) -> bool {
        self.check.capability == "format"
    }
}

#[derive(Clone, Copy)]
enum FixRun {
    Custom(fn(&FixInput<'_>) -> Result<Invocation, RunnerError>),
    Optional(fn(&Path, &[&Path], Option<&Path>) -> Invocation),
    Plain(fn(&Path, &[&Path]) -> Invocation),
    Required(fn(&Path, &[&Path], &Path) -> Invocation),
}

struct FixSpec {
    accept: &'static [i32],
    crash: &'static [&'static str],
    format_only: bool,
    placeholders: &'static [&'static str],
    quiet_stderr: bool,
    run: FixRun,
    single_file: bool,
    tool: &'static str,
}

impl FixSpec {
    const fn accept(mut self, accept: &'static [i32]) -> Self {
        self.accept = accept;
        self
    }

    const fn crash(mut self, crash: &'static [&'static str]) -> Self {
        self.crash = crash;
        self
    }

    const fn custom(
        tool: &'static str,
        run: fn(&FixInput<'_>) -> Result<Invocation, RunnerError>,
    ) -> Self {
        Self::new(tool, FixRun::Custom(run))
    }

    const fn format_only(mut self) -> Self {
        self.format_only = true;
        self
    }

    fn invocation(&self, fix: &FixInput<'_>) -> Result<Invocation, RunnerError> {
        let CheckInput {
            config, refs, tool, ..
        } = *fix.check;
        match self.run {
            FixRun::Custom(run) => run(fix),
            FixRun::Optional(run) => Ok(run(&tool.binary, refs, config)),
            FixRun::Plain(run) => Ok(run(&tool.binary, refs)),
            FixRun::Required(run) => {
                let config = config.ok_or_else(|| missing_base(self.tool))?;
                Ok(run(&tool.binary, refs, config))
            }
        }
    }

    const fn new(tool: &'static str, run: FixRun) -> Self {
        Self {
            accept: &[0i32],
            crash: &[],
            format_only: false,
            placeholders: &[],
            quiet_stderr: false,
            run,
            single_file: false,
            tool,
        }
    }

    const fn optional(
        tool: &'static str,
        run: fn(&Path, &[&Path], Option<&Path>) -> Invocation,
    ) -> Self {
        Self::new(tool, FixRun::Optional(run))
    }

    const fn placeholders(mut self, placeholders: &'static [&'static str]) -> Self {
        self.placeholders = placeholders;
        self
    }

    const fn plain(tool: &'static str, run: fn(&Path, &[&Path]) -> Invocation) -> Self {
        Self::new(tool, FixRun::Plain(run))
    }

    const fn quiet_stderr(mut self) -> Self {
        self.quiet_stderr = true;
        self
    }

    const fn required(tool: &'static str, run: fn(&Path, &[&Path], &Path) -> Invocation) -> Self {
        Self::new(tool, FixRun::Required(run))
    }

    const fn single_file(mut self) -> Self {
        self.single_file = true;
        self
    }
}

enum Route {
    Keep,
    Spec(&'static FixSpec),
    Sqlfluff,
    Typos,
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
    pub made: Vec<(PathBuf, String)>,
    pub match_newlines: bool,
    pub outputs_only: bool,
    pub placeholders: Vec<String>,
    pub quiet_stderr: bool,
}

fn launched(
    tool_id: &str,
    binary: &Path,
    build: impl FnOnce(&ResolvedTool) -> Result<Invocation, LaunchError>,
) -> Result<Invocation, RunnerError> {
    build(&ResolvedTool::direct(tool_id, binary)).map_err(|err| execution(tool_id, err.to_string()))
}

fn ansible_lint(fix: &FixInput<'_>) -> Result<Invocation, RunnerError> {
    let check = fix.check;
    let collections =
        RealBackend::ansible_collection_dirs("ansible_lint", check.staged, check.scratch)?;
    let collection_refs: Vec<&Path> = collections.iter().map(PathBuf::as_path).collect();
    let context = commands::AnsibleLintContext {
        config: check.config,
        collections: &collection_refs,
        project_dir: check.scratch_root,
    };
    Ok(commands::ansible_lint_fix(
        &check.tool.binary,
        check.refs,
        &context,
        fix.unsafe_fixes,
    ))
}

fn biome(fix: &FixInput<'_>) -> Result<Invocation, RunnerError> {
    let CheckInput {
        refs,
        scratch,
        tool,
        ..
    } = *fix.check;
    let config_dir = RealBackend::biome_config_dir(tool, scratch)?;
    let mut invocation = if fix.formats() {
        commands::biome_format_fix(&tool.binary, refs, &config_dir)
    } else {
        commands::biome_lint_fix(
            &tool.binary,
            refs,
            &config_dir,
            &tool.args,
            fix.unsafe_fixes,
        )
    };
    invocation.cwd_rel = RealBackend::cwd_rel("biome", tool.config_rel.as_deref());
    Ok(invocation)
}

fn rubocop(fix: &FixInput<'_>) -> Result<Invocation, RunnerError> {
    let CheckInput {
        config, refs, tool, ..
    } = *fix.check;
    Ok(if fix.formats() {
        commands::rubocop_format_fix(&tool.binary, refs, config)
    } else {
        commands::rubocop_lint_fix(&tool.binary, refs, config, fix.unsafe_fixes)
    })
}

fn ruff(fix: &FixInput<'_>) -> Result<Invocation, RunnerError> {
    let CheckInput {
        config,
        dirs,
        refs,
        tool,
        ..
    } = *fix.check;
    let cwd_rel = RealBackend::cwd_rel("ruff", tool.config_rel.as_deref());
    let ruff_config = super::python::ruff_config(tool, config);
    Ok(if fix.formats() {
        commands::ruff_format_fix(&tool.binary, refs, ruff_config, Some(dirs), &cwd_rel)
    } else {
        commands::ruff_fix(
            &tool.binary,
            refs,
            ruff_config,
            Some(dirs),
            &cwd_rel,
            fix.unsafe_fixes,
        )
    })
}

fn scalafix(fix: &FixInput<'_>) -> Result<Invocation, RunnerError> {
    let check = fix.check;
    let config = check.config.ok_or_else(|| missing_base("scalafix"))?;
    let classpath = super::staging::scalafix_classpath(check.staged, check.scratch_root).classpath;
    let jars: Vec<&Path> = classpath.iter().map(PathBuf::as_path).collect();
    let context = commands::ScalafixContext {
        args: &super::explicit_steps::scalafix_args(check.tool),
        config,
        sourceroot: check.scratch_root,
        classpath: &jars,
    };
    commands::scalafix_fix(&check.tool.binary, check.refs, &context)
        .map_err(|err| execution("scalafix", err.to_string()))
}

fn placeholders(known: &BTreeSet<String>, extensions: &[&str]) -> Vec<String> {
    known
        .iter()
        .filter(|candidate| {
            Path::new(candidate.as_str())
                .extension()
                .and_then(OsStr::to_str)
                .is_some_and(|ext| extensions.contains(&ext))
        })
        .cloned()
        .collect()
}

fn fix_spec(tool_id: &str, formats: bool) -> Option<&'static FixSpec> {
    match tool_id {
        "ruff" if formats => Some(&RUFF_FORMAT),
        "ruff" => Some(&RUFF_LINT),
        _ => FIX_SPECS.iter().find(|spec| spec.tool == tool_id),
    }
}

fn keeps_unchanged(tool_id: &str) -> bool {
    matches!(
        tool_id,
        "vale"
            | "markdown_check"
            | "schema_check"
            | "rustc"
            | "ty"
            | "pydoclint"
            | "clippy"
            | "ast_grep"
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
            | "perlc"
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

fn fix_route(tool_id: &str, fix: &FixInput<'_>) -> Result<Route, RunnerError> {
    let tool = fix.check.tool;
    if fix.check.capability == "typecheck" || keeps_unchanged(tool_id) {
        return Ok(Route::Keep);
    }
    match tool_id {
        "graphql_eslint" => match tool.config_rel {
            Some(_) => Ok(Route::Keep),
            None => Err(missing_base(tool_id)),
        },
        "keep_sorted" if !tool.upstream_diagnostics.is_empty() => Ok(Route::Keep),
        "sqlfluff" if fix.formats() => Ok(Route::Sqlfluff),
        "sqlfluff" => Ok(Route::Keep),
        "typos" => Ok(Route::Typos),
        _ => match fix_spec(tool_id, fix.formats()) {
            Some(spec) if spec.format_only && !fix.formats() => Ok(Route::Keep),
            Some(spec) => Ok(Route::Spec(spec)),
            None => Err(execution(
                tool_id,
                format!("unsupported real tool: {tool_id}"),
            )),
        },
    }
}

pub(super) fn splices_cells(tool_id: &str) -> bool {
    tool_id == "ruff"
}

pub(super) fn keeps_source_newlines(tool_id: &str) -> bool {
    matches!(tool_id, "latexindent" | "rubocop")
}

fn sqlfluff_split_fix(
    tool_id: &str,
    input: &CheckInput<'_>,
    names: &[String],
) -> Result<Option<SplitFix>, RunnerError> {
    let CheckInput { scratch, tool, .. } = *input;
    let config = input.config.ok_or_else(|| missing_base(tool_id))?;
    let staged: Vec<PathBuf> = names
        .iter()
        .map(|name| super::explicit_steps::staged_path(scratch.root(), name))
        .collect();
    let refs: Vec<&Path> = staged.iter().map(PathBuf::as_path).collect();
    let runs = super::sqlfluff::plan_sqlfluff(tool_id, tool, scratch, config, &refs)?;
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
        made: Vec::new(),
        match_newlines: false,
        outputs_only: false,
        placeholders: Vec::new(),
        quiet_stderr: false,
    }))
}

const CAPITALIZED_WORD: &str = r"\b\w*\p{Lu}\w*\b";

fn keeping_names(
    tool_id: &str,
    bound: Option<&[u8]>,
    config: Option<&Path>,
) -> Result<String, RunnerError> {
    let read_error = |err: String| execution(tool_id, format!("read config: {err}"));
    let text = match (bound, config) {
        (Some(bytes), _) => {
            String::from_utf8(bytes.to_vec()).map_err(|err| read_error(err.to_string()))?
        }
        (None, Some(path)) => {
            std::fs::read_to_string(path).map_err(|err| read_error(err.to_string()))?
        }
        (None, None) => String::new(),
    };
    let mut table: toml::Table =
        toml::from_str(&text).map_err(|err| execution(tool_id, err.to_string()))?;
    table
        .entry("default")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or_else(|| {
            execution(
                tool_id,
                "`default` in the typos config is not a table".to_owned(),
            )
        })?
        .entry("extend-ignore-re")
        .or_insert_with(|| toml::Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or_else(|| {
            execution(
                tool_id,
                "`extend-ignore-re` in the typos config is not a list".to_owned(),
            )
        })?
        .push(toml::Value::String(CAPITALIZED_WORD.to_owned()));
    Ok(table.to_string())
}

fn typos_split_fix(tool_id: &str, input: &CheckInput<'_>) -> Result<SplitFix, RunnerError> {
    let CheckInput { scratch, tool, .. } = *input;
    let merged = keeping_names(tool_id, tool.bound_config(), input.config)?;
    let config = scratch.root().join(".dx-typos-fix.toml");
    let invocation = commands::typos_fix(&tool.binary, &[Path::new(FILES)], Some(&config));
    let batch_budget = invocation
        .argv
        .first()
        .map_or(0, |program| commands::argv_budget(program));
    Ok(SplitFix {
        accept: vec![0i32],
        batch_budget,
        cell_sources: false,
        clean_report: clean_report(tool_id, input.capability),
        crash: Vec::new(),
        groups: Vec::new(),
        invocation,
        made: vec![(config, merged)],
        match_newlines: false,
        outputs_only: false,
        placeholders: Vec::new(),
        quiet_stderr: false,
    })
}

fn clean_report(tool_id: &str, capability: &str) -> CleanReport {
    match (tool_id, capability) {
        ("eslint", _) => CleanReport::MessageList,
        ("buildifier", _) | ("psscriptanalyzer", "format") => CleanReport::FileStates,
        ("keep_sorted" | "typos", "lint")
        | (
            "clang_format" | "cue" | "gofumpt" | "nixfmt" | "ormolu" | "ruff" | "rustfmt" | "shfmt"
            | "stylua" | "taplo",
            "format",
        ) => CleanReport::Blank,
        (
            "google_java_format" | "jsonnetfmt" | "julia_format" | "ktfmt" | "modfmt" | "pkl"
            | "scalafmt" | "terraform" | "topiary" | "zig_fmt",
            "format",
        ) => CleanReport::Listed,
        ("bicep" | "buf" | "opa" | "perltidy" | "qmlformat" | "swift_format", "format") => {
            CleanReport::Rewrite
        }
        (
            "biome" | "csharpier" | "dart" | "djlint" | "docstrfmt" | "erlfmt" | "fantomas"
            | "gersemi" | "latexindent" | "mbake" | "mix_format" | "prettier" | "remark" | "tombi"
            | "yamlfmt",
            "format",
        ) => CleanReport::Exit,
        _ => CleanReport::None,
    }
}

pub(super) fn split_fix(
    tool_id: &str,
    fix: &FixInput<'_>,
    names: &[String],
    known: &BTreeSet<String>,
) -> Result<Option<SplitFix>, RunnerError> {
    let spec = match fix_route(tool_id, fix)? {
        Route::Keep => return Ok(None),
        Route::Spec(spec) => spec,
        Route::Sqlfluff => return sqlfluff_split_fix(tool_id, fix.check, names),
        Route::Typos => return typos_split_fix(tool_id, fix.check).map(Some),
    };
    let invocation = spec.invocation(fix)?;
    let batch_budget = if spec.single_file {
        0
    } else {
        invocation
            .argv
            .first()
            .map_or(0, |program| commands::argv_budget(program))
    };
    Ok(Some(SplitFix {
        accept: spec.accept.to_vec(),
        batch_budget,
        cell_sources: splices_cells(tool_id),
        clean_report: clean_report(tool_id, fix.check.capability),
        crash: spec.crash.iter().map(|&line| line.to_owned()).collect(),
        groups: Vec::new(),
        invocation,
        made: Vec::new(),
        match_newlines: keeps_source_newlines(tool_id),
        outputs_only: tool_id == "notebook_outputs",
        placeholders: placeholders(known, spec.placeholders),
        quiet_stderr: spec.quiet_stderr,
    }))
}
