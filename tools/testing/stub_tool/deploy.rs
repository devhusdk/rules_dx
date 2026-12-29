use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn exit_code(text: &str) -> Option<ExitCode> {
    text.parse::<u8>().ok().map(ExitCode::from)
}

fn beside_exe(name: &str) -> io::Result<PathBuf> {
    let exe = env::current_exe()?;
    let dir = exe
        .parent()
        .ok_or_else(|| io::Error::other("stub has no parent directory"))?;
    Ok(dir.join(name))
}

fn open(name: &str, append: bool) -> io::Result<File> {
    let path = beside_exe(name)?;
    if append {
        OpenOptions::new().create(true).append(true).open(path)
    } else {
        File::create(path)
    }
}

fn record(args: &[String], append: bool) -> io::Result<()> {
    let mut seen = open("args.txt", append)?;
    for arg in args {
        writeln!(seen, "{arg}")?;
    }
    let mut vars = open("env.txt", append)?;
    for (key, value) in env::vars() {
        writeln!(vars, "{key}={value}")?;
    }
    Ok(())
}

fn nuget(version: &str, exit: ExitCode, args: &[String]) -> io::Result<ExitCode> {
    if args.get(1).is_some_and(|arg| arg == "--version") {
        let mut out = io::stdout().lock();
        writeln!(out, "NuGet Command Line")?;
        writeln!(out, "{}", version.replace('_', "."))?;
        return Ok(ExitCode::SUCCESS);
    }
    record(args, false)?;
    Ok(exit)
}

fn helm(exit: ExitCode, args: &[String]) -> io::Result<ExitCode> {
    let mut log = open("calls.txt", true)?;
    writeln!(log, "{}", args.join(" "))?;
    if args.first().is_some_and(|arg| arg == "package")
        && let Some(dir) = args.get(3)
    {
        drop(File::create(PathBuf::from(dir).join("demo-1.2.3.tgz"))?);
    }
    if args.get(1).is_some_and(|arg| arg == "login") {
        let mut input = Vec::new();
        let _read = io::stdin().read_to_end(&mut input)?;
        log.write_all(&input)?;
    }
    if args.first().is_some_and(|arg| arg == "lint") {
        return Ok(exit);
    }
    Ok(ExitCode::SUCCESS)
}

fn cosign(sign_exit: ExitCode, args: &[String]) -> io::Result<ExitCode> {
    if args.first().is_some_and(|arg| arg == "version") {
        writeln!(io::stdout(), "GitVersion:    v0.0.1")?;
        return Ok(ExitCode::SUCCESS);
    }
    let config = PathBuf::from(env::var_os("DOCKER_CONFIG").unwrap_or_default());
    if !config.join("config.json").is_file() {
        return Ok(ExitCode::from(3));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = |path: &Path| fs::metadata(path).map(|meta| meta.permissions().mode() & 0o777);
        if mode(&config.join("config.json"))? != 0o600 {
            return Ok(ExitCode::from(3));
        }
        if mode(&config)? != 0o700 {
            return Ok(ExitCode::from(4));
        }
    }
    writeln!(open("docker_config.seen", false)?, "{}", config.display())?;
    log_line("cosign.log", args, true)?;
    if args.first().is_some_and(|arg| arg == "sign") {
        return Ok(sign_exit);
    }
    Ok(ExitCode::SUCCESS)
}

fn cargo_failure(lines: &[&str]) -> io::Result<ExitCode> {
    let mut err = io::stderr().lock();
    for line in lines {
        writeln!(err, "{line}")?;
    }
    Ok(ExitCode::from(101))
}

fn log_line(name: &str, args: &[String], append: bool) -> io::Result<()> {
    writeln!(open(name, append)?, "{}", args.join(" "))
}

fn log_env(name: &str) -> io::Result<()> {
    let mut vars = open(name, false)?;
    for (key, value) in env::vars() {
        writeln!(vars, "{key}={value}")?;
    }
    Ok(())
}

fn twine(fail_check: bool, args: &[String]) -> io::Result<ExitCode> {
    if !fail_check {
        log_line("argv", args, true)?;
    } else if args.first().is_some_and(|arg| arg == "check") {
        return Ok(ExitCode::FAILURE);
    } else {
        drop(open("uploaded", false)?);
    }
    Ok(ExitCode::SUCCESS)
}

fn attest(args: &[String]) -> io::Result<ExitCode> {
    for file in args.iter().skip(1) {
        drop(File::create(format!("{file}.publish.attestation"))?);
    }
    Ok(ExitCode::SUCCESS)
}

