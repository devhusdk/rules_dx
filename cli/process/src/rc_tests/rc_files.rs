use super::{Machine, SYSTEM_RC, ws_policy};
use crate::BazelHead;
use crate::rc::{
    ResolutionPaths, VerbMask, creates_lock, decode, downloader_config, outside_registry,
    read_file, resolution_paths,
};
use dx_rc::import_path;
use dx_testing::cli::strings;
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn a_latin1_comment_keeps_the_user_disk_cache_and_memory() {
    let text = decode(
        b"# M\xFCller's build\nbuild --disk_cache=/x\nbuild --local_resources=memory=4096\n",
    );
    let policy = Machine::local().file("/ws/.bazelrc", &text).policy();
    assert_eq!(policy.disk_cache, None);
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from("/x")));
}

#[test]
fn a_bom_prefixed_rc_parses_its_first_build_line() {
    let text = decode(b"\xEF\xBB\xBFbuild --disk_cache=/x\n");
    let policy = Machine::local().file("/ws/.bazelrc", &text).policy();
    assert_eq!(policy.bazel_disk_cache, Some(PathBuf::from("/x")));
}

#[test]
fn read_file_decodes_bytes_and_drops_a_bom() {
    let dir = dx_test_scratch::tempdir("dx-rc-decode-");
    let path = dir.path().join(".bazelrc");
    fs::write(&path, b"\xEF\xBB\xBF# M\xFCller\nbuild --disk_cache=/x\n").expect("write");
    assert_eq!(
        read_file(&path).as_deref(),
        Some("# M\u{fffd}ller\nbuild --disk_cache=/x\n")
    );
}

#[test]
fn read_file_is_none_for_a_missing_or_unreadable_path() {
    let dir = dx_test_scratch::tempdir("dx-rc-missing-");
    assert_eq!(read_file(&dir.path().join("absent.bazelrc")), None);
    assert_eq!(read_file(dir.path()), None);
}

#[cfg(unix)]
#[test]
fn read_file_skips_an_rc_that_links_to_a_device() {
    let dir = dx_test_scratch::tempdir("dx-rc-device-");
    let path = dir.path().join(".bazelrc");
    std::os::unix::fs::symlink("/dev/zero", &path).expect("symlink");
    assert_eq!(read_file(&path), None);
}

#[cfg(windows)]
#[test]
fn import_path_reads_under_a_verbatim_workspace() {
    let dir = dx_test_scratch::tempdir("dx-rc-verbatim-");
    let ws = fs::canonicalize(dir.path()).expect("canonicalize");
    assert!(matches!(
        ws.components().next(),
        Some(std::path::Component::Prefix(prefix)) if prefix.kind().is_verbatim()
    ));
    fs::create_dir_all(ws.join("tools")).expect("mkdir");
    fs::write(ws.join("tools").join("x.bazelrc"), "build --x\n").expect("write");
    assert_eq!(
        read_file(&import_path("%workspace%/tools/x.bazelrc", &ws)).as_deref(),
        Some("build --x\n")
    );
}

#[test]
fn verb_mask_ignores_unknown_verbs() {
    let mask = VerbMask::NONE.with("build").with("not-a-verb");
    assert!(mask.contains("build"));
    assert!(!mask.contains("not-a-verb"));
    assert_eq!(VerbMask::NONE.with("not-a-verb"), VerbMask::NONE);
}

#[test]
fn an_rc_color_choice_counts_only_when_its_section_and_config_are_active() {
    let chosen = |rc: &str, argv: &[&str]| {
        let owned_argv: Vec<String> = argv.iter().map(|arg| (*arg).to_owned()).collect();
        ws_policy(rc).rc_color.chosen(&owned_argv)
    };
    assert!(chosen("build --color=yes\n", &["bazel", "build", "//..."]));
    assert!(!chosen("", &["bazel", "build", "//..."]));
    let ci = "build:ci --color=yes\n";
    assert!(!chosen(ci, &["bazel", "build", "//..."]));
    assert!(chosen(ci, &["bazel", "build", "--config=ci", "//..."]));
    assert!(chosen(
        ci,
        &["bazel", "--nosystem_rc", "build", "--config", "ci"]
    ));
    assert!(!chosen(
        ci,
        &["bazel", "run", "//:app", "--", "--config=ci"]
    ));
    assert!(chosen(
        "build:ci --color=yes\nbuild --config=ci\n",
        &["bazel", "build"]
    ));
    let nested = "build:inner --color=yes\nbuild:outer --config=inner\n";
    assert!(chosen(nested, &["bazel", "test", "--config=outer"]));
    assert!(!chosen("test --color=yes\n", &["bazel", "build", "//..."]));
}

