#![deny(clippy::indexing_slicing, clippy::string_slice)]

use serde as _;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::Duration;
use thiserror as _;

use dx_process_core::capture;

use cc_context::{AqueryGraph, CompilerBanner, Error};

const USAGE: &str = "Usage: bazel run //cc/private/tools/context:qualify -- --target <label>... \
[--compiler <name>] [--output <file>] [--bazel <bin>] [-- <bazel flags>...]";

const IDENTITIES: [&str; 2] = [
    "//cc/private/tools/context:identity",
    "//cc/private/tools/context:identity_exec",
];

const BANNER: &str = "//cc/private/tools/context:compiler_banner";

const BAZEL_TIMEOUT: Duration = Duration::from_secs(3600);

const COMPILE_ARGV: &str = "--starlark:expr=json.encode([{\"argv\": a.argv, \"outputs\": [f.path for f in a.outputs.to_list()]} for a in getattr(target, \"actions\", []) if a.mnemonic == \"CppCompile\"])";

struct Runner {
    bazel: String,
    cwd: PathBuf,
    log: Vec<String>,
}

impl Runner {
    fn bazel(&mut self, verb: &[&str], extra: &[String]) -> Result<String, Error> {
        let bazel = self.bazel.clone();
        let args: Vec<String> = verb
            .iter()
            .map(ToString::to_string)
            .chain(extra.iter().cloned())
            .collect();
        self.exec(&bazel, &args, BAZEL_TIMEOUT)
    }

    fn exec(&mut self, program: &str, args: &[String], timeout: Duration) -> Result<String, Error> {
        self.log.push(format!("{program} {}", args.join(" ")));
        let out = capture::run_checked(
            Command::new(program).args(args).current_dir(&self.cwd),
            timeout,
        )
        .map_err(|err| Error::Usage(err.to_string()))?;
        Ok(out.stdout_text())
    }
}

struct Options {
    bazel: String,
    compiler: Option<String>,
    flags: Vec<String>,
    output: Option<String>,
    targets: Vec<String>,
}

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

fn parse(args: Vec<String>) -> Result<Options, Error> {
    let mut targets = Vec::new();
    let mut flags = Vec::new();
    let mut output = None;
    let mut bazel = "bazel".to_owned();
    let mut compiler = None;
    let mut iter = args.into_iter();
    while let Some(flag) = iter.next() {
        if flag == "--" {
            flags.extend(iter.by_ref());
            break;
        }
        let value = iter
            .next()
            .ok_or_else(|| Error::Usage(format!("'{flag}' needs a value")))?;
        match flag.as_str() {
            "--target" => targets.push(value),
            "--compiler" => {
                flags.push(format!("--//cc:compiler={value}"));
                compiler = Some(value);
            }
            "--output" => output = Some(value),
            "--bazel" => bazel = value,
            _ => return Err(Error::Usage(format!("unknown flag '{flag}'"))),
        }
    }
    if targets.is_empty() {
        return Err(Error::Usage("'--target' is required".to_owned()));
    }
    Ok(Options {
        bazel,
        compiler,
        flags,
        output,
        targets,
    })
}

fn output_files(runner: &mut Runner, flags: &[String], expr: &str) -> Result<Vec<PathBuf>, Error> {
    let mut cquery = vec!["--output=files".to_owned()];
    cquery.extend(flags.iter().cloned());
    cquery.push(expr.to_owned());
    let files = runner.bazel(&["cquery"], &cquery)?;
    Ok(files
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| runner.cwd.join(line.trim()))
        .collect())
}

fn read_banner(paths: &[PathBuf], argv0: &str) -> Result<String, Error> {
    for path in paths {
        let text = fs::read_to_string(path).map_err(|err| {
            Error::Usage(format!("cannot read banner '{}': {err}", path.display()))
        })?;
        let banners: Vec<CompilerBanner> = serde_json::from_str(&text)
            .map_err(|err| Error::Usage(format!("malformed banner '{}': {err}", path.display())))?;
        if let Some(banner) = banners.into_iter().find(|item| item.compiler == argv0) {
            return Ok(banner.banner);
        }
    }
    Err(Error::Usage(format!(
        "no compiler banner for argv0 '{argv0}'"
    )))
}

fn run(args: Vec<String>) -> Result<(), Error> {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    let Options {
        targets,
        flags,
        output,
        bazel,
        compiler,
    } = parse(args)?;
    let cwd = env::var("BUILD_WORKSPACE_DIRECTORY")
        .map(PathBuf::from)
        .map_err(|err| Error::Usage(format!("run through 'bazel run' (no workspace): {err}")))?;
    let mut runner = Runner {
        bazel,
        cwd,
        log: Vec::new(),
    };
    let mut build: Vec<String> = flags.clone();
    build.extend(targets.iter().cloned());
    build.extend(IDENTITIES.iter().map(ToString::to_string));
    build.push(BANNER.to_owned());
    let _unused1 = runner.bazel(&["build"], &build)?;

    let identity_paths = output_files(&mut runner, &flags, &IDENTITIES.join(" + "))?;
    let banner_paths = output_files(&mut runner, &flags, BANNER)?;

    let universe = targets.join(" + ");
    let mut aquery = vec![
        "--include_param_files".to_owned(),
        "--output=jsonproto".to_owned(),
    ];
    aquery.extend(flags.iter().cloned());
    aquery.push(format!("mnemonic(\"CppCompile\", deps({universe}))"));
    let record = runner.bazel(&["aquery"], &aquery)?;
    let mut cquery = vec!["--output=starlark".to_owned(), COMPILE_ARGV.to_owned()];
    cquery.extend(flags.iter().cloned());
    cquery.push(format!("deps({universe})"));
    let compiles = cc_context::parse_starlark_compiles(&runner.bazel(&["cquery"], &cquery)?)?;
    let execroot = runner
        .bazel(&["info"], &["execution_root".to_owned()])?
        .trim()
        .to_owned();

    let mut graph = AqueryGraph::parse(&record)?;
    graph.add_compiler_param_files(&compiles);
    graph.retain_owned(&targets);
    let identities = cc_context::read_identities(&identity_paths)?;
    let commands = graph.compile_commands(&PathBuf::from(&execroot), &identities)?;
    if commands.is_empty() {
        return Err(Error::Usage("aquery returned no compile action".to_owned()));
    }
    let qualified = cc_context::qualify(&graph, &commands)?;

    let version = runner.exec(
        "git",
        &["rev-parse".to_owned(), "HEAD".to_owned()],
        capture::DEFAULT_TIMEOUT,
    )?;
    let bazel_version = runner.bazel(&["version"], &[])?;
    let banner = match commands.first().and_then(|item| item.arguments.first()) {
        Some(argv0) => read_banner(&banner_paths, argv0)?,
        None => String::new(),
    };
    let evidence = serde_json::json!({
        "sha": version.trim(),
        "bazel_version": bazel_version,
        "compiler_flag": compiler,
        "compiler_banner": banner,
        "commands": runner.log,
        "qualified": qualified,
    });
    let text =
        serde_json::to_string_pretty(&evidence).map_err(|err| Error::UnserializableDatabase {
            reason: err.to_string(),
        })?;
    match output {
        Some(path) => {
            fs::write(&path, format!("{text}\n")).map_err(|err| Error::UnwritableOutput {
                path,
                reason: err.to_string(),
            })?;
        }
        None => println!("{text}"),
    }
    println!("qualify: {} compile command(s) qualified", qualified.len());
    Ok(())
}
