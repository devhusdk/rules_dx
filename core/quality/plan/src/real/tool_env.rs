use super::explicit_steps::staged_path;
use super::{
    BICEP_HOME_REL, PKL_LSP_HOME_REL, RealTool, RunnerError, TERRAFORM_PLUGIN_DIRS_ENV, execution,
};
use dx_host::Os;
use quality_exec_schema::env_key;
use quality_exec_schema::schema::{
    EXECROOT, Globs, Report, Results, Runfiles, SCRATCH, SCRATCH_PARENT,
};
use quality_plan_types::cue;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const RUNFILES: &[(&str, Runfiles)] = &[
    ("ansible_lint", Runfiles::Own),
    ("asciidoctor", Runfiles::OwnIfPresent),
    ("cfn_lint", Runfiles::Own),
    ("cmakelint", Runfiles::Own),
    ("csharpier", Runfiles::Own),
    ("djlint", Runfiles::Own),
    ("docstrfmt", Runfiles::Own),
    ("eslint", Runfiles::OwnIfPresent),
    ("fantomas", Runfiles::Own),
    ("gplint", Runfiles::OwnIfPresent),
    ("graphql_eslint", Runfiles::OwnIfPresent),
    ("mbake", Runfiles::Own),
    ("prettier", Runfiles::OwnIfPresent),
    ("pydoclint", Runfiles::Own),
    ("redocly", Runfiles::OwnIfPresent),
    ("remark", Runfiles::OwnIfPresent),
    ("rst2html", Runfiles::Own),
    ("rubocop", Runfiles::Own),
    ("sqlfluff", Runfiles::Own),
    ("stylelint", Runfiles::OwnIfPresent),
    ("yamllint", Runfiles::Own),
];

pub(super) const LATEXINDENT_CRUFT_REL: &str = ".dx-latexindent";

const COMPILED_MODULES_EXISTING: Op =
    Op::Set("RULES_JULIA_COMPILED_MODULES", Value::Text("existing"));
const NO_COLOR: Op = Op::Set("NO_COLOR", Value::Text("1"));

const SYSTEM32_PATH: Op = Op::WindowsSet("PATH", Value::System32);

