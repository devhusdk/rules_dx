#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::BAZEL_SETTINGS;
    use dx_testing::cli::strings;

    #[test]
    fn unconfigured_selection_uses_query_without_options() {
        let selection = SelectionContext::unconfigured(&[]);
        assert!(!selection.configured());
        assert_eq!(selection.provenance(), "unconfigured");
        let argv = selection
            .selection_argv("query", &[], "kind('rule', //...)")
            .expect("argv");
        assert_eq!(
            argv,
            strings(&[
                "bazel",
                "--nohome_rc",
                "--nosystem_rc",
                "query",
                "--",
                "kind('rule', //...)",
            ])
        );
        assert_eq!(selection.redacted_detail(), "unconfigured");
    }

    #[test]
    fn query_file_argv_ends_with_the_file_instead_of_an_expression() {
        let file = Path::new("/tmp/q.txt");
        let unconfigured = SelectionContext::unconfigured(&strings(&["--output_base=/o"]));
        assert_eq!(
            unconfigured
                .selection_query_file_argv("query", &[], file)
                .expect("argv"),
            strings(&[
                "bazel",
                "--nohome_rc",
                "--nosystem_rc",
                "--output_base=/o",
                "query",
                "--query_file=/tmp/q.txt",
            ])
        );
        let configured = SelectionContext::for_test_execution(
            BuildMode::Dev,
            &strings(&["--test_arg=--exact", "--config=ci"]),
            &[],
        );
        let argv = configured
            .selection_query_file_argv("cquery", &[], file)
            .expect("argv");
        assert_eq!(argv[3], "cquery");
        let dev = argv
            .iter()
            .position(|arg| arg == "--config=dx_build_dev")
            .expect("build_mode config");
        let ci = argv
            .iter()
            .position(|arg| arg == "--config=ci")
            .expect("consumer config");
        assert!(dev < ci);
        assert!(!argv.iter().any(|arg| arg.contains("test_arg")), "{argv:?}");
        assert!(!argv.contains(&"--".to_owned()), "{argv:?}");
        assert_eq!(
            argv.last().map(String::as_str),
            Some("--query_file=/tmp/q.txt")
        );
    }

    #[test]
    fn configured_tests_selection_uses_cquery_with_options() {
        let selection = SelectionContext::for_tests_configured(
            &strings(&["--platforms=//:x", "--config=ci"]),
            &strings(&["--output_base=/tmp/a"]),
        );
        assert!(selection.configured());
        let argv = selection
            .selection_argv(
                "cquery",
                &["--output=label_kind".to_owned()],
                "tests(//...)",
            )
            .expect("argv");
        assert_eq!(argv[4], "cquery");
        assert_eq!(argv[5..7], strings(&["--platforms=//:x", "--config=ci"]));
        assert_eq!(argv[7..9], BAZEL_SETTINGS);
        assert_eq!(argv[9], "--output=label_kind");
        assert!(argv.contains(&"--output_base=/tmp/a".to_owned()));
        let detail = selection.redacted_detail();
        assert!(detail.contains("configured"));
        assert!(detail.contains("--platforms=//:x"));
    }

    #[test]
    fn selection_drops_separated_and_equals_test_args() {
        let options = strings(&[
            "--test_arg",
            "--exact",
            "--config=ci",
            "--test_arg=--nocapture",
            "--test_arg",
            "",
            "--test_arg",
            "--test_arg",
            "--platforms=//:x",
            "--test_arg",
        ]);
        let selection = SelectionContext::for_tests_configured(&options, &[]);
        assert_eq!(
            selection.filtered_options().expect("options"),
            strings(&["--config=ci", "--platforms=//:x"])
        );
        let unconfigured = SelectionContext::unconfigured_with_options(&options, &[]);
        assert_eq!(
            unconfigured.filtered_options().expect("options"),
            strings(&["--config=ci", "--platforms=//:x"])
        );
    }

    #[test]
    fn execution_selection_pins_build_mode_config() {
        let selection =
            SelectionContext::for_test_execution(BuildMode::Dev, &strings(&["--config=ci"]), &[]);
        let argv = selection
            .selection_argv("cquery", &[], "tests(//...)")
            .expect("argv");
        let dev = argv
            .iter()
            .position(|arg| arg == "--config=dx_build_dev")
            .expect("build_mode reaches selection");
        let ci = argv
            .iter()
            .position(|arg| arg == "--config=ci")
            .expect("consumer config reaches selection");
        assert!(dev < ci);
    }

    #[test]
    fn selection_drops_test_binary_args() {
        let selection = SelectionContext::for_tests_configured(
            &strings(&["--test_arg=--exact", "--config=ci"]),
            &[],
        );
        let argv = selection
            .selection_argv("cquery", &[], "tests(//...)")
            .expect("argv");
        assert!(!argv.iter().any(|arg| arg.contains("test_arg")));
        assert!(argv.contains(&"--config=ci".to_owned()));
    }

    #[test]
    fn selection_rejects_conflicting_build_mode_config() {
        let selection = SelectionContext::for_test_execution(
            BuildMode::Dev,
            &strings(&["--config=dx_build_release"]),
            &[],
        );
        let error = selection
            .selection_argv("cquery", &[], "tests(//...)")
            .expect_err("conflict");
        assert!(error.message().starts_with("conflicting_option: --"));
    }

    #[test]
    fn selection_redacts_secrets_from_detail() {
        let selection =
            SelectionContext::for_tests_configured(&strings(&["--token=abc", "--config=ci"]), &[]);
        let detail = selection.redacted_detail();
        assert!(!detail.contains("abc"));
        assert!(detail.contains("--token"));
        assert!(detail.contains("--config=ci"));
        let argv = selection
            .selection_argv("cquery", &[], "tests(//...)")
            .expect("argv");
        assert!(argv.contains(&"--token=abc".to_owned()));
    }

    #[test]
    fn selection_redacts_headers_env_values_and_url_credentials() {
        let selection = SelectionContext::for_tests_configured(
            &strings(&[
                "--remote_header=Authorization=Bearer hunter2",
                "--bes_header",
                "x-api=hunter2",
                "--action_env=API_KEY=hunter2",
                "--test_env",
                "DB=hunter2",
                "--repo_env=HOME",
                "--remote_cache=grpcs://ci:hunter2@cache.example",
                "--define=API_TOKEN=hunter2",
                "--//pkg:token=hunter2",
                "--config=ci",
            ]),
            &[],
        );
        let detail = selection.redacted_detail();
        assert!(!detail.contains("hunter2"), "{detail}");
        for kept in [
            "--remote_header",
            "--bes_header",
            "--action_env=API_KEY=(value)",
            "--test_env DB=(value)",
            "--repo_env=HOME",
            "--remote_cache=grpcs://(credentials)@cache.example",
            "--define=API_TOKEN=(value)",
            "--//pkg:token",
            "--config=ci",
        ] {
            assert!(detail.contains(kept), "{kept}: {detail}");
        }
    }

    fn query_test_options() -> Vec<String> {
        strings(&[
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
        ])
    }

    #[test]
    fn query_verb_keeps_only_fetch_options() {
        let selection =
            SelectionContext::for_test_execution(BuildMode::Dev, &query_test_options(), &[])
                .unconfigured_view();
        let expected = strings(&[
            "--config=ci",
            "--override_repository=a=/p",
            "--config",
            "ci",
            "--repo_env=K=V",
            "--keep_going",
            "--override_module",
            "m=/p",
        ]);
        let argv = selection
            .selection_argv("query", &[], "tests(//...)")
            .expect("argv");
        assert_eq!(argv[3], "query");
        assert_eq!(argv[4..12], expected, "{argv:?}");
        for dropped in [
            "--config=dx_build_dev",
            "--test_filter=x",
            "--test_filter",
            "--test_tag_filters=a",
            "--platforms=//:x",
            "--jobs=2",
            "--nobuild_tests_only",
            "x",
        ] {
            assert!(!argv.contains(&dropped.to_owned()), "{dropped}: {argv:?}");
        }
        let file_argv = selection
            .selection_query_file_argv("query", &[], Path::new("/tmp/q.txt"))
            .expect("argv");
        assert_eq!(file_argv[4..12], expected, "{file_argv:?}");
        assert!(!file_argv.contains(&"--config=dx_build_dev".to_owned()));
    }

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
    fn module_head_keeps_the_fetch_options_and_drops_build_options() {
        let options = strings(&[
            "--config=ci",
            "--config",
            "dx_build_release",
            "--config=dx_build_dev",
            "--experimental_remote_downloader=grpcs://cache.example",
            "--experimental_remote_downloader_local_fallback",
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
                "--experimental_remote_downloader=grpcs://cache.example",
                "--experimental_remote_downloader_local_fallback",
                "--remote_cache",
                "grpcs://cache.example",
                "--credential_helper=cache.example=/helper.sh",
                "--noremote_upload_local_results",
                "--registry=https://bcr.example",
            ])
        );
        assert!(head.settings.is_empty(), "{head:?}");
    }

    #[test]
    fn cquery_verb_keeps_every_option_and_the_build_mode() {
        let options = query_test_options();
        let selection = SelectionContext::for_test_execution(
            BuildMode::Dev,
            &options[..options.len() - 1],
            &[],
        );
        let argv = selection
            .selection_argv("cquery", &[], "tests(//...)")
            .expect("argv");
        assert!(
            argv.contains(&"--config=dx_build_dev".to_owned()),
            "{argv:?}"
        );
        for kept in &options[..options.len() - 1] {
            assert!(argv.contains(kept), "{kept}: {argv:?}");
        }
    }

    #[test]
    fn query_verb_still_rejects_a_conflicting_build_mode() {
        let selection = SelectionContext::for_test_execution(
            BuildMode::Dev,
            &strings(&["--config=dx_build_release"]),
            &[],
        )
        .unconfigured_view();
        let error = selection
            .selection_argv("query", &[], "tests(//...)")
            .expect_err("conflict");
        assert!(error.message().starts_with("conflicting_option: --"));
    }

    #[test]
    fn startup_options_reach_selection_argv() {
        let selection =
            SelectionContext::for_tests_configured(&[], &strings(&["--output_base=/tmp/a"]));
        let argv = selection
            .selection_argv("cquery", &[], "tests(//...)")
            .expect("argv");
        assert_eq!(
            argv[..5],
            strings(&[
                "bazel",
                "--nohome_rc",
                "--nosystem_rc",
                "--output_base=/tmp/a",
                "cquery",
            ])
        );
    }
}
use dx_error::DxError;
use std::path::Path;