fn downloader(machine: &Machine, read_user_rc: bool, options: &[&str]) -> Option<PathBuf> {
    downloader_config(
        &|name| machine.env.get(name).cloned(),
        Path::new("/ws"),
        &|path| machine.files.get(path).cloned(),
        read_user_rc,
        &[],
        &strings(options),
    )
}

#[test]
fn the_last_effective_downloader_config_for_run_wins() {
    let machine = Machine::local()
        .file(
            "/ws/.bazelrc",
            "common --downloader_config=tools/a.cfg\nbuild --downloader_config %workspace%/b.cfg\ntest --downloader_config=/ignored.cfg\n",
        )
        .file("/home/u/.bazelrc", "run --downloader_config=/abs/c.cfg\n");
    let workspace_b = PathBuf::from("/ws").join("b.cfg");
    assert_eq!(downloader(&machine, false, &[]), Some(workspace_b));
    assert_eq!(
        downloader(&machine, true, &[]),
        Some(PathBuf::from("/abs/c.cfg"))
    );
    let mut flagged = PathBuf::from("/ws");
    flagged.extend(["tools", "d.cfg"]);
    assert_eq!(
        downloader(&machine, true, &["--downloader_config=tools/d.cfg"]),
        Some(flagged)
    );
    assert_eq!(downloader(&machine, true, &["--downloader_config="]), None);
}

#[test]
fn every_override_and_downloader_config_on_the_command_line_or_an_rc_line_is_named() {
    let machine = Machine::local()
        .file(
            "/ws/.bazelrc",
            "common:pinned --override_module=a=%workspace%/a\nbuild --override_module b=/abs/b\ncommon --downloader_config=tools/a.cfg\nimport %workspace%/tools/more.bazelrc\ntry-import %workspace%/tools/gone.bazelrc\n",
        )
        .file(
            "/ws/tools/more.bazelrc",
            "try-import %workspace%/tools/deeper.bazelrc\ncommon --override_module=e=/abs/e\n",
        )
        .file(
            "/ws/tools/deeper.bazelrc",
            "build --downloader_config=/abs/deep.cfg\ncommon --override_repository=r=/abs/r\nbuild --inject_repository i=%workspace%/i\n",
        )
        .file(
            "/home/u/.bazelrc",
            "test --override_module=c=~/c\nrun --downloader_config=/abs/c.cfg\n",
        );
    let paths = |options: &[&str]| {
        resolution_paths(
            &|name| machine.env.get(name).cloned(),
            Path::new("/ws"),
            &|path| machine.files.get(path).cloned(),
            &[],
            &strings(options),
        )
    };
    assert_eq!(
        paths(&[
            "--override_module",
            "d=d",
            "--downloader_config=",
            "--downloader_config",
            "d.cfg",
            "--experimental_downloader_config=e.cfg",
            "--override_repository",
            "o=o"
        ]),
        Some(ResolutionPaths {
            override_dirs: vec![
                import_path("%workspace%/a", Path::new("/ws")),
                PathBuf::from("/abs/b"),
                PathBuf::from("/abs/r"),
                import_path("%workspace%/i", Path::new("/ws")),
                PathBuf::from("/abs/e"),
                PathBuf::from("/home/u").join("c"),
                PathBuf::from("/ws").join("d"),
                PathBuf::from("/ws").join("o"),
            ],
            downloader_configs: vec![
                import_path("tools/a.cfg", Path::new("/ws")),
                PathBuf::from("/abs/deep.cfg"),
                PathBuf::from("/abs/c.cfg"),
                import_path("d.cfg", Path::new("/ws")),
                import_path("e.cfg", Path::new("/ws")),
            ],
        })
    );
    for options in [
        &["--override_module=d"][..],
        &["--override_repository=d"],
        &["--inject_repository=d"],
        &["--flagfile=more.txt"],
        &["--registry", "file:///ws/registry"],
    ] {
        assert_eq!(paths(options), None, "{options:?}");
    }
    assert!(paths(&["--registry=https://registry.example"]).is_some());
}

#[test]
fn no_downloader_config_is_none() {
    let machine = Machine::local().file("/ws/.bazelrc", "build --jobs=4\n");
    assert_eq!(downloader(&machine, true, &[]), None);
}

