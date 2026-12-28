use crate::Env;
use crate::run::{
    self, DeployRun, OwnerGate, Refusal, Secrets, exit_text, resolve_version, run_publish,
};
use crate::stage::tempfile_stage_dir;
use alloc::fmt;
use core::error;
use dx_process_core::capture::Captured;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug)]
pub(crate) enum StagedError {
    Refused(Refusal),
    Tool {
        tool: &'static str,
        message: String,
    },
    StepFailed {
        tool: &'static str,
        step: &'static str,
        status: String,
        lines: Vec<String>,
    },
}

impl fmt::Display for StagedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Refused(ref source) => write!(f, "{source}"),
            Self::Tool { tool, ref message } => write!(f, "{tool}: {message}"),
            Self::StepFailed {
                tool,
                step,
                ref status,
                ref lines,
            } => {
                write!(f, "{tool}: {step} failed with {status}")?;
                for line in lines {
                    write!(f, "\n{line}")?;
                }
                Ok(())
            }
        }
    }
}

impl error::Error for StagedError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::Refused(ref source) => Some(source),
            Self::Tool { .. } | Self::StepFailed { .. } => None,
        }
    }
}

impl StagedError {
    pub(crate) fn tool(tool: &'static str, source: &dyn fmt::Display) -> Self {
        Self::Tool {
            tool,
            message: source.to_string(),
        }
    }
}

pub(crate) struct Staged {
    pub(crate) run: DeployRun,
    pub(crate) secrets: Option<Secrets>,
    pub(crate) files: Vec<PathBuf>,
    pub(crate) program: PathBuf,
    pub(crate) staging: PathBuf,
}

pub(crate) struct StagedSpec<'spec> {
    pub(crate) gate: &'spec OwnerGate,
    pub(crate) pinned: &'spec str,
    pub(crate) rlocs: &'spec [String],
    pub(crate) program_rloc: &'spec str,
    pub(crate) stage_prefix: &'spec str,
}

fn prepare(env: &Env, spec: &StagedSpec<'_>, argv: &[String]) -> Option<Staged> {
    let tool = spec.gate.tool;
    let run = DeployRun::start(env, tool, spec.pinned, argv)?;
    let secrets = if OwnerGate::requested(|key: &str| env.or_empty(key)) {
        Some(
            spec.gate
                .live_secrets(|key: &str| env.or_empty(key), None)?,
        )
    } else {
        None
    };
    let files = spec
        .rlocs
        .iter()
        .map(|rloc| run.resolve(rloc))
        .collect::<Option<Vec<_>>>()?;
    let program = run.resolve(spec.program_rloc)?;
    match tempfile_stage_dir(spec.stage_prefix) {
        Ok(staging) => Some(Staged {
            run,
            secrets,
            files,
            program,
            staging,
        }),
        Err(error) => {
            drop(writeln!(io::stderr(), "{tool}: {error}"));
            None
        }
    }
}

pub(crate) fn staged_publish(
    env: &Env,
    spec: &StagedSpec<'_>,
    argv: &[String],
    publish: impl FnOnce(&Staged) -> Result<String, StagedError>,
) -> i32 {
    let Some(staged) = prepare(env, spec, argv) else {
        return 1;
    };
    let result = publish(&staged);
    dx_atomic_fs::discard_dir(&staged.staging);
    match result {
        Ok(message) => {
            drop(writeln!(io::stdout(), "{message}"));
            0
        }
        Err(error) => {
            drop(writeln!(io::stderr(), "{error}"));
            1
        }
    }
}

pub(crate) fn run_step(
    command: &mut Command,
    tool: &'static str,
    step: &'static str,
    secret: &str,
) -> Result<Captured, StagedError> {
    let output = run_publish(command).map_err(|source| StagedError::tool(tool, &source))?;
    if output.success() {
        return Ok(output);
    }
    Err(StagedError::StepFailed {
        tool,
        step,
        status: exit_text(&output),
        lines: run::stream_lines(&output.stdout, &output.stderr, secret),
    })
}

pub(crate) fn built_version(
    tool: &'static str,
    built: &Path,
    (prefix, suffix): (&str, &str),
    file: &str,
    declared: &str,
) -> Result<(PathBuf, String), StagedError> {
    let names = std::fs::read_dir(built)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|found| found.file_name().to_string_lossy().into_owned()))
                .collect::<io::Result<Vec<_>>>()
        })
        .map_err(|source| StagedError::tool(tool, &source))?;
    let packages: Vec<&String> = names.iter().filter(|name| name.ends_with(suffix)).collect();
    let [name] = packages.as_slice() else {
        return Err(StagedError::Tool {
            tool,
            message: format!("want one {suffix} package, built {names:?}"),
        });
    };
    let Some(version) = name
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(suffix))
    else {
        return Err(StagedError::Tool {
            tool,
            message: format!("built {name}, want a name starting with {prefix}; refusing"),
        });
    };
    let checked =
        resolve_version(tool, file, Some(version), declared).map_err(StagedError::Refused)?;
    Ok((built.join(name), checked))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::scratch_dir;

    #[test]
    fn the_built_package_names_the_version_that_must_match() {
        let scratch = scratch_dir();
        let built = scratch.path();
        let read = |prefix: &str, declared: &str| {
            built_version("t", built, (prefix, ".nupkg"), "Demo.psd1", declared)
                .map(|(_, version)| version)
                .map_err(|error| error.to_string())
        };
        assert_eq!(
            read("Demo.", ""),
            Err("t: want one .nupkg package, built []".to_owned())
        );
        drop(dx_testing::write_at(built, "Demo.1.2.3.nupkg", ""));
        assert_eq!(read("Demo.", ""), Ok("1.2.3".to_owned()));
        assert_eq!(read("Demo.", "1.2.3"), Ok("1.2.3".to_owned()));
        assert_eq!(
            read("Other.", ""),
            Err("t: built Demo.1.2.3.nupkg, want a name starting with Other.; refusing".to_owned())
        );
        let mismatch = read("Demo.", "2.0.0").expect_err("version refused");
        assert!(
            mismatch.contains("declares version 1.2.3, BUILD declares 2.0.0"),
            "{mismatch}"
        );
    }
}
