use crate::config::{Config, WINDOWS_SYMLINKS_ENV, WindowsSymlinks};
use crate::layout::{REPO_CONTENTS, install_base};
use crate::shared::Shares;
use std::path::Path;
use std::process::Command;
use std::process::Stdio;

pub const MAX_IDLE_SECS: u32 = 60;

pub const CPUS: u32 = 2;

const REMOTE_FLAGS: &[&str] = &[
    "--remote_cache=",
    "--credential_helper=",
    "--experimental_remote_downloader",
];

const REMOTE_REPO_CONTENTS_CACHE: &str = "--experimental_remote_repo_contents_cache";

const PRINT_CLASS_HISTOGRAM: &str = "--host_jvm_args=-XX:+PrintClassHistogram";

const DISK_CACHE: &str = "disk-cache";

#[must_use]
#[inline]
pub fn wrapper_argv(config: &Config, user_root: &Path, rc: &Path) -> Vec<String> {
    let mut argv = vec![
        config.bazel.to_string_lossy().into_owned(),
        format!("--output_user_root={}", user_root.display()),
    ];
    if let Some(shared) = config.shared.as_ref() {
        argv.push(format!(
            "--install_base={}",
            install_base(shared, &config.bazel).display()
        ));
    }
    argv.extend([
        format!("--max_idle_secs={MAX_IDLE_SECS}"),
        format!("--host_jvm_args=-Xmx{}", config.heap),
        PRINT_CLASS_HISTOGRAM.to_owned(),
    ]);
    if !config.remote.is_empty() {
        argv.push(REMOTE_REPO_CONTENTS_CACHE.to_owned());
    }
    argv.extend(
        config
            .windows_symlinks
            .map(|mode| mode.startup_option().to_owned()),
    );
    argv.push(format!("--bazelrc={}", rc.display()));
    argv
}

#[must_use]
#[inline]
pub fn bazelrc(config: &Config, repository_cache: &Path) -> String {
    let mut text = format!("common --local_resources=cpu={CPUS}\n");
    match config.shared.as_ref() {
        Some(shared) => {
            text.extend([format!(
                "common --disk_cache={}\n",
                slashed(&shared.join(DISK_CACHE))
            )]);
            let budget = Shares::of(config.limit);
            text.extend([format!(
                "common --experimental_disk_cache_gc_max_size={}\n",
                size(budget.disk_cache)
            )]);
            text.push_str("common --experimental_disk_cache_gc_idle_delay=1s\n");
            text.extend([
                format!(
                    "common --repo_contents_cache={}\n",
                    slashed(&shared.join(REPO_CONTENTS))
                ),
                format!(
                    "common --repo_contents_cache_gc_max_size={}\n",
                    size(budget.repo_contents)
                ),
                format!(
                    "common --experimental_repository_cache_gc_max_size={}\n",
                    size(budget.downloads)
                ),
            ]);
            text.push_str("common --experimental_repository_cache_gc_idle_delay=1s\n");
        }
        None => text.push_str("common --disk_cache=\n"),
    }
    if config.remote.is_empty() {
        text.push_str("common --remote_cache=\n");
    }
    for flag in &config.remote {
        text.extend([format!("common {flag}\n")]);
    }
    if !config.remote.is_empty() {
        text.push_str("common --noremote_upload_local_results\n");
    }
    text.extend([format!(
        "common --repository_cache={}\n",
        slashed(repository_cache)
    )]);
    text.push_str("common --repo_env=BAZEL_HTTP_RULES_URLS_AS_DEFAULT_CANONICAL_ID=0\n");
    text.push_str("build --spawn_strategy=local\n");
    if config.windows_symlinks == Some(WindowsSymlinks::Off) {
        text.extend([format!(
            "build --test_env={WINDOWS_SYMLINKS_ENV}={}\n",
            WindowsSymlinks::Off.name()
        )]);
    }
    text
}

#[must_use]
pub(crate) fn remote_flags(args: &str) -> Vec<String> {
    let mut flags: Vec<String> = args
        .split_whitespace()
        .filter(|flag| REMOTE_FLAGS.iter().any(|name| flag.starts_with(name)))
        .map(str::to_owned)
        .collect();
    let has_cache = flags.iter().any(|flag| flag.starts_with("--remote_cache="));
    let helper_host = flags
        .iter()
        .find_map(|flag| flag.strip_prefix("--credential_helper="))
        .and_then(|value| value.split_once('=').map(|(host, _)| host.to_owned()));
    if let Some(host) =
        helper_host.filter(|host| !has_cache && !host.is_empty() && !host.contains('*'))
    {
        flags.insert(0, format!("--remote_cache=grpcs://{host}"));
    }
    flags
}

pub(crate) fn remote_report(flags: &[String]) -> String {
    let mut report = String::from("nested bazel remote cache:");
    for name in REMOTE_FLAGS {
        let state = if flags.iter().any(|flag| flag.starts_with(name)) {
            "<set>"
        } else {
            "<unset>"
        };
        report.extend([format!(" {name}{state}")]);
    }
    let program = flags
        .iter()
        .find_map(|flag| flag.strip_prefix("--credential_helper="))
        .and_then(|value| value.split_once('=').map(|(_, path)| path));
    if let Some(path) = program {
        let mut probe = Command::new(path);
        let _get = probe.arg("get").stdin(Stdio::null());
        let verdict = match dx_testing::CommandExt::run_output(&mut probe) {
            Ok(out) if out.status.success() => "exits 0".to_owned(),
            Ok(out) => format!("fails with {}", out.status),
            Err(_) => "cannot run".to_owned(),
        };
        report.extend([format!("; credential helper {verdict}")]);
    }
    report
}

fn size(bytes: u64) -> String {
    if bytes.trailing_zeros() >= 30 {
        format!("{}G", bytes >> 30i32)
    } else {
        bytes.to_string()
    }
}

fn slashed(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}
