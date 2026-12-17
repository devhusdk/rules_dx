use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

use dx_baseline_store::{inherited_env, keyed_flags};
use dx_bep::ParsedOptions;
use dx_tree_digest::stamp_key::{self, Host};

use super::QueryRunner;

const BUILD_EVENT_FILE: &str = "--build_event_binary_file";

const UI_FLAGS: [&str; 3] = ["isatty", "terminal_columns", "ui_event_filters"];

const SHORT_FLAGS: [(&str, &str, bool); 4] = [
    ("-c", "compilation_mode", true),
    ("-j", "jobs", true),
    ("-k", "keep_going", false),
    ("-s", "subcommands", false),
];

const LOCATION_FLAGS: [&str; 5] = [
    "failure_detail_out",
    "install_base",
    "output_base",
    "output_user_root",
    "server_jvm_out",
];

const TRUE: &str = "true";

const FALSE: &str = "false";

const TRUE_VALUES: [&str; 3] = ["1", TRUE, "yes"];

const FALSE_VALUES: [&str; 3] = ["0", FALSE, "no"];

pub const POISON: &str = "";

pub const VERIFIED_VERBS: [&str; 5] = ["build", "coverage", "fetch", "run", "test"];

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
                argv: argv.to_vec(),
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
    let read = |name: &str| options.client_var(name).or_else(|| host.var(name));
    for (name, value) in inherited_env(&shown, &read) {
        fields.field(format!("env {name}").as_bytes());
        fields.field(value.as_bytes());
    }
    Some(dx_digest::to_hex(&fields.blake3()))
}

