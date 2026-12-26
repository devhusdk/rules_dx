use quality_commands::commands;
use quality_exec_schema::schema::EXECROOT;

use super::split::{SplitCheck, required_config};
use super::{Invocation, PKL_LSP_HOME_REL, Path, PathBuf, RealTool, RunnerError, execution};
use std::collections::BTreeSet;
use std::ffi::OsString;

const PHPCS_STANDARD: &str = "PSR12";

const PHPSTAN_LEVEL: u8 = 5;

const PARSED: &[&str] = &[
    "checkmake",
    "erlfmt",
    "hadolint",
    "mix_format",
    "ormolu",
    "perltidy",
    "phpcs",
    "phpstan",
    "rubocop",
    "selene",
    "shellcheck",
    "sorbet",
    "stylua",
    "yamllint",
];

pub(super) fn parser(tool_id: &str) -> Option<&'static str> {
    PARSED.iter().copied().find(|id| *id == tool_id)
}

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
            let deps = sorbet_deps(input.staged, input.scratch_root)?;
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

pub(super) struct PhpstanSetup {
    pub invocation: Invocation,
    pub neon: PathBuf,
    pub neon_text: String,
    pub tmp_dir: PathBuf,
}

pub(super) struct DialyzerSetup {
    pub input_list: PathBuf,
    pub input_text: String,
    pub invocation: Invocation,
}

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
    commands::pkl_lsp_check(&tool.binary, &java, &jar, &natives, &home, files)
        .map_err(|error| execution(TOOL, format!("pkl_lsp classpath: {error}")))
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

pub(super) fn sorbet_deps(staged: &[&str], root: &Path) -> Result<Vec<PathBuf>, RunnerError> {
    let mut deps: Vec<PathBuf> = staged
        .iter()
        .filter(|rel| rel.starts_with("dx-sorbet/dep/"))
        .map(|rel| root.join(rel))
        .collect();
    deps.sort();
    let rbis: Vec<(&str, &str)> = staged
        .iter()
        .filter_map(|rel| tapioca_rbi_gem(rel))
        .collect();
    let gems: BTreeSet<&str> = staged
        .iter()
        .filter_map(|rel| Some(rel.strip_prefix("dx-sorbet/gem/")?.split_once('/')?.0))
        .collect();
    for dir in gems {
        let (gem, locked) = locked_gem(dir);
        let mut described = false;
        for (_, version) in rbis.iter().filter(|(name, _)| *name == gem) {
            if !describes(version, locked) {
                return Err(execution(
                    "sorbet",
                    format!(
                        "{gem}@{version}.rbi describes {gem} {version}, but the bundle has {gem} {locked}; run `tapioca gem {gem}` again and replace the file"
                    ),
                ));
            }
            described = true;
        }
        if !described {
            deps.push(root.join("dx-sorbet/gem").join(dir));
        }
    }
    Ok(deps)
}

fn tapioca_rbi_gem(rel: &str) -> Option<(&str, &str)> {
    let stem = rel.strip_prefix("dx-sorbet/dep/")?.strip_suffix(".rbi")?;
    let name = stem.rsplit_once('/').map_or(stem, |(_, name)| name);
    name.split_once('@')
}

/// Splits the install directory of a gem, `<name>-<version>[-<platform>]` or `<name>-<git revision>`, into its name and its version or revision.
fn locked_gem(dir: &str) -> (&str, &str) {
    let mut end = dir.len();
    while let Some((name, version)) = dir[..end].rsplit_once('-') {
        if is_gem_version(version) && !name.ends_with("-darwin") {
            return (name, version);
        }
        end = name.len();
    }
    dir.rsplit_once('-').unwrap_or((dir, ""))
}

fn is_gem_version(text: &str) -> bool {
    text.split('.').enumerate().all(|(index, part)| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_digit() || (index > 0 && c.is_ascii_alphanumeric()))
    })
}

/// Tapioca names the RBI of a git gem `<gem>@<version>-<revision>.rbi`, and Bundler installs it below a shortened revision.
fn describes(rbi_version: &str, locked: &str) -> bool {
    rbi_version == locked
        || rbi_version
            .split_once('-')
            .is_some_and(|(_, revision)| !locked.is_empty() && revision.starts_with(locked))
}
