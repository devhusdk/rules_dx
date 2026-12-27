mod non_utf8 {
    use super::*;

    fn bad() -> OsString {
        dx_test_scratch::non_utf8_name("/", "")
    }

    fn env_of(name: &'static str) -> impl Fn(&str) -> Option<OsString> {
        move |key: &str| (key == name).then(bad)
    }

    #[test]
    fn cache_dir_is_used_as_is() {
        let root = cache_root(&env_of("DX_CACHE_DIR"), Os::Linux)
            .expect("root")
            .expect("set");
        assert_eq!(root, PathBuf::from(bad()));
    }

    #[test]
    fn home_is_not_reported_unset() {
        let root = cache_root(&env_of("HOME"), Os::Linux)
            .expect("root")
            .expect("set");
        assert_eq!(root, PathBuf::from(bad()).join(".cache").join("dx"));
    }

    #[test]
    fn release_base_and_version_name_the_variable() {
        let dir = workspace(&module("1.2.3"));
        let base_err = release_base(&env_of("DX_RELEASE_BASE_URL")).expect_err("base");
        assert_eq!(base_err.code, EXIT_USAGE);
        assert!(
            base_err.message.contains("DX_RELEASE_BASE_URL"),
            "{}",
            base_err.message
        );
        let version_err = resolve_version(&env_of("DX_VERSION"), dir.path()).expect_err("version");
        assert_eq!(version_err.code, EXIT_USAGE);
        assert!(
            version_err.message.contains("DX_VERSION"),
            "{}",
            version_err.message
        );
    }
}

use super::*;
use crate::run::{Launch, resolve_on};
use crate::spec::SPEC_FILE;
use std::collections::HashMap;
use std::fs;

fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
    let map: HashMap<String, OsString> = pairs
        .iter()
        .map(|&(key, value)| (key.to_owned(), OsString::from(value)))
        .collect();
    move |name: &str| map.get(name).cloned()
}

fn module(version: &str) -> String {
    format!("module(name = \"app\")\nbazel_dep(name = \"rules_dx\", version = \"{version}\")\n")
}

fn workspace(module_text: &str) -> dx_test_scratch::TempDir {
    let dir = dx_test_scratch::tempdir("dx-shim-");
    fs::write(dir.path().join("MODULE.bazel"), module_text).expect("module");
    dir
}

fn release(version: &str) -> Route {
    Route::Module {
        version: version.to_owned(),
    }
}

#[test]
fn resolves_the_version_from_module_bazel_in_an_ancestor() {
    let dir = workspace(&module("1.2.3"));
    let nested = dir.path().join("a/b/c");
    fs::create_dir_all(&nested).expect("nested");
    let route = resolve_version(&env(&[]), &nested).expect("resolves");
    assert_eq!(route, release("1.2.3"));
}

#[test]
fn nearest_module_wins() {
    let dir = workspace(&module("1.0.0"));
    let inner = dir.path().join("sub");
    fs::create_dir_all(&inner).expect("mkdir");
    fs::write(inner.join("MODULE.bazel"), module("2.0.0")).expect("module");
    let route = resolve_version(&env(&[]), &inner).expect("resolves");
    assert_eq!(route, release("2.0.0"));
}

fn route_of(text: &str) -> Result<Route, LaunchError> {
    route_with(text, &[])
}

fn route_with(text: &str, files: &[(&str, &str)]) -> Result<Route, LaunchError> {
    let dir = workspace(text);
    for &(rel, body) in files {
        let path = dir.path().join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, body).expect("file");
    }
    resolve_version(&env(&[]), dir.path())
}

