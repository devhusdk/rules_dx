use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

use dx_baseline_store::{inherited_env, inherited_names, keyed_flags};
use dx_bep::ParsedOptions;
use dx_tree_digest::stamp_key::{self, Host};

use super::QueryRunner;

const BUILD_EVENT_FILE: &str = "--build_event_binary_file";

const UI_FLAGS: [&str; 4] = ["emacs", "isatty", "terminal_columns", "ui_event_filters"];

const CREDENTIAL_FLAGS: [&str; 9] = [
    "--auth_credentials",
    "--bes_header",
    "--google_credentials",
    "--invocation_policy",
    "--remote_cache_header",
    "--remote_downloader_header",
    "--remote_exec_header",
    "--remote_header",
    "--tls_client_key",
];

const REDACTED: &str = "<REDACTED>";

const LOCATION_FLAGS: [&str; 5] = [
    "failure_detail_out",
    "install_base",
    "output_base",
    "output_user_root",
    "server_jvm_out",
];

const RESIDUE: &str = "residue ";

pub const POISON: &str = "";

pub const VERIFIED_VERBS: [&str; 5] = ["build", "coverage", "fetch", "run", "test"];

#[derive(Debug, Clone, Copy)]
pub enum LaunchEnv<'a> {
    Cleared(&'a [(&'a str, &'a str)]),
    Inherited(&'a [(&'a str, &'a str)]),
}

impl LaunchEnv<'_> {
    pub const HOST: LaunchEnv<'static> = LaunchEnv::Inherited(&[]);

    fn var(self, name: &str) -> Option<String> {
        let (Self::Cleared(set) | Self::Inherited(set)) = self;
        let given = set
            .iter()
            .rev()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| (*value).to_owned());
        match self {
            Self::Cleared(_) => given,
            Self::Inherited(_) => given
                .or_else(|| env::var_os(name).map(|value| value.to_string_lossy().into_owned())),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Probed {
    pub added: BTreeMap<String, String>,
    pub options: BTreeMap<String, String>,
}

#[derive(Debug)]
pub struct OptionsProbe {
    argv: Vec<String>,
    bep: PathBuf,
    _file: Option<tempfile::NamedTempFile>,
}

impl OptionsProbe {
    #[inline]
    #[must_use]
    pub fn new(argv: &[String], run_dir: &Path) -> Option<Self> {
        let argv = &stamp_key::with_run_residue(argv);
        let options = argv.iter().take_while(|arg| *arg != "--");
        let mut named = options.clone().skip(1);
        let given = options.clone().find_map(|arg| {
            arg.strip_prefix(BUILD_EVENT_FILE)?
                .strip_prefix('=')
                .map(PathBuf::from)
        });
        let split = named
            .position(|arg| arg == BUILD_EVENT_FILE)
            .and_then(|at| argv.get(at.checked_add(2)?))
            .map(PathBuf::from);
        if let Some(bep) = given.or(split) {
            return Some(Self {
                argv: argv.clone(),
                bep,
                _file: None,
            });
        }
        let file = tempfile::Builder::new()
            .prefix("dx-bep-")
            .tempfile_in(run_dir)
            .ok()?;
        let bep = file.path().to_path_buf();
        let argv = stamp_key::with_build_events(argv, &bep)?;
        Some(Self {
            argv,
            bep,
            _file: Some(file),
        })
    }

    #[inline]
    #[must_use]
    pub fn argv(&self) -> &[String] {
        &self.argv
    }

    #[inline]
    #[must_use]
    pub fn options(self) -> Option<ParsedOptions> {
        let file = File::open(&self.bep).ok()?;
        dx_bep::parsed_options(BufReader::new(file)).ok().flatten()
    }
}

#[inline]
#[must_use]
pub fn verb_of(argv: &[String]) -> Option<&str> {
    argv.get(stamp_key::startup_of(argv).len().checked_add(1)?)
        .map(String::as_str)
}

#[inline]
#[must_use]
pub fn options_digest(
    options: &ParsedOptions,
    launched: &[String],
    workspace: &Path,
    host: &Host,
) -> Option<String> {
    let mut fields = dx_digest::Fields::new();
    fields.field(stamp_key::wrapper_fingerprint(workspace, host)?.as_bytes());
    fields.field(options.version.as_bytes());
    let own = stamp_key::startup_of(launched);
    let startup = unmatched_startup(&options.explicit_startup, own);
    let effective: Vec<String> = options
        .startup
        .iter()
        .filter(|option| !own.contains(option))
        .filter(|option| {
            let name = option.trim_start_matches('-');
            let name = name.split_once('=').map_or(name, |(name, _)| name);
            !LOCATION_FLAGS.contains(&name)
        })
        .cloned()
        .collect();
    for option in in_workspace(&startup.added, workspace) {
        fields.field(format!("startup {option}").as_bytes());
    }
    for option in in_workspace(&effective, workspace) {
        fields.field(format!("effective startup {option}").as_bytes());
    }
    let shown = in_workspace(&options.command, workspace);
    for (name, value) in keyed(&shown) {
        fields.field(name.as_bytes());
        fields.field(value.unwrap_or_default().as_bytes());
    }
    for option in in_workspace(&options.starlark, workspace) {
        fields.field(format!("starlark {option}").as_bytes());
    }
    let args = unmatched_args(options, launched);
    for arg in in_workspace(&args.added, workspace) {
        fields.field(format!("added {arg}").as_bytes());
    }
    let read = |name: &str| options.client_var(name).or_else(|| host.var(name));
    for (name, value) in inherited_env(&shown, &read) {
        fields.field(format!("env {name}").as_bytes());
        fields.field(value.as_bytes());
    }
    Some(dx_digest::to_hex(&fields.blake3()))
}

#[inline]
#[must_use]
pub fn added_digest(options: &ParsedOptions, launched: &[String], env: LaunchEnv<'_>) -> String {
    let startup = unmatched_startup(&options.explicit_startup, stamp_key::startup_of(launched));
    let args = unmatched_args(options, launched);
    let mut fields = dx_digest::Fields::new();
    fields.field(options.version.as_bytes());
    fields.field(&options.invocation_policy);
    for (kind, unmatched) in [("added", &startup.added), ("missing", &startup.missing)] {
        for option in unmatched {
            fields.field(format!("{kind} startup {option}").as_bytes());
        }
    }
    for (kind, unmatched) in [("added", &args.added), ("missing", &args.missing)] {
        for arg in unmatched {
            fields.field(format!("{kind} {arg}").as_bytes());
        }
    }
    let rc = rc_options(options);
    for (command, option) in &rc {
        fields.field(format!("rc {command}={option}").as_bytes());
    }
    let mut named: Vec<String> = rc.into_iter().map(|(_, option)| option).collect();
    named.extend(
        options
            .command_args
            .iter()
            .take_while(|arg| *arg != "--")
            .cloned(),
    );
    named.extend(options.command.iter().cloned());
    for name in inherited_names(&named) {
        let reported = options.client_var(&name);
        if reported != env.var(&name) {
            fields.field(format!("env {name}").as_bytes());
            fields.field(reported.as_deref().map_or(b"\0".as_slice(), str::as_bytes));
        }
    }
    dx_digest::to_hex(&fields.blake3())
}

#[inline]
#[must_use]
pub fn probe_wrapper(
    workspace: &Path,
    runner: &dyn QueryRunner,
    startup_options: &[String],
    verbs: &[&str],
) -> Option<Probed> {
    let host = Host::current();
    if stamp_key::wrappers(workspace, &host).is_empty() {
        return None;
    }
    let head = dx_process::settingless_argv(dx_process::SettinglessVerb::Query, startup_options);
    let mut probed = Probed::default();
    for verb in verbs {
        let reported = VERIFIED_VERBS
            .contains(verb)
            .then(|| stamp_key::probe_argv(&head, verb))
            .flatten()
            .and_then(|argv| Some((runner.effective_options(&argv, workspace)?, argv)));
        let (options, added) = reported.map_or_else(
            || (POISON.to_owned(), POISON.to_owned()),
            |(options, argv)| {
                (
                    options_digest(&options, &argv, workspace, &host).unwrap_or_default(),
                    added_digest(&options, &argv, LaunchEnv::HOST),
                )
            },
        );
        drop(probed.options.insert((*verb).to_owned(), options));
        drop(probed.added.insert((*verb).to_owned(), added));
    }
    Some(probed)
}

fn keyed(options: &[String]) -> Vec<(String, Option<String>)> {
    keyed_flags(options)
        .into_iter()
        .filter(|(name, _)| !UI_FLAGS.contains(&name.as_str()))
        .collect()
}

#[derive(Default)]
struct Unmatched {
    added: Vec<String>,
    missing: Vec<String>,
}

fn unmatched_startup(reported: &[String], launched: &[String]) -> Unmatched {
    let mut added = reported.to_vec();
    let mut missing = Vec::new();
    let mut tokens = launched.iter().peekable();
    while let Some(token) = tokens.next() {
        if take(&mut added, token).is_some() {
            continue;
        }
        if let Some(value) = tokens.peek()
            && take(&mut added, &format!("{token} {value}")).is_some()
        {
            let _value = tokens.next();
            continue;
        }
        missing.push(token.clone());
    }
    Unmatched { added, missing }
}

fn unmatched_args(options: &ParsedOptions, launched: &[String]) -> Unmatched {
    let given = launched
        .get(stamp_key::startup_of(launched).len().saturating_add(2)..)
        .unwrap_or_default();
    let kept = |args: &[String]| keyed_args(&sectioned(&redacted(args)), &options.command);
    let mut added = kept(&options.command_args);
    let missing: Vec<String> = kept(given)
        .into_iter()
        .filter(|arg| take(&mut added, arg).is_none())
        .collect();
    Unmatched { added, missing }
}

fn rc_options(options: &ParsedOptions) -> Vec<(String, String)> {
    let mut commands: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for line in &options.rc {
        let (source, option) = line.split_once('=').unwrap_or((line.as_str(), ""));
        let command = source
            .split_once(':')
            .map_or(source, |(_, command)| command);
        commands.entry(command).or_default().push(option.to_owned());
    }
    commands
        .into_iter()
        .flat_map(|(command, group)| {
            keyed_args(&group, &options.command)
                .into_iter()
                .map(move |option| (command.to_owned(), option))
        })
        .collect()
}

fn redacted(args: &[String]) -> Vec<String> {
    let mut next = false;
    args.iter()
        .map(|arg| {
            if core::mem::take(&mut next) {
                return REDACTED.to_owned();
            }
            let prefix = CREDENTIAL_FLAGS.iter().find_map(|name| {
                let prefix = arg.get(..name.len().checked_add(1)?)?;
                let (flag, equals) = prefix.split_at(name.len());
                (flag.eq_ignore_ascii_case(name) && equals == "=").then_some(prefix)
            });
            if let Some(prefix) = prefix {
                return format!("{prefix}{REDACTED}");
            }
            next = CREDENTIAL_FLAGS.contains(&arg.as_str());
            arg.clone()
        })
        .collect()
}

fn sectioned(args: &[String]) -> Vec<String> {
    let split = args
        .iter()
        .position(|arg| arg == "--")
        .unwrap_or(args.len());
    args.iter()
        .enumerate()
        .map(|(at, arg)| {
            if at > split {
                format!("{RESIDUE}{arg}")
            } else {
                arg.clone()
            }
        })
        .collect()
}

fn keyed_args(args: &[String], effective: &[String]) -> Vec<String> {
    let mut kept = Vec::new();
    let mut tokens = args.iter().peekable();
    while let Some(arg) = tokens.next() {
        if !arg.starts_with("--") || arg == "--" || !keyed(core::slice::from_ref(arg)).is_empty() {
            kept.push(arg.clone());
            continue;
        }
        let separate = tokens.peek().is_some_and(|value| {
            !arg.contains('=')
                && !value.starts_with(RESIDUE)
                && !effective.contains(arg)
                && effective.contains(&format!("{arg}={value}"))
        });
        if separate {
            let _value = tokens.next();
        }
    }
    kept
}

fn take(remaining: &mut Vec<String>, token: &str) -> Option<String> {
    remaining
        .iter()
        .rposition(|option| option == token)
        .map(|at| remaining.remove(at))
}

fn in_workspace(options: &[String], workspace: &Path) -> Vec<String> {
    let mut roots = vec![workspace.display().to_string()];
    roots.extend(
        fs::canonicalize(workspace)
            .ok()
            .map(|path| path.display().to_string()),
    );
    roots.sort_by_key(|root| core::cmp::Reverse(root.len()));
    options
        .iter()
        .map(|option| {
            roots
                .iter()
                .filter(|root| !root.is_empty())
                .fold(option.clone(), |shown, root| {
                    shown.replace(root.as_str(), "%workspace%")
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::QueryResult;
    use core::cell::RefCell;
    use dx_test_scratch::write;
    use dx_testing::cli::strings;
    use std::io;
    use std::io::Write as _;

    fn parsed(command: &[&str], args: &[&str], env: &[(&str, &str)]) -> ParsedOptions {
        ParsedOptions {
            client_env: env
                .iter()
                .map(|&(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
            command: strings(command),
            command_args: strings(args),
            ..ParsedOptions::default()
        }
    }

    fn started(startup: &[&str], explicit_startup: &[&str], version: &str) -> ParsedOptions {
        ParsedOptions {
            explicit_startup: strings(explicit_startup),
            startup: strings(startup),
            version: version.to_owned(),
            ..ParsedOptions::default()
        }
    }

    fn host_added(options: &ParsedOptions, launched: &[String]) -> String {
        added_digest(options, launched, LaunchEnv::Inherited(&[]))
    }

    fn flagged(starlark: &[&str], args: &[&str]) -> ParsedOptions {
        ParsedOptions {
            command_args: strings(args),
            starlark: strings(starlark),
            ..ParsedOptions::default()
        }
    }

    #[test]
    fn the_options_digest_follows_the_startup_options_and_the_bazel_version() {
        let scratch = dx_test_scratch::tempdir("dx-wrapper-probe-startup-");
        let root = scratch.path();
        write(root, "tools/bazel", "x\n").unwrap();
        let host = Host::current();
        let launched = strings(&["bazel", "--nohome_rc", "--max_idle_secs=5", "build", "//:"]);
        let digest = |options: &ParsedOptions| {
            options_digest(options, &launched, root, &host).expect("wrapped")
        };
        let effective = [
            "--max_idle_secs=5",
            "--output_base=/o/1",
            "--output_user_root=/o",
            "--failure_detail_out=/o/1/f",
            "--host_jvm_args=-Dfrom=rc",
        ];
        let first = digest(&started(
            &effective,
            &["--nohome_rc", "--max_idle_secs=5"],
            "9.4.0",
        ));
        assert_eq!(
            digest(&started(
                &[
                    "--max_idle_secs=5",
                    "--output_base=/elsewhere/2",
                    "--output_user_root=/elsewhere",
                    "--failure_detail_out=/elsewhere/2/f",
                    "--host_jvm_args=-Dfrom=rc",
                ],
                &["--nohome_rc", "--max_idle_secs=5"],
                "9.4.0"
            )),
            first,
            "where Bazel keeps its outputs is not an option of the build"
        );
        for moved in [
            started(&effective, &["--nohome_rc", "--max_idle_secs=5"], "9.5.0"),
            started(
                &effective,
                &[
                    "--nohome_rc",
                    "--max_idle_secs=5",
                    "--bazelrc=/outside/ci.rc",
                ],
                "9.4.0",
            ),
            started(
                &[
                    "--max_idle_secs=5",
                    "--output_base=/o/1",
                    "--host_jvm_args=-Dfrom=outside",
                ],
                &["--nohome_rc", "--max_idle_secs=5"],
                "9.4.0",
            ),
            started(
                &[
                    "--max_idle_secs=5",
                    "--output_base=/o/1",
                    "--host_jvm_args=-Dfrom=rc",
                    "--digest_function=sha256",
                ],
                &["--nohome_rc", "--max_idle_secs=5"],
                "9.4.0",
            ),
        ] {
            assert_ne!(digest(&moved), first, "{moved:?}");
        }
        assert_ne!(
            digest(&flagged(&["--//:f=ci"], &[])),
            digest(&flagged(&[], &[])),
            "a Starlark flag the wrapper or an rc file sets is an option of the build"
        );
        for added in ["--//:f=a", "--alias=a"] {
            assert_ne!(
                digest(&flagged(&[], &[added, "//:"])),
                digest(&flagged(&[], &["//:"])),
                "a Starlark flag the wrapper adds counts even at its default value: {added}"
            );
        }
    }

    #[test]
    fn the_added_digest_sees_startup_options_and_the_bazel_version_the_wrapper_adds() {
        let probe = strings(&["bazel", "--nohome_rc", "build", "//:"]);
        let launch = strings(&[
            "bazel",
            "--nohome_rc",
            "--max_idle_secs=5",
            "--host_jvm_args",
            "-Xmx2g",
            "build",
            "//:a",
        ]);
        let given = |options: ParsedOptions, target: &str| ParsedOptions {
            command_args: strings(&[target]),
            ..options
        };
        let probed = host_added(
            &given(
                started(&[], &["--nohome_rc", "--host_jvm_args=-Dci=1"], "9.4.0"),
                "//:",
            ),
            &probe,
        );
        assert_eq!(
            host_added(
                &given(
                    started(
                        &[],
                        &[
                            "--nohome_rc",
                            "--max_idle_secs=5",
                            "--host_jvm_args -Xmx2g",
                            "--host_jvm_args=-Dci=1"
                        ],
                        "9.4.0"
                    ),
                    "//:a"
                ),
                &launch
            ),
            probed
        );
        for changed in [
            started(
                &[],
                &[
                    "--nohome_rc",
                    "--max_idle_secs=5",
                    "--host_jvm_args -Xmx2g",
                    "--host_jvm_args=-Dci=2",
                ],
                "9.4.0",
            ),
            started(
                &[],
                &[
                    "--nohome_rc",
                    "--max_idle_secs=5",
                    "--host_jvm_args -Xmx2g",
                    "--host_jvm_args=-Dci=1",
                ],
                "9.5.0",
            ),
            started(
                &[],
                &[
                    "--nohome_rc",
                    "--host_jvm_args -Xmx2g",
                    "--host_jvm_args=-Dci=1",
                ],
                "9.4.0",
            ),
        ] {
            assert_ne!(
                host_added(&given(changed.clone(), "//:a"), &launch),
                probed,
                "{changed:?}"
            );
        }
    }

    #[test]
    fn a_wrapper_that_drops_or_rewrites_an_option_dx_passed_changes_the_added_digest() {
        let passed = [
            "--config=dx_build_dev",
            "--define",
            "x=1",
            "-c",
            "opt",
            "--@rules_rust//rust/settings:lint=true",
            "--no@ws//:slow",
            "--//:list=a",
            "--//:list=b,c",
            "--//:same=default",
            "--alias=default",
            "//:a",
            "--",
            "--app=1",
        ];
        let mut launched = strings(&["bazel", "run"]);
        launched.extend(strings(&passed));
        let nothing = host_added(&ParsedOptions::default(), &[]);
        let options = |args: &[&str]| parsed(&[], args, &[]);
        assert_eq!(host_added(&options(&passed), &launched), nothing);
        let rewritten = |from: &str, to: &str| -> Vec<String> {
            passed
                .iter()
                .filter(|arg| !to.is_empty() || **arg != from)
                .map(|arg| if *arg == from { to } else { *arg })
                .map(str::to_owned)
                .collect()
        };
        let mut changed = vec![
            rewritten("--config=dx_build_dev", ""),
            rewritten("x=1", "x=2"),
            rewritten("opt", "dbg"),
            rewritten("--@rules_rust//rust/settings:lint=true", ""),
            rewritten("--//:list=b,c", ""),
            rewritten("--//:same=default", ""),
            rewritten("--//:same=default", "--//:same=other"),
            rewritten("--alias=default", ""),
            rewritten("--alias=default", "--alias=other"),
            rewritten("//:a", "//:b"),
            rewritten("--app=1", "--app=2"),
            rewritten("--app=1", ""),
        ];
        for added in ["--//:same=default", "--alias=x", "--config=ci"] {
            let mut more: Vec<String> = strings(&passed);
            more.insert(1, added.to_owned());
            changed.push(more);
        }
        let mut moved: Vec<String> = strings(&passed);
        moved.retain(|arg| arg != "--app=1");
        moved.insert(0, "--app=1".to_owned());
        changed.push(moved);
        for args in changed {
            let reported = ParsedOptions {
                command_args: args.clone(),
                ..ParsedOptions::default()
            };
            assert_ne!(host_added(&reported, &launched), nothing, "{args:?}");
        }
    }

    #[test]
    fn the_options_digest_follows_what_bazel_would_use_and_nothing_else() {
        let scratch = dx_test_scratch::tempdir("dx-wrapper-probe-digest-");
        let root = scratch.path();
        let host = Host::current();
        let base = [
            "--define=c=1",
            "--action_env=TOKEN",
            "--nobuild",
            "--build_event_binary_file=/run/a/bep",
        ];
        let digest = |command: &[&str], env: &[(&str, &str)]| {
            options_digest(&parsed(command, &[], env), &[], root, &host)
        };
        assert_eq!(digest(&base, &[]), None, "no wrapper, no digest");
        write(root, "tools/bazel", "x\n").unwrap();
        let first = digest(&base, &[("TOKEN", "a")]).expect("wrapped");
        for same in [
            &[
                "--define=c=1",
                "--action_env=TOKEN",
                "--nobuild",
                "--build_event_binary_file=/run/b/bep",
            ][..],
            &[
                "--define=c=1",
                "--action_env=TOKEN",
                "--nobuild",
                "--isatty=1",
                "--color=no",
                "--jobs=4",
            ],
        ] {
            assert_eq!(
                digest(same, &[("TOKEN", "a"), ("OTHER", "x")]).as_deref(),
                Some(first.as_str())
            );
        }
        for moved in [
            &["--define=c=2", "--action_env=TOKEN", "--nobuild"][..],
            &[
                "--define=c=1",
                "--action_env=TOKEN",
                "--nobuild",
                "--config=ci",
                "--define=ci=1",
            ],
            &[
                "--define=c=1",
                "--action_env=TOKEN",
                "--nobuild",
                "--compilation_mode=opt",
            ],
            &[
                "--define=c=1",
                "--action_env=TOKEN",
                "--nobuild",
                "--define=ci=1",
            ],
        ] {
            assert_ne!(
                digest(moved, &[("TOKEN", "a")]).as_deref(),
                Some(first.as_str()),
                "{moved:?}"
            );
        }
        assert_ne!(
            digest(&base, &[("TOKEN", "b")]).as_deref(),
            Some(first.as_str())
        );
        let other = dx_test_scratch::tempdir("dx-wrapper-probe-digest-other-");
        write(other.path(), "tools/bazel", "x\n").unwrap();
        let shown = |workspace: &Path| {
            let flag = format!("--define=out={}/out", workspace.display());
            options_digest(&parsed(&[&flag], &[], &[]), &[], workspace, &host)
        };
        assert_eq!(shown(root), shown(other.path()));
        write(root, "tools/bazel", "y\n").unwrap();
        assert_ne!(
            digest(&base, &[("TOKEN", "a")]).as_deref(),
            Some(first.as_str())
        );
    }

    #[test]
    fn the_added_digest_keeps_only_options_the_launch_did_not_pass() {
        let launched = strings(&[
            "bazel",
            "--output_base=/o",
            "build",
            "--build_event_binary_file=/run/bep",
            "--config=dx_build_dev",
            "-c",
            "opt",
            "--stamp=true",
            "//pkg:a",
            "--",
            "--config=ci",
        ]);
        let given: Vec<&str> = launched[3..].iter().map(String::as_str).collect();
        let reported = |args: &[&str]| ParsedOptions {
            explicit_startup: strings(&["--output_base=/o"]),
            ..parsed(&[], args, &[])
        };
        let nothing = host_added(&parsed(&[], &[], &[]), &[]);
        assert_eq!(host_added(&reported(&given), &launched), nothing);
        for transport in ["--jobs=4", "--invocation_id=a", "--isatty=1"] {
            let mut wrapped = given.clone();
            wrapped.insert(0, transport);
            assert_eq!(
                host_added(&reported(&wrapped), &launched),
                nothing,
                "{transport}"
            );
        }
        let mut wrapped = given.clone();
        wrapped.insert(0, "--config=ci");
        assert_ne!(host_added(&reported(&wrapped), &launched), nothing);
        let probe = strings(&["bazel", "test", "--build_event_binary_file=/p", "--nobuild"]);
        assert_eq!(
            host_added(
                &parsed(
                    &[],
                    &[
                        "--config=ci",
                        "--invocation_id=b",
                        "--build_event_binary_file=/p",
                        "--nobuild"
                    ],
                    &[]
                ),
                &probe
            ),
            host_added(&reported(&wrapped), &launched),
            "the probe and the run see the same wrapper additions"
        );
    }

    #[test]
    fn an_rc_file_or_an_inherited_variable_the_wrapper_changes_changes_the_added_digest() {
        let launched = strings(&["bazel", "build", "--config=dx_build_dev", "//:a"]);
        let inherited = [
            "--action_env=DX_PROBE_ACTION",
            "--host_action_env=DX_PROBE_HOST",
            "--repo_env=DX_PROBE_REPO",
            "--test_env=DX_PROBE_TEST",
        ];
        let rc = [
            "0:common=--isatty=0",
            "0:common=--terminal_columns=80",
            "1:build=--action_env=DX_PROBE_ACTION",
            "1:build=--host_action_env=DX_PROBE_HOST",
            "1:common=--repo_env=DX_PROBE_REPO",
            "1:test=--test_env=DX_PROBE_TEST",
            "1:build=--define=rc=1",
        ];
        let reported = |lines: &[&str], command: &[&str], env: &[(&str, &str)]| {
            let mut effective = strings(&inherited);
            effective.extend(strings(command));
            ParsedOptions {
                command: effective,
                rc: strings(lines),
                ..parsed(&[], &["--config=dx_build_dev", "//:a"], env)
            }
        };
        let with_rc = |more: &[&'static str]| {
            let mut all = rc.to_vec();
            all.extend(more);
            all
        };
        let digest =
            |options: &ParsedOptions, env: LaunchEnv<'_>| added_digest(options, &launched, env);
        let nothing = digest(&reported(&rc, &[], &[]), LaunchEnv::Cleared(&[]));
        assert_eq!(
            digest(
                &reported(
                    &[
                        "0:common=--isatty=0",
                        "0:common=--terminal_columns=80",
                        "1:common=--repo_env=DX_PROBE_REPO",
                        "2:test=--test_env=DX_PROBE_TEST",
                        "1:build=--action_env=DX_PROBE_ACTION",
                        "1:build=--host_action_env=DX_PROBE_HOST",
                        "1:build=--define=rc=1",
                    ],
                    &[],
                    &[],
                ),
                LaunchEnv::Cleared(&[]),
            ),
            nothing,
            "Bazel lists the commands of an rc file in any order and numbers files as it meets them"
        );
        let exported = [("DX_PROBE_ACTION", "1"), ("DX_PROBE_OTHER", "1")];
        for (options, env) in [
            (
                reported(
                    &[
                        "0:common=--isatty=1",
                        "0:common=--terminal_columns=120",
                        "0:common=--emacs",
                        "1:build=--action_env=DX_PROBE_ACTION",
                        "1:build=--host_action_env=DX_PROBE_HOST",
                        "1:common=--repo_env=DX_PROBE_REPO",
                        "1:test=--test_env=DX_PROBE_TEST",
                        "1:build=--define=rc=1",
                    ],
                    &[],
                    &[],
                ),
                LaunchEnv::Cleared(&[]),
            ),
            (
                reported(
                    &with_rc(&[
                        "2:build=--build_metadata",
                        "2:build=COMMIT_SHA=2",
                        "2:build=--invocation_id=b",
                    ]),
                    &["--build_metadata=COMMIT_SHA=2", "--invocation_id=b"],
                    &[],
                ),
                LaunchEnv::Cleared(&[]),
            ),
            (
                reported(&rc, &[], &[("DX_PROBE_OTHER", "1")]),
                LaunchEnv::Cleared(&[]),
            ),
            (
                reported(&rc, &[], &[("DX_PROBE_ACTION", "dx")]),
                LaunchEnv::Cleared(&[("DX_PROBE_ACTION", "dx")]),
            ),
            (
                reported(&rc, &[], &[("DX_PROBE_HOST", "dx")]),
                LaunchEnv::Inherited(&[("DX_PROBE_HOST", "dx")]),
            ),
        ] {
            assert_eq!(digest(&options, env), nothing, "{options:?}");
        }
        assert_eq!(
            digest(&reported(&rc, &[], &exported), LaunchEnv::Inherited(&[])),
            digest(&reported(&rc, &[], &exported), LaunchEnv::Cleared(&[])),
            "a variable the wrapper always exports is the same for the probe and the launch"
        );
        let mut changed: Vec<(ParsedOptions, LaunchEnv<'_>)> =
            ["2:build=--define=extra=1", "2:build=--//:f=default"]
                .iter()
                .map(|line| {
                    (
                        reported(&with_rc(&[line]), &[], &[]),
                        LaunchEnv::Cleared(&[]),
                    )
                })
                .collect();
        changed.push((reported(&rc[..6], &[], &[]), LaunchEnv::Cleared(&[])));
        let mut moved = rc;
        moved[6] = "1:test=--define=rc=1";
        changed.push((reported(&moved, &[], &[]), LaunchEnv::Cleared(&[])));
        let mut reordered = rc;
        reordered.swap(2, 6);
        changed.push((reported(&reordered, &[], &[]), LaunchEnv::Cleared(&[])));
        for (unset, set, dx, wrapper) in [
            (
                [("DX_PROBE_ACTION", "1")],
                [("DX_PROBE_ACTION", "dx")],
                [("DX_PROBE_ACTION", "wrapper")],
                [("DX_PROBE_ACTION", "dx")],
            ),
            (
                [("DX_PROBE_HOST", "1")],
                [("DX_PROBE_HOST", "dx")],
                [("DX_PROBE_HOST", "wrapper")],
                [("DX_PROBE_HOST", "dx")],
            ),
            (
                [("DX_PROBE_REPO", "1")],
                [("DX_PROBE_REPO", "dx")],
                [("DX_PROBE_REPO", "wrapper")],
                [("DX_PROBE_REPO", "dx")],
            ),
            (
                [("DX_PROBE_TEST", "1")],
                [("DX_PROBE_TEST", "dx")],
                [("DX_PROBE_TEST", "wrapper")],
                [("DX_PROBE_TEST", "dx")],
            ),
        ] {
            assert_ne!(
                digest(&reported(&rc, &[], &unset), LaunchEnv::Cleared(&[])),
                nothing
            );
            assert_ne!(
                digest(&reported(&rc, &[], &[]), LaunchEnv::Cleared(&set)),
                nothing
            );
            assert_ne!(
                digest(&reported(&rc, &[], &dx), LaunchEnv::Inherited(&wrapper)),
                nothing
            );
        }
        for (options, env) in changed {
            assert_ne!(digest(&options, env), nothing, "{options:?}");
        }
    }

    #[test]
    fn an_ignored_option_given_with_a_separate_value_is_left_out_with_its_value() {
        let launched = strings(&["bazel", "build", "//:a"]);
        let reported = |command: &[&str], args: &[&str]| parsed(command, args, &[]);
        let nothing = host_added(&reported(&[], &["//:a"]), &launched);
        for (command, args) in [
            (
                &[
                    "--invocation_id=7c9e6679",
                    "--build_metadata=COMMIT_SHA=abc",
                ][..],
                &[
                    "--invocation_id",
                    "7c9e6679",
                    "--build_metadata",
                    "COMMIT_SHA=abc",
                    "//:a",
                ][..],
            ),
            (&["--jobs=8"], &["--jobs", "8", "//:a"]),
            (&["--jobs=1"], &["--jobs", "1", "//:a"]),
        ] {
            assert_eq!(
                host_added(&reported(command, args), &launched),
                nothing,
                "{args:?}"
            );
        }
        for (command, args) in [
            (&["--keep_going"][..], &["--keep_going", "//:b"][..]),
            (&["--keep_going"], &["--keep_going", "true", "//:a"]),
            (&["--jobs=8"], &["--jobs", "8", "//:b"]),
            (&[], &["--invocation_id", "7c9e6679", "//:a"]),
        ] {
            assert_ne!(
                host_added(&reported(command, args), &launched),
                nothing,
                "{args:?}"
            );
        }
    }

    #[test]
    fn what_bazel_redacts_from_the_command_line_matches_what_dx_passed() {
        let passed = [
            "--remote_header=h=1",
            "--bes_header",
            "h=2",
            "--invocation_policy=p",
            "--Remote_Cache_Header=h=3",
            "//:a",
            "--",
            "--auth_credentials=x",
            "--remote_header",
            "h=4",
        ];
        let mut launched = strings(&["bazel", "run"]);
        launched.extend(strings(&passed));
        let reported = |args: &[&str], policy: &[u8]| ParsedOptions {
            invocation_policy: policy.to_vec(),
            ..parsed(&["--bes_header=<REDACTED>"], args, &[])
        };
        let nothing = host_added(&reported(&passed, &[1]), &launched);
        let redacted = [
            "--remote_header=<REDACTED>",
            "--bes_header",
            "<REDACTED>",
            "--invocation_policy=<REDACTED>",
            "--Remote_Cache_Header=<REDACTED>",
            "//:a",
            "--",
            "--auth_credentials=<REDACTED>",
            "--remote_header",
            "<REDACTED>",
        ];
        assert_eq!(host_added(&reported(&redacted, &[1]), &launched), nothing);
        let mut older = redacted;
        older[7] = "--auth_credentials=x";
        assert_eq!(
            host_added(&reported(&older, &[1]), &launched),
            nothing,
            "a Bazel that does not redact a credential reports it as given"
        );
        assert_ne!(
            host_added(&reported(&redacted, &[2]), &launched),
            nothing,
            "a policy the wrapper rewrote is seen in the policy Bazel applied"
        );
        let mut dropped = redacted.to_vec();
        dropped.truncate(9);
        assert_ne!(host_added(&reported(&dropped, &[1]), &launched), nothing);
    }

    const PROBE_BEP_LINES: [&str; 4] = [
        r#"{"id":{"unstructuredCommandLine":{}},"unstructuredCommandLine":{"args":["build","--client_cwd=/w","--config=ci"]}}"#,
        r#"{"id":{"optionsParsed":{}},"optionsParsed":{"cmdLine":["--define=c=1"],"explicitCmdLine":["--config=ci"]}}"#,
        r#"{"id":{"structuredCommandLine":{"commandLineLabel":"original"}},"structuredCommandLine":{"commandLineLabel":"original"}}"#,
        r#"{"id":{"structuredCommandLine":{"commandLineLabel":"canonical"}},"structuredCommandLine":{"commandLineLabel":"canonical"}}"#,
    ];

    fn probe_bep() -> Vec<u8> {
        dx_bep_testing::encode_stream(&PROBE_BEP_LINES.join("\n")).unwrap()
    }

    #[test]
    fn a_probe_writes_its_own_private_build_event_file_and_removes_it_once_read() {
        let scratch = dx_test_scratch::tempdir("dx-wrapper-probe-bep-");
        let argv = strings(&["bazel", "--output_base=/o", "run", "//:a", "--", "--x"]);
        let named_by = |probe: &OptionsProbe| {
            PathBuf::from(
                probe.argv()[3]
                    .strip_prefix("--build_event_binary_file=")
                    .expect("named"),
            )
        };
        let empty = OptionsProbe::new(&argv, scratch.path()).expect("probe");
        let unread = named_by(&empty);
        assert_eq!(empty.options(), None);
        assert!(!unread.exists(), "an unreadable file is removed too");
        let probe = OptionsProbe::new(&argv, scratch.path()).expect("probe");
        assert_eq!(probe.argv().len(), argv.len() + 2);
        assert_eq!(probe.argv()[2], "run");
        assert_eq!(
            probe.argv()[4],
            "--experimental_run_bep_event_include_residue",
            "a run reports its command line only with its residue"
        );
        let named = named_by(&probe);
        assert!(named.starts_with(scratch.path()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&named).unwrap().permissions().mode();
            assert_eq!(
                mode & 0o777,
                0o600,
                "the file exists before Bazel writes it"
            );
        }
        fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&named)
            .unwrap()
            .write_all(&probe_bep())
            .unwrap();
        assert_eq!(
            probe.options().map(|options| options.command_args),
            Some(strings(&["--config=ci"]))
        );
        assert!(
            !named.exists(),
            "the client env it holds is removed once read"
        );
        assert_eq!(verb_of(&argv), Some("run"));
        assert_eq!(verb_of(&strings(&["bazel"])), None);
    }

    #[test]
    fn a_probe_reads_the_build_event_file_the_launch_names_and_keeps_it() {
        let scratch = dx_test_scratch::tempdir("dx-wrapper-probe-given-");
        let given = scratch.path().join("given.bin");
        let path = given.display().to_string();
        for argv in [
            strings(&[
                "bazel",
                "build",
                &format!("--build_event_binary_file={path}"),
                "//:a",
            ]),
            strings(&["bazel", "build", "--build_event_binary_file", &path, "//:a"]),
        ] {
            fs::write(&given, probe_bep()).unwrap();
            let reused = OptionsProbe::new(&argv, scratch.path()).expect("reused");
            assert_eq!(reused.argv(), argv);
            assert_eq!(
                reused.options().map(|options| options.command_args),
                Some(strings(&["--config=ci"]))
            );
            assert!(given.exists(), "a file the user named is theirs");
        }
        let named = format!("--build_event_binary_file={path}");
        let run = OptionsProbe::new(&strings(&["bazel", "run", &named, "//:a"]), scratch.path())
            .expect("reused");
        assert_eq!(
            run.argv(),
            strings(&[
                "bazel",
                "run",
                "--experimental_run_bep_event_include_residue",
                &named,
                "//:a"
            ])
        );
    }

    struct Reports {
        launched: RefCell<Vec<Vec<String>>>,
        fails: bool,
    }

    impl QueryRunner for Reports {
        fn run_query(&self, _argv: &[String], _cwd: &Path) -> io::Result<QueryResult> {
            Err(io::Error::other("no queries"))
        }

        fn effective_options(&self, argv: &[String], _cwd: &Path) -> Option<ParsedOptions> {
            self.launched.borrow_mut().push(argv.to_vec());
            let after_verb = stamp_key::startup_of(argv).len().saturating_add(2);
            let given: Vec<&str> = argv
                .get(after_verb..)
                .unwrap_or_default()
                .iter()
                .map(String::as_str)
                .collect();
            (!self.fails).then(|| ParsedOptions {
                explicit_startup: stamp_key::startup_of(argv).to_vec(),
                ..parsed(&["--define=c=1"], &given, &[])
            })
        }
    }

    #[test]
    fn every_verb_is_probed_once_and_an_unreadable_one_is_poisoned() {
        let scratch = dx_test_scratch::tempdir("dx-wrapper-probe-verbs-");
        let root = scratch.path();
        let reports = Reports {
            launched: RefCell::new(Vec::new()),
            fails: false,
        };
        let verbs = ["run", "build", "vendor"];
        assert_eq!(probe_wrapper(root, &reports, &[], &verbs), None);
        assert!(reports.launched.borrow().is_empty());
        write(root, "tools/bazel", "x\n").unwrap();
        let probed = probe_wrapper(root, &reports, &[], &verbs).expect("wrapped");
        let launched: Vec<String> = reports
            .launched
            .borrow()
            .iter()
            .filter_map(|argv| verb_of(argv).map(str::to_owned))
            .collect();
        assert_eq!(launched, strings(&["run", "build"]));
        assert_eq!(probed.options["vendor"], POISON);
        assert_eq!(probed.added["vendor"], POISON);
        assert_ne!(probed.options["run"], POISON);
        assert_eq!(probed.added["run"], host_added(&parsed(&[], &[], &[]), &[]));
        let failing = Reports {
            launched: RefCell::new(Vec::new()),
            fails: true,
        };
        let unread = probe_wrapper(root, &failing, &[], &["build"]).expect("wrapped");
        assert_eq!(unread.options["build"], POISON);
    }
}