type RcFiles<'a> = &'a [(&'a str, &'a str)];
type ExpectedWarning<'a> = Option<(&'a Path, usize, &'a str)>;

#[test]
fn a_test_only_configuration_option_warns_once_with_its_line() {
    let ws_rc = Path::new("/ws").join(".bazelrc");
    let home_rc = Path::new("/home/u").join(".bazelrc");
    let cases: [(RcFiles<'_>, ExpectedWarning<'_>); 14] = [
        (
            &[(
                "/ws/.bazelrc",
                "build --jobs=4\ntest --test_env=TOKEN=s3cret\n",
            )],
            Some((&ws_rc, 2, "--test_env")),
        ),
        (
            &[("/ws/.bazelrc", "test --test_arg s3cret --test_env=A\n")],
            Some((&ws_rc, 1, "--test_arg")),
        ),
        (
            &[("/home/u/.bazelrc", "# runs\n\ntest --runs_per_test=3\n")],
            Some((&home_rc, 3, "--runs_per_test")),
        ),
        (
            &[(
                "/ws/.bazelrc",
                "build --jobs=4 \\\n  --keep_going\ntest \\\n  --test_filter=Foo\n",
            )],
            Some((&ws_rc, 3, "--test_filter")),
        ),
        (
            &[("/ws/.bazelrc", "test --notest_runner_fail_fast\n")],
            Some((&ws_rc, 1, "--notest_runner_fail_fast")),
        ),
        (
            &[("/ws/.bazelrc", "common --test_env=A\ntest --test_env=A\n")],
            Some((&ws_rc, 2, "--test_env")),
        ),
        (&[("/ws/.bazelrc", "common --test_env=A\n")], None),
        (
            &[(
                "/ws/.bazelrc",
                "common --test_timeout=60\ntest --test_timeout=60\n",
            )],
            None,
        ),
        (
            &[(
                "/ws/.bazelrc",
                "build --nocache_test_results\ntest --cache_test_results=false\n",
            )],
            None,
        ),
        (
            &[(
                "/ws/.bazelrc",
                "test --test_output=errors --test_tag_filters=-slow --keep_going\n",
            )],
            None,
        ),
        (&[("/ws/.bazelrc", "test:ci --test_env=A\n")], None),
        (&[("/ws/.bazelrc", "test --test_environment=A\n")], None),
        (
            &[
                ("/ws/.bazelrc", "try-import %workspace%/.dx/bazelrc\n"),
                ("/ws/.dx/bazelrc", "test --test_env=A\n"),
            ],
            None,
        ),
        (&[], None),
    ];
    for (files, expected) in cases {
        let policy = files
            .iter()
            .fold(Machine::local(), |machine, (path, text)| {
                machine.file(path, text)
            })
            .policy();
        let warning = policy.test_only_option_warning();
        let wanted = expected.map(|(path, line, option)| {
            format!(
                "dx: warning: {}:{line}: `test {option}` makes build and test re-analyse each other; use `common {option}` or set it on the test target",
                path.display()
            )
        });
        assert_eq!(warning, wanted, "{files:?}");
    }
}

#[test]
fn a_config_is_defined_by_any_rc_file_bazel_reads_for_the_verb() {
    let named = "dx_build_dev";
    let cases: [(RcFiles<'_>, [bool; 2]); 7] = [
        (
            &[("/ws/.bazelrc", "build:dx_build_dev --copt=-g\n")],
            [true, true],
        ),
        (
            &[("/home/u/.bazelrc", "common:dx_build_dev --copt=-g\n")],
            [true, true],
        ),
        (
            &[
                ("/ws/.bazelrc", "try-import %workspace%/.dx/bazelrc\n"),
                (
                    "/ws/.dx/bazelrc",
                    "build:dx_build_dev --compilation_mode=fastbuild\n",
                ),
            ],
            [true, true],
        ),
        (
            &[("/ws/.bazelrc", "run:dx_build_dev --run_under=//:env\n")],
            [false, true],
        ),
        (
            &[
                ("/ws/.bazelrc", "# try-import %workspace%/.dx/bazelrc\n"),
                (
                    "/ws/.dx/bazelrc",
                    "build:dx_build_dev --compilation_mode=fastbuild\n",
                ),
            ],
            [false, false],
        ),
        (
            &[(
                "/ws/.bazelrc",
                "build --copt=-g\nbuild:dx_build_debug -c dbg\n",
            )],
            [false, false],
        ),
        (&[], [false, false]),
    ];
    for (files, expected) in cases {
        let policy = files
            .iter()
            .fold(Machine::local(), |machine, (path, text)| {
                machine.file(path, text)
            })
            .policy();
        assert_eq!(
            ["build", "run"].map(|verb| policy.defines_config(verb, named)),
            expected,
            "{files:?}"
        );
    }
}

struct RegistryCase<'case> {
    expected: Option<&'case str>,
    files: RcFiles<'case>,
    name: &'case str,
    options: &'case [&'case str],
    startup: &'case [&'case str],
}