#[test]
fn every_spelling_of_the_dep_gives_its_version() {
    let dep = module("1.2.3");
    let cases = [
        dep.clone(),
        dep.replace('\n', "\r\n"),
        format!("\u{feff}{dep}"),
        "bazel_dep(\n    name = \"rules_dx\",\n    version = \"1.2.3\",\n)\n".to_owned(),
        "bazel_dep(\r\n\tversion = \"1.2.3\",\r\n\tname = \"rules_dx\",\r\n)\r\n".to_owned(),
        "bazel_dep(\n    # version = \"9.9.9\",\n    version = \"1.2.3\",  # not \"9.9.9\")\n    name = \"rules_dx\",\n)  # end\n".to_owned(),
        "bazel_dep (name='rules_dx',version='1.2.3',dev_dependency=True)".to_owned(),
        "bazel_dep(name = \"rules_dx\", repo_name = \"dx\", version = \"1.2.3\")\n".to_owned(),
        format!("# bazel_dep(name = \"rules_dx\", version = \"9.9.9\")\n{dep}"),
        format!("\"\"\"\nbazel_dep(name = \"rules_dx\", version = \"9.9.9\")\n\"\"\"\n{dep}"),
        format!("bazel_dep(name = \"rules_go\", version = \"9.9.9\")\n{dep}bazel_dep(\n    name = \"rules_dx_extra\",\n    version = \"9.9.9\",\n)\n"),
        format!("{dep}single_version_override(module_name = \"rules_go\", version = \"9.9.9\")\n"),
        format!("{dep}single_version_override(module_name = \"rules_dx\", patch_strip = 1)\n"),
        format!("{}single_version_override(\n    module_name = \"rules_dx\",\n    version = \"1.2.3\",\n)\n", module("9.9.9")),
    ];
    for text in cases {
        assert_eq!(route_of(&text), Ok(release("1.2.3")), "{text}");
    }
}

#[test]
fn an_included_file_can_hold_the_dep_or_its_override() {
    let dep = module("1.2.3");
    let include = "include(\"//build:dx.MODULE.bazel\")\n";
    let cases = [
        (include.to_owned(), dep.as_str(), release("1.2.3")),
        (
            format!("{dep}{include}"),
            "local_path_override(module_name = \"rules_dx\", path = \"../r\")\n",
            Route::Bazel { own: false },
        ),
    ];
    for (text, included, want) in cases {
        assert_eq!(
            route_with(&text, &[("build/dx.MODULE.bazel", included)]),
            Ok(want),
            "{included}"
        );
    }
}

#[test]
fn a_module_without_a_rules_dx_dep_stops_and_prints_the_line_to_add() {
    let commented = format!("# {}", module("1.2.3").replace('\n', "\n# "));
    let next = format!(
        "add bazel_dep(name = \"rules_dx\", version = \"{SHIM_VERSION}\") to it, then run dx again"
    );
    for text in [
        "",
        "module(name = \"app\")\n",
        "bazel_dep(name = \"rules_go\", version = \"1.2.3\")\n",
        &commented,
    ] {
        let err = route_of(text).expect_err(text);
        assert_eq!(err.code, EXIT_FAILURE, "{text}");
        for want in ["MODULE.bazel has no bazel_dep for rules_dx", &next] {
            assert!(err.message.contains(want), "{text}: {}", err.message);
        }
    }
}

#[test]
fn bazel_answers_when_the_module_names_no_single_release() {
    let dep = module("1.2.3");
    let cases = [
        module("../x"),
        module("1.2"),
        module("1.2.3.bcr.1"),
        module(""),
        "bazel_dep(name = \"rules_dx\")\n".to_owned(),
        "bazel_dep(name = \"rules_dx\", version = VERSION)\n".to_owned(),
        "DX = \"rules_dx\"\nbazel_dep(name = DX, version = \"1.2.3\")\n".to_owned(),
        "[bazel_dep(name = n, version = v) for n, v in {\"rules_dx\": \"1.2.3\"}.items()]\n"
            .to_owned(),
        format!("{dep}DX = \"rules_dx\"\nlocal_path_override(module_name = DX, path = \"../r\")\n"),
        format!("{dep}bazel_dep(name = \"rules_dx\", version = \"2.0.0\", repo_name = \"dx2\")\n"),
        format!("{dep}single_version_override(module_name = \"rules_dx\", version = VERSION)\n"),
        format!("{dep}bazel_dep(\n"),
        format!("{dep}include(\"//:gone.MODULE.bazel\")\n"),
    ];
    for text in cases {
        assert_eq!(route_of(&text), Ok(Route::Bazel { own: false }), "{text}");
    }
}

