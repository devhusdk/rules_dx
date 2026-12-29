use core::fmt::Display;
use core::time::Duration;
use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

use dx_path_resolve::Resolver;
use dx_process_core::capture::{Captured, run_captured};

pub(crate) const MANIFEST_ENV: &str = "DX_REGO_TEST_MANIFEST";

const OPA_TIMEOUT: Duration = Duration::from_hours(1);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Descriptor {
    pub files: Vec<(String, String)>,
    pub opa: String,
    pub v0_compatible: bool,
}

#[derive(Debug)]
pub(crate) struct Outcome {
    pub code: u8,
    pub stderr: String,
    pub stdout: String,
}

fn bad(message: impl Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

pub(crate) fn parse(text: &str) -> io::Result<Descriptor> {
    let mut opa_name: Option<String> = None;
    let mut files: Vec<(String, String)> = Vec::new();
    let mut dests: BTreeSet<&str> = BTreeSet::new();
    let mut v0_compatible = false;
    for line in text.lines().filter(|line| !line.is_empty()) {
        if let Some(value) = line.strip_prefix("opa=") {
            if value.is_empty() || opa_name.is_some() {
                return Err(bad("descriptor needs exactly one opa line"));
            }
            opa_name = Some(value.to_owned());
        } else if line == "v0_compatible" {
            v0_compatible = true;
        } else if let Some(value) = line.strip_prefix("file=") {
            let (key, dest) = value
                .split_once('\t')
                .ok_or_else(|| bad(format!("file line needs a tab: {line}")))?;
            check_dest(dest)?;
            if key.is_empty() {
                return Err(bad(format!("file line has an empty key: {line}")));
            }
            if !dests.insert(dest) {
                return Err(bad(format!("duplicate destination {dest}")));
            }
            files.push((key.to_owned(), dest.to_owned()));
        } else {
            return Err(bad(format!("unknown descriptor line: {line}")));
        }
    }
    let opa = opa_name.ok_or_else(|| bad("descriptor needs exactly one opa line"))?;
    if files.is_empty() {
        return Err(bad("descriptor lists no files"));
    }
    Ok(Descriptor {
        files,
        opa,
        v0_compatible,
    })
}

fn check_dest(dest: &str) -> io::Result<()> {
    let invalid = dest.is_empty()
        || dest.contains('\\')
        || dest.contains(':')
        || dest
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if invalid {
        return Err(bad(format!("invalid destination {dest:?}")));
    }
    Ok(())
}

pub(crate) fn opa_args(
    v0_compatible: bool,
    test_only: Option<&str>,
    user_args: &[String],
) -> Vec<String> {
    let mut args = vec![
        "test".to_owned(),
        "--fail-on-empty".to_owned(),
        "-v".to_owned(),
    ];
    if v0_compatible {
        args.push("--v0-compatible".to_owned());
    }
    if let Some(filter) = test_only.filter(|filter| !filter.is_empty()) {
        args.push("--run".to_owned());
        args.push(filter.to_owned());
    }
    args.extend(user_args.iter().cloned());
    args.push(".".to_owned());
    args
}

pub(crate) fn stage(resolver: &Resolver, descriptor: &Descriptor, root: &Path) -> io::Result<()> {
    dx_tool_sys::fs::remove_tree(root)?;
    fs::create_dir_all(root)?;
    for (key, dest) in descriptor.files.iter().map(|entry| (&entry.0, &entry.1)) {
        let source = resolver.lookup(key)?;
        let target = root.join(dest);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let _bytes = fs::copy(&source, &target).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("cannot stage {} as {dest}: {error}", source.display()),
            )
        })?;
    }
    Ok(())
}

pub(crate) fn resolver_for(
    exe: &Path,
    inherited: impl FnOnce() -> io::Result<Resolver>,
) -> io::Result<Resolver> {
    Resolver::for_executable(exe).or_else(|missing| inherited().or(Err(missing)))
}

pub(crate) fn run(
    resolver: &Resolver,
    manifest_key: &str,
    user_args: &[String],
    test_only: Option<&str>,
    scratch: &Path,
) -> io::Result<Outcome> {
    let manifest = resolver.lookup(manifest_key)?;
    let descriptor = parse(&fs::read_to_string(&manifest)?)?;
    let opa_path = resolver.lookup(&descriptor.opa).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!(
                "the opa binary {} is missing from the runfiles: {error}",
                descriptor.opa
            ),
        )
    })?;
    let root = scratch.join("rego_tree");
    stage(resolver, &descriptor, &root)?;
    let output = run_captured(
        Command::new(&opa_path)
            .args(opa_args(descriptor.v0_compatible, test_only, user_args))
            .current_dir(&root),
        OPA_TIMEOUT,
    )
    .map_err(|error| bad(error.to_string()))?;
    Ok(outcome(&output))
}

pub(crate) fn outcome(output: &Captured) -> Outcome {
    let mut stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if output.code.is_none() {
        stderr = format!("{stderr}\nopa {}\n", output.exit());
    }
    Outcome {
        code: u8::try_from(output.shell_code()).unwrap_or(1),
        stdout: output.stdout_text(),
        stderr,
    }
}

pub(crate) fn run_from_env() -> io::Result<u8> {
    let argv: Vec<String> = env::args().collect();
    let exe = argv.first().ok_or_else(|| bad("no argv[0]"))?;
    let resolver = resolver_for(Path::new(exe), Resolver::for_environment)?;
    let key =
        env::var(MANIFEST_ENV).map_err(|error| bad(format!("missing {MANIFEST_ENV}: {error}")))?;
    let test_only = env::var("TESTBRIDGE_TEST_ONLY").ok();
    let mut temporary = None;
    let scratch = if let Some(dir) = env::var_os("TEST_TMPDIR") {
        PathBuf::from(dir)
    } else {
        let dir = tempfile::Builder::new()
            .prefix("rego_test_")
            .tempdir()
            .map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("cannot create a scratch directory: {error}"),
                )
            })?;
        temporary.insert(dir).path().to_path_buf()
    };
    let result = run(
        &resolver,
        &key,
        argv.get(1..).unwrap_or_default(),
        test_only.as_deref(),
        &scratch,
    );
    drop(temporary);
    let outcome = result?;
    write!(io::stdout(), "{}", outcome.stdout)?;
    write!(io::stderr(), "{}", outcome.stderr)?;
    Ok(outcome.code)
}
