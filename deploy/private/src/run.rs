use crate::archive::basename;
use crate::config::{stderr_line, stdout_line};
use crate::env_source::names_match;
use crate::stage::{PackageFile, copy_verified, runfiles_variable};
use crate::{Env, deploy_outdir, resolve_runfile, resolve_runfile_anchored};
use alloc::collections::BTreeMap;
use alloc::fmt;
use core::error::Error;
use core::time::Duration;
use dx_atomic_fs::path_io;
use dx_path::host::Os;
use dx_process_core::capture;
use dx_process_core::capture::Captured;
use dx_process_core::capture::RunError;
use std::fs;
use std::io;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const DEPLOY_LIVE_ENV: &str = "DX_DEPLOY_LIVE";

const SECRET_WORDS: [&str; 5] = ["TOKEN", "PASSWORD", "SECRET", "JWT", "KEY"];

pub(crate) const PUBLISH_CHILD_ENV_KEEP: &[&str] = &[
    "HOME",
    "LANG",
    "LC_ALL",
    "PATH",
    "TMPDIR",
    "USER",
    "LOGNAME",
    "SystemRoot",
    "SystemDrive",
    "PATHEXT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramFiles",
    "ProgramData",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
];

pub(crate) const DOTNET_CHILD_ENV_EXTRA: &[&str] = &[
    "DOTNET_ROOT",
    "DOTNET_CLI_HOME",
    "NUGET_PACKAGES",
    "DOTNET_CLI_TELEMETRY_OPTOUT",
    "DOTNET_NOLOGO",
];

pub(crate) const PUBLISH_TIMEOUT: Duration = Duration::from_mins(15);

pub(crate) struct OwnerGate {
    pub(crate) action: &'static str,
    pub(crate) approved: &'static str,
    pub(crate) credentials: &'static [&'static str],
    pub(crate) tool: &'static str,
}

pub(crate) struct Secrets(Vec<(&'static str, String)>);

impl Secrets {
    pub(crate) fn get(&self, key: &str) -> &str {
        self.0
            .iter()
            .find(|name_row| {
                let (name, _) = **name_row;
                name == key
            })
            .map_or("", |value_row| {
                let (_, ref value) = *value_row;
                value.as_str()
            })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    NoApproval {
        action: &'static str,
        approved: &'static str,
        tool: &'static str,
    },
    NoCredentials {
        action: &'static str,
        approved: &'static str,
        credentials: &'static [&'static str],
        tool: &'static str,
    },
    NoVersion {
        file: String,
        tool: &'static str,
    },
    Placeholder {
        tool: &'static str,
        version: String,
    },
    VersionMismatch {
        declared: String,
        expected: String,
        file: String,
        tool: &'static str,
    },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::NoApproval {
                action,
                approved,
                tool,
            } => write!(
                f,
                "{tool}: live {action} needs {approved}=1 (owner approval); refusing"
            ),
            Self::NoCredentials {
                action,
                approved,
                credentials,
                tool,
            } => write!(
                f,
                "{tool}: live {action} needs {} plus explicit owner approval ({approved}=1); refusing",
                credentials.join(" plus ")
            ),
            Self::NoVersion { ref file, tool } => {
                write!(f, "{tool}: {file} declares no plain version")
            }
            Self::Placeholder { tool, ref version } => write!(
                f,
                "{tool}: live publish refuses placeholder version {version}; set a real version"
            ),
            Self::VersionMismatch {
                ref declared,
                ref expected,
                ref file,
                tool,
            } => write!(
                f,
                "{tool}: {file} declares version {declared}, BUILD declares {expected}; refusing"
            ),
        }
    }
}

impl Error for Refusal {}

impl OwnerGate {
    pub(crate) fn authorize(&self, var: impl Fn(&str) -> String) -> Result<Secrets, Refusal> {
        if let Some(error) = self.refusal(&var) {
            return Err(error);
        }
        Ok(Secrets(
            self.credentials
                .iter()
                .map(|key| (*key, var(key)))
                .collect(),
        ))
    }