const ROWS: &[Row] = &[
    Row {
        ops: &[
            Op::Set("HOME", Value::ScratchDir(BICEP_HOME_REL)),
            Op::Set("USERPROFILE", Value::ScratchDir(BICEP_HOME_REL)),
            Op::Set(
                "DOTNET_BUNDLE_EXTRACT_BASE_DIR",
                Value::Scratch("dx-bicep/home/extract"),
            ),
            Op::Set("DOTNET_CLI_TELEMETRY_OPTOUT", Value::Text("1")),
            Op::Set("DOTNET_NOLOGO", Value::Text("1")),
            Op::Set("DOTNET_SYSTEM_GLOBALIZATION_INVARIANT", Value::Text("1")),
        ],
        tool: "bicep",
    },
    Row {
        ops: &[Op::Set("BUF_CACHE_DIR", Value::ScratchDir("dx-buf/cache"))],
        tool: "buf",
    },
    Row {
        ops: &[Op::Set("TEXMFCNF", Value::TexLiveConfig)],
        tool: "chktex",
    },
    Row {
        ops: &[
            Op::Set("CUE_CACHE_DIR", Value::Scratch(".dx-cue-state/cache")),
            Op::Set("CUE_CONFIG_DIR", Value::Scratch(".dx-cue-state/config")),
        ],
        tool: "cue",
    },
    Row {
        ops: &[Op::Set("DART_SUPPRESS_ANALYTICS", Value::Text("true"))],
        tool: "dart",
    },
    Row {
        ops: &[SYSTEM32_PATH],
        tool: "dialyzer",
    },
    Row {
        ops: &[Op::Set("PYTHONUTF8", Value::Text("1"))],
        tool: "docstrfmt",
    },
    Row {
        ops: &[COMPILED_MODULES_EXISTING],
        tool: "jet",
    },
    Row {
        ops: &[COMPILED_MODULES_EXISTING],
        tool: "julia_format",
    },
    Row {
        ops: &[COMPILED_MODULES_EXISTING],
        tool: "julialint",
    },
    Row {
        ops: &[
            Op::Set("HOME", Value::ScratchDir("dx-latexindent/home")),
            Op::Set("USERPROFILE", Value::ScratchDir("dx-latexindent/home")),
            Op::MakeDir(LATEXINDENT_CRUFT_REL),
            Op::WindowsSet("LC_ALL", Value::Text("C")),
            Op::WindowsSet(
                "PAR_GLOBAL_TEMP",
                Value::BesideScratchDir("dx-latexindent-par"),
            ),
        ],
        tool: "latexindent",
    },
    Row {
        ops: &[
            NO_COLOR,
            Op::Set("TERM", Value::Text("dumb")),
            Op::Set("COLUMNS", Value::Text("100000")),
            Op::Set("PYTHONUTF8", Value::Text("1")),
        ],
        tool: "mbake",
    },
    Row {
        ops: &[
            Op::Set("USERPROFILE", Value::Scratch(PKL_LSP_HOME_REL)),
            Op::Set("APPDATA", Value::Scratch(PKL_LSP_HOME_REL)),
            Op::Set("LOCALAPPDATA", Value::Scratch(PKL_LSP_HOME_REL)),
            SYSTEM32_PATH,
        ],
        tool: "pkl_lsp",
    },
    Row {
        ops: &[NO_COLOR],
        tool: "prettier",
    },
    Row {
        ops: &[
            NO_COLOR,
            Op::Set("REDOCLY_TELEMETRY", Value::Text("off")),
            Op::Set("REDOCLY_SUPPRESS_UPDATE_NOTICE", Value::Text("true")),
        ],
        tool: "redocly",
    },
    Row {
        ops: &[Op::Set("NODE_NO_WARNINGS", Value::Text("1"))],
        tool: "stylelint",
    },
    Row {
        ops: &[
            Op::Unset(TERRAFORM_PLUGIN_DIRS_ENV),
            Op::Unset("TF_DATA_DIR"),
            Op::Unset("TF_PLUGIN_CACHE_DIR"),
            Op::UnsetPrefix("TF_CLI_ARGS"),
            Op::Set(
                "TF_CLI_CONFIG_FILE",
                Value::ScratchFile("dx-terraform/cli.tfrc"),
            ),
            Op::Set("TF_IN_AUTOMATION", Value::Text("1")),
            Op::Set("CHECKPOINT_DISABLE", Value::Text("1")),
        ],
        tool: "terraform",
    },
    Row {
        ops: &[
            Op::Unset("TFLINT_CONFIG_FILE"),
            Op::Set("TFLINT_PLUGIN_DIR", Value::ScratchDir("dx-tflint-plugins")),
            Op::Set("TFLINT_LOG", Value::Text("")),
        ],
        tool: "tflint",
    },
    Row {
        ops: &[Op::Unset("SOURCE_DATE_EPOCH")],
        tool: "tinymist",
    },
    Row {
        ops: &[
            NO_COLOR,
            Op::Set("TOMBI_CACHE_HOME", Value::Scratch("dx-tombi/cache")),
        ],
        tool: "tombi",
    },
    Row {
        ops: &[NO_COLOR],
        tool: "typstyle",
    },
    Row {
        ops: &[Op::Absolute("OCAMLLIB")],
        tool: "zanuda",
    },
];