#[test]
fn a_module_that_is_not_utf8_still_gives_its_version() {
    let dir = dx_test_scratch::tempdir("dx-shim-");
    let mut bytes = b"# caf\xe9\n".to_vec();
    bytes.extend_from_slice(module("1.2.3").as_bytes());
    fs::write(dir.path().join("MODULE.bazel"), bytes).expect("module");
    assert_eq!(resolve_version(&env(&[]), dir.path()), Ok(release("1.2.3")));
}

#[test]
fn the_rules_dx_repo_builds_from_source_and_never_uses_a_release() {
    let dep = module("1.2.3");
    let spec = [(SPEC_FILE, "{}")];
    let cases = [
        (
            format!("module(\n    name = \"rules_dx\",\n    version = \"0.0.1\",\n)\n{dep}"),
            &[][..],
        ),
        (
            "module(version = '0.0.1', name = 'rules_dx')\n".to_owned(),
            &[][..],
        ),
        (
            "<<<<<<< HEAD\nmodule(name = \"rules_dx\")\n".to_owned(),
            &spec[..],
        ),
    ];
    for (text, files) in cases {
        assert_eq!(
            route_with(&text, files),
            Ok(Route::Bazel { own: true }),
            "{text}"
        );
    }
}

#[test]
fn the_rules_dx_module_names_its_own_version() {
    let cases = [
        (
            "module(\n    name = \"rules_dx\",\n    version = \"0.0.1\",\n    bazel_compatibility = [\">=10.0.0\"],\n)\n",
            Some("0.0.1"),
        ),
        (
            "module(version = \"1.2.3\", name = \"rules_dx\")\n",
            Some("1.2.3"),
        ),
        ("module(name = \"rules_dx\")\n", None),
        ("module(name = \"rules_dx\", version = VERSION)\n", None),
        ("module(name = \"rules_dx\", version = \"soon\")\n", None),
        ("module(name = \"app\", version = \"1.2.3\")\n", None),
    ];
    for (text, want) in cases {
        let dir = workspace(&format!("{text}{}", module("9.9.9")));
        let got = module::own_version(&dir.path().join("MODULE.bazel")).expect("reads");
        assert_eq!(got.as_deref(), want, "{text}");
    }
}

#[test]
fn source_overrides_of_rules_dx_build_from_source() {
    let dep = module("1.2.3");
    let overrides = [
        "local_path_override(module_name = \"rules_dx\", path = \"../r\")",
        "local_path_override (path = 'C:/src (1)/r', module_name = 'rules_dx')",
        "git_override(\n    module_name = \"rules_dx\",\n    remote = \"https://x/y.git\",\n    commit = \"abc\",\n)",
        "git_override(\r\n    remote = \"https://x/y.git\",  # the fork :)\r\n    module_name = \"rules_dx\",\r\n)",
        "archive_override(module_name=\"rules_dx\", urls = [\"https://x/y.tgz\"])",
        "multiple_version_override(module_name = \"rules_dx\", versions = [\"1.2.3\", \"2.0.0\"])",
    ];
    for text in overrides {
        for deps in [dep.as_str(), "bazel_dep(name = \"rules_dx\")\n"] {
            assert_eq!(
                route_of(&format!("{deps}{text}\n")),
                Ok(Route::Bazel { own: false }),
                "{deps}{text}"
            );
        }
        let commented = text.replace('\n', "\n# ");
        assert_eq!(
            route_of(&format!("{dep}# {commented}\n")),
            Ok(release("1.2.3")),
            "{commented}"
        );
        let other = text.replace("rules_dx", "other");
        assert_eq!(
            route_of(&format!("{dep}{other}\n")),
            Ok(release("1.2.3")),
            "{other}"
        );
    }
}

