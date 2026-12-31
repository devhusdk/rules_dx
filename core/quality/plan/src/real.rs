mod avro;
mod bicep;
mod cfn_lint;
mod check;
mod cmakelint;
mod config_tools;
mod delegated;
mod explicit_steps;
mod helm;
mod jvm;
mod kubeconform;
mod lychee;
mod native;
mod python;
mod read_sources;
mod rustfmt;
mod scalafmt_dialect;
mod schema;
mod scripting;
mod single_run;
mod split;
mod sqlfluff;
mod staging;
mod tool_env;
mod web;
mod weeder;

#[path = "real_fix.rs"]
mod real_fix;

use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;
use std::path::{Path, PathBuf};

use quality_commands::commands::{self, Invocation};
use quality_commands::exec;
use quality_exec_schema::schema::Step;
use quality_exec_schema::scratch::Scratch;

use crate::RunnerError;
use quality_plan_types::outcome::{cleaned, execution};
use quality_request::request::PathTool;

pub(crate) use quality_real_tools::REAL_TOOLS;

pub(crate) use explicit_steps::{
    Surroundings, config_names_sources, reads_staged_names, reads_tool_files,
};
pub(crate) use helm::is_library;
pub(crate) use read_sources::{plans_search_paths, reads_resolves, reads_sources};
#[cfg(test)]
pub(crate) use split::upstream_only_tools;
pub(crate) use split::{is_delegated, split_stage};
pub(crate) use staging::also_reads;

const BICEP_CONFIG_REL: &str = "bicepconfig.json";
const BICEP_HOME_REL: &str = "dx-bicep/home";
const PKL_LSP_HOME_REL: &str = ".dx-pkl-lsp/home";
const TERRAFORM_PLUGIN_DIRS_ENV: &str = "DX_TERRAFORM_PLUGIN_DIRS";
const TERRAFORM_EMPTY_MIRROR_REL: &str = "dx-terraform/empty-mirror";
const DEADNIX_SHIPPED: &str = include_str!("../../configs/deadnix/config.txt");
const ZANUDA_SHIPPED: &str = include_str!("../../configs/zanuda/config.txt");
const ZANUDA_OPT_IN: &[&str] = &["exc_failwith", "mutability_check"];
const JULIALINT_SHIPPED: &str = include_str!("../../configs/julialint/config.toml");

#[derive(Clone)]
pub(crate) struct RealTool {
    pub args: Vec<String>,
    pub binary: PathBuf,
    pub config_rel: Option<String>,
    pub dialect: Option<String>,
    pub dll_dirs: Vec<PathBuf>,
    pub edition: Option<String>,
    pub extra_env: Vec<(String, String)>,
    pub nested: bool,
    pub path_tools: Vec<PathTool>,
    pub search_paths: Vec<PathBuf>,
    pub tool_files: Vec<(String, Vec<u8>)>,
    pub upstream_diagnostics: Vec<PathBuf>,
}

impl RealTool {
    fn bound_config(&self) -> Option<&[u8]> {
        let rel = self.config_rel.as_deref()?;
        self.tool_files
            .iter()
            .find(|entry| entry.0 == rel)
            .map(|entry| entry.1.as_slice())
    }

    fn nested_dir(&self) -> String {
        self.config_rel
            .as_deref()
            .filter(|_| self.nested)
            .map(parent_rel)
            .unwrap_or_default()
    }
}

pub(crate) struct RealBackend {
    scratch_parent: PathBuf,
    tools: BTreeMap<String, RealTool>,
    unsafe_fixes: bool,
}

impl RealBackend {
    pub(crate) fn fresh_scratch(&self, tool_id: &str) -> Result<Scratch, RunnerError> {
        Scratch::create(&self.scratch_parent)
            .map_err(|err| execution(tool_id, format!("scratch: {err}")))
    }

    #[must_use]
    pub(crate) fn new(tools: BTreeMap<String, RealTool>, scratch_parent: PathBuf) -> Self {
        Self {
            scratch_parent,
            tools,
            unsafe_fixes: false,
        }
    }

    pub(crate) fn tool(&self, tool_id: &str) -> Result<&RealTool, RunnerError> {
        self.tools
            .get(tool_id)
            .ok_or_else(|| RunnerError::UnknownTool {
                tool_id: tool_id.to_owned(),
            })
    }

    #[must_use]
    pub(crate) const fn with_unsafe_fixes(mut self, unsafe_fixes: bool) -> Self {
        self.unsafe_fixes = unsafe_fixes;
        self
    }
}

