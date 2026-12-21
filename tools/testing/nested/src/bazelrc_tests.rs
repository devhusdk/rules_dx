#[cfg(unix)]
use crate::bazelrc::remote_report;
use crate::bazelrc::{bazelrc, remote_flags, wrapper_argv};
use crate::config::{Config, WindowsSymlinks};
#[cfg(unix)]
use crate::layout::install_base;
use crate::shim::shim_args;
use crate::testkit::config;
#[cfg(unix)]
use crate::testkit::probe;
use std::path::Path;

#[test]
fn the_wrapper_pins_the_startup_options_and_the_rc_names_the_repository_cache() {
    let config = config(Path::new("/b"), Path::new("/usr/bin/bazel"));
    assert_eq!(
        shim_args(&wrapper_argv(
            &config,
            Path::new("/b/0/u"),
            Path::new("/b/0/bazelrc")
        ))
        .expect("args"),
        "/usr/bin/bazel\n--output_user_root=/b/0/u\n--max_idle_secs=60\n--host_jvm_args=-Xmx1g\n--host_jvm_args=-XX:+PrintClassHistogram\n--bazelrc=/b/0/bazelrc\n"
    );
    let cache = Path::new("/b/repository-cache");
    assert_eq!(
        bazelrc(&config, cache),
        "common --local_resources=cpu=2\ncommon --disk_cache=\ncommon --remote_cache=\ncommon --repository_cache=/b/repository-cache\ncommon --repo_env=BAZEL_HTTP_RULES_URLS_AS_DEFAULT_CANONICAL_ID=0\nbuild --spawn_strategy=local\n"
    );
}

#[test]
fn the_remote_flags_reach_the_rc_without_uploads_and_the_server_reads_remote_repo_contents() {
    let flags = remote_flags(
        "--remote_cache=grpcs://r.example --credential_helper=r.example=/t/helper.sh --experimental_remote_downloader=grpcs://r.example --experimental_remote_downloader_local_fallback --jobs=3",
    );
    assert_eq!(
        flags,
        [
            "--remote_cache=grpcs://r.example",
            "--credential_helper=r.example=/t/helper.sh",
            "--experimental_remote_downloader=grpcs://r.example",
            "--experimental_remote_downloader_local_fallback"
        ]
    );
    let config = Config {
        remote: flags,
        ..config(Path::new("/b"), Path::new("/usr/bin/bazel"))
    };
    let rc = bazelrc(&config, Path::new("/b/repository-cache"));
    assert!(
        rc.contains(
            "common --remote_cache=grpcs://r.example\ncommon --credential_helper=r.example=/t/helper.sh\ncommon --experimental_remote_downloader=grpcs://r.example\ncommon --experimental_remote_downloader_local_fallback\ncommon --noremote_upload_local_results\n"
        ),
        "{rc}"
    );
    assert!(!rc.contains("common --remote_cache=\n"), "{rc}");
    assert_eq!(
        shim_args(&wrapper_argv(
            &config,
            Path::new("/b/0/u"),
            Path::new("/b/0/bazelrc")
        ))
        .expect("args"),
        "/usr/bin/bazel\n--output_user_root=/b/0/u\n--max_idle_secs=60\n--host_jvm_args=-Xmx1g\n--host_jvm_args=-XX:+PrintClassHistogram\n--experimental_remote_repo_contents_cache\n--bazelrc=/b/0/bazelrc\n"
    );
}

#[test]
fn the_nested_server_and_its_tests_take_the_outer_symlink_mode() {
    let rc = Path::new("/b/0/bazelrc");
    let cache = Path::new("/b/repository-cache");
    let nested = |windows_symlinks| {
        let config = Config {
            windows_symlinks,
            ..config(Path::new("/b"), Path::new("/usr/bin/bazel"))
        };
        (
            wrapper_argv(&config, Path::new("/b/0/u"), rc),
            bazelrc(&config, cache),
        )
    };
    let (plain_argv, plain_rc) = nested(None);
    for (mode, option, test_env) in [
        (WindowsSymlinks::On, "--windows_enable_symlinks", ""),
        (
            WindowsSymlinks::Off,
            "--nowindows_enable_symlinks",
            "build --test_env=DX_WINDOWS_SYMLINKS=off\n",
        ),
    ] {
        let (argv, text) = nested(Some(mode));
        let added: Vec<&String> = argv
            .iter()
            .filter(|arg| !plain_argv.contains(arg))
            .collect();
        assert_eq!(added, [option]);
        assert_eq!(text, format!("{plain_rc}{test_env}"));
    }
}

#[test]
fn a_credential_helper_without_a_remote_cache_names_the_cache_host() {
    assert_eq!(
        remote_flags("--credential_helper=r.example=/t/helper.sh"),
        [
            "--remote_cache=grpcs://r.example",
            "--credential_helper=r.example=/t/helper.sh"
        ]
    );
    assert_eq!(remote_flags("--jobs=3"), Vec::<String>::new());
}

#[test]
fn a_wildcard_credential_helper_host_names_no_cache() {
    for helper in ["*.example.com", "*"] {
        let flag = format!("--credential_helper={helper}=/t/helper.sh");
        assert_eq!(remote_flags(&flag), [flag.as_str()]);
    }
}

#[cfg(unix)]
#[test]
fn the_remote_report_names_flags_and_never_their_values() {
    let none = remote_report(&[]);
    assert_eq!(
        none,
        "nested bazel remote cache: --remote_cache=<unset> --credential_helper=<unset> --experimental_remote_downloader<unset>"
    );
    let flags = [
        "--remote_cache=grpcs://secret.example".to_owned(),
        format!("--credential_helper=secret.example={}", probe().display()),
    ];
    let report = remote_report(&flags);
    assert_eq!(
        report,
        "nested bazel remote cache: --remote_cache=<set> --credential_helper=<set> --experimental_remote_downloader<unset>; credential helper exits 0"
    );
    assert!(!report.contains("secret.example"), "{report}");
}

#[cfg(unix)]
#[test]
fn a_shared_root_holds_the_install_base_and_every_cache_but_the_output_base() {
    let shared = Path::new("/s");
    let config = Config {
        shared: Some(shared.to_path_buf()),
        ..config(Path::new("/b"), Path::new("/b/bin/bazel"))
    };
    let argv = wrapper_argv(&config, Path::new("/b/u"), Path::new("/b/bazelrc"));
    let install = format!(
        "--install_base={}",
        install_base(shared, Path::new("/b/bin/bazel")).display()
    );
    assert_eq!(
        argv.get(1).map(String::as_str),
        Some("--output_user_root=/b/u")
    );
    assert_eq!(argv.get(2), Some(&install));
    assert_eq!(
        bazelrc(&config, Path::new("/s/repository-cache")),
        "common --local_resources=cpu=2\ncommon --disk_cache=/s/disk-cache\ncommon --experimental_disk_cache_gc_max_size=8G\ncommon --experimental_disk_cache_gc_idle_delay=1s\ncommon --repo_contents_cache=/s/repo-contents\ncommon --repo_contents_cache_gc_max_size=16G\ncommon --experimental_repository_cache_gc_max_size=4G\ncommon --experimental_repository_cache_gc_idle_delay=1s\ncommon --remote_cache=\ncommon --repository_cache=/s/repository-cache\ncommon --repo_env=BAZEL_HTTP_RULES_URLS_AS_DEFAULT_CANONICAL_ID=0\nbuild --spawn_strategy=local\n"
    );
}