const LINUX: (&str, &str) = ("linux", "x86_64");
const LINUX_ASSET: &str = "dx-linux-x86_64";
const PINNED: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn launch(vars: &[(&str, &str)], cwd: &Path, own_sha256: Option<&str>) -> Launch {
    let mut all = vec![("DX_CACHE_DIR", "/dx")];
    all.extend_from_slice(vars);
    resolve_on(&env(&all), cwd, LINUX, own_sha256).expect("resolves")
}

fn outside() -> &'static Path {
    Path::new("/dx-no-module/here")
}

fn assert_release(launch: &Launch, version: &str, asset: &str) {
    let Launch::Release(resolved) = launch else {
        panic!("{version}: not a release");
    };
    assert!(
        resolved
            .bin()
            .ends_with(Path::new("bin").join(version).join(asset)),
        "{}",
        resolved.bin().display()
    );
}

fn write_lock(dir: &Path, text: &str) {
    fs::write(dir.join("MODULE.bazel.lock"), text).expect("lock");
}

fn lock(version: &str, asset: &str, sha256: &str) -> String {
    format!(
        "{{\"facts\": {{\"@@rules_dx+//core:extensions.bzl%dx_prebuilt\": {{\"{version}\": {{\"{asset}\": \"{sha256}\"}}}}}}}}"
    )
}

#[test]
fn no_module_runs_the_version_the_shim_was_released_with() {
    let host = platform(OS, ARCH).expect("supported host");
    assert_release(
        &launch(&[], outside(), Some(PINNED)),
        SHIM_VERSION,
        &cache_file_name(host),
    );
}

#[test]
fn a_shim_without_a_released_dx_refuses_to_pick_one() {
    for own_sha256 in [None, Some("not a hash")] {
        let Err(err) = resolve_on(&env(&[]), outside(), LINUX, own_sha256) else {
            panic!("{own_sha256:?}: resolved");
        };
        assert_eq!(err.code, EXIT_FAILURE, "{own_sha256:?}");
        assert!(err.message.contains("install dx-shim"), "{}", err.message);
    }
}

#[test]
fn dx_version_runs_the_binary_dx_sha256_names() {
    let vars = [("DX_VERSION", "1.2.3"), ("DX_SHA256", PINNED)];
    assert_release(&launch(&vars, outside(), None), "1.2.3", LINUX_ASSET);
}

#[test]
fn dx_version_without_a_usable_sha256_is_a_usage_error() {
    for (vars, want) in [
        (&[("DX_VERSION", "1.2.3")][..], LINUX_ASSET),
        (
            &[("DX_VERSION", "1.2.3"), ("DX_SHA256", "abc")][..],
            "'abc'",
        ),
    ] {
        let Err(err) = resolve_on(&env(vars), outside(), LINUX, Some(PINNED)) else {
            panic!("{vars:?}: resolved");
        };
        assert_eq!(err.code, EXIT_USAGE, "{vars:?}");
        assert!(
            err.message.contains("DX_SHA256") && err.message.contains(want),
            "{}",
            err.message
        );
    }
}

#[test]
fn a_module_runs_the_binary_its_lock_pins() {
    let dir = workspace(&module("1.2.3"));
    let nested = dir.path().join("a/b");
    fs::create_dir_all(&nested).expect("nested");
    write_lock(dir.path(), &lock("1.2.3", LINUX_ASSET, PINNED));
    assert_release(&launch(&[], &nested, None), "1.2.3", LINUX_ASSET);
}

#[test]
fn a_module_whose_lock_does_not_pin_the_binary_runs_bazel() {
    let dir = workspace(&module("1.2.3"));
    let runs_bazel = || {
        matches!(
            launch(&[], dir.path(), Some(PINNED)),
            Launch::Bazel { own: false }
        )
    };
    assert!(runs_bazel(), "no lock");
    for text in [
        "{}".to_owned(),
        lock("1.2.4", LINUX_ASSET, PINNED),
        lock("1.2.3", "dx-linux-arm64", PINNED),
    ] {
        write_lock(dir.path(), &text);
        assert!(runs_bazel(), "{text}");
    }
}

