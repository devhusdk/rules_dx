use crate::args;

pub const REPOSITORY_OPTIONS: &[&str] = &[
    "override_repository",
    "override_module",
    "repo_env",
    "registry",
    "lockfile_mode",
    "vendor_dir",
    "distdir",
    "repository_cache",
    "repo_contents_cache",
    "experimental_repo_contents_cache_read_only",
    "repository_disable_download",
    "downloader_config",
    "check_direct_dependencies",
    "ignore_dev_dependency",
    "allow_yanked_versions",
    "enable_platform_specific_config",
    "check_bazel_compatibility",
    "deleted_packages",
    "package_path",
];

pub const MODULE_FETCH_OPTIONS: &[&str] = &[
    "config",
    "credential_helper",
    "credential_helper_cache_duration",
    "credential_helper_timeout",
    "google_credentials",
    "google_default_credentials",
    "remote_accept_cached",
    "remote_cache",
    "remote_downloader",
    "remote_downloader_header",
    "remote_downloader_local_fallback",
    "remote_header",
    "remote_instance_name",
    "remote_proxy",
    "remote_timeout",
    "remote_upload_local_results",
    "tls_certificate",
    "tls_client_certificate",
    "tls_client_key",
];

const RUN_OPTIONS: &[&str] = &[
    "emit_script_path_in_exec_request",
    "omit_run_args",
    "portable_paths",
    "run",
    "run_env",
    "run_in_cwd",
    "script_path",
];

fn option_in(arg: &str, allowed: &[&str]) -> bool {
    let Some(name) = dx_process::flag_name(arg) else {
        return false;
    };
    let bare = name.strip_prefix("no").unwrap_or(&name);
    allowed.iter().any(|entry| *entry == name || *entry == bare)
}

fn kept_options(options: &[String], keep: impl Fn(&str) -> bool) -> Vec<String> {
    let mut kept = Vec::with_capacity(options.len());
    let mut index = 0;
    while let Some(arg) = options.get(index) {
        let consumed = match options.get(index.saturating_add(1)) {
            Some(next)
                if !arg.contains('=')
                    && (!next.starts_with('-') || dx_process::is_test_binary_arg(arg)) =>
            {
                2
            }
            _ => 1,
        };
        if keep(arg) {
            kept.extend(options.iter().skip(index).take(consumed).cloned());
        }
        index = index.saturating_add(consumed);
    }
    kept
}

fn is_fetch_option(arg: &str) -> bool {
    option_in(arg, REPOSITORY_OPTIONS) || option_in(arg, MODULE_FETCH_OPTIONS)
}

#[must_use]
#[inline]
pub fn repository_options(options: &[String]) -> Vec<String> {
    kept_options(options, |arg| option_in(arg, REPOSITORY_OPTIONS))
}

#[must_use]
pub(crate) fn without_run_options(options: &[String]) -> Vec<String> {
    kept_options(options, |arg| !option_in(arg, RUN_OPTIONS))
}

#[must_use]
#[inline]
pub fn fetch_options(options: &[String]) -> Vec<String> {
    args::without_build_mode_configs(&kept_options(options, is_fetch_option))
}

#[must_use]
#[inline]
pub fn module_head(bazel_options: &[String], startup: Vec<String>) -> dx_process::BazelHead {
    dx_process::BazelHead::default()
        .with_startup(startup)
        .with_options(fetch_options(bazel_options))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_testing::cli::strings;

    #[test]
    fn repository_options_keep_the_read_only_repo_contents_cache_switch() {
        for flag in [
            "--experimental_repo_contents_cache_read_only",
            "--noexperimental_repo_contents_cache_read_only",
            "--experimental_repo_contents_cache_read_only=false",
        ] {
            assert_eq!(
                repository_options(&strings(&[flag, "--jobs=2"])),
                strings(&[flag])
            );
        }
    }

    #[test]
    fn a_query_gets_the_options_that_change_what_bazel_fetches_and_no_others() {
        let options = strings(&[
            "--config=ci",
            "--override_repository=a=/p",
            "--config",
            "ci",
            "--test_filter=x",
            "--repo_env=K=V",
            "--test_filter",
            "x",
            "--test_tag_filters=a",
            "--keep_going",
            "--platforms=//:x",
            "--override_module",
            "m=/p",
            "--jobs=2",
            "--nobuild_tests_only",
            "--config=dx_build_dev",
        ]);
        assert_eq!(
            fetch_options(&options),
            strings(&[
                "--config=ci",
                "--override_repository=a=/p",
                "--config",
                "ci",
                "--repo_env=K=V",
                "--override_module",
                "m=/p",
            ])
        );
    }

    #[test]
    fn a_probe_of_a_run_drops_the_options_that_only_bazel_run_knows() {
        let options = strings(&[
            "--copt=-g",
            "--run_env=K=V",
            "--run_env",
            "K=V",
            "--norun",
            "--run_under=//:wrapper",
            "--script_path=/tmp/s",
            "--config=ci",
        ]);
        assert_eq!(
            without_run_options(&options),
            strings(&["--copt=-g", "--run_under=//:wrapper", "--config=ci"])
        );
    }

    #[test]
    fn the_value_of_a_test_arg_is_never_read_as_a_bazel_option() {
        let options = strings(&[
            "--test_arg",
            "--config=inner",
            "--config=ci",
            "--test_arg=--registry=inner",
            "--test_arg",
            "",
            "--test_arg",
            "--test_arg",
            "--registry=outer",
            "--test_arg",
        ]);
        assert_eq!(
            fetch_options(&options),
            strings(&["--config=ci", "--registry=outer"])
        );
    }

    #[test]
    fn module_head_keeps_the_fetch_options_and_drops_build_options() {
        let options = strings(&[
            "--config=ci",
            "--config",
            "dx_build_release",
            "--config=dx_build_dev",
            "--remote_downloader=grpcs://cache.example",
            "--remote_downloader_local_fallback",
            "--remote_cache",
            "grpcs://cache.example",
            "--credential_helper=cache.example=/helper.sh",
            "--noremote_upload_local_results",
            "--registry=https://bcr.example",
            "--allow_analysis_cache_discard=false",
            "--test_tag_filters=",
            "--//config:cross_tests",
        ]);
        let head = module_head(&options, strings(&["--output_base=/ob"]));
        assert_eq!(head.startup, strings(&["--output_base=/ob"]));
        assert_eq!(
            head.options,
            strings(&[
                "--config=ci",
                "--remote_downloader=grpcs://cache.example",
                "--remote_downloader_local_fallback",
                "--remote_cache",
                "grpcs://cache.example",
                "--credential_helper=cache.example=/helper.sh",
                "--noremote_upload_local_results",
                "--registry=https://bcr.example",
            ])
        );
        assert!(head.settings.is_empty(), "{head:?}");
    }
}