impl RegistryCase<'_> {
    fn check(&self, verb: &str) {
        let machine = self
            .files
            .iter()
            .fold(Machine::local(), |machine, (path, text)| {
                machine.file(path, text)
            });
        let head = BazelHead::new(strings(self.options), Vec::new(), strings(self.startup));
        let found = outside_registry(
            &|key| machine.env.get(key).cloned(),
            Path::new("/ws"),
            &|path| machine.files.get(path).cloned(),
            &|path| path.ends_with("ignored.bazelrc"),
            &head,
            verb,
        );
        assert_eq!(found.as_deref(), self.expected, "{} {verb}", self.name);
    }
}

const MIRROR: &str = "# mine\ncommon --registry=file:///mirror\n";
const PRIVATE: &str = "common --registry=file:///private\n";
const USER_IMPORT: &str = "try-import %workspace%/user.bazelrc\n";

fn rc_line(dir: &str, file: &str, number: usize) -> String {
    format!("{}:{number}", Path::new(dir).join(file).display())
}

fn home_line(number: usize) -> String {
    rc_line("/home/u", ".bazelrc", number)
}

#[test]
fn a_registry_from_outside_the_workspace_is_named_unless_the_workspace_lists_its_own_first() {
    let system = format!("{SYSTEM_RC}:2");
    let (first, second, third) = (home_line(1), home_line(2), home_line(3));
    let imported_first = format!("{USER_IMPORT}{PRIVATE}");
    let imported_last = format!("{PRIVATE}{USER_IMPORT}");
    let ignored = rc_line("/ws", "ignored.bazelrc", 2);
    let user = rc_line("/ws", "user.bazelrc", 2);
    let cases: [(&str, RcFiles<'_>, Option<&str>); 19] = [
        (
            "no registry",
            &[("/home/u/.bazelrc", "common --jobs=4\n")],
            None,
        ),
        (
            "home mirror",
            &[("/home/u/.bazelrc", MIRROR)],
            Some(&second),
        ),
        (
            "home mirror as two words",
            &[("/home/u/.bazelrc", "\nmod --registry file:///mirror\n")],
            Some(&second),
        ),
        ("system mirror", &[(SYSTEM_RC, MIRROR)], Some(&system)),
        ("private registry", &[("/ws/.bazelrc", PRIVATE)], None),
        (
            "private registry before the home mirror",
            &[("/ws/.bazelrc", PRIVATE), ("/home/u/.bazelrc", MIRROR)],
            None,
        ),
        (
            "private registry in an imported file of the workspace",
            &[
                ("/ws/.bazelrc", "import %workspace%/tools/ci.bazelrc\n"),
                ("/ws/tools/ci.bazelrc", PRIVATE),
            ],
            None,
        ),
        (
            "mirror in an imported file outside the workspace",
            &[
                ("/ws/.bazelrc", "import /opt/shared.bazelrc\n"),
                ("/opt/shared.bazelrc", MIRROR),
            ],
            Some("/opt/shared.bazelrc:2"),
        ),
        (
            "mirror in an imported file that git ignores",
            &[
                ("/ws/.bazelrc", "import %workspace%/ignored.bazelrc\n"),
                ("/ws/ignored.bazelrc", MIRROR),
            ],
            Some(&ignored),
        ),
        (
            "mirror in user.bazelrc",
            &[("/ws/.bazelrc", USER_IMPORT), ("/ws/user.bazelrc", MIRROR)],
            Some(&user),
        ),
        (
            "mirror in user.bazelrc before the private registry",
            &[
                ("/ws/.bazelrc", &imported_first),
                ("/ws/user.bazelrc", MIRROR),
            ],
            Some(&user),
        ),
        (
            "mirror in user.bazelrc after the private registry",
            &[
                ("/ws/.bazelrc", &imported_last),
                ("/ws/user.bazelrc", MIRROR),
            ],
            None,
        ),
        (
            "system mirror before the private registry",
            &[("/ws/.bazelrc", PRIVATE), (SYSTEM_RC, MIRROR)],
            Some(&system),
        ),
        (
            "the same registry in both",
            &[("/ws/.bazelrc", PRIVATE), (SYSTEM_RC, PRIVATE)],
            None,
        ),
        (
            "an unused config",
            &[("/home/u/.bazelrc", "common:m --registry=file:///mirror\n")],
            None,
        ),
        (
            "a used config",
            &[(
                "/home/u/.bazelrc",
                "common --config=m\ncommon:m --registry=file:///mirror\n",
            )],
            Some(&second),
        ),
        (
            "a config of the workspace that the home file turns on",
            &[
                ("/ws/.bazelrc", "common:corp --registry=file:///corp\n"),
                ("/home/u/.bazelrc", "common --config=corp\n"),
            ],
            Some(&first),
        ),
        (
            "an unused config above the mirror",
            &[(
                "/home/u/.bazelrc",
                "common:m --registry=file:///unused\ncommon --jobs=4\ncommon --registry=file:///mirror\n",
            )],
            Some(&third),
        ),
        (
            "a registry for query only",
            &[("/home/u/.bazelrc", "query --registry=file:///mirror\n")],
            None,
        ),
    ];
    for (name, files, expected) in cases {
        RegistryCase {
            expected,
            files,
            name,
            options: &[],
            startup: &[],
        }
        .check("mod");
    }
}

#[test]
fn a_registry_from_the_command_line_is_outside_the_workspace() {
    let config = "common:m --registry=file:///mirror\n";
    let own_first = format!("{PRIVATE}{config}");
    let home = home_line(1);
    for case in [
        RegistryCase {
            expected: Some("the command line"),
            files: &[],
            name: "registry",
            options: &["--registry=file:///mirror"],
            startup: &[],
        },
        RegistryCase {
            expected: Some("the command line"),
            files: &[("/ws/.bazelrc", config)],
            name: "config of the workspace",
            options: &["--config=m"],
            startup: &[],
        },
        RegistryCase {
            expected: Some(&home),
            files: &[("/home/u/.bazelrc", config)],
            name: "config of the home file",
            options: &["--config", "m"],
            startup: &[],
        },
        RegistryCase {
            expected: None,
            files: &[("/ws/.bazelrc", &own_first)],
            name: "config after the private registry",
            options: &["--config=m"],
            startup: &[],
        },
        RegistryCase {
            expected: None,
            files: &[("/ws/.bazelrc", config)],
            name: "other config",
            options: &["--config=ci"],
            startup: &[],
        },
        RegistryCase {
            expected: Some("/opt/ci.bazelrc:2"),
            files: &[("/opt/ci.bazelrc", MIRROR)],
            name: "rc file from a startup option",
            options: &[],
            startup: &["--bazelrc=/opt/ci.bazelrc"],
        },
    ] {
        case.check("mod");
    }
}

#[test]
fn a_registry_counts_for_the_commands_that_read_its_line() {
    let home = home_line(1);
    let files: RcFiles<'_> = &[("/home/u/.bazelrc", "build --registry=file:///mirror\n")];
    for (verb, expected) in [("mod", None), ("build", Some(&home)), ("run", Some(&home))] {
        RegistryCase {
            expected: expected.map(String::as_str),
            files,
            name: "build line",
            options: &[],
            startup: &[],
        }
        .check(verb);
    }
}

#[test]
fn bazel_creates_a_lock_unless_the_last_lockfile_mode_forbids_it() {
    for (rc, options, expected) in [
        ("", &[][..], true),
        ("common --lockfile_mode=off\n", &[], false),
        ("common --lockfile_mode off\n", &[], false),
        ("common:ci --lockfile_mode=error\n", &["--config=ci"], false),
        (
            "common --lockfile_mode=off\n",
            &["--lockfile_mode=update"],
            true,
        ),
    ] {
        let machine = Machine::local().file("/ws/.bazelrc", rc);
        let creates = creates_lock(
            &|key| machine.env.get(key).cloned(),
            Path::new("/ws"),
            &|path| machine.files.get(path).cloned(),
            &BazelHead::new(strings(options), Vec::new(), Vec::new()),
            "build",
        );
        assert_eq!(creates, expected, "{rc:?} {options:?}");
    }
}