#[test]
fn the_shims_own_release_starts_before_the_lock_pins_it() {
    let version = SHIM_VERSION;
    let dir = workspace(&module(version));
    assert_release(&launch(&[], dir.path(), Some(PINNED)), version, LINUX_ASSET);
    assert!(matches!(
        launch(&[], dir.path(), None),
        Launch::Bazel { own: false }
    ));
}

#[test]
fn a_lock_that_cannot_be_used_is_an_error_that_says_what_to_do() {
    let dir = workspace(&module("1.2.3"));
    let path = dir.path().join("MODULE.bazel.lock");
    let refused = |state: &str, action: &str| {
        let Err(err) = resolve_on(&env(&[]), dir.path(), LINUX, Some(PINNED)) else {
            panic!("{state}: resolved");
        };
        assert_eq!(err.code, EXIT_FAILURE, "{state}");
        for want in [&path.display().to_string(), action] {
            assert!(err.message.contains(want), "{state}: {}", err.message);
        }
    };
    for (state, bytes) in [
        ("conflict", b"<<<<<<< HEAD\n{}".to_vec()),
        ("not UTF-8", b"{\"caf\xe9\": 1}".to_vec()),
        ("bad pin", lock("1.2.3", LINUX_ASSET, "abc").into_bytes()),
    ] {
        fs::write(&path, bytes).expect("lock");
        refused(state, "bazel mod deps");
    }
    fs::remove_file(&path).expect("remove");
    fs::create_dir_all(&path).expect("folder");
    refused("folder", "cannot read");
}

#[test]
fn env_beats_module() {
    let dir = workspace(&module("1.2.3"));
    let route = resolve_version(&env(&[("DX_VERSION", "4.5.6")]), dir.path()).expect("resolves");
    assert_eq!(route, Route::Env("4.5.6".into()));
}

#[test]
fn bad_env_version_is_a_usage_error() {
    let dir = workspace(&module("1.2.3"));
    for bad in ["v1.2.3", "1.2", "../x", "1.2.3/../../x", "latest"] {
        let err = resolve_version(&env(&[("DX_VERSION", bad)]), dir.path()).expect_err(bad);
        assert_eq!(err.code, EXIT_USAGE, "{bad}");
        assert!(err.message.contains(bad), "{}", err.message);
    }
}

#[test]
fn bad_env_version_message_is_exact() {
    let dir = workspace(&module("1.2.3"));
    let err = resolve_version(&env(&[("DX_VERSION", "../../etc")]), dir.path()).expect_err("bad");
    assert_eq!(err.code, EXIT_USAGE);
    assert_eq!(
        err.to_string(),
        "dx: DX_VERSION must be a plain semver such as 1.2.3, got '../../etc'"
    );
}

#[test]
fn plain_http_mirror_message_is_exact() {
    let err =
        release_base(&env(&[("DX_RELEASE_BASE_URL", "http://example.com/r")])).expect_err("http");
    assert_eq!(err.code, EXIT_USAGE);
    assert_eq!(
        err.to_string(),
        "dx: DX_RELEASE_BASE_URL must use https:// with a host and no credentials (http:// only to 127.0.0.1, [::1] or localhost), got 'http://example.com/r'"
    );
}

#[test]
fn platforms_map_to_the_six_assets() {
    let cases = [
        ("linux", "x86_64", Some("dx-linux-x86_64")),
        ("linux", "aarch64", Some("dx-linux-arm64")),
        ("macos", "aarch64", Some("dx-macos-arm64")),
        ("macos", "x86_64", Some("dx-macos-x86_64")),
        ("windows", "x86_64", Some("dx-windows-x86_64")),
        ("windows", "aarch64", Some("dx-windows-arm64")),
        ("linux", "riscv64", None),
        ("freebsd", "x86_64", None),
    ];
    for (os, arch, want) in cases {
        assert_eq!(
            platform(os, arch).map(asset_name).as_deref(),
            want,
            "{os} {arch}"
        );
    }
}