    pub(crate) fn live_secrets(
        &self,
        var: impl Fn(&str) -> String,
        version: Option<&str>,
    ) -> Option<Secrets> {
        if let Some(refusal) = version.and_then(|value| placeholder_refusal(self.tool, value)) {
            stderr_line(format_args!("{refusal}"));
            return None;
        }
        match self.authorize(var) {
            Ok(secrets) => Some(secrets),
            Err(error) => {
                stderr_line(format_args!("{error}"));
                None
            }
        }
    }

    pub(crate) fn refusal(&self, var: impl Fn(&str) -> String) -> Option<Refusal> {
        let Self {
            action,
            approved,
            credentials,
            tool,
        } = *self;
        if credentials.iter().any(|key| var(key).is_empty()) {
            return Some(Refusal::NoCredentials {
                action,
                approved,
                credentials,
                tool,
            });
        }
        if var(approved) != "1" {
            return Some(Refusal::NoApproval {
                action,
                approved,
                tool,
            });
        }
        None
    }

    pub(crate) fn requested(var: impl Fn(&str) -> String) -> bool {
        var(DEPLOY_LIVE_ENV) == "1"
    }
}

pub(crate) enum IdentityMismatch {
    Package { actual: String, expected: String },
    Version { actual: String, expected: String },
}

#[derive(Debug)]
pub struct DeployRun {
    env: Env,
    outdir: PathBuf,
    tool: &'static str,
}

impl DeployRun {
    #[inline]
    #[must_use]
    pub const fn new(env: Env, tool: &'static str, outdir: PathBuf) -> Self {
        Self { env, outdir, tool }
    }

    #[inline]
    #[must_use]
    pub const fn env(&self) -> &Env {
        &self.env
    }

    #[inline]
    #[must_use]
    pub fn outdir(&self) -> &Path {
        &self.outdir
    }

    #[inline]
    #[must_use]
    pub fn resolve(&self, rloc: &str) -> Option<PathBuf> {
        match resolve_runfile(&self.env, rloc) {
            Ok(path) => Some(path),
            Err(error) => {
                drop(writeln!(io::stderr(), "{}: {error}", self.tool));
                None
            }
        }
    }

    #[inline]
    #[must_use]
    pub fn resolve_anchored(&self, rloc: &str, anchor: &str) -> Option<PathBuf> {
        match resolve_runfile_anchored(&self.env, rloc, anchor) {
            Ok(path) => Some(path),
            Err(error) => {
                drop(writeln!(io::stderr(), "{}: {error}", self.tool));
                None
            }
        }
    }

    #[inline]
    #[must_use]
    pub fn resolve_optional(&self, rloc: &str) -> Option<Option<PathBuf>> {
        if rloc.is_empty() {
            return Some(None);
        }
        self.resolve(rloc).map(Some)
    }

    pub(crate) fn package_files(&self, rlocs: &[String]) -> Option<Vec<PackageFile>> {
        rlocs
            .iter()
            .filter(|rloc| !rloc.is_empty())
            .map(|rloc| Some(PackageFile::at(rloc, self.resolve(rloc)?)))
            .collect()
    }

    pub(crate) fn stage_single(
        &self,
        file: &Path,
        dir_name: &str,
        role: &str,
        (package, version): (&str, &str),
    ) -> i32 {
        let tool = self.tool;
        let staged = basename(file).and_then(|base| {
            let dir = self.outdir.join(dir_name);
            fs::create_dir_all(&dir)?;
            let dest = dir.join(base);
            drop(copy_verified(file, &dest)?);
            Ok(dest)
        });
        match staged {
            Ok(dest) => {
                stdout_line(format_args!(
                    "{tool}: staged {package} {version} (build_mode: {})",
                    deploy_build_mode(&self.env)
                ));
                stdout_line(format_args!("  {role}: {}", dest.display()));
                0
            }
            Err(error) => {
                stderr_line(format_args!("{tool}: {error}"));
                1
            }
        }
    }

