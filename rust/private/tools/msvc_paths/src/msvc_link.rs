#![deny(clippy::indexing_slicing, clippy::string_slice)]

use core::time::Duration;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::{Command, ExitCode};

use msvc_paths::{
    Rewriter, edit_args, exit_code, link_copy_dir, run_bounded, rustc_temp_file, split_option,
};

const REPRODUCIBLE_ARGS: [&str; 3] = ["/Brepro", r"/pdbsourcepath:X:\dx", "/pdbaltpath:%_PDB%"];

const NO_INSTALLED_VISUAL_STUDIO: &str = "/winsysroot:dx-no-installed-visual-studio";

const TOOL_LIMIT: Duration = Duration::from_hours(1);

fn main() -> ExitCode {
    run().unwrap_or_else(|err| {
        writeln!(io::stderr().lock(), "msvc_link: {err}").unwrap_or_default();
        ExitCode::FAILURE
    })
}

fn run() -> io::Result<ExitCode> {
    let cwd = env::current_dir()?;
    let mut rewriter = Rewriter::from_cwd()?;
    let mut args: Vec<String> = env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "-flavor") {
        drop(args.drain(..args.len().min(2)));
    }

    let mut seen = Vec::new();
    edit_args(&mut args, |arg| {
        seen.push(arg.to_owned());
        Ok(arg.to_owned())
    })?;
    rewriter.learn_resolved_roots(&cwd, &seen);

    let mut out = None;
    edit_args(&mut args, |arg| {
        let rewritten = rewriter.rewrite(arg);
        let (option, value) = split_option(&rewritten);
        if option.eq_ignore_ascii_case("/out:") || option.eq_ignore_ascii_case("-out:") {
            out = Some(value.to_owned());
        }
        Ok(rewritten)
    })?;
    let copy_dir = link_copy_dir(&out.ok_or_else(|| io::Error::other("no /OUT: argument"))?);
    let copy = |path: &str, name: &str| -> io::Result<String> {
        fs::create_dir_all(&copy_dir)?;
        let target = format!("{copy_dir}/{name}");
        fs::copy(path, &target).map(drop)?;
        Ok(target)
    };
    edit_args(&mut args, |arg| {
        let (option, value) = split_option(arg);
        match rustc_temp_file(value) {
            Some(name) => Ok(format!("{option}{}", copy(value, name)?)),
            None => Ok(arg.to_owned()),
        }
    })?;
    for arg in &mut args {
        if let Some(path) = arg.strip_prefix('@') {
            let rewritten = rewriter.rewrite(path);
            *arg = match rustc_temp_file(&rewritten) {
                Some(name) => format!("@{}", copy(&rewritten, name)?),
                None => format!("@{rewritten}"),
            };
        }
    }

    let status = run_bounded(
        Command::new(rust_lld(&rewriter)?)
            .args(["-flavor", "link"])
            .args(&args)
            .args(REPRODUCIBLE_ARGS)
            .arg(NO_INSTALLED_VISUAL_STUDIO),
        TOOL_LIMIT,
    );
    fs::remove_dir_all(&copy_dir).unwrap_or(());
    Ok(exit_code(status?))
}

fn rust_lld(rewriter: &Rewriter) -> io::Result<String> {
    let name = format!("rust-lld{}", env::consts::EXE_SUFFIX);
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path)
        .map(|dir| dir.join(&name))
        .find(|lld| lld.is_file())
        .map(|lld| rewriter.rewrite(&lld.to_string_lossy()))
        .filter(|lld| Path::new(lld).is_file())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{name} is not on PATH")))
}