#[test]
fn unsupported_platform_text() {
    let text = unsupported_platform("1.2.3", "linux", "riscv64").to_string();
    assert!(
        text.contains("no dx 1.2.3 binary for linux riscv64") && text.contains("supported:"),
        "{text}"
    );
}

#[test]
fn windows_cache_file_has_exe_but_asset_does_not() {
    let win = platform("windows", "x86_64").expect("win");
    assert_eq!(asset_name(win), "dx-windows-x86_64");
    assert_eq!(cache_file_name(win), "dx-windows-x86_64.exe");
    let linux = platform("linux", "x86_64").expect("linux");
    assert_eq!(cache_file_name(linux), "dx-linux-x86_64");
    assert_eq!(
        bin_path(Path::new("/c"), "1.2.3", win),
        Path::new("/c/bin/1.2.3/dx-windows-x86_64.exe")
    );
}

#[test]
fn cache_root_precedence() {
    type Case<'case> = (&'case [(&'case str, &'case str)], Os, Option<&'case str>);
    let all = [
        ("DX_CACHE_DIR", "/dx"),
        ("XDG_CACHE_HOME", "/xdg"),
        ("HOME", "/home/u"),
        ("USERPROFILE", "/profile"),
    ];
    let cases: [Case<'_>; 11] = [
        (&all, Os::Linux, Some("/dx")),
        (&all, Os::Windows, Some("/dx")),
        (&all[1..], Os::Linux, Some("/xdg/dx")),
        (&all[1..], Os::Windows, Some("/xdg/dx")),
        (&all[2..], Os::Linux, Some("/home/u/.cache/dx")),
        (&all[2..], Os::Macos, Some("/home/u/.cache/dx")),
        (&all[2..], Os::Windows, Some("/profile/.cache/dx")),
        (
            &[("DX_CACHE_DIR", ""), ("XDG_CACHE_HOME", ""), ("HOME", "/h")],
            Os::Linux,
            Some("/h/.cache/dx"),
        ),
        (&[("USERPROFILE", "/p")], Os::Linux, None),
        (&[("HOME", "/h")], Os::Windows, None),
        (&[], Os::Linux, None),
    ];
    for (pairs, os, want) in cases {
        assert_eq!(
            cache_root(&env(pairs), os).expect("root"),
            want.map(PathBuf::from),
            "{pairs:?} os={os:?}"
        );
    }
}

#[test]
fn relative_xdg_cache_home_is_ignored() {
    for xdg in ["rel", ".cache", "./x"] {
        assert_eq!(
            cache_root(&env(&[("XDG_CACHE_HOME", xdg), ("HOME", "/h")]), Os::Linux).expect("root"),
            Some(PathBuf::from("/h/.cache/dx")),
            "{xdg}"
        );
        assert_eq!(
            cache_root(&env(&[("XDG_CACHE_HOME", xdg)]), Os::Linux).expect("root"),
            None,
            "{xdg}"
        );
    }
}

#[test]
fn relative_dx_cache_dir_is_rejected_or_absolutized() {
    for dir in ["rel", ".cache/dx", "./x"] {
        let err =
            cache_root(&env(&[("DX_CACHE_DIR", dir), ("HOME", "/h")]), Os::Linux).expect_err(dir);
        assert_eq!(err.code, EXIT_USAGE);
        assert!(err.message.contains("DX_CACHE_DIR"), "{}", err.message);
        assert!(err.message.contains(dir), "{}", err.message);
    }
}

#[test]
fn release_url_layout() {
    assert_eq!(
        release_url(DEFAULT_RELEASE_BASE, "1.2.3", "dx-linux-x86_64"),
        "https://github.com/devhusdk/rules_dx/releases/download/v1.2.3/dx-linux-x86_64"
    );
    assert_eq!(
        release_url("http://127.0.0.1:9/r/", "1.2.3", "a"),
        "http://127.0.0.1:9/r/v1.2.3/a"
    );
}

