use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use dx_atomic_fs::path_io::{if_exists, read_reason};
use dx_coverage_summary::{Inputs, PROFILE_IDS, Run, render};

#[derive(Debug, Parser)]
#[command(
    name = "coverage_summary",
    about = "Render the coverage summary comment of one CI cell",
    long_about = "coverage_summary reads the coverage step outputs under --runner-temp \
(dx_coverage.rc, dx-reports/coverage/coverage.ndjson, dx_changed_lines.txt and \
dx-reports/<build|test>/profile-<id>.json), writes --runner-temp/coverage_comment.md and \
appends it to --step-summary. The minimums come from dx.settings in MODULE.bazel; dx_coverage.rc \
already counts a missed changed-line minimum.\n\nExit codes: 0 success, 2 usage error, 1 read or write failure."
)]
struct Cli {
    #[arg(
        long,
        default_value = "",
        help = "Invocation id that tells two calls of the workflow apart"
    )]
    invocation_id: String,
    #[arg(long, help = "Matrix platform of the cell")]
    platform: String,
    #[arg(long, help = "Repository as owner/name")]
    repository: String,
    #[arg(long, help = "Workflow run id")]
    run_id: String,
    #[arg(long, help = "Directory holding the coverage step outputs")]
    runner_temp: PathBuf,
    #[arg(long, help = "GitHub server URL")]
    server_url: String,
    #[arg(long, help = "Analyzed revision")]
    sha: String,
    #[arg(long, help = "File the comment is appended to")]
    step_summary: PathBuf,
}

fn optional(path: &Path) -> io::Result<Option<String>> {
    let bytes = if_exists(fs::read(path)).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!("{}: {}", path.display(), read_reason(path, &err)),
        )
    })?;
    Ok(bytes.map(|text| String::from_utf8_lossy(&text).into_owned()))
}

fn at(path: &Path, err: &io::Error) -> io::Error {
    io::Error::new(err.kind(), format!("{}: {err}", path.display()))
}

fn inputs(cli: &Cli) -> io::Result<Inputs> {
    let temp = &cli.runner_temp;
    let reports = temp.join("dx-reports");
    Ok(Inputs::new(
        cli.platform.clone(),
        cli.invocation_id.clone(),
        Run::new(
            cli.sha.clone(),
            cli.server_url.clone(),
            cli.repository.clone(),
            cli.run_id.clone(),
        ),
        optional(&temp.join("dx_coverage.rc"))?,
        optional(&reports.join("coverage").join("coverage.ndjson"))?.unwrap_or_default(),
        optional(&temp.join("dx_changed_lines.txt"))?.unwrap_or_default(),
        PROFILE_IDS
            .iter()
            .map(|id| {
                let path = reports.join(id).join(format!("profile-{id}.json"));
                Ok(((*id).to_owned(), optional(&path)?.unwrap_or_default()))
            })
            .collect::<io::Result<_>>()?,
    ))
}

fn write(cli: &Cli) -> io::Result<()> {
    let body = render(&inputs(cli)?);
    let comment = cli.runner_temp.join("coverage_comment.md");
    dx_atomic_fs::write_scratch(&comment, body.as_bytes()).map_err(|err| at(&comment, &err))?;
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&cli.step_summary)
        .and_then(|mut file| file.write_all(body.as_bytes()))
        .map_err(|err| at(&cli.step_summary, &err))
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match write(&cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            writeln!(io::stderr(), "coverage_summary: {err}").unwrap_or_default();
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod main_tests;
