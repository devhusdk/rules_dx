use quality_adapter::dockerfile_guard;
use quality_adapter::parsers::checkmake::parse_checkmake;
use quality_adapter::parsers::common::FileFinding;
use quality_adapter::parsers::credo::parse_credo;
use quality_adapter::parsers::dialyzer::parse_dialyzer;
use quality_adapter::parsers::elvis::parse_elvis;
use quality_adapter::parsers::erlfmt::parse_erlfmt;
use quality_adapter::parsers::hadolint::parse_hadolint;
use quality_adapter::parsers::mix_format::parse_mix_format;
use quality_adapter::parsers::ormolu::parse_ormolu;
use quality_adapter::parsers::pkl_lsp::parse_pkl_lsp;
use quality_adapter::parsers::yamllint::parse_yamllint;
use quality_commands::commands;
use quality_exec::schema::EXECROOT;
use quality_parsers_scripting::jet::parse_jet;
use quality_parsers_scripting::julialint::parse_julialint;
use quality_parsers_scripting::luals::parse_luals;
use quality_parsers_scripting::perltidy::parse_perltidy;
use quality_parsers_scripting::phpcs::parse_phpcs;
use quality_parsers_scripting::phpstan::parse_phpstan;
use quality_parsers_scripting::rubocop::parse_rubocop;
use quality_parsers_scripting::selene::parse_selene;
use quality_parsers_scripting::shellcheck::parse_shellcheck;
use quality_parsers_scripting::sorbet::parse_sorbet;
use quality_parsers_scripting::stylua::parse_stylua;

use super::check::{CheckCall, ToolDef, in_file, real_launcher};
use super::single_run::paths;
use super::split::{SplitCheck, required_config};
use super::{
    Invocation, JULIALINT_SHIPPED, PKL_LSP_HOME_REL, Path, PathBuf, RealBackend, RealTool,
    RunnerError, execution, missing_base, parsed, with_stderr,
};
use core::slice;
use std::ffi::OsString;
use std::fs;

/// The bundled standard phpcs runs when the consumer binds no config.
const PHPCS_STANDARD: &str = "PSR12";

/// The rule level `PHPStan` runs at when the consumer binds no config.
const PHPSTAN_LEVEL: u8 = 5;

/// BEAM, PHP, Ruby, Lua and Haskell tools with their own launch and parse.
pub(super) const TOOLS: &[ToolDef] = &[
    ToolDef {
        id: "dialyzer",
        run: dialyzer,
    },
    ToolDef {
        id: "phpcs",
        run: phpcs,
    },
    ToolDef {
        id: "jet",
        run: jet,
    },
    ToolDef {
        id: "pkl_lsp",
        run: pkl_lsp,
    },
    ToolDef {
        id: "julialint",
        run: julialint,
    },
    ToolDef {
        id: "luals",
        run: luals,
    },
    ToolDef {
        id: "phpstan",
        run: phpstan,
    },
    ToolDef {
        id: "sorbet",
        run: sorbet,
    },
    ToolDef {
        id: "perltidy",
        run: perltidy,
    },
    ToolDef {
        id: "elvis",
        run: elvis,
    },
    ToolDef {
        id: "erlfmt",
        run: erlfmt,
    },
    ToolDef {
        id: "credo",
        run: credo,
    },
    ToolDef {
        id: "mix_format",
        run: mix_format,
    },
    ToolDef {
        id: "selene",
        run: selene,
    },
    ToolDef {
        id: "stylua",
        run: stylua,
    },
    ToolDef {
        id: "ormolu",
        run: ormolu,
    },
    ToolDef {
        id: "rubocop",
        run: rubocop,
    },
    ToolDef {
        id: "yamllint",
        run: lint_family,
    },
    ToolDef {
        id: "shellcheck",
        run: lint_family,
    },
    ToolDef {
        id: "hadolint",
        run: hadolint,
    },
    ToolDef {
        id: "checkmake",
        run: lint_family,
    },
];