    #[inline]
    #[must_use]
    pub fn start(env: &Env, tool: &'static str, pinned: &str, argv: &[String]) -> Option<Self> {
        if argv.len() > 2 {
            drop(writeln!(
                io::stderr(),
                "{tool}: this deploy target takes at most an output directory; {pinned}"
            ));
            return None;
        }
        let outdir = deploy_outdir(env, argv);
        if let Err(error) = path_io::create_dir_all(&outdir) {
            drop(writeln!(io::stderr(), "{tool}: {error}"));
            return None;
        }
        Some(Self::new(env.clone(), tool, outdir))
    }

    #[inline]
    #[must_use]
    pub const fn tool(&self) -> &'static str {
        self.tool
    }
}

pub(crate) fn placeholder_refusal(tool: &'static str, value: &str) -> Option<Refusal> {
    let bare = value.strip_prefix('v').unwrap_or(value);
    (bare == "0.0.0" || bare == "0.0.0-dryrun").then(|| Refusal::Placeholder {
        tool,
        version: value.to_owned(),
    })
}

pub(crate) fn resolve_version(
    tool: &'static str,
    file: &str,
    declared: Option<&str>,
    expected: &str,
) -> Result<String, Refusal> {
    let Some(declared_next) = declared else {
        return Err(Refusal::NoVersion {
            file: file.to_owned(),
            tool,
        });
    };
    if expected.is_empty() || declared_next == expected {
        return Ok(declared_next.to_owned());
    }
    Err(Refusal::VersionMismatch {
        declared: declared_next.to_owned(),
        expected: expected.to_owned(),
        file: file.to_owned(),
        tool,
    })
}

fn keeps(os: Os, keep: &[&str], name: &str) -> bool {
    let same = |left: &str, right: &str| names_match(os, left, right);
    keep.iter().any(|entry| {
        if entry.ends_with('_') {
            let upper = name.to_ascii_uppercase();
            name.get(..entry.len())
                .is_some_and(|head| same(head, entry))
                && !SECRET_WORDS.iter().any(|word| upper.contains(word))
        } else {
            same(entry, name)
        }
    })
}

fn minimal_env(source: &Env, keep: &[&str], extra: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for (key, value) in source.iter() {
        let (Some(key_next), Some(value_next)) = (key.to_str(), value.to_str()) else {
            continue;
        };
        if keeps(source.os(), keep, key_next) {
            let _unused4 = env.insert(key_next.to_owned(), value_next.to_owned());
        }
    }
    for key_row in extra {
        let (key, value) = *key_row;
        let _unused3 = env.insert(key.to_owned(), value.to_owned());
    }
    env
}

pub(crate) fn runfiles_command(
    env: &Env,
    program: &Path,
    keep: &[&[&str]],
    extra: &[(&str, &str)],
) -> Command {
    let mut cmd = scrubbed_command(env, program, keep, extra);
    let _unused4 = cmd.envs(runfiles_variable(env));
    cmd
}

pub(crate) fn scrubbed_command(
    env: &Env,
    program: &Path,
    keep: &[&[&str]],
    extra: &[(&str, &str)],
) -> Command {
    let names: Vec<&str> = keep.iter().flat_map(|list| list.iter().copied()).collect();
    let mut cmd = Command::new(program);
    let _unused2 = cmd.env_clear();
    for (key, value) in &minimal_env(env, &names, extra) {
        let _unused1 = cmd.env(key, value);
    }
    cmd
}

pub(crate) fn run_publish(cmd: &mut Command) -> Result<Captured, RunError> {
    capture::run_captured(cmd, PUBLISH_TIMEOUT)
}

