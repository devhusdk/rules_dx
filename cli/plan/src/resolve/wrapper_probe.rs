use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

use dx_baseline_store::{inherited_env, keyed_flags};
use dx_bep::ParsedOptions;
use dx_tree_digest::stamp_key::{self, Host};

use super::QueryRunner;

const BEP: &str = "bep";

const BUILD_EVENT_FILE: &str = "--build_event_binary_file";

const UI_FLAGS: [&str; 3] = ["isatty", "terminal_columns", "ui_event_filters"];

const SHORT_FLAGS: [(&str, &str, bool); 4] = [
    ("-c", "compilation_mode", true),
    ("-j", "jobs", true),
    ("-k", "keep_going", false),
    ("-s", "subcommands", false),
];

const TRUE_VALUES: [&str; 3] = ["1", "true", "yes"];

const FALSE_VALUES: [&str; 3] = ["0", "false", "no"];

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
    _dir: Option<tempfile::TempDir>,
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
                _dir: None,
            });
        }
        let dir = tempfile::Builder::new()
            .prefix("dx-bep-")
            .tempdir_in(run_dir)
            .ok()?;
        let bep = dir.path().join(BEP);
        let argv = stamp_key::with_build_events(argv, &bep)?;
        Some(Self {
            argv,
            bep,
            _dir: Some(dir),
        })
    }

    #[inline]
    #[must_use]
    pub fn argv(&self) -> &[String] {
        &self.argv
    }

    #[inline]
    #[must_use]
    pub fn options(&self) -> Option<ParsedOptions> {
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
pub fn options_digest(options: &ParsedOptions, workspace: &Path, host: &Host) -> Option<String> {
    let mut fields = dx_digest::Fields::new();
    fields.field(stamp_key::wrapper_fingerprint(workspace, host)?.as_bytes());
    let shown = in_workspace(&options.command, workspace);
    for (name, value) in keyed(&shown) {
        fields.field(name.as_bytes());
        fields.field(value.unwrap_or_default().as_bytes());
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
    let mut remaining = options.explicit_command.clone();
    let after_verb = stamp_key::startup_of(launched).len().saturating_add(2);
    let mut tokens = launched
        .get(after_verb..)
        .unwrap_or_default()
        .iter()
        .take_while(|token| *token != "--")
        .peekable();
    while let Some(token) = tokens.next() {
        if take(&mut remaining, token).is_some() {
            continue;
        }
        if let Some((flag, value)) = token.split_once('=') {
            let bare = flag.trim_start_matches('-');
            if TRUE_VALUES.contains(&value) {
                drop(take(&mut remaining, &format!("--{bare}")));
            } else if FALSE_VALUES.contains(&value) {
                drop(take(&mut remaining, &format!("--no{bare}")));
            }
            continue;
        }
        let short = SHORT_FLAGS
            .iter()
            .find(|flag| flag.0 == token)
            .map(|flag| (format!("--{}", flag.1), flag.2));
        let (name, valued) = short.unwrap_or_else(|| (token.clone(), true));
        if !valued {
            drop(take(&mut remaining, &name));
        } else if let Some(value) = tokens.peek()
            && take(&mut remaining, &format!("{name}={value}")).is_some()
        {
            let _value = tokens.next();
        }
    }
    let mut fields = dx_digest::Fields::new();
    for (name, value) in keyed(&remaining) {
        fields.field(name.as_bytes());
        fields.field(value.unwrap_or_default().as_bytes());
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
                    options_digest(&options, workspace, &host).unwrap_or_default(),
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

    fn parsed(command: &[&str], explicit: &[&str], env: &[(&str, &str)]) -> ParsedOptions {
        ParsedOptions {
            client_env: env
                .iter()
                .map(|&(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
            command: strings(command),
            explicit_command: strings(explicit),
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
            options_digest(&parsed(command, &[], env), root, &host)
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
            options_digest(&parsed(&[&flag], &[], &[]), workspace, &host)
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
        let nothing = added_digest(&parsed(&[], &[], &[]), &[]);
        assert_eq!(
            added_digest(&parsed(&[], &explicit, &[]), &launched),
            nothing
        );
        let mut wrapped = explicit.to_vec();
        wrapped.push("--config=ci");
        assert_ne!(
            added_digest(&parsed(&[], &wrapped, &[]), &launched),
            nothing
        );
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
            added_digest(&parsed(&[], &wrapped, &[]), &launched),
            "the probe and the run see the same wrapper additions"
        );
    }

    #[test]
    fn a_probe_writes_its_own_build_event_file_or_reads_the_one_the_launch_names() {
        let scratch = dx_test_scratch::tempdir("dx-wrapper-probe-bep-");
        let argv = strings(&["bazel", "--output_base=/o", "run", "//:a", "--", "--x"]);
        let probe = OptionsProbe::new(&argv, scratch.path()).expect("probe");
        assert_eq!(probe.argv().len(), argv.len() + 1);
        assert_eq!(probe.argv()[2], "run");
        let named = probe.argv()[3]
            .strip_prefix("--build_event_binary_file=")
            .expect("named");
        assert!(Path::new(named).starts_with(scratch.path()));
        assert_eq!(probe.options(), None);
        let line = r#"{"id":{"optionsParsed":{}},"optionsParsed":{"cmdLine":["--define=c=1"],"explicitCmdLine":["--config=ci"]}}"#;
        fs::write(named, dx_bep_testing::encode_stream(line).unwrap()).unwrap();
        assert_eq!(
            probe.options().map(|options| options.explicit_command),
            Some(strings(&["--config=ci"]))
        );
        for given in [
            strings(&[
                "bazel",
                "build",
                "--build_event_binary_file=/given/bep",
                "//:a",
            ]),
            strings(&[
                "bazel",
                "build",
                "--build_event_binary_file",
                "/given/bep",
                "//:a",
            ]),
        ] {
            let reused = OptionsProbe::new(&given, scratch.path()).expect("reused");
            assert_eq!(reused.argv(), given);
            assert_eq!(reused.bep, Path::new("/given/bep"));
        }
        assert_eq!(verb_of(&argv), Some("run"));
        assert_eq!(verb_of(&strings(&["bazel"])), None);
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
            (!self.fails).then(|| parsed(&["--define=c=1"], &explicit, &[]))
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