fn gem_build(args: &[String]) -> io::Result<ExitCode> {
    let Some(output) = args
        .get(3)
        .filter(|_| args.first().is_some_and(|a| a == "build"))
    else {
        return Ok(ExitCode::FAILURE);
    };
    fs::copy(beside_exe("gem-payload")?, output).map(drop)?;
    Ok(ExitCode::SUCCESS)
}

fn conan_log(args: &[String]) -> io::Result<ExitCode> {
    let password = env::var("CONAN_PASSWORD").unwrap_or_else(|_| "none".to_owned());
    let first = args.first().map_or("", String::as_str);
    writeln!(open("log", true)?, "{first}:{password}")?;
    Ok(ExitCode::SUCCESS)
}

fn mix_fails() -> io::Result<ExitCode> {
    let mut err = io::stderr().lock();
    writeln!(err, "key {}", env::var("HEX_API_KEY").unwrap_or_default())?;
    let home = env::var_os("HOME").unwrap_or_default();
    if fs::read_dir(home)?.next().is_none() {
        writeln!(err, "home empty")?;
    }
    Ok(ExitCode::FAILURE)
}

fn env_dump() -> io::Result<ExitCode> {
    let mut out = io::stdout().lock();
    for (key, value) in env::vars() {
        writeln!(out, "{key}={value}")?;
    }
    Ok(ExitCode::SUCCESS)
}

fn gh_previous_release() -> io::Result<ExitCode> {
    write!(io::stdout(), "tag\tv1.2.2\nasset\tapp.tar.gz\t1234\n")?;
    Ok(ExitCode::SUCCESS)
}

fn gh_api_put(args: &[String]) -> io::Result<ExitCode> {
    let token = env::var("GH_TOKEN").unwrap_or_default();
    writeln!(open("gh.log", true)?, "{token} {}", args.join(" "))?;
    if args.get(2).is_some_and(|arg| arg == "PUT") {
        return Ok(ExitCode::SUCCESS);
    }
    writeln!(io::stderr(), "gh: Not Found (HTTP 404)")?;
    Ok(ExitCode::FAILURE)
}

fn gh_probe(args: &[String]) -> io::Result<ExitCode> {
    let mut log = open("gh.log", false)?;
    writeln!(log, "{}", env::current_dir()?.display())?;
    for arg in args {
        writeln!(log, "{arg}")?;
    }
    log_env("gh.env")?;
    Ok(ExitCode::SUCCESS)
}

const GIT_LOG: &str = "aaaaaaa1\0feat(cli): add init\0\u{1e}bbbbbbb2\0fix: stop crash\0\u{1e}ccccccc3\0fix: second\0\u{1e}";

fn git_history(args: &[String]) -> io::Result<ExitCode> {
    let joined = args.join(" ");
    let mut out = io::stdout().lock();
    match args.first().map(String::as_str) {
        Some("rev-parse") => writeln!(out, "{}", Path::new("shallow-repository").exists())?,
        Some("rev-list") if joined.contains("no-such-tag") => return Ok(ExitCode::FAILURE),
        Some("rev-list") if joined.contains("root-commit") => writeln!(out, "aaaaaaa")?,
        Some("rev-list") => writeln!(out, "bbbbbbb aaaaaaa")?,
        Some("tag") if joined.contains("no-older-tag") => {}
        Some("tag") => writeln!(out, "v1.1.0")?,
        Some("describe") if joined.contains("broken-describe") => return Ok(ExitCode::FAILURE),
        Some("describe") if joined.contains("--match") => writeln!(out, "v1.0.0")?,
        Some("describe") => writeln!(out, "mirror-php-8.5.12")?,
        Some("log") if joined.contains("v1.0.0..") => write!(out, "{GIT_LOG}")?,
        Some("diff") if joined == "diff v1.0.0 v1.1.0 -- api/" => {
            write!(out, "--- a/api/cli.json\n+++ b/api/cli.json\n-old\n+new\n")?;
        }
        Some("diff") if joined == "diff v1.0.0 v1.1.0 -- big/" => {
            for _ in 0..50_000 {
                writeln!(out, "+line")?;
            }
        }
        Some("diff") => return Ok(ExitCode::FAILURE),
        _ => {}
    }
    Ok(ExitCode::SUCCESS)
}

fn gem_repush() -> io::Result<ExitCode> {
    let token = env::var("GEM_HOST_API_KEY").unwrap_or_default();
    writeln!(
        io::stderr(),
        "Repushing of gem versions is not allowed {token}"
    )?;
    Ok(ExitCode::FAILURE)
}

fn walk_files(root: &Path, dir: &Path, out: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            walk_files(root, &path, out)?;
        } else {
            let rel = path
                .strip_prefix(root)
                .map_err(io::Error::other)?
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>();
            out.push(rel.join("/"));
        }
    }
    Ok(())
}