#[test]
fn release_base_allows_https_and_loopback_http_only() {
    assert_eq!(
        release_base(&env(&[])).expect("default"),
        DEFAULT_RELEASE_BASE
    );
    for ok in [
        "https://mirror.example/r",
        "http://127.0.0.1:8080/r",
        "http://localhost/r",
        "http://[::1]:1/r",
    ] {
        assert!(
            release_base(&env(&[("DX_RELEASE_BASE_URL", ok)])).is_ok(),
            "{ok}"
        );
    }
    for bad in [
        "http://example.com/r",
        "http://127.0.0.1.evil.com/r",
        "http://localhost@evil.com/r",
        "ftp://127.0.0.1/r",
        "https://",
        "file:///tmp",
    ] {
        let err = release_base(&env(&[("DX_RELEASE_BASE_URL", bad)])).expect_err(bad);
        assert_eq!(err.code, EXIT_USAGE);
    }
}

#[test]
fn relative_home_is_rejected() {
    for (name, os) in [
        ("HOME", Os::Linux),
        ("HOME", Os::Macos),
        ("USERPROFILE", Os::Windows),
    ] {
        let err = cache_root(&env(&[(name, "rel")]), os).expect_err(name);
        assert_eq!(err.code, EXIT_USAGE);
        assert!(err.message.contains(name), "{}", err.message);
    }
}

#[test]
fn release_base_needs_a_bare_host() {
    for bad in [
        "https:///",
        "https:///r",
        "https://:443/r",
        "https://user:pw@mirror.example/r",
        "https://mirror.example@evil.example/r",
    ] {
        let err = release_base(&env(&[("DX_RELEASE_BASE_URL", bad)])).expect_err(bad);
        assert_eq!(err.code, EXIT_USAGE, "{bad}");
        assert!(!err.message.contains("pw@"), "{}", err.message);
    }
}

#[test]
fn pin_rule_matches_tools_dx() {
    for input in [
        "1.2.3",
        "0.0.0",
        "1.2.3-rc.1",
        "1.2.3+build",
        "v1.2.3",
        "1.2",
        "",
        "../x",
        "1.2.3 4",
        "01.2.3",
    ] {
        assert_eq!(
            version_is_valid(input),
            dx_adopt::pin_is_valid(input),
            "{input:?}"
        );
    }
}

#[test]
fn shim_version_tracks_dx_version() {
    assert_eq!(SHIM_VERSION, dx_adopt::DX_VERSION);
}

fn flags_set(set: &[&CStr]) -> impl Fn(&CStr) -> bool {
    move |name| set.contains(&name)
}

#[test]
fn rosetta_on_apple_silicon_resolves_the_arm64_asset() {
    let cache = dx_test_scratch::tempdir("dx-shim-");
    let cache_dir = cache.path().to_str().expect("utf8");
    for set in [&[c"hw.optional.arm64"], &[c"sysctl.proc_translated"]] {
        let arch = effective_arch("macos", "x86_64", &flags_set(set));
        let Launch::Release(resolved) = resolve_on(
            &env(&[
                ("DX_CACHE_DIR", cache_dir),
                ("DX_SHA256", PINNED),
                ("DX_VERSION", "1.2.3"),
            ]),
            outside(),
            ("macos", arch),
            None,
        )
        .expect("resolves") else {
            panic!("a release launch");
        };
        assert_eq!(asset_name(resolved.platform()), "dx-macos-arm64");
        assert!(resolved.bin().ends_with("dx-macos-arm64"));
    }
}

#[test]
fn intel_mac_resolves_the_x86_64_asset() {
    let arch = effective_arch("macos", "x86_64", &flags_set(&[]));
    let resolved = platform("macos", arch).expect("intel mac is supported");
    assert_eq!(asset_name(resolved), "dx-macos-x86_64");
}

#[test]
fn other_hosts_skip_sysctl() {
    let never = |name: &CStr| -> bool { panic!("sysctl {name:?} probed") };
    for (os, arch) in [
        ("linux", "x86_64"),
        ("linux", "aarch64"),
        ("windows", "x86_64"),
        ("macos", "aarch64"),
    ] {
        assert_eq!(effective_arch(os, arch, &never), arch);
        assert!(platform(os, arch).is_some());
    }
}
