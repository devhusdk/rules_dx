use crate::{deploy_outdir, resolve_runfile, resolve_runfile_anchored};
use alloc::collections::BTreeMap;
use core::time::Duration;
use dx_process_core::capture;
use dx_process_core::capture::Captured;
use dx_process_core::capture::RunError;
use std::env;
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

impl OwnerGate {
    pub(crate) fn authorize(&self, var: impl Fn(&str) -> String) -> Result<Secrets, String> {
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

    pub(crate) fn refusal(&self, var: impl Fn(&str) -> String) -> Option<String> {
        let (tool, action, approved) = (self.tool, self.action, self.approved);
        if self.credentials.iter().any(|key| var(key).is_empty()) {
            let creds = self.credentials.join(" plus ");
            return Some(format!(
                "{tool}: live {action} needs {creds} plus explicit owner approval ({approved}=1); refusing"
            ));
        }
        if var(approved) != "1" {
            return Some(format!(
                "{tool}: live {action} needs {approved}=1 (owner approval); refusing"
            ));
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

/// State of one deploy command.
#[derive(Debug)]
pub struct DeployRun {
    outdir: PathBuf,
    tool: &'static str,
}

impl DeployRun {
    /// Creates a run for `tool` that writes to `outdir`.
    #[inline]
    #[must_use]
    pub fn new(tool: &'static str, outdir: PathBuf) -> Self {
        Self { outdir, tool }
    }

    /// Returns the output directory.
    #[inline]
    #[must_use]
    pub fn outdir(&self) -> &Path {
        &self.outdir
    }

    /// Resolves a runfile and prints the error when it fails.
    #[inline]
    #[must_use]
    pub fn resolve(&self, rloc: &str) -> Option<PathBuf> {
        match resolve_runfile(rloc) {
            Ok(path) => Some(path),
            Err(error) => {
                drop(writeln!(io::stderr(), "{}: {error}", self.tool));
                None
            }
        }
    }

    /// Resolves a runfile next to an anchor and prints the error when it fails.
    #[inline]
    #[must_use]
    pub fn resolve_anchored(&self, rloc: &str, anchor: &str) -> Option<PathBuf> {
        match resolve_runfile_anchored(rloc, anchor) {
            Ok(path) => Some(path),
            Err(error) => {
                drop(writeln!(io::stderr(), "{}: {error}", self.tool));
                None
            }
        }
    }

    /// Resolves a runfile, or returns an empty answer when `rloc` is empty.
    #[inline]
    #[must_use]
    pub fn resolve_optional(&self, rloc: &str) -> Option<Option<PathBuf>> {
        if rloc.is_empty() {
            return Some(None);
        }
        self.resolve(rloc).map(Some)
    }

    /// Starts a run from the command line, or prints why it cannot.
    #[inline]
    #[must_use]
    pub fn start(tool: &'static str, pinned: &str, argv: &[String]) -> Option<Self> {
        if argv.len() > 2 {
            drop(writeln!(
                io::stderr(),
                "{tool}: this deploy target takes at most an output directory; {pinned}"
            ));
            return None;
        }
        let outdir = deploy_outdir(argv);
        if fs::create_dir_all(&outdir).is_err() {
            drop(writeln!(
                io::stderr(),
                "{tool}: cannot create {}",
                outdir.display()
            ));
            return None;
        }
        Some(Self::new(tool, outdir))
    }

    /// Returns the tool name.
    #[inline]
    #[must_use]
    pub fn tool(&self) -> &'static str {
        self.tool
    }
}

pub(crate) fn env_or_empty(key: &str) -> String {
    env::var(key).unwrap_or_default()
}

pub(crate) fn placeholder_refusal(tool: &str, value: &str) -> Option<String> {
    let bare = value.strip_prefix('v').unwrap_or(value);
    (bare == "0.0.0" || bare == "0.0.0-dryrun").then(|| {
        format!("{tool}: live publish refuses placeholder version {value}; set a real version")
    })
}

pub(crate) fn resolve_version(
    tool: &str,
    file: &str,
    declared: Option<&str>,
    expected: &str,
) -> Result<String, String> {
    let Some(declared_next) = declared else {
        return Err(format!("{tool}: {file} declares no plain version"));
    };
    if expected.is_empty() || declared_next == expected {
        return Ok(declared_next.to_owned());
    }
    Err(format!(
        "{tool}: {file} declares version {declared_next}, BUILD declares {expected}; refusing"
    ))
}

fn keeps(keep: &[&str], name: &str) -> bool {
    keeps_in(keep, name, cfg!(windows))
}

fn keeps_in(keep: &[&str], name: &str, ignore_case: bool) -> bool {
    let same = |left: &str, right: &str| {
        if ignore_case {
            left.eq_ignore_ascii_case(right)
        } else {
            left == right
        }
    };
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

fn minimal_env(keep: &[&str], extra: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for (key, value) in env::vars_os() {
        let (Some(key_next), Some(value_next)) = (key.to_str(), value.to_str()) else {
            continue;
        };
        if keeps(keep, key_next) {
            let _unused4 = env.insert(key_next.to_owned(), value_next.to_owned());
        }
    }
    for key_row in extra {
        let (key, value) = *key_row;
        let _unused3 = env.insert(key.to_owned(), value.to_owned());
    }
    env
}

pub(crate) fn scrubbed_command(
    program: &Path,
    keep: &[&[&str]],
    extra: &[(&str, &str)],
) -> Command {
    let names: Vec<&str> = keep.iter().flat_map(|list| list.iter().copied()).collect();
    let mut cmd = Command::new(program);
    let _unused2 = cmd.env_clear();
    for (key, value) in &minimal_env(&names, extra) {
        let _unused1 = cmd.env(key, value);
    }
    cmd
}

pub(crate) fn run_publish(cmd: &mut Command) -> Result<Captured, RunError> {
    capture::run_captured(cmd, PUBLISH_TIMEOUT)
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

/// Returns the build mode of this deploy, or `<unset>`.
#[inline]
#[must_use]
pub fn deploy_build_mode() -> String {
    env::var("DX_BUILD_MODE").unwrap_or_else(|_| "<unset>".to_owned())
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

pub(crate) fn check_size_budget(
    tool: &str,
    what: &str,
    bytes: u64,
    budget: u64,
) -> Result<(), String> {
    if budget == 0 || bytes <= budget {
        return Ok(());
    }
    Err(format!(
        "{tool}: {what} is {bytes} bytes, over the size_budget of {budget} bytes"
    ))
}

/// Returns the total size of the files when it fits the budget.
///
/// # Errors
///
/// Returns an error when a file cannot be sized or the total is over `budget`.
#[inline]
pub fn check_files_size_budget(paths: &[PathBuf], budget: u64) -> Result<u64, String> {
    let mut bytes = 0;
    for path in paths {
        bytes +=
            tree_bytes(path).map_err(|error| format!("cannot size {}: {error}", path.display()))?;
    }
    check_size_budget("deployment", "artifacts total", bytes, budget)?;
    Ok(bytes)
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use crate::test_support::{env_test_in_child, scratch_dir, with_env};

    const TEST_GATE: OwnerGate = OwnerGate {
        tool: "test_deploy",
        action: "publish",
        credentials: &["TEST_USER", "TEST_TOKEN"],
        approved: "TEST_APPROVED",
    };

    fn env_dumper(dir: &Path) -> PathBuf {
        let path = dir.join("dump-env");
        dx_testing::executable_script(&path, "#!/bin/sh\nexec env\n");
        path
    }

    fn child_env(cmd: &mut Command) -> Vec<String> {
        let out = cmd.output().expect("run dumper");
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn placeholder_refusal_covers_all_placeholders() {
        for value in ["0.0.0", "v0.0.0", "0.0.0-dryrun", "v0.0.0-dryrun"] {
            let message = placeholder_refusal("demo", value).expect("refused");
            assert!(message.starts_with("demo: "), "{message}");
            assert!(
                message.contains(&format!("placeholder version {value}")),
                "{message}"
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
            resolve_version("t", "f", Some("1.2.3"), "9.9.9").expect_err("mismatch"),
            "t: f declares version 1.2.3, BUILD declares 9.9.9; refusing"
        );
        assert_eq!(
            resolve_version("t", "f", None, "").expect_err("missing"),
            "t: f declares no plain version"
        );
    }

    #[test]
    fn tail_lines_keeps_the_last_lines_in_order() {
        let text = "a\nb\nc\nd";
        assert_eq!(tail_lines(text.lines(), 2), vec!["c", "d"]);
        assert_eq!(tail_lines(text.lines(), 9), vec!["a", "b", "c", "d"]);
        assert_eq!(tail_lines("".lines(), 3), [] as [String; 0]);
    }

    #[test]
    fn package_version_check_orders_package_before_version() {
        let actual = ("pkg".to_owned(), "1.0".to_owned());
        let same = |a: &str, e: &str| a == e;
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
        let out = Captured {
            command: "publisher".to_owned(),
            code: Some(0i32),
            stdout: b"key-sekret\n".to_vec(),
            stderr: b"err key-sekret\n".to_vec(),
        };
        let (stdout, stderr) = redacted_streams(&out, "key-sekret");
        assert_eq!(stdout, "[redacted]\n");
        assert_eq!(stderr, "err [redacted]\n");
    }

    #[test]
    fn scrubbed_command_drops_probe_and_keeps_entries() {
        if env_test_in_child("run::tests::scrubbed_command_drops_probe_and_keeps_entries") {
            return;
        }
        let scratch = scratch_dir();
        let tool = env_dumper(scratch.path());
        with_env(
            &[
                ("DX_RUN_PROBE", Some("leak")),
                ("DX_KEEP_EXACT", Some("exact")),
                ("DXPFX_PLAIN", Some("plain")),
                ("DXPFX_JOB_TOKEN", Some("t")),
                ("DXPFX_PASSWORD_X", Some("p")),
                ("DXPFX_SECRET", Some("s")),
                ("DXPFX_ID_JWT", Some("j")),
                ("DXPFX_api_key", Some("k")),
                ("DX_KEEP_TOKEN", Some("exact-token")),
            ],
            || {
                let env = child_env(&mut scrubbed_command(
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
            },
        );
    }

    #[test]
    fn keeps_matches_exact_and_filtered_prefix() {
        assert!(keeps(&["PATH"], "PATH"));
        assert!(!keeps(&["PATH"], "PATHEXT"));
        assert!(!keeps(&["PATH"], "PAT"));
        assert!(keeps(&["CI_"], "CI_PROJECT_URL"));
        assert!(!keeps(&["CI_"], "CI_JOB_TOKEN"));
        assert!(!keeps(&["CI_"], "CI_JOB_JWT_V2"));
        assert!(!keeps(&["GITLAB_"], "GITLAB_DEPLOY_KEY"));
        assert!(!keeps(&["GITLAB_"], "GITLAB_PASSWORD"));
        assert!(!keeps(&["GITLAB_"], "GITLAB_Secret"));
        assert!(!keeps(&["CI_"], "XCI_FOO"));
    }

    #[test]
    fn keeps_ignores_case_only_on_windows() {
        assert!(keeps_in(&["PATH"], "Path", true));
        assert!(keeps_in(&["ComSpec"], "COMSPEC", true));
        assert!(keeps_in(&["SystemRoot"], "SYSTEMROOT", true));
        assert!(keeps_in(&["CI_"], "ci_project_url", true));
        assert!(!keeps_in(&["CI_"], "ci_job_token", true));
        assert!(!keeps_in(&["PATH"], "Pathext", true));
        assert!(!keeps_in(&["PATH"], "Path", false));
        assert!(!keeps_in(&["CI_"], "ci_project_url", false));
        assert_eq!(keeps(&["PATH"], "Path"), cfg!(windows));
    }

    #[test]
    fn minimal_env_keeps_allowlist_and_applies_extras() {
        if env_test_in_child("run::tests::minimal_env_keeps_allowlist_and_applies_extras") {
            return;
        }
        with_env(
            &[
                ("DX_TEST_KEEP", Some("kept")),
                ("DX_TEST_DROP", Some("dropped")),
            ],
            || {
                let env = minimal_env(
                    &["DX_TEST_KEEP", "DX_TEST_ABSENT"],
                    &[("DX_TEST_EXTRA", "extra")],
                );
                assert_eq!(env.get("DX_TEST_KEEP").map(String::as_str), Some("kept"));
                assert_eq!(env.get("DX_TEST_EXTRA").map(String::as_str), Some("extra"));
                assert!(!env.contains_key("DX_TEST_DROP"));
                assert!(!env.contains_key("DX_TEST_ABSENT"));
                assert!(env.keys().is_sorted());
            },
        );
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
    fn launcher_live_var_is_ignored() {
        assert!(!OwnerGate::requested(lookup(&[("TEST_LIVE", "1")])));
        assert!(!OwnerGate::requested(lookup(&[
            ("DX_DEPLOY_LIVE", "0"),
            ("TEST_LIVE", "1")
        ])));
    }

    #[test]
    fn deploy_run_start_rejects_extra_args_and_creates_dir() {
        let scratch = scratch_dir();
        let outdir = scratch.path().join("nested").join("out");
        let path = outdir.to_string_lossy().into_owned();
        let extra = vec!["prog".to_owned(), path.clone(), "more".to_owned()];
        assert!(DeployRun::start("test_deploy", "pinned", &extra).is_none());
        assert!(!outdir.exists());
        let run =
            DeployRun::start("test_deploy", "pinned", &["prog".to_owned(), path]).expect("started");
        assert!(outdir.is_dir());
        assert_eq!(run.outdir(), outdir);
        assert_eq!(run.tool(), "test_deploy");
        assert_eq!(run.resolve_optional("").expect("empty is fine"), None);
        assert!(run.resolve("").is_none());
    }

    #[test]
    fn deploy_build_mode_reports_unset() {
        if env_test_in_child("run::tests::deploy_build_mode_reports_unset") {
            return;
        }
        with_env(&[("DX_BUILD_MODE", None)], || {
            assert_eq!(deploy_build_mode(), "<unset>");
        });
        with_env(&[("DX_BUILD_MODE", Some("release"))], || {
            assert_eq!(deploy_build_mode(), "release");
        });
    }
}

#[cfg(test)]
mod size_budget_tests {
    use super::*;
    use crate::test_support::scratch_dir;
    use core::slice;

    #[test]
    fn check_size_budget_names_both_sizes() {
        let error = check_size_budget("archive_deploy", "tarball", 2_000_000, 1_000_000)
            .expect_err("over budget");
        assert!(error.starts_with("archive_deploy: tarball"), "{error}");
        assert!(error.contains("2000000 bytes"), "{error}");
        assert!(error.contains("1000000 bytes"), "{error}");
        assert_eq!(
            check_size_budget("archive_deploy", "tarball", 1_000_000, 1_000_000),
            Ok(())
        );
        assert_eq!(
            check_size_budget("oci_deploy", "image", 2_000_000, 0),
            Ok(())
        );
    }

    #[test]
    fn check_files_size_budget_fails_a_two_megabyte_file_over_one_megabyte() {
        let scratch = scratch_dir();
        let big = scratch.path().join("big.bin");
        fs::write(&big, vec![0u8; 2_000_000]).expect("big");
        let error =
            check_files_size_budget(slice::from_ref(&big), 1_000_000).expect_err("over budget");
        assert!(error.contains("2000000 bytes"), "{error}");
        assert!(error.contains("1000000 bytes"), "{error}");
        assert_eq!(check_files_size_budget(&[big], 2_000_000), Ok(2_000_000));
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