#[inline]
#[must_use]
pub fn added_digest(options: &ParsedOptions, launched: &[String]) -> String {
    let after_verb = stamp_key::startup_of(launched).len().saturating_add(2);
    let (flags, command): (Vec<&String>, Vec<&String>) = launched
        .get(after_verb..)
        .unwrap_or_default()
        .iter()
        .take_while(|token| *token != "--")
        .partition(|token| starlark_flag(token).is_some());
    let startup = unmatched_startup(&options.explicit_startup, stamp_key::startup_of(launched));
    let command = unmatched_command(&options.explicit_command, &command);
    let mut fields = dx_digest::Fields::new();
    fields.field(options.version.as_bytes());
    for (kind, unmatched) in [("added", &startup.added), ("missing", &startup.missing)] {
        for option in unmatched {
            fields.field(format!("{kind} startup {option}").as_bytes());
        }
    }
    for (kind, unmatched) in [("added", &command.added), ("missing", &command.missing)] {
        for (name, value) in keyed(unmatched) {
            fields.field(format!("{kind} {name}").as_bytes());
            fields.field(value.unwrap_or_default().as_bytes());
        }
    }
    let starlark = unmatched_starlark(options, &flags);
    for (kind, unmatched) in [("added", &starlark.added), ("missing", &starlark.missing)] {
        for option in unmatched {
            fields.field(format!("{kind} starlark {option}").as_bytes());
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
                    added_digest(&options, &argv),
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

fn unmatched_command(explicit: &[String], launched: &[&String]) -> Unmatched {
    let mut added = explicit.to_vec();
    let mut missing = Vec::new();
    let mut tokens = launched.iter().peekable();
    while let Some(token) = tokens.next() {
        if take(&mut added, token).is_some() || !token.starts_with('-') {
            continue;
        }
        if let Some((flag, value)) = token.split_once('=') {
            let bare = flag.trim_start_matches('-');
            let canonical = if TRUE_VALUES.contains(&value) {
                Some(format!("--{bare}"))
            } else if FALSE_VALUES.contains(&value) {
                Some(format!("--no{bare}"))
            } else {
                None
            };
            if canonical.is_none_or(|canonical| take(&mut added, &canonical).is_none()) {
                missing.push((*token).clone());
            }
            continue;
        }
        let short = SHORT_FLAGS
            .iter()
            .find(|flag| flag.0 == token.as_str())
            .map(|flag| (format!("--{}", flag.1), flag.2));
        let (name, valued) = short.unwrap_or_else(|| ((*token).clone(), true));
        if !valued {
            if take(&mut added, &name).is_none() {
                missing.push(name);
            }
        } else if let Some(value) = tokens.peek()
            && take(&mut added, &format!("{name}={value}")).is_some()
        {
            let _value = tokens.next();
        } else {
            missing.push(name);
        }
    }
    Unmatched { added, missing }
}

fn unmatched_starlark(options: &ParsedOptions, launched: &[&String]) -> Unmatched {
    let mut set: Vec<(&str, Vec<String>)> = Vec::new();
    for (name, value) in launched.iter().filter_map(|token| starlark_flag(token)) {
        match set.iter_mut().find(|(known, _)| *known == name) {
            Some((_, values)) => values.push(value),
            None => set.push((name, vec![value])),
        }
    }
    let added = options
        .explicit_starlark
        .iter()
        .filter(|option| {
            starlark_flag(option)
                .is_none_or(|(name, _)| !set.iter().any(|(known, _)| *known == name))
        })
        .cloned()
        .collect();
    let missing = set
        .iter()
        .filter(|(name, values)| {
            options
                .starlark
                .iter()
                .rev()
                .filter_map(|option| starlark_flag(option))
                .find(|(reported, _)| reported == name)
                .is_some_and(|(_, reported)| !same_value(&reported, values))
        })
        .map(|(name, _)| (*name).to_owned())
        .collect();
    Unmatched { added, missing }
}

fn starlark_flag(token: &str) -> Option<(&str, String)> {
    let flag = token.strip_prefix("--")?;
    let negated = flag.strip_prefix("no").filter(|rest| is_label(rest));
    let label = negated.unwrap_or(flag);
    if !is_label(label) {
        return None;
    }
    let (name, value) = label
        .split_once('=')
        .map_or((label, None), |(name, value)| (name, Some(value)));
    let name = name.get(name.find("//")?..)?;
    let value = if negated.is_some() {
        FALSE
    } else {
        value.unwrap_or(TRUE)
    };
    Some((name, value.to_owned()))
}

fn is_label(flag: &str) -> bool {
    flag.starts_with("//") || flag.starts_with('@')
}

fn same_value(reported: &str, launched: &[String]) -> bool {
    let Some(last) = launched.last() else {
        return false;
    };
    let listed = launched
        .iter()
        .flat_map(|value| value.split(','))
        .collect::<Vec<_>>()
        .join(", ");
    reported == last
        || (reported == TRUE && TRUE_VALUES.contains(&last.as_str()))
        || (reported == FALSE && FALSE_VALUES.contains(&last.as_str()))
        || reported == format!("[{listed}]")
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

    fn parsed(command: &[&str], explicit: &[&str], env: &[(&str, &str)]) -> ParsedOptions {
        ParsedOptions {
            client_env: env
                .iter()
                .map(|&(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
            command: strings(command),
            explicit_command: strings(explicit),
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

    fn flagged(starlark: &[&str], explicit_starlark: &[&str]) -> ParsedOptions {
        ParsedOptions {
            explicit_starlark: strings(explicit_starlark),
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
        let probed = added_digest(
            &started(&[], &["--nohome_rc", "--host_jvm_args=-Dci=1"], "9.4.0"),
            &probe,
        );
        assert_eq!(
            added_digest(
                &started(
                    &[],
                    &[
                        "--nohome_rc",
                        "--max_idle_secs=5",
                        "--host_jvm_args -Xmx2g",
                        "--host_jvm_args=-Dci=1"
                    ],
                    "9.4.0"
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
            assert_ne!(added_digest(&changed, &launch), probed, "{changed:?}");
        }
    }

    #[test]
    fn a_wrapper_that_drops_or_rewrites_an_option_dx_passed_changes_the_added_digest() {
        let launched = strings(&[
            "bazel",
            "build",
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
            "//:a",
        ]);
        let explicit = [
            "--config=dx_build_dev",
            "--define=x=1",
            "--compilation_mode=opt",
        ];
        let starlark = [
            "--@@rules_rust+//rust/settings:lint=true",
            "--//:slow=false",
            "--//:list=[a, b, c]",
        ];
        let options =
            |command: &[&str], effective: &[&str], explicit_starlark: &[&str]| ParsedOptions {
                explicit_command: strings(command),
                explicit_starlark: strings(explicit_starlark),
                starlark: strings(effective),
                ..ParsedOptions::default()
            };
        let nothing = added_digest(&ParsedOptions::default(), &[]);
        assert_eq!(
            added_digest(&options(&explicit, &starlark, &starlark), &launched),
            nothing
        );
        for changed in [
            options(
                &["--define=x=1", "--compilation_mode=opt"],
                &starlark,
                &starlark,
            ),
            options(
                &[
                    "--config=dx_build_dev",
                    "--define=x=2",
                    "--compilation_mode=opt",
                ],
                &starlark,
                &starlark,
            ),
            options(
                &["--config=dx_build_dev", "--define=x=1"],
                &starlark,
                &starlark,
            ),
            options(
                &explicit,
                &[
                    "--@@rules_rust+//rust/settings:lint=false",
                    "--//:slow=false",
                    "--//:list=[a, b, c]",
                ],
                &starlark,
            ),
            options(
                &explicit,
                &[
                    "--@@rules_rust+//rust/settings:lint=true",
                    "--//:slow=false",
                    "--//:list=[a, b, c]",
                    "--//:ci=true",
                ],
                &[
                    "--@@rules_rust+//rust/settings:lint=true",
                    "--//:slow=false",
                    "--//:list=[a, b, c]",
                    "--//:ci=true",
                ],
            ),
        ] {
            assert_ne!(added_digest(&changed, &launched), nothing, "{changed:?}");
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
            "--define",
            "x=1",
            "-k",
            "--stamp=true",
            "--nocache_test_results",
            "--ui_event_filters=-info,-debug",
            "//pkg:a",
            "--",
            "--config=ci",
        ]);
        let explicit = [
            "--build_event_binary_file=/run/bep",
            "--config=dx_build_dev",
            "--compilation_mode=opt",
            "--define=x=1",
            "--keep_going",
            "--stamp",
            "--nocache_test_results",
            "--ui_event_filters=-info",
            "--isatty=1",
            "--terminal_columns=80",
            "--color=no",
        ];
        let reported = |command: &[&str]| ParsedOptions {
            explicit_startup: strings(&["--output_base=/o"]),
            ..parsed(&[], command, &[])
        };
        let nothing = added_digest(&parsed(&[], &[], &[]), &[]);
        assert_eq!(added_digest(&reported(&explicit), &launched), nothing);
        let mut wrapped = explicit.to_vec();
        wrapped.push("--config=ci");
        assert_ne!(added_digest(&reported(&wrapped), &launched), nothing);
        let probe = strings(&["bazel", "test", "--build_event_binary_file=/p", "--nobuild"]);
        assert_eq!(
            added_digest(
                &parsed(
                    &[],
                    &["--build_event_binary_file=/p", "--nobuild", "--config=ci"],
                    &[]
                ),
                &probe
            ),
            added_digest(&reported(&wrapped), &launched),
            "the probe and the run see the same wrapper additions"
        );
    }

    const PROBE_BEP_LINES: [&str; 3] = [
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
        assert_eq!(probe.argv().len(), argv.len() + 1);
        assert_eq!(probe.argv()[2], "run");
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
            probe.options().map(|options| options.explicit_command),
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
                reused.options().map(|options| options.explicit_command),
                Some(strings(&["--config=ci"]))
            );
            assert!(given.exists(), "a file the user named is theirs");
        }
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
            let explicit: Vec<&str> = argv
                .get(after_verb..)
                .unwrap_or_default()
                .iter()
                .map(String::as_str)
                .collect();
            (!self.fails).then(|| ParsedOptions {
                explicit_startup: stamp_key::startup_of(argv).to_vec(),
                ..parsed(&["--define=c=1"], &explicit, &[])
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
        assert_eq!(
            probed.added["run"],
            added_digest(&parsed(&[], &[], &[]), &[])
        );
        let failing = Reports {
            launched: RefCell::new(Vec::new()),
            fails: true,
        };
        let unread = probe_wrapper(root, &failing, &[], &["build"]).expect("wrapped");
        assert_eq!(unread.options["build"], POISON);
    }
}