use crate::args;
use crate::args::BuildMode;
use crate::plan;
#[cfg(test)]
use crate::plan::quality;

const REPOSITORY_OPTIONS: &[&str] = &[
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

const QUERY_ONLY_OPTIONS: &[&str] = &["keep_going", "loading_phase_threads"];

const MODULE_FETCH_OPTIONS: &[&str] = &[
    "config",
    "credential_helper",
    "credential_helper_cache_duration",
    "credential_helper_timeout",
    "experimental_remote_downloader",
    "experimental_remote_downloader_local_fallback",
    "google_credentials",
    "google_default_credentials",
    "remote_accept_cached",
    "remote_cache",
    "remote_downloader_header",
    "remote_header",
    "remote_instance_name",
    "remote_proxy",
    "remote_timeout",
    "remote_upload_local_results",
    "tls_certificate",
    "tls_client_certificate",
    "tls_client_key",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionContext {
    build_mode: Option<BuildMode>,
    configured: bool,
    options: Vec<String>,
    startup: Vec<String>,
}

impl SelectionContext {
    #[must_use]
    #[inline]
    pub const fn configured(&self) -> bool {
        self.configured
    }

    #[inline]
    pub fn filtered_options(&self) -> Result<Vec<String>, DxError> {
        args::filter_build_mode_configs(&self.options, self.build_mode)
    }

    #[must_use]
    #[inline]
    pub fn for_test_execution(
        build_mode: BuildMode,
        bazel_options: &[String],
        startup: &[String],
    ) -> Self {
        Self {
            configured: true,
            build_mode: Some(build_mode),
            options: selection_options(bazel_options),
            startup: startup.to_vec(),
        }
    }

    #[cfg(test)]
    #[must_use]
    #[inline]
    pub fn for_tests_configured(bazel_options: &[String], startup: &[String]) -> Self {
        Self {
            configured: true,
            build_mode: None,
            options: selection_options(bazel_options),
            startup: startup.to_vec(),
        }
    }

    #[must_use]
    #[inline]
    pub const fn provenance(&self) -> &'static str {
        if self.configured {
            "configured"
        } else {
            "unconfigured"
        }
    }

    #[cfg(test)]
    #[must_use]
    #[inline]
    pub fn redacted_detail(&self) -> String {
        let mut parts = Vec::new();
        if let Some(build_mode) = self.build_mode {
            parts.push(build_mode.config_flag());
        }
        let filtered = self.filtered_options().unwrap_or_default();
        let (mut safe, withheld) = quality::partition_provenance_options(&filtered);
        safe.extend(withheld);
        parts.extend(safe);
        if parts.is_empty() {
            self.provenance().to_owned()
        } else {
            format!("{} ({})", self.provenance(), parts.join(" "))
        }
    }

    #[inline]
    pub fn selection_argv(
        &self,
        verb: &str,
        required: &[String],
        expr: &str,
    ) -> Result<Vec<String>, DxError> {
        let mut argv = self.verb_argv(verb, required)?;
        argv.push("--".to_owned());
        argv.push(expr.to_owned());
        Ok(argv)
    }

    pub(crate) fn selection_query_file_argv(
        &self,
        verb: &str,
        required: &[String],
        query_file: &Path,
    ) -> Result<Vec<String>, DxError> {
        let mut argv = self.verb_argv(verb, required)?;
        argv.push(format!("--query_file={}", query_file.display()));
        Ok(argv)
    }

    #[cfg(test)]
    pub(crate) fn startup(&self) -> &[String] {
        &self.startup
    }
    #[must_use]
    #[inline]
    pub fn unconfigured(startup: &[String]) -> Self {
        Self {
            configured: false,
            build_mode: None,
            options: Vec::new(),
            startup: startup.to_vec(),
        }
    }

    #[must_use]
    #[inline]
    pub fn unconfigured_view(&self) -> Self {
        Self {
            configured: false,
            ..self.clone()
        }
    }

    #[must_use]
    #[inline]
    pub fn unconfigured_with_options(bazel_options: &[String], startup: &[String]) -> Self {
        Self {
            configured: false,
            build_mode: None,
            options: selection_options(bazel_options),
            startup: startup.to_vec(),
        }
    }

    fn verb_argv(&self, verb: &str, required: &[String]) -> Result<Vec<String>, DxError> {
        let filtered = self.filtered_options()?;
        let options = if verb == "query" {
            query_options(&filtered)
        } else {
            plan::build_mode_options(self.build_mode, &filtered)
        };
        plan::bazel_argv(verb, &options, required, &[], &[], &self.startup)
    }
}

fn selection_options(options: &[String]) -> Vec<String> {
    let mut kept = Vec::with_capacity(options.len());
    let mut index = 0;
    while let Some(arg) = options.get(index) {
        if dx_process::is_test_binary_arg(arg) {
            index = index.saturating_add(if arg.contains('=') { 1 } else { 2 });
        } else {
            kept.push(arg.clone());
            index = index.saturating_add(1);
        }
    }
    kept
}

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
            Some(next) if !arg.contains('=') && !next.starts_with('-') => 2,
            _ => 1,
        };
        if keep(arg) {
            kept.extend(options.iter().skip(index).take(consumed).cloned());
        }
        index = index.saturating_add(consumed);
    }
    kept
}

fn query_options(options: &[String]) -> Vec<String> {
    let kept = kept_options(options, |arg| {
        is_fetch_option(arg) || option_in(arg, QUERY_ONLY_OPTIONS)
    });
    args::without_build_mode_configs(&kept)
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
