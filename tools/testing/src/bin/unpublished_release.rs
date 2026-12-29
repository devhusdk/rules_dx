use std::env;
use std::io::{self, Write as _};
use std::process::{Command, ExitCode};

const STAND_IN: &str = "http://releases.invalid";

fn run(args: &[String]) -> io::Result<u8> {
    let Some((program, rest)) = args.split_first() else {
        return Err(io::Error::other(
            "usage: unpublished_release <program> [args]",
        ));
    };
    let base = dx_testing::http::unpublished_release_base();
    let home = dx_test_scratch::tempdir("unpublished-release-");
    let done = dx_testing::hermetic_env(&mut Command::new(program), home.path())
        .args(rest)
        .env("DX_RELEASE_BASE_URL", &base)
        .env("GIT_CEILING_DIRECTORIES", env::current_dir()?)
        .output()?;
    for bytes in [&done.stdout, &done.stderr] {
        let text = String::from_utf8_lossy(bytes).replace(&base, STAND_IN);
        io::stdout().write_all(text.as_bytes())?;
    }
    Ok(done
        .status
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .unwrap_or(1))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            let _lost = writeln!(io::stderr(), "unpublished_release: {error}");
            ExitCode::FAILURE
        }
    }
}