fn lines_of(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

fn deadnix_reports(tool: &RealTool) -> Result<(bool, bool), RunnerError> {
    let text = match (tool.config_rel.as_deref(), tool.bound_config()) {
        (None, _) => DEADNIX_SHIPPED,
        (Some(_), Some(bytes)) => std::str::from_utf8(bytes)
            .map_err(|err| execution("deadnix", format!("config is not UTF-8: {err}")))?,
        (Some(rel), None) => {
            return Err(execution("deadnix", format!("config {rel} is not staged")));
        }
    };
    let reports = |name: &str| text.lines().map(str::trim).any(|line| line == name);
    Ok((reports("lambda-arg"), reports("lambda-pattern-names")))
}

// Why: yamlfmt ends lines with CRLF on Windows and LF elsewhere unless it is told which.
fn yamlfmt_defaults(tool: &RealTool) -> Result<commands::YamlfmtDefaults, RunnerError> {
    let own = match (tool.config_rel.as_deref(), tool.bound_config()) {
        (None, _) => "",
        (Some(_), Some(bytes)) => std::str::from_utf8(bytes)
            .map_err(|err| execution("yamlfmt", format!("config is not UTF-8: {err}")))?,
        (Some(rel), None) => {
            return Err(execution("yamlfmt", format!("config {rel} is not staged")));
        }
    };
    let chooses_line_ending = own
        .lines()
        .filter_map(|line| line.split('#').next())
        .any(|line| line.contains("line_ending"));
    Ok(commands::YamlfmtDefaults {
        line_ending: !chooses_line_ending,
        document_start: tool.args.iter().any(|arg| arg == "document_start"),
    })
}

fn resolves_launcher(tool_id: &str) -> bool {
    tool_id == "psscriptanalyzer"
}

fn missing_base(tool_id: &str) -> RunnerError {
    execution(
        tool_id,
        format!(
            "invariant: {tool_id} reached the runner with no bound config; the shipped config should be bound (dx bug)"
        ),
    )
}

pub(crate) fn parse_subject(tool_id: &str, tool: &RealTool) -> Option<String> {
    match tool_id {
        "container_structure_test" | "trivy_image_config" => Some(
            Path::new(tool.args.first()?)
                .file_name()?
                .to_str()?
                .to_owned(),
        ),
        "helm" | "trivy_config" => config_tools::helm_chart_root(tool),
        "ast_grep" | "shfmt" => Some(String::from_utf8_lossy(tool.bound_config()?).into_owned()),
        _ => None,
    }
}

pub(crate) fn step_parsers(
    backend: &RealBackend,
    tool_id: &str,
    capability: &str,
    steps: &[Step],
) -> Result<Vec<String>, RunnerError> {
    let tool = backend.tool(tool_id)?;
    if tool_id == bicep::SPLIT.id {
        return Ok(bicep::parsers(capability)
            .iter()
            .zip(steps)
            .map(|(parser, _)| (*parser).to_owned())
            .collect());
    }
    if explicit_steps::is_explicit(tool_id, capability) {
        return Ok(match tool_id {
            "capnp" | "flatc" | "thrift" => steps
                .iter()
                .map(|_| schema::schema_parser(tool_id, capability))
                .collect(),
            "buf" => {
                let (first, rest) = match capability {
                    "format" => ("buf_format", "buf_format"),
                    "typecheck" => ("buf_build", "buf_build"),
                    _ => ("buf_lint", "buf_breaking"),
                };
                iter::once(first)
                    .chain(iter::repeat(rest))
                    .zip(steps)
                    .map(|(parser, _)| parser.to_owned())
                    .collect()
            }
            "cue" => steps.iter().map(|_| "cue_vet".to_owned()).collect(),
            "opa" => steps.iter().map(|_| "opa_check".to_owned()).collect(),
            "pkl" => steps.iter().map(|_| "pkl_eval".to_owned()).collect(),
            "qmllint" => steps
                .iter()
                .map(|_| native::qmllint_parser(capability).to_owned())
                .collect(),
            "terraform" => steps
                .iter()
                .zip(
                    [
                        "terraform_preflight",
                        "terraform_init",
                        "terraform_validate",
                    ]
                    .iter()
                    .cycle(),
                )
                .map(|(_, parser)| (*parser).to_owned())
                .collect(),
            "trivy_config" => config_tools::trivy_config_parsers(tool, steps),
            "avro_tools"
            | "helm"
            | "redocly"
            | "ty"
            | "ast_grep"
            | "container_structure_test"
            | "credo"
            | "dialyzer"
            | "elvis"
            | "fortitude"
            | "fsharplint"
            | "jet"
            | "julialint"
            | "luals"
            | "markdown_check"
            | "pkl_lsp"
            | "pmd"
            | "regal"
            | "scalafix"
            | "schema_check"
            | "spotbugs"
            | "sqlfluff"
            | "tflint"
            | "trivy_image_config"
            | "weeder"
            | "zanuda" => steps.iter().map(|_| tool_id.to_owned()).collect(),
            _ => return Err(execution(tool_id, format!("{tool_id} has no parser"))),
        });
    }
    let parser = single_run::parser(tool_id)
        .or_else(|| config_tools::parser(tool_id, capability))
        .or_else(|| jvm::parser(tool_id))
        .or_else(|| native::parser(tool_id, tool, capability))
        .or_else(|| python::parser(tool_id, capability))
        .or_else(|| scripting::parser(tool_id))
        .or_else(|| web::parser(tool_id, capability))
        .or_else(|| {
            [
                cfn_lint::SPLIT.id,
                "cmakelint",
                kubeconform::SPLIT.id,
                rustfmt::SPLIT.id,
            ]
            .into_iter()
            .find(|id| *id == tool_id)
        });
    steps
        .iter()
        .map(|_| {
            parser
                .map(str::to_owned)
                .ok_or_else(|| execution(tool_id, format!("{tool_id} has no parser")))
        })
        .collect()
}

fn fortran_free_form(path: &Path) -> bool {
    !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("f"))
}

