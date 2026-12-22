use crate::bazelrc::{bazelrc, wrapper_argv};
use crate::config::{Config, WindowsSymlinks};
#[cfg(unix)]
use crate::layout::install_base;
use crate::shim::shim_args;
use crate::testkit::config;
use std::path::{Path, PathBuf};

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
fn the_remote_rc_comes_first_so_the_harness_rc_keeps_it_read_only() {
    let config = Config {
        remote: Some(PathBuf::from("/s/remote.bazelrc")),
        ..config(Path::new("/b"), Path::new("/usr/bin/bazel"))
    };
    assert_eq!(
        bazelrc(&config, Path::new("/b/repository-cache")),
        "common --local_resources=cpu=2\ncommon --disk_cache=\ncommon --noremote_upload_local_results\ncommon --remote_local_fallback\ncommon --incompatible_remote_local_fallback_for_remote_cache\ncommon --repository_cache=/b/repository-cache\ncommon --repo_env=BAZEL_HTTP_RULES_URLS_AS_DEFAULT_CANONICAL_ID=0\nbuild --spawn_strategy=local\n"
    );
    assert_eq!(
        shim_args(&wrapper_argv(
            &config,
            Path::new("/b/0/u"),
            Path::new("/b/0/bazelrc")
        ))
        .expect("args"),
        "/usr/bin/bazel\n--output_user_root=/b/0/u\n--max_idle_secs=60\n--host_jvm_args=-Xmx1g\n--host_jvm_args=-XX:+PrintClassHistogram\n--experimental_remote_repo_contents_cache\n--bazelrc=/s/remote.bazelrc\n--bazelrc=/b/0/bazelrc\n"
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
        "common --local_resources=cpu=2\ncommon --disk_cache=/s/disk-cache\ncommon --disk_cache_gc_max_size=8G\ncommon --disk_cache_gc_idle_delay=1s\ncommon --repo_contents_cache=/s/repo-contents\ncommon --repo_contents_cache_gc_max_size=16G\ncommon --experimental_repository_cache_gc_max_size=4G\ncommon --repo_contents_cache_gc_idle_delay=1s\ncommon --experimental_repository_cache_gc_idle_delay=1s\ncommon --remote_cache=\ncommon --repository_cache=/s/repository-cache\ncommon --repo_env=BAZEL_HTTP_RULES_URLS_AS_DEFAULT_CANONICAL_ID=0\nbuild --spawn_strategy=local\n"
    );
}
