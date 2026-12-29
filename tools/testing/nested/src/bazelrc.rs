use crate::config::{Config, WINDOWS_SYMLINKS_ENV, WindowsSymlinks};
use crate::layout::{REPO_CONTENTS, install_base};
use crate::shared::Shares;
use std::path::Path;

pub const PATH_MAPPING_STRATEGIES: &str = if cfg!(windows) {
    "local,hardlink-sandbox"
} else {
    "processwrapper-sandbox,local"
};

pub const MAX_IDLE_SECS: u32 = 60;

pub const CPUS: u32 = 2;

const REMOTE_REPO_CONTENTS_CACHE: &str = "--experimental_remote_repo_contents_cache";

const REMOTE_READ_ONLY: &str = "common --noremote_upload_local_results\ncommon --remote_local_fallback\ncommon --incompatible_remote_local_fallback_for_remote_cache\n";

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
    argv.extend_from_slice(&config.trust);
    if config.remote.is_some() {
        argv.push(REMOTE_REPO_CONTENTS_CACHE.to_owned());
    }
    argv.extend(
        config
            .windows_symlinks
            .map(|mode| mode.startup_option().to_owned()),
    );
    argv.extend(
        config
            .remote
            .as_deref()
            .into_iter()
            .chain([rc])
            .map(|file| format!("--bazelrc={}", file.display())),
    );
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
                "common --disk_cache_gc_max_size={}\n",
                size(budget.disk_cache)
            )]);
            text.push_str("common --disk_cache_gc_idle_delay=1s\n");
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
            text.push_str("common --repo_contents_cache_gc_idle_delay=1s\n");
            text.push_str("common --experimental_repository_cache_gc_idle_delay=1s\n");
        }
        None => text.push_str("common --disk_cache=\n"),
    }
    text.push_str(if config.remote.is_some() {
        REMOTE_READ_ONLY
    } else {
        "common --remote_cache=\n"
    });
    text.extend([format!(
        "common --repository_cache={}\n",
        slashed(repository_cache)
    )]);
    text.push_str("build --spawn_strategy=local\n");
    if config.windows_symlinks == Some(WindowsSymlinks::Off) {
        text.extend([format!(
            "build --test_env={WINDOWS_SYMLINKS_ENV}={}\n",
            WindowsSymlinks::Off.name()
        )]);
    }
    text
}

pub(crate) fn remote_report(remote: Option<&Path>) -> String {
    let state = remote.map_or_else(|| "none".to_owned(), slashed);
    format!("nested bazel remote cache rc: {state}")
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