pub(crate) fn upload_with_cli(
    cmd: &mut Command,
    (tool, cli): (&str, &str),
    secret: &str,
    (package, version): (&str, &str),
) -> i32 {
    let out = match run_publish(cmd) {
        Ok(out) => out,
        Err(error) => {
            stderr_line(format_args!(
                "{tool}: {}",
                pages_redact(&error.to_string(), secret)
            ));
            return 1;
        }
    };
    print_redacted(&out, secret);
    if !out.success() {
        stderr_line(format_args!(
            "{tool}: {cli} failed with {}",
            exit_text(&out)
        ));
        return 1;
    }
    stdout_line(format_args!("{tool}: uploaded {package} {version}"));
    0
}

pub(crate) fn exit_text(out: &Captured) -> String {
    match out.code {
        Some(code) => format!("exit status: {code}"),
        None => "signal".to_owned(),
    }
}

pub(crate) fn pages_redact(text: &str, token: &str) -> String {
    let cleaned: String = text
        .chars()
        .filter(|ch| *ch == '\n' || !ch.is_control())
        .collect();
    if token.is_empty() {
        cleaned
    } else {
        cleaned.replace(token, "[redacted]")
    }
}

const FAILURE_LINES: usize = 40;

pub(crate) fn stream_lines(stdout: &[u8], stderr: &[u8], token: &str) -> Vec<String> {
    let mut text = String::from_utf8_lossy(stdout).into_owned();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&String::from_utf8_lossy(stderr));
    if !token.is_empty() {
        text = text.replace(token, "[redacted]");
    }
    tail_lines(text.lines(), FAILURE_LINES)
}

pub(crate) fn tail_lines<'src>(lines: impl Iterator<Item = &'src str>, keep: usize) -> Vec<String> {
    let lines_next: Vec<&str> = lines.collect();
    lines_next
        .iter()
        .skip(lines_next.len().saturating_sub(keep))
        .map(|line| (*line).to_owned())
        .collect()
}

pub(crate) fn check_package_version(
    actual: &(String, String),
    expected_package: &str,
    expected_version: &str,
    version_matches: impl Fn(&str, &str) -> bool,
) -> Result<(), IdentityMismatch> {
    if !expected_package.is_empty() && actual.0 != expected_package {
        return Err(IdentityMismatch::Package {
            actual: actual.0.clone(),
            expected: expected_package.to_owned(),
        });
    }
    if !expected_version.is_empty() && !version_matches(&actual.1, expected_version) {
        return Err(IdentityMismatch::Version {
            actual: actual.1.clone(),
            expected: expected_version.to_owned(),
        });
    }
    Ok(())
}

pub(crate) fn print_redacted(out: &Captured, secret: &str) {
    let (stdout, stderr) = redacted_streams(out, secret);
    drop(write!(io::stdout(), "{stdout}"));
    drop(write!(io::stderr(), "{stderr}"));
}

fn redacted_streams(out: &Captured, secret: &str) -> (String, String) {
    (
        pages_redact(&String::from_utf8_lossy(&out.stdout), secret),
        pages_redact(&String::from_utf8_lossy(&out.stderr), secret),
    )
}

#[inline]
#[must_use]
pub fn deploy_build_mode(env: &Env) -> String {
    env.var("DX_BUILD_MODE")
        .map_or_else(|| "<unset>".to_owned(), str::to_owned)
}

pub(crate) fn tree_bytes(path: &Path) -> io::Result<u64> {
    let meta = fs::metadata(path)?;
    if !meta.is_dir() {
        return Ok(meta.len());
    }
    let mut total = 0;
    for entry in fs::read_dir(path)? {
        total += tree_bytes(&entry?.path())?;
    }
    Ok(total)
}

#[derive(Debug)]
pub(crate) enum SizeBudgetError {
    Over { budget: u64, bytes: u64 },
    Unreadable { path: PathBuf, source: io::Error },
}