#[derive(Debug, Clone, Copy)]
enum Value {
    BesideScratchDir(&'static str),
    Scratch(&'static str),
    ScratchDir(&'static str),
    ScratchFile(&'static str),
    System32,
    TexLiveConfig,
    Text(&'static str),
}

#[derive(Debug, Clone, Copy)]
enum Op {
    Absolute(&'static str),
    MakeDir(&'static str),
    Set(&'static str, Value),
    Unset(&'static str),
    UnsetPrefix(&'static str),
    WindowsSet(&'static str, Value),
}
struct Row {
    ops: &'static [Op],
    tool: &'static str,
}

enum Change {
    Absolute(&'static str),
    MakeDir(&'static str),
    Set(&'static str, Value, Option<String>),
    Unset(&'static str),
    UnsetPrefix(&'static str),
}

#[derive(Debug, Default)]
pub(super) struct Made {
    pub archives: Vec<(String, String)>,
    pub copies: Vec<(String, String)>,
    pub dirs: Vec<String>,
    pub extracts: Vec<(String, String)>,
    pub files: Vec<(String, String)>,
    pub outputs: Vec<String>,
}

pub(super) fn runfiles(tool_id: &str) -> Runfiles {
    RUNFILES
        .iter()
        .find(|&&(tool, _)| tool == tool_id)
        .map_or(Runfiles::None, |&(_, mode)| mode)
}

fn changes(
    tool_id: &str,
    tool: &RealTool,
    program: Option<&Path>,
    os: Os,
) -> Result<Vec<Change>, RunnerError> {
    let rows = ROWS.iter().filter(|row| {
        row.tool == tool_id
            || tool
                .path_tools
                .iter()
                .any(|helper| helper.name == row.tool && program == Some(helper.binary.as_path()))
    });
    let mut out = Vec::new();
    for op in rows.flat_map(|row| row.ops.iter()) {
        out.push(match *op {
            Op::Absolute(key) => Change::Absolute(key),
            Op::MakeDir(rel) => Change::MakeDir(rel),
            Op::Unset(key) => Change::Unset(key),
            Op::UnsetPrefix(prefix) => Change::UnsetPrefix(prefix),
            Op::WindowsSet(..) if os != Os::Windows => continue,
            Op::Set(key, value) | Op::WindowsSet(key, value) => {
                let planned = template(tool_id, tool, value)?;
                if matches!(value, Value::System32) && planned.is_none() {
                    continue;
                }
                Change::Set(key, value, planned)
            }
        });
    }
    Ok(out)
}

fn utf8<'path>(tool_id: &str, path: &'path Path) -> Result<&'path str, RunnerError> {
    path.to_str()
        .ok_or_else(|| execution(tool_id, format!("path is not UTF-8: {}", path.display())))
}

fn tex_live_config(tool_id: &str, binary: &Path) -> Result<String, RunnerError> {
    let root = binary.ancestors().nth(3).ok_or_else(|| {
        execution(
            tool_id,
            format!("{} is not in a TeX Live bin dir", binary.display()),
        )
    })?;
    let anchored = if binary.is_absolute() {
        root.to_path_buf()
    } else {
        Path::new(EXECROOT).join(root)
    };
    Ok(utf8(tool_id, &anchored.join("texmf-dist").join("web2c"))?.to_owned())
}

pub(super) fn resolved_args(tool_id: &str, tool: &RealTool) -> Vec<String> {
    if tool_id != "pkl_lsp" {
        return Vec::new();
    }
    tool.path_tools
        .iter()
        .filter(|helper| helper.name == "java")
        .filter_map(|helper| {
            Path::new(EXECROOT)
                .join(&helper.binary)
                .to_str()
                .map(str::to_owned)
        })
        .collect()
}

pub(super) fn short_tmp(tool_id: &str) -> bool {
    matches!(tool_id, "docstrfmt" | "terraform" | "tflint")
}

pub(super) fn subcommand(argv: &[OsString]) -> &str {
    argv.iter()
        .skip(1)
        .filter_map(|arg| arg.to_str())
        .find(|arg| !arg.starts_with('-'))
        .unwrap_or_default()
}

fn results(codes: &[i32], phrases: &[&str], report: Report) -> Results {
    Results {
        codes: codes.to_vec(),
        phrases: phrases.iter().map(|&phrase| phrase.to_owned()).collect(),
        report,
    }
}

const RUBOCOP_MISSING: [&str; 2] = ["cannot load such file -- ", "Unable to find gem "];

pub(super) fn check_results(tool_id: &str, subcommand: &str) -> Results {
    let codes: &[i32] = match tool_id {
        "bicep" if subcommand == "format" => &[0],
        "terraform" if subcommand == "fmt" => &[0, 2, 3],
        "buildifier" | "fsharplint" | "jet" | "julialint" | "markdown_check"
        | "psscriptanalyzer" | "qmlformat" | "schema_check" | "spotbugs" | "trivy_config"
        | "trivy_image_config" | "xml_check" | "zanuda" => &[0],
        "ansible_lint" | "dialyzer" | "jsonnet_lint" | "lychee" | "perlcritic" | "perltidy"
        | "stylelint" | "swiftlint" | "typos" => &[0, 2],
        "buf" | "sorbet" => &[0, 100],
        "erlfmt" => &[0, 1, 4],
        "cfn_lint" => &[0, 2, 4, 6, 8, 10, 12, 14],
        "chktex" | "phpcs" => &[0, 1, 2, 3],
        "dart" => &[0, 1, 2, 3, 65],
        "fantomas" => &[0, 1, 99],
        "gersemi" => &[0, 1, 123],
        "jsonnetfmt" | "mbake" | "opa" | "prettier" | "remark" | "rubocop" | "tflint" | "vale" => {
            &[0, 1, 2]
        }
        "ormolu" => &[0, 3, 4, 5, 6, 11, 100, 102],
        "pkl" => &[0, 1, 11],
        "pmd" => &[0, 4, 5],
        "qmllint" => &[-1, 0, 255],
        "detekt" | "regal" => &[0, 2, 3],
        "scalafix" => &[0, 32, 64, 96, 256],
        "weeder" => &[0, 228],
        "zizmor" => &[0, 10, 11, 12, 13, 14],
        _ => &[0, 1],
    };
    let report = match tool_id {
        "bicep" if subcommand == "lint" => Report::Json,
        "bicep" | "cue" | "ty" => Report::Located,
        "helm" if subcommand == "lint" => Report::Dirs,
        "terraform" if subcommand == "fmt" => Report::Files,
        "checkmake" | "clang_format" | "cmakelint" | "csharpier" | "djlint" | "docstrfmt"
        | "elvis" | "erlfmt" | "gersemi" | "google_java_format" | "jsonnet_lint"
        | "julia_format" | "keep_sorted" | "ktfmt" | "mbake" | "mix_format" | "nixfmt" | "opa"
        | "ormolu" | "prettier" | "pydoclint" | "rustfmt" | "scalafmt" | "shfmt" | "stylua"
        | "taplo" | "yamlfmt" | "yamllint" => Report::Files,
        "ast_grep" | "biome" | "credo" | "eslint" | "fantomas" | "gplint" | "graphql_eslint"
        | "hadolint" | "hlint" | "kubeconform" | "phpstan" | "pkl_lsp" | "qmllint" | "redocly"
        | "regal" | "remark" | "rubocop" | "sqlfluff" | "staticcheck" | "swiftlint"
        | "terraform" | "tflint" | "vale" => Report::Json,
        _ => Report::None,
    };
    let phrases = match tool_id {
        "cue" => [
            ["\n    .", "\n+++ "].as_slice(),
            &cue::MODULE_ERRORS,
            &cue::VALUE_ERRORS,
        ]
        .concat(),
        "detekt" => vec!["Run failed with "],
        "helm" if subcommand == "lint" => vec!["Error: failed to parse "],
        "redocly" => vec![
            "Failed to parse API description at ",
            "Something went wrong when processing ",
        ],
        "phpstan" => vec!["[ERROR] No files found to analyse."],
        "rubocop" => RUBOCOP_MISSING.to_vec(),
        _ => Vec::new(),
    };
    results(codes, &phrases, report)
}

pub(super) fn fix_results(tool_id: &str) -> Results {
    let (codes, report): (&[i32], Report) = match tool_id {
        "ansible_lint" => (&[0, 2, 8], Report::None),
        "bicep" => (&[0], Report::None),
        "csharpier" | "google_java_format" | "julia_format" | "ktfmt" | "mix_format"
        | "sqlfluff" => (&[0, 1], Report::Files),
        "dart" => (&[0, 65], Report::Files),
        "djlint" => (&[0, 1], Report::None),
        "erlfmt" => (&[0, 1, 4], Report::Files),
        "eslint" => (&[0, 1], Report::Json),
        "gersemi" => (&[0, 1, 123], Report::Files),
        "ormolu" => (&[0, 3, 4, 5, 6, 11, 102], Report::Files),
        "perltidy" | "prettier" | "remark" => (&[0, 2], Report::Files),
        "scalafix" => (&[0, 2, 16, 18, 64, 66, 80, 82, 256], Report::Files),
        "typos" => (&[0, 2], Report::None),
        _ => (&[0, 1, 2], Report::Files),
    };
    let phrases: &[&str] = match tool_id {
        "rubocop" => &RUBOCOP_MISSING,
        "scalafix" => &["No rules requested to run"],
        "sqlfluff" => &[" unfixable linting violations found]"],
        _ => &[],
    };
    results(codes, phrases, report)
}

pub(super) fn globs(tool_id: &str) -> Globs {
    match tool_id {
        "lychee" | "mix_format" | "taplo" => Globs::Paths,
        "tombi" => Globs::CwdPaths,
        "typos" | "yamlfmt" | "yamllint" => Globs::Relative,
        _ => Globs::Literal,
    }
}

pub(super) fn lock(tool_id: &str, os: Os) -> String {
    match (tool_id, os) {
        ("latexindent", Os::Windows) => format!("{SCRATCH_PARENT}/dx-latexindent-par.lock"),
        _ => String::new(),
    }
}

pub(super) fn sort_json(tool_id: &str) -> bool {
    matches!(tool_id, "luals" | "lychee" | "terraform")
}

pub(super) fn scrub(tool_id: &str) -> Vec<String> {
    let patterns: &[&str] = match tool_id {
        "biome" => &[r#""duration":#"#, r#""scannerDuration":#"#],
        "cfn_lint" => &[r#"Id": "*-*-*-*-*""#],
        "checkmake" => &["#/#/# #:#:# ", "Running rule '*'..."],
        "container_structure_test" => &[r#"time="*""#],
        "csharpier" => &["files in #ms."],
        "dart" => &["in #.# seconds"],
        "dialyzer" => &["done in #m#.#s"],
        "lychee" => &[r#""secs": #"#, r#""nanos": #"#],
        "redocly" => &["validated in #ms"],
        "sqlfluff" => &[r#""timings": {*}"#],
        "terraform" => &[r#""@timestamp":"*""#],
        "trivy_config" => &[
            r#""ReportID": "*""#,
            r#""CreatedAt": "*""#,
            "#-#-#T#:#:#*\t",
            "\tINFO\t*\n",
        ],
        "trivy_image_config" => &[r#""ReportID": "*""#, r#""CreatedAt": "*""#],
        _ => &[],
    };
    patterns.iter().map(|&pattern| pattern.to_owned()).collect()
}

fn template(tool_id: &str, tool: &RealTool, value: Value) -> Result<Option<String>, RunnerError> {
    Ok(match value {
        Value::Scratch(rel) | Value::ScratchDir(rel) | Value::ScratchFile(rel) => {
            Some(utf8(tool_id, &staged_path(Path::new(SCRATCH), rel))?.to_owned())
        }
        Value::TexLiveConfig => Some(tex_live_config(tool_id, &tool.binary)?),
        Value::Text(text) => Some(text.to_owned()),
        Value::BesideScratchDir(rel) => {
            Some(utf8(tool_id, &staged_path(Path::new(SCRATCH_PARENT), rel))?.to_owned())
        }
        Value::System32 => host_value(value).and_then(|path| path.to_str().map(str::to_owned)),
    })
}

fn edit(env: &mut Vec<(OsString, OsString)>, change: &Change, exec_root: &Path) {
    match *change {
        Change::Absolute(key) => {
            for pair in env.iter_mut().filter(|pair| pair.0 == key) {
                if Path::new(&pair.1).is_relative() {
                    pair.1 = exec_root.join(&pair.1).into_os_string();
                }
            }
        }
        Change::Unset(name) => env.retain(|pair| !env_key::is(&pair.0, name)),
        Change::UnsetPrefix(prefix) => env.retain(|pair| {
            !pair
                .0
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with(prefix)
        }),
        Change::MakeDir(_) | Change::Set(..) => {}
    }
}

fn host_value(value: Value) -> Option<PathBuf> {
    match value {
        Value::System32 => {
            std::env::var_os("SystemRoot").map(|root| Path::new(&root).join("System32"))
        }
        Value::BesideScratchDir(_)
        | Value::Scratch(_)
        | Value::ScratchDir(_)
        | Value::ScratchFile(_)
        | Value::TexLiveConfig
        | Value::Text(_) => None,
    }
}

pub(super) fn plan(
    tool_id: &str,
    tool: &RealTool,
    program: Option<&Path>,
    env: &mut Vec<(OsString, OsString)>,
    os: Os,
) -> Result<Made, RunnerError> {
    let mut made = Made::default();
    for change in changes(tool_id, tool, program, os)? {
        let (key, value, planned) = match change {
            Change::MakeDir(rel) => {
                made.dirs
                    .push(utf8(tool_id, &staged_path(Path::new(SCRATCH), rel))?.to_owned());
                continue;
            }
            Change::Set(key, value, planned) => (key, value, planned),
            Change::Absolute(_) | Change::Unset(_) | Change::UnsetPrefix(_) => {
                edit(env, &change, Path::new(EXECROOT));
                continue;
            }
        };
        let Some(text) = planned else {
            return Err(execution(
                tool_id,
                format!("{tool_id} env {key} has no split plan"),
            ));
        };
        match value {
            Value::BesideScratchDir(_) | Value::ScratchDir(_) => made.dirs.push(text.clone()),
            Value::ScratchFile(_) => made.files.push((text.clone(), String::new())),
            Value::Scratch(_) | Value::System32 | Value::TexLiveConfig | Value::Text(_) => {}
        }
        env_key::set(env, key, OsString::from(text));
    }
    Ok(made)
}