fn parent_rel(rel: &str) -> String {
    Path::new(rel)
        .parent()
        .and_then(|parent| parent.to_str())
        .unwrap_or_default()
        .to_owned()
}

fn sole<T>(items: &[T]) -> Option<&T> {
    items.first().filter(|_| items.len() == 1)
}

fn has_extension<P: AsRef<Path>>(path: P, extension: &str) -> bool {
    path.as_ref()
        .extension()
        .is_some_and(|found| found == extension)
}

#[cfg(test)]
pub(crate) use split::split_tool_ids;
#[cfg(test)]
pub(crate) use staging::BASE_TOOLS;

#[cfg(test)]
mod tests {
    mod crash_runs;
    mod finding_runs;
    mod planned_paths;

    use super::{REAL_TOOLS, resolves_launcher, tool_env};
    use alloc::collections::{BTreeMap, BTreeSet};
    use quality_exec_schema::schema::Runfiles;

    fn parsers_of(tool_id: &str) -> BTreeSet<String> {
        let backend = super::RealBackend {
            scratch_parent: std::path::PathBuf::new(),
            tools: BTreeMap::from([(tool_id.to_owned(), planned_paths::plain_tool())]),
            unsafe_fixes: false,
        };
        let steps = vec![quality_exec_schema::schema::Step::default(); 3];
        ["format", "lint", "typecheck"]
            .into_iter()
            .filter_map(|capability| {
                super::step_parsers(&backend, tool_id, capability, &steps).ok()
            })
            .flatten()
            .collect()
    }

    #[test]
    fn a_tool_that_fails_without_a_word_never_passes() {
        let names = ["/s/a.txt"];
        let rels = ["a.txt"];
        let texts: [&[u8]; 1] = [b"a\n"];
        let docs: [(&str, &[u8]); 1] = [("a.txt", b"a\n")];
        let batch = quality_parse::Batch {
            argv: &[],
            around: &[],
            config: None,
            cwd: std::path::Path::new("/s"),
            docs: &docs,
            names: &names,
            recheck: false,
            rels: &rels,
            staged: &names,
            subject: None,
            texts: &texts,
        };
        let silent = quality_parse::Output {
            code: Some(70),
            stderr: Vec::new(),
            stdout: Vec::new(),
        };
        let mut tried = 0usize;
        let mut passed = Vec::new();
        for &tool_id in REAL_TOOLS {
            for parser in parsers_of(tool_id) {
                tried += 1;
                let read = quality_parse::parse_output(tool_id, &parser, &silent, &batch);
                if read.is_ok_and(|found| found.is_empty()) {
                    passed.push(format!("{tool_id}: {parser}"));
                }
            }
        }
        assert!(tried > 0, "no registered tool has a parser");
        assert!(passed.is_empty(), "{passed:#?}");
    }

    #[test]
    fn sole_yields_only_a_single_item() {
        assert_eq!(super::sole::<u8>(&[]), None);
        assert_eq!(super::sole(&[7u8]), Some(&7u8));
        assert_eq!(super::sole(&[7u8, 8u8]), None);
    }

