use dx_error::ErrorKind;
use dx_process::ChildStatus;
use dx_update::backend;
use std::env::consts::EXE_SUFFIX;
use std::ffi::OsStr;
use std::io;
use std::path::Path;

const COMMAND_WORDS: usize = 2;

pub(super) struct Failure {
    pub exited: bool,
    pub kind: ErrorKind,
    pub text: String,
}

pub(super) fn label(argv: &[String]) -> String {
    let bazel = backend::runs_bazel(argv);
    let mut command = argv
        .first()
        .map_or("", |program| program_name(program))
        .to_owned();
    // Why: a non-bazel flag may take the next word as its value, so its words end at the first flag.
    let words = argv
        .iter()
        .skip(1)
        .take_while(|word| *word != "--" && (bazel || !word.starts_with('-')))
        .filter(|word| !word.starts_with('-'))
        .take(COMMAND_WORDS);
    for word in words {
        command.push(' ');
        command.push_str(word);
    }
    format!("`{command}`")
}

fn program_name(program: &str) -> &str {
    let name = Path::new(program)
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or(program);
    name.strip_suffix(EXE_SUFFIX).unwrap_or(name)
}

pub(super) fn failure(tool: &str, launched: &io::Result<ChildStatus>) -> Option<Failure> {
    let (exited, kind, text) = match *launched {
        Err(ref error) => (
            false,
            ErrorKind::of_io(error),
            format!("failed to launch {tool}: {error}"),
        ),
        Ok(ref status) => match status.code {
            Some(0i32) => return None,
            Some(code) => (true, ErrorKind::Failure, format!("{tool} exited {code}")),
            None => (
                false,
                ErrorKind::Failure,
                format!("{tool} terminated by signal"),
            ),
        },
    };
    Some(Failure { exited, kind, text })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_testing::cli;

    #[test]
    fn label_names_the_command_without_its_flags_or_tool_arguments() {
        let uv = format!("/pinned/uv{EXE_SUFFIX}");
        let cases: [(&[&str], &str); 5] = [
            (
                &[uv.as_str(), "lock", "--directory", "/ws/app"],
                "`uv lock`",
            ),
            (&["cargo", "update", "serde"], "`cargo update serde`"),
            (
                &[
                    "bazel",
                    "--output_base=/ob",
                    "run",
                    "--config=dx_build_dev",
                    "@pnpm//:pnpm",
                    "--",
                    "install",
                ],
                "`bazel run @pnpm//:pnpm`",
            ),
            (&["bazel", "fetch", "--repo=@crates"], "`bazel fetch`"),
            (&["npm"], "`npm`"),
        ];
        for (argv, want) in cases {
            assert_eq!(label(&cli::strings(argv)), want);
        }
    }

    #[test]
    fn failure_names_the_tool_and_whether_it_exited() {
        let cases = [
            (Ok(ChildStatus::exited(0)), None),
            (
                Ok(ChildStatus::exited(3)),
                Some((true, ErrorKind::Failure, "go exited 3")),
            ),
            (
                Ok(ChildStatus::signalled(None)),
                Some((false, ErrorKind::Failure, "go terminated by signal")),
            ),
            (
                Err(io::Error::other("boom")),
                Some((false, ErrorKind::Infra, "failed to launch go: boom")),
            ),
            (
                Err(io::Error::new(io::ErrorKind::NotFound, "gone")),
                Some((false, ErrorKind::Failure, "failed to launch go: gone")),
            ),
        ];
        for (launched, want) in cases {
            let got = failure("go", &launched);
            assert_eq!(
                got.as_ref()
                    .map(|found| (found.exited, found.kind, found.text.as_str())),
                want
            );
        }
    }
}