impl fmt::Display for SizeBudgetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Over { budget, bytes } => write!(
                f,
                "deployment: artifacts total is {bytes} bytes, over the size_budget of {budget} bytes"
            ),
            Self::Unreadable {
                ref path,
                ref source,
            } => write!(f, "cannot size {}: {source}", path.display()),
        }
    }
}

impl Error for SizeBudgetError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Over { .. } => None,
            Self::Unreadable { ref source, .. } => Some(source),
        }
    }
}

pub(crate) fn check_files_size_budget(
    paths: &[PathBuf],
    budget: u64,
) -> Result<u64, SizeBudgetError> {
    let mut bytes = 0;
    for path in paths {
        bytes += tree_bytes(path).map_err(|source| SizeBudgetError::Unreadable {
            path: path.clone(),
            source,
        })?;
    }
    if budget != 0 && bytes > budget {
        return Err(SizeBudgetError::Over { budget, bytes });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{scratch_dir, stub_tool};
    use dx_testing::CommandExt as _;

    const TEST_GATE: OwnerGate = OwnerGate {
        tool: "test_deploy",
        action: "publish",
        credentials: &["TEST_USER", "TEST_TOKEN"],
        approved: "TEST_APPROVED",
    };

    fn child_env(cmd: &mut Command) -> Vec<String> {
        let out = cmd.run_output().expect("run dumper");
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn placeholder_refusal_covers_all_placeholders() {
        for value in ["0.0.0", "v0.0.0", "0.0.0-dryrun", "v0.0.0-dryrun"] {
            assert_eq!(
                placeholder_refusal("demo", value)
                    .expect("refused")
                    .to_string(),
                format!(
                    "demo: live publish refuses placeholder version {value}; set a real version"
                )
            );
        }
        for value in ["1.0.0", "v1.0.0", "0.0.1", "0.0.0-rc1"] {
            assert!(placeholder_refusal("demo", value).is_none());
        }
    }

    #[test]
    fn resolve_version_reads_the_manifest_and_checks_the_declared_one() {
        assert_eq!(
            resolve_version("t", "f", Some("1.2.3"), ""),
            Ok("1.2.3".to_owned())
        );
        assert_eq!(
            resolve_version("t", "f", Some("1.2.3"), "1.2.3"),
            Ok("1.2.3".to_owned())
        );
        assert_eq!(
            resolve_version("t", "f", Some("1.2.3"), "9.9.9")
                .expect_err("mismatch")
                .to_string(),
            "t: f declares version 1.2.3, BUILD declares 9.9.9; refusing"
        );
        assert_eq!(
            resolve_version("t", "f", None, "")
                .expect_err("missing")
                .to_string(),
            "t: f declares no plain version"
        );
    }

    #[test]
    fn stream_lines_keep_stdout_and_stderr_apart_and_hide_the_token() {
        assert_eq!(
            stream_lines(b"Pushing", b"ERROR: denied for s3cr3t\n", "s3cr3t"),
            ["Pushing", "ERROR: denied for [redacted]"]
        );
        assert_eq!(
            stream_lines(b"Pushing\n", b"ERROR: denied", ""),
            ["Pushing", "ERROR: denied"]
        );
        assert_eq!(stream_lines(b"", b"ERROR: denied", ""), ["ERROR: denied"]);
    }

    #[test]
    fn tail_lines_keeps_the_last_lines_in_order() {
        let text = "a\nb\nc\nd";
        assert_eq!(tail_lines(text.lines(), 2), vec!["c", "d"]);
        assert_eq!(tail_lines(text.lines(), 9), vec!["a", "b", "c", "d"]);
        assert_eq!(tail_lines("".lines(), 3), Vec::<String>::new());
    }

    #[test]
    fn package_version_check_orders_package_before_version() {
        let actual = ("pkg".to_owned(), "1.0".to_owned());
        let same = |arg: &str, item: &str| arg == item;
        assert!(check_package_version(&actual, "", "", same).is_ok());
        assert!(check_package_version(&actual, "pkg", "1.0", same).is_ok());
        assert!(matches!(
            check_package_version(&actual, "other", "2.0", same),
            Err(IdentityMismatch::Package { actual: found, expected }) if found == "pkg" && expected == "other"
        ));
        assert!(matches!(
            check_package_version(&actual, "pkg", "2.0", same),
            Err(IdentityMismatch::Version { actual: found, expected }) if found == "1.0" && expected == "2.0"
        ));
        assert!(check_package_version(&actual, "pkg", "x", |_, _| true).is_ok());
    }

    #[test]
    fn publisher_output_never_shows_the_secret() {
        let out = Captured::new(
            Some(0i32),
            "publisher".to_owned(),
            b"err key-sekret\n".to_vec(),
            b"key-sekret\n".to_vec(),
        );
        let (stdout, stderr) = redacted_streams(&out, "key-sekret");
        assert_eq!(stdout, "[redacted]\n");
        assert_eq!(stderr, "err [redacted]\n");
    }

    #[test]
    fn scrubbed_command_drops_probe_and_keeps_entries() {
        let scratch = scratch_dir();
        let tool = stub_tool(scratch.path(), "env-dump");
        let source = Env::from([
            ("DX_RUN_PROBE", "leak"),
            ("DX_KEEP_EXACT", "exact"),
            ("DXPFX_PLAIN", "plain"),
            ("DXPFX_JOB_TOKEN", "t"),
            ("DXPFX_PASSWORD_X", "p"),
            ("DXPFX_SECRET", "s"),
            ("DXPFX_ID_JWT", "j"),
            ("DXPFX_api_key", "k"),
            ("DX_KEEP_TOKEN", "exact-token"),
        ]);
        let env = child_env(&mut scrubbed_command(
            &source,
            &tool,
            &[&["PATH", "DX_KEEP_EXACT", "DXPFX_", "DX_KEEP_TOKEN"]],
            &[("DX_EXTRA", "extra")],
        ));
        assert!(!env.iter().any(|line| line.starts_with("DX_RUN_PROBE=")));
        assert!(env.contains(&"DX_KEEP_EXACT=exact".to_owned()));
        assert!(env.contains(&"DXPFX_PLAIN=plain".to_owned()));
        assert!(env.contains(&"DX_EXTRA=extra".to_owned()));
        assert!(
            env.contains(&"DX_KEEP_TOKEN=exact-token".to_owned()),
            "exact entries are not filtered by secret words"
        );
        for dropped in [
            "DXPFX_JOB_TOKEN",
            "DXPFX_PASSWORD_X",
            "DXPFX_SECRET",
            "DXPFX_ID_JWT",
            "DXPFX_api_key",
        ] {
            assert!(
                !env.iter()
                    .any(|line| line.starts_with(&format!("{dropped}="))),
                "{dropped} passed a prefix entry: {env:?}"
            );
        }
    }

    #[test]
    fn runfiles_command_passes_an_absolute_runfiles_path() {
        let scratch = scratch_dir();
        let tool = stub_tool(scratch.path(), "env-dump");
        let tree = scratch.path().join("tree");
        fs::create_dir_all(&tree).expect("tree");
        let manifest = scratch.path().join("tree_manifest");
        fs::write(&manifest, "").expect("manifest");
        for (key, path) in [
            ("RUNFILES_DIR", &tree),
            ("RUNFILES_MANIFEST_FILE", &manifest),
        ] {
            let source = Env::from([(key, path.to_str().expect("UTF-8"))]);
            let env = child_env(&mut runfiles_command(&source, &tool, &[], &[]));
            assert!(
                env.contains(&format!("{key}={}", path.display())),
                "{env:?}"
            );
        }
    }

    #[test]
    fn keeps_matches_exact_and_filtered_prefix() {
        assert!(keeps(Os::Linux, &["PATH"], "PATH"));
        assert!(!keeps(Os::Linux, &["PATH"], "PATHEXT"));
        assert!(!keeps(Os::Linux, &["PATH"], "PAT"));
        assert!(keeps(Os::Linux, &["CI_"], "CI_PROJECT_URL"));
        assert!(!keeps(Os::Linux, &["CI_"], "CI_JOB_TOKEN"));
        assert!(!keeps(Os::Linux, &["CI_"], "CI_JOB_JWT_V2"));
        assert!(!keeps(Os::Linux, &["GITLAB_"], "GITLAB_DEPLOY_KEY"));
        assert!(!keeps(Os::Linux, &["GITLAB_"], "GITLAB_PASSWORD"));
        assert!(!keeps(Os::Linux, &["GITLAB_"], "GITLAB_Secret"));
        assert!(!keeps(Os::Linux, &["CI_"], "XCI_FOO"));
    }

    #[test]
    fn keeps_ignores_case_only_on_windows() {
        assert!(keeps(Os::Windows, &["PATH"], "Path"));
        assert!(keeps(Os::Windows, &["ComSpec"], "COMSPEC"));
        assert!(keeps(Os::Windows, &["SystemRoot"], "SYSTEMROOT"));
        assert!(keeps(Os::Windows, &["CI_"], "ci_project_url"));
        assert!(!keeps(Os::Windows, &["CI_"], "ci_job_token"));
        assert!(!keeps(Os::Windows, &["PATH"], "Pathext"));
        assert!(!keeps(Os::Linux, &["PATH"], "Path"));
        assert!(!keeps(Os::Linux, &["CI_"], "ci_project_url"));
        assert!(!keeps(Os::Macos, &["PATH"], "Path"));
    }

    #[test]
    fn minimal_env_keeps_allowlist_and_applies_extras() {
        let source = Env::from([("DX_TEST_KEEP", "kept"), ("DX_TEST_DROP", "dropped")]);
        let env = minimal_env(
            &source,
            &["DX_TEST_KEEP", "DX_TEST_ABSENT"],
            &[("DX_TEST_EXTRA", "extra")],
        );
        assert_eq!(env.get("DX_TEST_KEEP").map(String::as_str), Some("kept"));
        assert_eq!(env.get("DX_TEST_EXTRA").map(String::as_str), Some("extra"));
        assert!(!env.contains_key("DX_TEST_DROP"));
        assert!(!env.contains_key("DX_TEST_ABSENT"));
        assert!(env.keys().is_sorted());
    }

    fn lookup<'src>(vars: &'src [(&'src str, &'src str)]) -> impl Fn(&str) -> String + 'src {
        move |key| {
            vars.iter()
                .find(|name_row| {
                    let (name, _) = **name_row;
                    name == key
                })
                .map(|value_row| {
                    let (_, value) = *value_row;
                    value.to_owned()
                })
                .unwrap_or_default()
        }
    }

    #[test]
    fn authorize_matches_refusal_and_returns_credentials() {
        let cases: [&[(&str, &str)]; 4] = [
            &[],
            &[("TEST_USER", "u")],
            &[("TEST_USER", "u"), ("TEST_TOKEN", "t")],
            &[
                ("TEST_USER", "u"),
                ("TEST_TOKEN", "t"),
                ("TEST_APPROVED", "true"),
            ],
        ];
        for vars in cases {
            let refusal = TEST_GATE.refusal(lookup(vars)).expect("refused");
            match TEST_GATE.authorize(lookup(vars)) {
                Err(error) => assert_eq!(error, refusal),
                Ok(_) => panic!("authorize passed where refusal refused"),
            }
        }
        let vars = [
            ("TEST_USER", "u"),
            ("TEST_TOKEN", "t"),
            ("TEST_APPROVED", "1"),
        ];
        assert!(TEST_GATE.refusal(lookup(&vars)).is_none());
        let Ok(secrets) = TEST_GATE.authorize(lookup(&vars)) else {
            panic!("authorize refused a passing gate");
        };
        assert_eq!(secrets.get("TEST_USER"), "u");
        assert_eq!(secrets.get("TEST_TOKEN"), "t");
        assert_eq!(secrets.get("TEST_APPROVED"), "");
    }

    #[test]
    fn requested_is_true_only_for_exact_one() {
        assert!(OwnerGate::requested(lookup(&[("DX_DEPLOY_LIVE", "1")])));
        for value in ["", "0", "true", "yes", " 1", "1 ", "01"] {
            assert!(
                !OwnerGate::requested(lookup(&[("DX_DEPLOY_LIVE", value)])),
                "{value:?}"
            );
        }
        assert!(!OwnerGate::requested(lookup(&[])));
    }

    #[test]
    fn deploy_run_start_rejects_extra_args_and_creates_dir() {
        let scratch = scratch_dir();
        let outdir = scratch.path().join("nested").join("out");
        let path = outdir.to_string_lossy().into_owned();
        let extra = vec!["prog".to_owned(), path.clone(), "more".to_owned()];
        assert!(DeployRun::start(&Env::default(), "test_deploy", "pinned", &extra).is_none());
        assert!(!outdir.exists());
        let run = DeployRun::start(
            &Env::default(),
            "test_deploy",
            "pinned",
            &["prog".to_owned(), path],
        )
        .expect("started");
        assert!(outdir.is_dir());
        assert_eq!(run.outdir(), outdir);
        assert_eq!(run.tool(), "test_deploy");
        assert_eq!(run.resolve_optional("").expect("empty is fine"), None);
        assert!(run.resolve("").is_none());
    }

    #[test]
    fn deploy_build_mode_reports_unset() {
        assert_eq!(deploy_build_mode(&Env::default()), "<unset>");
        let release = Env::from([("DX_BUILD_MODE", "release")]);
        assert_eq!(deploy_build_mode(&release), "release");
    }
}