fn pages(environment: &str, args: &[String]) -> io::Result<ExitCode> {
    let var = |key: &str| env::var(key).unwrap_or_default();
    let mut files = Vec::new();
    if let Some(staged) = args.get(2) {
        walk_files(Path::new(staged), Path::new(staged), &mut files)?;
    }
    files.sort();
    let mut record = open("record.txt", false)?;
    writeln!(record, "argv: {}", args.join(" "))?;
    writeln!(record, "cwd: {}", env::current_dir()?.display())?;
    writeln!(record, "token: {}", var("CLOUDFLARE_API_TOKEN"))?;
    writeln!(record, "account: {}", var("CLOUDFLARE_ACCOUNT_ID"))?;
    writeln!(record, "ci: {}", var("CI"))?;
    writeln!(record, "metrics: {}", var("WRANGLER_SEND_METRICS"))?;
    writeln!(record, "home: {}", var("HOME"))?;
    writeln!(
        record,
        "leak: {}",
        env::var("AMBIENT_SECRET")
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "unset".to_owned())
    )?;
    writeln!(record, "closure:")?;
    for file in files {
        writeln!(record, "{file}")?;
    }
    let mut out = File::create(var("WRANGLER_OUTPUT_FILE_PATH"))?;
    writeln!(out, "{{\"type\":\"wrangler-session\",\"version\":1}}")?;
    writeln!(
        out,
        "{{\"type\":\"pages-deploy-detailed\",\"version\":1,\"pages_project\":\"my-site\",\"deployment_id\":\"dep-123\",\"url\":\"https://abc.my-site.pages.dev\",\"environment\":\"{environment}\"}}"
    )?;
    Ok(ExitCode::SUCCESS)
}

fn pages_auth_fail() -> io::Result<ExitCode> {
    writeln!(
        io::stderr(),
        "Authentication error [code: 10000] for token {}",
        env::var("CLOUDFLARE_API_TOKEN").unwrap_or_default()
    )?;
    Ok(ExitCode::from(7))
}

fn pages_malformed() -> io::Result<ExitCode> {
    fs::write(
        env::var("WRANGLER_OUTPUT_FILE_PATH").unwrap_or_default(),
        "not json\n",
    )?;
    Ok(ExitCode::SUCCESS)
}

pub(crate) fn run(mode: &str, args: &[String]) -> Option<io::Result<ExitCode>> {
    if let Some(code) = mode.strip_prefix("record-").and_then(exit_code) {
        return Some(record(args, false).map(|()| code));
    }
    if let Some(code) = mode.strip_prefix("append-").and_then(exit_code) {
        return Some(record(args, true).map(|()| code));
    }
    if let Some(code) = mode.strip_prefix("helm-").and_then(exit_code) {
        return Some(helm(code, args));
    }
    if let Some(code) = mode.strip_prefix("cosign-").and_then(exit_code) {
        return Some(cosign(code, args));
    }
    if let Some((version, code)) = mode
        .strip_prefix("nuget-")
        .and_then(|rest| rest.split_once('-'))
        .and_then(|(version, code)| exit_code(code).map(|code| (version, code)))
    {
        return Some(nuget(version, code, args));
    }
    match mode {
        "npm" => Some(record(args, false).map(|()| ExitCode::SUCCESS)),
        "cargo-uploaded" => {
            let token = env::var("CARGO_REGISTRY_TOKEN").unwrap_or_default();
            let token_line = format!("token {token}");
            Some(cargo_failure(&[
                "error: crate version 0.0.0 is already uploaded",
                &token_line,
            ]))
        }
        "twine" => Some(twine(false, args)),
        "twine-check-fails" => Some(twine(true, args)),
        "attest" => Some(attest(args)),
        "gem-build" => Some(gem_build(args)),
        "conan-log" => Some(conan_log(args)),
        "mix-fails" => Some(mix_fails()),
        "env-dump" => Some(env_dump()),
        "gh-previous-release" => Some(gh_previous_release()),
        "gh-api-put" => Some(gh_api_put(args)),
        "gh-probe" => Some(gh_probe(args)),
        "git" => Some(git_history(args)),
        "gem-repush" => Some(gem_repush()),
        "pages-preview" => Some(pages("preview", args)),
        "pages-production" => Some(pages("production", args)),
        "pages-auth-fail" => Some(pages_auth_fail()),
        "pages-malformed" => Some(pages_malformed()),
        "cargo-no-license" => Some(cargo_failure(&["error: no license or license-file"])),
        _ => None,
    }
}