pub(super) const SPLIT_CHECKS: &[SplitCheck] = &[
    SplitCheck {
        each_file: false,
        id: "erlfmt",
        invocation: Some(|input| Ok(commands::erlfmt_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "mix_format",
        invocation: Some(|input| {
            Ok(commands::mix_format_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: true,
        id: "perltidy",
        invocation: Some(|input| {
            let Some(file) = super::sole(input.refs) else {
                return Err(execution(
                    "perltidy",
                    "perltidy checks one file per spawn".to_owned(),
                ));
            };
            Ok(commands::perltidy_check(
                &input.tool.binary,
                file,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "rubocop",
        invocation: Some(|input| {
            Ok(if input.capability == "format" {
                commands::rubocop_format_check(&input.tool.binary, input.refs, input.config)
            } else {
                commands::rubocop_check(&input.tool.binary, input.refs, input.config)
            })
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "phpcs",
        invocation: Some(|input| {
            let standard = input.config.map_or_else(
                || OsString::from(PHPCS_STANDARD),
                |path| path.as_os_str().to_owned(),
            );
            Ok(commands::phpcs_check(
                &input.tool.binary,
                &standard,
                input.refs,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "phpstan",
        invocation: Some(|input| {
            Ok(phpstan_setup(
                &input.tool.binary,
                input.staged,
                input.scratch_root,
                input.config,
                input.refs,
            )
            .invocation)
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "sorbet",
        invocation: Some(|input| {
            let deps = sorbet_deps(input.staged, input.scratch_root);
            let mut inputs: Vec<&Path> = input.refs.to_vec();
            inputs.extend(deps.iter().map(PathBuf::as_path));
            Ok(commands::sorbet_check(&input.tool.binary, &inputs))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: true,
        id: "ormolu",
        invocation: Some(|input| Ok(commands::ormolu_check(&input.tool.binary, input.refs))),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "selene",
        invocation: Some(|input| {
            Ok(commands::selene_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "stylua",
        invocation: Some(|input| {
            Ok(commands::stylua_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "yamllint",
        invocation: Some(|input| {
            Ok(commands::yamllint_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "shellcheck",
        invocation: Some(|input| {
            Ok(commands::shellcheck_check(
                &input.tool.binary,
                input.refs,
                input.config,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "hadolint",
        invocation: Some(|input| {
            Ok(commands::hadolint_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "hadolint")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
    SplitCheck {
        each_file: false,
        id: "checkmake",
        invocation: Some(|input| {
            Ok(commands::checkmake_check(
                &input.tool.binary,
                input.refs,
                required_config(input, "checkmake")?,
            ))
        }),
        per_file_on_failure: |_| false,
    },
];

/// What one phpstan spawn needs: the invocation, and the tmp dir and generated config it reads, as the full runner and the split plan both lay them out under `root`.
pub(super) struct PhpstanSetup {
    pub invocation: Invocation,
    pub neon: PathBuf,
    pub neon_text: String,
    pub tmp_dir: PathBuf,
}

/// What one dialyzer spawn needs: the invocation and the input list it reads, as the full runner and the split plan both lay them out under `root`.
pub(super) struct DialyzerSetup {
    pub input_list: PathBuf,
    pub input_text: String,
    pub invocation: Invocation,
}

/// The dialyzer spawn over the staged beams, or none when no owned beam is staged: an app with no sources has an empty ebin directory and nothing to analyse.
pub(super) fn dialyzer_setup(binary: &Path, staged: &[&str], root: &Path) -> Option<DialyzerSetup> {
    let under = |prefix: &str| -> Vec<PathBuf> {
        let mut rels: Vec<&str> = staged
            .iter()
            .copied()
            .filter(|rel| rel.starts_with(prefix))
            .collect();
        rels.sort_unstable();
        rels.into_iter().map(|rel| root.join(rel)).collect()
    };
    let is_beam = |path: &PathBuf| path.extension().is_some_and(|ext| ext == "beam");
    let owned = under("dx-dialyzer/owned/");
    if !owned.iter().any(is_beam) {
        return None;
    }
    let plts = under("dx-dialyzer/plt/");
    let beams: Vec<PathBuf> = owned
        .into_iter()
        .chain(under("dx-dialyzer/aux/"))
        .filter(is_beam)
        .collect();
    // Language compiler beams go on the code path for dialyzer.
    let code_dir = root.join("dx-dialyzer/pa");
    let code_dirs: Vec<&Path> = if under("dx-dialyzer/pa/").is_empty() {
        Vec::new()
    } else {
        vec![code_dir.as_path()]
    };
    let plt_refs: Vec<&Path> = plts.iter().map(PathBuf::as_path).collect();
    let beam_refs: Vec<&Path> = beams.iter().map(PathBuf::as_path).collect();
    let input_list = root.join("dx-dialyzer/beams.txt");
    Some(DialyzerSetup {
        invocation: commands::dialyzer_check(binary, &code_dirs, &plt_refs, &input_list),
        input_text: commands::dialyzer_input_list(&beam_refs),
        input_list,
    })
}

fn dialyzer(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let pairs = &call.staged.pairs;
    let staged: Vec<&str> = tool
        .tool_files
        .iter()
        .map(|entry| entry.0.as_str())
        .collect();
    let Some(setup) = dialyzer_setup(&tool.binary, &staged, scratch.root()) else {
        return Ok(Vec::new());
    };
    let name_refs: Vec<&str> = pairs.iter().map(|pair| pair.0.as_str()).collect();
    fs::write(&setup.input_list, &setup.input_text)
        .map_err(|err| execution(tool_id, format!("write dialyzer input list: {err}")))?;
    let out = backend.run(tool_id, tool, &setup.invocation, scratch)?;
    let mut findings = parsed(tool_id, parse_dialyzer(&out.stdout, out.code, &name_refs))?;
    // The parser names owned files by workspace path.
    for found in &mut findings {
        if let Some(hit) = pairs.iter().find(|pair| pair.0 == found.file) {
            found.file = hit.1.to_string_lossy().into_owned();
        }
    }
    Ok(findings)
}

fn phpcs(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let pairs = &call.staged.pairs;
    let config = call.config;
    // phpcs reports the paths it was given, resolved; pass and match canonical ones.
    let mut owned: Vec<(PathBuf, &PathBuf)> = Vec::with_capacity(pairs.len());
    for (workspace, absolute) in pairs.iter().map(|pair| (&pair.0, &pair.1)) {
        let real = real_launcher(absolute);
        if !real.exists() {
            return Err(execution(tool_id, format!("resolve {workspace}: missing")));
        }
        owned.push((real, absolute));
    }
    // Always name a standard.
    let standard: OsString = match config {
        Some(path) => real_launcher(path).into_os_string(),
        None => PHPCS_STANDARD.into(),
    };
    let path_refs: Vec<&Path> = owned.iter().map(|pair| pair.0.as_path()).collect();
    let invocation = commands::phpcs_check(&tool.binary, &standard, &path_refs);
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    let real_names: Vec<String> = owned
        .iter()
        .map(|pair| pair.0.to_string_lossy().into_owned())
        .collect();
    let real_strs: Vec<&str> = real_names.iter().map(String::as_str).collect();
    let mut findings = parsed(tool_id, parse_phpcs(&out.stdout, out.code, &real_strs))?;
    for found in &mut findings {
        if let Some(hit) = owned
            .iter()
            .find(|pair| pair.0.to_string_lossy() == found.file.as_str())
        {
            found.file = hit.1.to_string_lossy().into_owned();
        }
    }
    Ok(findings)
}

fn jet(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let pairs = &call.staged.pairs;
    let root = dx_path::without_verbatim(
        &fs::canonicalize(scratch.root())
            .map_err(|err| execution(tool_id, format!("canonicalize scratch root: {err}")))?,
    );
    let mut owned: Vec<(PathBuf, &PathBuf)> = Vec::with_capacity(pairs.len());
    for (workspace, absolute) in pairs.iter().map(|pair| (&pair.0, &pair.1)) {
        let real = dx_path::without_verbatim(
            &fs::canonicalize(absolute)
                .map_err(|err| execution(tool_id, format!("resolve {workspace}: {err}")))?,
        );
        owned.push((real, absolute));
    }
    let work = root.join(".dx-jet");
    fs::create_dir_all(&work)
        .map_err(|err| execution(tool_id, format!("stage jet work dir: {err}")))?;
    let report = work.join("report.json");
    let invocation = commands::jet_check(
        &tool.binary,
        &root.join("dx-jet/config.toml"),
        &root,
        &report,
    );
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    let body = fs::read(&report).map_err(|err| {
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
    let real_names: Vec<String> = owned
        .iter()
        .map(|pair| pair.0.to_string_lossy().into_owned())
        .collect();
    let real_strs: Vec<&str> = real_names.iter().map(String::as_str).collect();
    let mut findings = parsed(tool_id, parse_jet(&body, &real_strs))?;
    for found in &mut findings {
        if let Some(hit) = owned
            .iter()
            .find(|pair| pair.0.to_string_lossy() == found.file.as_str())
        {
            found.file = hit.1.to_string_lossy().into_owned();
        }
    }
    Ok(findings)
}

/// The pkl-lsp spawn over `files`. The companions are named under `${execroot}` so the split plan and its replay agree, which an absolute path of the full runner passes through unchanged.
pub(super) fn pkl_lsp_invocation(
    tool: &RealTool,
    scratch_root: &Path,
    files: &[&Path],
) -> Result<Invocation, RunnerError> {
    const TOOL: &str = "pkl_lsp";
    let companion = |name: &str| {
        tool.path_tools
            .iter()
            .find(|helper| helper.name == name)
            .map(|helper| Path::new(EXECROOT).join(&helper.binary))
            .ok_or_else(|| {
                execution(
                    TOOL,
                    format!("pkl_lsp needs the {name} companion; the aspect did not supply it"),
                )
            })
    };
    let java = companion("java")?;
    let jar = companion("pkl-lsp.jar")?;
    let natives = companion("pkl-lsp-natives.jar")?;
    let home = scratch_root.join(PKL_LSP_HOME_REL);
    Ok(commands::pkl_lsp_check(
        &tool.binary,
        &java,
        &jar,
        &natives,
        &home,
        files,
    ))
}

/// The tool as the pkl-lsp spawn sees it: the companions are named by path, so the child needs no PATH shims.
pub(super) fn bare_tool(tool: &RealTool) -> RealTool {
    RealTool {
        binary: tool.binary.clone(),
        extra_env: tool.extra_env.clone(),
        config_rel: None,
        edition: None,
        dialect: None,
        args: Vec::new(),
        tool_files: Vec::new(),
        upstream_diagnostics: Vec::new(),
        search_paths: Vec::new(),
        path_tools: Vec::new(),
    }
}

fn pkl_lsp(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let scratch = &call.staged.scratch;
    let (refs, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    let invocation = pkl_lsp_invocation(call.tool, scratch.root(), &refs)?;
    fs::create_dir_all(scratch.root().join(PKL_LSP_HOME_REL))
        .map_err(|err| execution(tool_id, format!("stage pkl-lsp home: {err}")))?;
    let out = backend.run(tool_id, &bare_tool(call.tool), &invocation, scratch)?;
    parsed(tool_id, parse_pkl_lsp(&out.stdout, out.code, &strs))
        .map_err(|err| with_stderr(err, &out.stderr))
}

fn julialint(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let (refs, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    let work = scratch.root().join(".dx-julialint");
    fs::create_dir_all(&work)
        .map_err(|err| execution(tool_id, format!("stage julialint work dir: {err}")))?;
    let report = work.join("report.json");
    let config = if let Some(path) = call.config {
        path.to_path_buf()
    } else {
        let path = work.join("JuliaLint.toml");
        fs::write(&path, JULIALINT_SHIPPED)
            .map_err(|err| execution(tool_id, format!("stage julialint config: {err}")))?;
        path
    };
    let invocation = commands::julialint_check(&tool.binary, &work, &report, &config, &refs);
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    let body = fs::read(&report).map_err(|err| {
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
    parsed(tool_id, parse_julialint(&body, out.code, &strs))
}

fn luals(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let pairs = &call.staged.pairs;
    let config = call.config.ok_or_else(|| missing_base(tool_id))?;
    // LuaLS reports file URIs of the real paths, so analyse and match canonical ones.
    let root = real_launcher(scratch.root());
    if !root.is_dir() {
        return Err(execution(
            tool_id,
            "canonicalize scratch root: not a directory".to_owned(),
        ));
    }
    let mut owned: Vec<(PathBuf, &PathBuf)> = Vec::with_capacity(pairs.len());
    for (workspace, absolute) in pairs.iter().map(|pair| (&pair.0, &pair.1)) {
        let real = real_launcher(absolute);
        if !real.exists() {
            return Err(execution(
                tool_id,
                format!("resolve {workspace}: not found"),
            ));
        }
        owned.push((real, absolute));
    }
    let work = root.join(".dx-luals");
    fs::create_dir_all(&work)
        .map_err(|err| execution(tool_id, format!("stage luals work dir: {err}")))?;
    let library = tool
        .tool_files
        .iter()
        .any(|entry| entry.0.starts_with("dx-luals/mod/"))
        .then(|| root.join("dx-luals/mod"));
    // The bound config is a flat .luarc.json object; .jsonc is not read.
    let text = fs::read_to_string(config)
        .map_err(|err| execution(tool_id, format!("read luals config: {err}")))?;
    let consumer: serde_json::Value = serde_json::from_str(&text).map_err(|err| {
        execution(
            tool_id,
            format!("luals config is not plain JSON (.jsonc is unsupported): {err}"),
        )
    })?;
    let luarc = work.join("luarc.json");
    fs::write(
        &luarc,
        commands::luals_luarc(&consumer, library.as_deref(), &["dx-luals", ".dx-luals"]),
    )
    .map_err(|err| execution(tool_id, format!("write luals config: {err}")))?;
    let report = work.join("check.json");
    let invocation = commands::luals_check(&tool.binary, &root, &work, &report, &luarc);
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    // LuaLS exits 0 with findings, so only the report tells a run from a crash.
    let body = fs::read(&report).map_err(|err| {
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
    let real_names: Vec<String> = owned
        .iter()
        .map(|pair| pair.0.to_string_lossy().into_owned())
        .collect();
    let real_strs: Vec<&str> = real_names.iter().map(String::as_str).collect();
    let mut findings = parsed(tool_id, parse_luals(&body, &real_strs))?;
    for found in &mut findings {
        if let Some(hit) = owned
            .iter()
            .find(|pair| pair.0.to_string_lossy() == found.file.as_str())
        {
            found.file = hit.1.to_string_lossy().into_owned();
        }
    }
    Ok(findings)
}

pub(super) fn phpstan_setup(
    binary: &Path,
    staged: &[&str],
    root: &Path,
    config: Option<&Path>,
    files: &[&Path],
) -> PhpstanSetup {
    let work = root.join(".dx-phpstan");
    let tmp_dir = work.join("tmp");
    let scan_dirs: Vec<PathBuf> = ["dx-phpstan/scan", "dx-phpstan/pkg"]
        .iter()
        .filter(|dir| staged.iter().any(|rel| rel.starts_with(&format!("{dir}/"))))
        .map(|dir| root.join(dir))
        .collect();
    let scan_refs: Vec<&Path> = scan_dirs.iter().map(PathBuf::as_path).collect();
    let neon = work.join("dx.neon");
    let neon_text = commands::phpstan_neon(config, PHPSTAN_LEVEL, &tmp_dir, &scan_refs, None);
    let autoload = staged
        .contains(&"dx-phpstan/ext/autoload.php")
        .then(|| root.join("dx-phpstan/ext/autoload.php"));
    PhpstanSetup {
        invocation: commands::phpstan_check(binary, &neon, autoload.as_deref(), files),
        neon,
        neon_text,
        tmp_dir,
    }
}

fn phpstan(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let pairs = &call.staged.pairs;
    let root = real_launcher(scratch.root());
    let mut owned: Vec<(PathBuf, &PathBuf)> = Vec::with_capacity(pairs.len());
    for (workspace, absolute) in pairs.iter().map(|pair| (&pair.0, &pair.1)) {
        let real = real_launcher(absolute);
        if !real.exists() {
            return Err(execution(tool_id, format!("resolve {workspace}: missing")));
        }
        owned.push((real, absolute));
    }
    let staged: Vec<&str> = tool
        .tool_files
        .iter()
        .map(|entry| entry.0.as_str())
        .collect();
    let path_refs: Vec<&Path> = owned.iter().map(|pair| pair.0.as_path()).collect();
    let consumer = call.config.map(real_launcher);
    let setup = phpstan_setup(
        &tool.binary,
        &staged,
        &root,
        consumer.as_deref(),
        &path_refs,
    );
    fs::create_dir_all(&setup.tmp_dir)
        .map_err(|err| execution(tool_id, format!("stage phpstan tmp: {err}")))?;
    fs::write(&setup.neon, &setup.neon_text)
        .map_err(|err| execution(tool_id, format!("write phpstan config: {err}")))?;
    let out = backend.run(tool_id, tool, &setup.invocation, scratch)?;
    let real_names: Vec<String> = owned
        .iter()
        .map(|pair| pair.0.to_string_lossy().into_owned())
        .collect();
    let real_strs: Vec<&str> = real_names.iter().map(String::as_str).collect();
    let mut findings = parsed(tool_id, parse_phpstan(&out.stdout, out.code, &real_strs))?;
    for found in &mut findings {
        if let Some(hit) = owned
            .iter()
            .find(|pair| pair.0.to_string_lossy() == found.file.as_str())
        {
            found.file = hit.1.to_string_lossy().into_owned();
        }
    }
    Ok(findings)
}

/// The sorted staged dependency sources sorbet reads along with the owned files.
pub(super) fn sorbet_deps(staged: &[&str], root: &Path) -> Vec<PathBuf> {
    let mut deps: Vec<PathBuf> = staged
        .iter()
        .filter(|rel| rel.starts_with("dx-sorbet/dep/"))
        .map(|rel| root.join(rel))
        .collect();
    deps.sort();
    deps
}

fn sorbet(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let (refs, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    let staged: Vec<&str> = tool
        .tool_files
        .iter()
        .map(|entry| entry.0.as_str())
        .collect();
    let deps = sorbet_deps(&staged, scratch.root());
    let mut inputs: Vec<&Path> = refs.clone();
    inputs.extend(deps.iter().map(PathBuf::as_path));
    let invocation = commands::sorbet_check(&tool.binary, &inputs);
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    // Sorbet prints its errors on stderr.
    parsed(tool_id, parse_sorbet(&out.stderr, out.code, &strs))
}

fn perltidy(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let pairs = &call.staged.pairs;
    // One process per file: --standard-output takes a single file.
    let mut findings = Vec::new();
    for (workspace, absolute) in pairs.iter().map(|pair| (&pair.0, &pair.1)) {
        let invocation = commands::perltidy_check(&tool.binary, absolute.as_path(), call.config);
        let out = backend.run(tool_id, tool, &invocation, scratch)?;
        let input = fs::read(absolute)
            .map_err(|err| execution(tool_id, format!("read {workspace}: {err}")))?;
        let name = absolute.to_string_lossy();
        let found = parsed(
            tool_id,
            parse_perltidy(&out.stdout, &out.stderr, out.code, &input, &name),
        )?;
        findings.extend(found);
    }
    Ok(findings)
}

fn elvis(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let pairs = &call.staged.pairs;
    let (_, names) = paths(call);
    let Some(config) = call.config else {
        return Err(execution(tool_id, "elvis needs a config path".to_owned()));
    };
    let root = scratch.root();
    let relative = pairs
        .iter()
        .map(|pair| {
            let absolute = pair.1.as_path();
            absolute.strip_prefix(root).map_err(|error| {
                execution(
                    tool_id,
                    format!("{} is outside the scratch: {error}", absolute.display()),
                )
            })
        })
        .collect::<Result<Vec<&Path>, RunnerError>>()?;
    let relative_names: Vec<String> = relative
        .iter()
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .collect();
    let relative_strs: Vec<&str> = relative_names.iter().map(String::as_str).collect();
    let relative_args: Vec<&Path> = relative_strs.iter().map(Path::new).collect();
    let invocation = commands::elvis_check(&tool.binary, &relative_args, config);
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    let mut findings = parsed(
        tool_id,
        parse_elvis(&out.stdout, &out.stderr, out.code, &relative_strs),
    )?;
    for found in &mut findings {
        if let Some(name) = relative_names
            .iter()
            .position(|name| *name == found.file)
            .and_then(|at| names.get(at))
        {
            found.file.clone_from(name);
        }
    }
    Ok(findings)
}

fn erlfmt(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let (refs, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    let invocation = commands::erlfmt_check(&tool.binary, &refs);
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    parsed(
        tool_id,
        parse_erlfmt(&out.stdout, &out.stderr, out.code, &strs),
    )
}

fn credo(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let (refs, names) = paths(call);
    let cwd_rel = RealBackend::cwd_rel(tool_id, tool.config_rel.as_deref());
    let Some(config) = call.config else {
        return Err(execution(tool_id, "credo needs a config path".to_owned()));
    };
    // Credo prints paths relative to its working directory, so it gets them that way.
    let cwd = scratch.root().join(&cwd_rel);
    let relative = refs
        .iter()
        .map(|absolute| {
            absolute.strip_prefix(&cwd).map_err(|error| {
                execution(
                    tool_id,
                    format!(
                        "{} is outside {}: {error}",
                        absolute.display(),
                        cwd.display()
                    ),
                )
            })
        })
        .collect::<Result<Vec<&Path>, RunnerError>>()?;
    let relative_names: Vec<String> = relative
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let relative_strs: Vec<&str> = relative_names.iter().map(String::as_str).collect();
    let invocation = commands::credo_check(&tool.binary, &relative, config);
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    let mut findings = parsed(
        tool_id,
        parse_credo(&out.stdout, &out.stderr, out.code, &relative_strs),
    )?;
    for found in &mut findings {
        if let Some(name) = relative_names
            .iter()
            .position(|name| *name == found.file)
            .and_then(|at| names.get(at))
        {
            found.file.clone_from(name);
        }
    }
    Ok(findings)
}

fn mix_format(
    backend: &RealBackend,
    call: &CheckCall<'_>,
) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let (refs, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    let cwd_rel = RealBackend::cwd_rel(tool_id, tool.config_rel.as_deref());
    let config = backend.config_abs(tool_id, tool, scratch)?;
    let invocation = commands::mix_format_check(&tool.binary, &refs, config.as_deref());
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    let cwd = scratch.root().join(&cwd_rel);
    parsed(
        tool_id,
        parse_mix_format(&out.stdout, &out.stderr, out.code, &strs, &cwd),
    )
}

fn selene(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let config = call.config;
    let (refs, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    let invocation = commands::selene_check(&tool.binary, &refs, config);
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    parsed(tool_id, parse_selene(&out.stdout, out.code, &strs))
}

fn stylua(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let config = call.config;
    let (refs, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    let invocation = commands::stylua_check(&tool.binary, &refs, config);
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    parsed(
        tool_id,
        parse_stylua(&out.stdout, &out.stderr, out.code, &strs),
    )
}

fn ormolu(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let (refs, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    // One process per file.
    let mut merged = Vec::new();
    for (name, path) in strs.iter().zip(refs.iter()) {
        let invocation = commands::ormolu_check(&tool.binary, slice::from_ref(path));
        let out = backend.run(tool_id, tool, &invocation, scratch)?;
        let found = parsed(
            tool_id,
            parse_ormolu(&out.stdout, &out.stderr, out.code, &[*name]),
        )
        .map_err(|err| in_file(err, name))?;
        merged.extend(found);
    }
    Ok(merged)
}

fn rubocop(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    if call.capability != "format" {
        return lint_family(backend, call);
    }
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let (refs, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    let invocation = commands::rubocop_format_check(&tool.binary, &refs, call.config);
    let out = backend.run(tool_id, tool, &invocation, scratch)?;
    parsed(
        tool_id,
        parse_rubocop(&out.stdout, &out.stderr, out.code, &strs, scratch.root()),
    )
}

fn hadolint(backend: &RealBackend, call: &CheckCall<'_>) -> Result<Vec<FileFinding>, RunnerError> {
    let mut findings = lint_family(backend, call)?;
    let (refs, names) = paths(call);
    for (name, path) in names.iter().zip(refs) {
        let bytes =
            fs::read(path).map_err(|err| execution(call.tool_id, format!("read {name}: {err}")))?;
        let source = String::from_utf8_lossy(&bytes);
        findings.extend(dockerfile_guard::dockerfile_guard(name, &source));
    }
    Ok(findings)
}

fn lint_family(
    backend: &RealBackend,
    call: &CheckCall<'_>,
) -> Result<Vec<FileFinding>, RunnerError> {
    let tool_id = call.tool_id;
    let tool = call.tool;
    let scratch = &call.staged.scratch;
    let pairs = &call.staged.pairs;
    let config = call.config;
    let (refs, names) = paths(call);
    let strs: Vec<&str> = names.iter().map(String::as_str).collect();
    if tool.upstream_diagnostics.is_empty() {
        let invocation = match tool_id {
            "rubocop" => commands::rubocop_check(&tool.binary, &refs, config),
            "yamllint" => commands::yamllint_check(&tool.binary, &refs, config),
            "checkmake" => {
                let Some(path) = config else {
                    return Err(execution(
                        tool_id,
                        "checkmake needs a config path".to_owned(),
                    ));
                };
                commands::checkmake_check(&tool.binary, &refs, path)
            }
            "hadolint" => {
                let Some(path) = config else {
                    return Err(execution(
                        tool_id,
                        "hadolint needs a config path".to_owned(),
                    ));
                };
                commands::hadolint_check(&tool.binary, &refs, path)
            }
            _ => commands::shellcheck_check(&tool.binary, &refs, config),
        };
        let out = backend.run(tool_id, tool, &invocation, scratch)?;
        let report = match tool_id {
            "rubocop" => parse_rubocop(&out.stdout, &out.stderr, out.code, &strs, scratch.root()),
            "yamllint" => parse_yamllint(&out.stdout, out.code, &strs),
            "checkmake" => parse_checkmake(
                &out.stdout,
                &out.stderr,
                out.code,
                &strs,
                config.and_then(Path::to_str),
            ),
            "hadolint" => parse_hadolint(&out.stdout, &out.stderr, out.code, &strs),
            _ => parse_shellcheck(&out.stdout, out.code, &strs),
        };
        parsed(tool_id, report)
    } else {
        backend.check_file_family_delegated(tool_id, tool, pairs)
    }
}