#[cfg(test)]
mod size_budget_tests {
    use super::*;
    use crate::test_support::scratch_dir;
    use core::slice;

    #[test]
    fn check_files_size_budget_fails_a_file_over_the_budget() {
        let scratch = scratch_dir();
        let big = scratch.path().join("big.bin");
        fs::write(&big, [0u8; 2_000]).expect("big");
        let paths = slice::from_ref(&big);
        assert_eq!(
            check_files_size_budget(paths, 1_000)
                .expect_err("over budget")
                .to_string(),
            "deployment: artifacts total is 2000 bytes, over the size_budget of 1000 bytes"
        );
        assert_eq!(
            check_files_size_budget(paths, 2_000).expect("at budget"),
            2_000
        );
        assert_eq!(check_files_size_budget(paths, 0).expect("no budget"), 2_000);
    }

    #[test]
    fn check_files_size_budget_names_a_missing_file() {
        let scratch = scratch_dir();
        let absent = scratch.path().join("absent.bin");
        let error = check_files_size_budget(slice::from_ref(&absent), 1).expect_err("absent");
        assert!(
            matches!(&error, SizeBudgetError::Unreadable { path, .. } if *path == absent),
            "{error:?}"
        );
    }

    #[test]
    fn tree_bytes_sums_a_directory_tree() {
        let scratch = scratch_dir();
        let layout = scratch.path().join("layout");
        fs::create_dir_all(layout.join("blobs")).expect("layout");
        fs::write(layout.join("blobs/a"), [0u8; 3]).expect("blob");
        fs::write(layout.join("index.json"), [0u8; 5]).expect("index");
        assert_eq!(tree_bytes(&layout).expect("tree"), 8);
        assert_eq!(tree_bytes(&layout.join("index.json")).expect("file"), 5);
    }
}