    #[test]
    fn python_tools_read_their_own_runfiles_everywhere() {
        for tool_id in [
            "ansible_lint",
            "cfn_lint",
            "cmakelint",
            "djlint",
            "docstrfmt",
            "mbake",
            "pydoclint",
            "rst2html",
            "sqlfluff",
            "yamllint",
        ] {
            assert_eq!(tool_env::runfiles(tool_id), Runfiles::Own, "{tool_id}");
        }
    }

    #[test]
    fn the_powershell_launcher_is_resolved_through_symlinks() {
        assert!(resolves_launcher("psscriptanalyzer"));
        assert!(!resolves_launcher("buildifier"));
    }

    #[test]
    fn julia_launchers_keep_their_symlink_path() {
        assert!(!resolves_launcher("julia_format"));
        assert!(!resolves_launcher("julialint"));
    }

    #[test]
    fn javascript_tools_take_a_manifest_only_when_present() {
        for tool_id in [
            "asciidoctor",
            "eslint",
            "gplint",
            "graphql_eslint",
            "prettier",
            "redocly",
            "remark",
            "stylelint",
        ] {
            assert_eq!(
                tool_env::runfiles(tool_id),
                Runfiles::OwnIfPresent,
                "{tool_id}"
            );
        }
    }

    #[test]
    fn a_tool_that_finds_its_own_tree_is_left_alone() {
        for tool_id in ["buildifier", "biome"] {
            assert_eq!(tool_env::runfiles(tool_id), Runfiles::None, "{tool_id}");
        }
    }

    #[test]
    fn keep_sorted_runner_edge_is_present() {
        assert!(REAL_TOOLS.contains(&"keep_sorted"));
    }

    #[test]
    fn quality_tools_page_lists_every_real_tool() {
        const QUALITY_TOOLS_DOC: &str =
            include_str!("../../../../docs/cli/commands/quality-tools.md");
        let listed: Vec<&str> = QUALITY_TOOLS_DOC
            .lines()
            .filter_map(|line| line.strip_prefix("| `"))
            .filter_map(|row| row.split_once(" |").map(|(names, _)| names))
            .flat_map(|names| names.split(", "))
            .map(|name| name.trim().trim_matches('`'))
            .collect();
        for &tool_id in REAL_TOOLS {
            assert!(
                listed.contains(&tool_id),
                "{tool_id} has no row in docs/cli/commands/quality-tools.md"
            );
        }
    }

    #[test]
    fn quality_tools_page_not_on_cells_match_the_tool_registry() {
        const QUALITY_TOOLS_DOC: &str =
            include_str!("../../../../docs/cli/commands/quality-tools.md");
        let text = std::fs::read_to_string(dx_testing::env_file("DX_TOOLS_SUPPORT_JSON"))
            .expect("tool support json");
        let support: BTreeMap<String, Vec<serde_json::Value>> =
            serde_json::from_str(&text).expect("tool support parses");
        let not_on: BTreeMap<&str, BTreeSet<BTreeSet<&str>>> = support
            .iter()
            .map(|(id, entries)| {
                let sets = entries
                    .iter()
                    .map(|entry| {
                        let unsupported = entry.get("unsupported").and_then(|u| u.as_object());
                        dx_platforms::HOST_PLATFORMS
                            .iter()
                            .copied()
                            .filter(|p| unsupported.is_some_and(|u| u.contains_key(*p)))
                            .collect()
                    })
                    .collect();
                (id.as_str(), sets)
            })
            .collect();
        let mut in_table = false;
        let mut checked = 0;
        for line in QUALITY_TOOLS_DOC.lines() {
            if line
                .split('|')
                .map(str::trim)
                .eq(["", "Tool", "Checks", "Not on", ""])
            {
                in_table = true;
                continue;
            }
            if !line.starts_with('|') {
                in_table = false;
            }
            let Some(tool_row) = line.strip_prefix("| `").filter(|_| in_table) else {
                continue;
            };
            let cells: Vec<&str> = tool_row.split(" |").map(str::trim).collect();
            let cell: BTreeSet<&str> = cells[2]
                .split(", ")
                .filter(|name| !name.is_empty())
                .map(|name| name.trim().trim_matches('`'))
                .collect();
            for name in cells[0]
                .split(", ")
                .map(|name| name.trim().trim_matches('`'))
            {
                let sets = not_on
                    .get(name)
                    .unwrap_or_else(|| panic!("{name} is not in the tool registry"));
                let Some(want) = sets.first().filter(|_| sets.len() == 1) else {
                    continue;
                };
                assert_eq!(&cell, want, "Not on cell of {name}");
                checked += 1;
            }
        }
        assert!(checked > 0, "no Not on cell was checked");
    }
}
