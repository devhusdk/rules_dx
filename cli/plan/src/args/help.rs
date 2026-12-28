use core::fmt::Write as _;
use std::ffi::OsStr;

use super::ArgsError;
use super::command::Command;
use super::grammar::{Cli, option_at};
use crate::plan;
use crate::reports;

pub(crate) const OTHER_ENV: [(&str, &str, &str); 3] = [
    ("NO_COLOR", "non-empty", "Disable color output."),
    (
        "BUILD_WORKSPACE_DIRECTORY",
        "dir",
        "Workspace start under `bazel run`.",
    ),
    (
        "BUILD_WORKING_DIRECTORY",
        "dir",
        "Current directory under `bazel run`, for `--here` and a relative `worktree release <path>`.",
    ),
];

const EXAMPLES: &[(Command, &[&str])] = &[
    (
        Command::Security,
        &["security", "security --offline --fail-on warning"],
    ),
    (Command::License, &["license", "license --here"]),
    (Command::Lint, &["lint", "lint --apply //pkg/..."]),
    (Command::Typecheck, &["typecheck", "typecheck //pkg/..."]),
    (
        Command::Format,
        &["format --apply", "format --diff //pkg/..."],
    ),
    (
        Command::Generate,
        &["generate", "generate --apply //pkg/..."],
    ),
    (
        Command::Build,
        &[
            "build //...",
            "build --release //app -- --local_resources=cpu=4",
        ],
    ),
    (Command::Test, &["test", "test //pkg/..."]),
    (
        Command::Coverage,
        &["coverage //pkg/...", "coverage --report lcov=lcov.info"],
    ),
    (
        Command::Bench,
        &[
            "bench //...",
            "bench //app:parse_bench --output=json",
            "bench --compare main --max-regression 20",
            "bench //app:parse_bench -- --test_env=DX_BENCH_NONCE=1",
        ],
    ),
    (
        Command::Run,
        &["run //app", "run --release //app -- --port 8080"],
    ),
    (
        Command::Deploy,
        &["deploy //app:push", "deploy --apply //app:push"],
    ),
    (
        Command::Check,
        &["check", "check --apply", "check --accept-existing"],
    ),
    (Command::Clean, &["clean", "clean --bazel", "clean --disk"]),
    (Command::Lock, &["lock", "lock --apply"]),
    (Command::Update, &["update --outdated", "update --apply"]),
    (
        Command::Add,
        &["add crates:anyhow", "add --apply --group=dev web:vitest"],
    ),
    (
        Command::Remove,
        &["remove crates:anyhow", "remove --apply web:vitest"],
    ),
    (Command::Sync, &["sync", "sync //proto:api"]),
    (
        Command::Init,
        &["init", "init --apply --agents claude --ci github"],
    ),
    (Command::Upgrade, &["upgrade", "upgrade --apply --to 0.2.0"]),
    (Command::Status, &["status", "status --output json"]),
    (
        Command::Watch,
        &["watch test //pkg/...", "watch lint --here"],
    ),
    (Command::Completion, &["completion bash", "completion zsh"]),
    (Command::Docs, &["docs", "docs --serve --open"]),
    (
        Command::Worktree,
        &["worktree add my-branch", "worktree list --disk"],
    ),
    (
        Command::Fuzz,
        &["fuzz //pkg:parser", "fuzz --budget 5m //pkg/..."],
    ),
    (
        Command::Config,
        &["config", "config hlint", "config diff hlint"],
    ),
    (Command::Fetch, &["fetch //...", "fetch --vendor //..."]),
    (Command::Explain, &["explain", "explain lock_stale"]),
];

const ENV_LINE: &str = "Environment: NO_COLOR=<non-empty> disables color; \
BUILD_WORKSPACE_DIRECTORY=<dir> sets the workspace start. `dx --help` lists every DX_ default.";

fn skip_flag<S>(args: &[S], index: usize, arg: &str) -> usize
where
    S: AsRef<OsStr>,
{
    let next = args
        .get(index.saturating_add(1))
        .and_then(|next| next.as_ref().to_str());
    let used_next = option_at(arg, next).is_some_and(|option| option.used_next);
    index
        .saturating_add(1)
        .saturating_add(usize::from(used_next))
}

#[must_use]
#[inline]
pub fn help_command_in<S>(args: &[S]) -> Option<Command>
where
    S: AsRef<OsStr>,
{
    let mut index = 0;
    while let Some(raw) = args.get(index) {
        let arg = raw.as_ref().to_str()?;
        if arg == "--" {
            return None;
        }
        if arg.starts_with('-') {
            index = skip_flag(args, index, arg);
            continue;
        }
        return Command::parse(arg);
    }
    None
}

pub(crate) fn help_verb_error_in<S>(args: &[S]) -> Option<ArgsError>
where
    S: AsRef<OsStr>,
{
    let mut index = 0;
    let mut help_at: Option<usize> = None;
    while let Some(raw) = args.get(index) {
        let Some(arg) = raw.as_ref().to_str() else {
            break;
        };
        if arg == "--" {
            break;
        }
        if arg.starts_with('-') {
            index = skip_flag(args, index, arg);
            continue;
        }
        if arg == "help" {
            help_at = Some(index);
        }
        break;
    }
    let help_at_second = help_at?;
    let mut target: Option<String> = None;
    let mut scan = help_at_second.saturating_add(1);
    while let Some(raw) = args.get(scan) {
        let raw_second = raw.as_ref();
        let Some(arg) = raw_second.to_str() else {
            target = Some(raw_second.to_string_lossy().into_owned());
            break;
        };
        if arg == "--" {
            break;
        }
        if arg.starts_with('-') {
            scan = skip_flag(args, scan, arg);
            continue;
        }
        target = Some(arg.to_owned());
        break;
    }
    match target {
        None => Some(ArgsError::Help {
            text: render_top_help(),
        }),
        Some(word) if word == "help" => Some(ArgsError::Help {
            text: render_top_help(),
        }),
        Some(word) => Command::parse(&word).map_or_else(
            || {
                Some(ArgsError::Usage {
                    text: unknown_command_text(&word),
                })
            },
            |command| {
                Some(ArgsError::Help {
                    text: render_command_help(command),
                })
            },
        ),
    }
}

pub(crate) fn unknown_command_text(word: &str) -> String {
    use clap::CommandFactory as _;
    let root = Cli::command();
    let names: Vec<String> = root
        .get_subcommands()
        .map(|sub| sub.get_name().to_owned())
        .collect();
    let mut out = root.try_get_matches_from(["dx", word]).err().map_or_else(
        || format!("unknown command {word:?}"),
        |error| super::tokenizer::without_usage(&error.render().to_string()),
    );
    write!(out, "\nAvailable commands: {}", names.join("|")).unwrap_or_default();
    out
}

pub(crate) fn render_top_help() -> String {
    use clap::CommandFactory as _;
    let mut out = String::new();
    if let Some(about) = Cli::command().get_about() {
        writeln!(out, "dx - {about}\n").unwrap_or_default();
    }
    out.push_str(&Cli::command().render_long_help().to_string());
    out.push_str(&render_env_help());
    out
}

fn render_env_help() -> String {
    use dx_output::defaults::ENV_DEFAULTS;
    let mut out = String::new();
    out.push_str("\nEnvironment:\n");
    for (env, flag, shape) in ENV_DEFAULTS {
        writeln!(out, "  {env}=<{shape}>").unwrap_or_default();
        writeln!(out, "      Default for {flag}.").unwrap_or_default();
    }
    for (env, shape, meaning) in OTHER_ENV {
        writeln!(out, "  {env}=<{shape}>").unwrap_or_default();
        writeln!(out, "      {meaning}").unwrap_or_default();
    }
    out.push_str("  In CI the DX_ variables are ignored; flags still win.\n");
    out
}

pub(crate) fn exit_codes(command: Command) -> String {
    if command == Command::Watch {
        return "Exit codes: 2 usage errors, not watchable, or CI=true; 36 infrastructure failures such as watch_failed; 141 when stdout closes; 129 after SIGHUP, 130 after Ctrl-C, 143 after SIGTERM.".to_owned();
    }
    let failure = if matches!(
        command,
        Command::Lint | Command::Typecheck | Command::Format
    ) {
        "1 findings and operational failures"
    } else {
        "1 operational failures"
    };
    let mut codes = vec!["0 success", "2 usage/scope/owner errors", failure];
    if runs_tests(command) {
        codes.extend(["3 failed tests", "4 no tests in the scope you named"]);
    }
    codes.push("36 infrastructure failures such as a host I/O error");
    if keeps_bazel_code(command) {
        codes.push("Bazel failures preserve Bazel's code");
    }
    codes.push("1 when a dx-owned Bazel call lost Bazel state");
    format!("Exit codes: {}.", codes.join("; "))
}

const fn keeps_bazel_code(command: Command) -> bool {
    matches!(command, Command::Init)
        || (runs_bazel(command) && !matches!(command, Command::Lock | Command::Status))
}

const fn runs_tests(command: Command) -> bool {
    matches!(
        command,
        Command::Bench | Command::Check | Command::Coverage | Command::Test
    )
}

#[must_use]
#[inline]
pub const fn runs_bazel(command: Command) -> bool {
    !matches!(
        command,
        Command::Security
            | Command::License
            | Command::Config
            | Command::Clean
            | Command::Update
            | Command::Add
            | Command::Remove
            | Command::Upgrade
            | Command::Completion
            | Command::Explain
            | Command::Init
            | Command::Worktree
    )
}

#[must_use]
#[inline]
pub fn usage_banner() -> String {
    let commands = Command::pipe_list();
    format!(
        "usage: dx <{commands}> [flags] [scope ...] [-- bazel-options ...]\n\
see `dx <command> --help`."
    )
}

pub(crate) fn output_modes(command: Command) -> String {
    let mut modes = vec!["text"];
    if command.supports_json() {
        modes.push("json");
    }
    modes.join("|")
}

fn report_clause(command: Command) -> String {
    let formats = reports::format_names(plan::spec(command).reports).join("|");
    if formats.is_empty() {
        return "--report has no standard format for this command.".to_owned();
    }
    format!("--report {formats}=<destination> (repeatable).")
}

pub(crate) fn output_line(command: Command) -> String {
    if !command.supports_json() {
        return format!("Output: text only; {}", report_clause(command));
    }
    let streamed = if command.output_caps().streamed {
        " (json streams events while the command runs)"
    } else {
        ""
    };
    format!(
        "Output: --output {}{streamed}; {}",
        output_modes(command),
        report_clause(command)
    )
}

pub(crate) fn examples(command: Command) -> impl Iterator<Item = &'static str> {
    EXAMPLES
        .iter()
        .filter(move |entry| entry.0 == command)
        .flat_map(|entry| entry.1.iter().copied())
}

fn examples_text(command: Command) -> String {
    let mut out = String::from("Examples:\n");
    for line in examples(command) {
        writeln!(out, "  dx {line}").unwrap_or_default();
    }
    out
}

pub(crate) fn after_long_help(command: Command) -> String {
    let mut out = examples_text(command);
    out.push_str(command.scopes_text());
    out.push('\n');
    out.push_str(&exit_codes(command));
    out.push('\n');
    out.push_str(&output_line(command));
    out.push('\n');
    out.push_str(ENV_LINE);
    out
}

pub(crate) fn render_command_help(command: Command) -> String {
    let root = super::grammar::cli_command();
    let mut out = root
        .find_subcommand(command.name())
        .map_or_else(String::new, |sub| {
            sub.clone().render_long_help().to_string()
        });
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::super::{ArgsError, Command, assert_usage, parse};
    use super::{render_command_help, render_top_help};
    use crate::plan;
    use crate::reports;
    use dx_output::defaults::ENV_DEFAULTS;
    use dx_testing::cli::strings;

    fn help_of(words: &[&str]) -> String {
        match parse(&strings(words)) {
            Err(ArgsError::Help { text }) => text,
            other => panic!("{words:?}: want Help, got {other:?}"),
        }
    }

    #[test]
    fn help_scans_skip_the_value_word_of_a_short_cluster() {
        assert_eq!(
            super::help_command_in(&["-qo", "json", "lint"]),
            Some(Command::Lint)
        );
        assert_eq!(super::help_command_in(&["-qo", "lint"]), None);
        assert!(super::help_verb_error_in(&["-qo", "json", "help"]).is_some());
        assert!(super::help_verb_error_in(&["-qo", "json", "lint"]).is_none());
    }

    #[test]
    fn every_command_has_examples_that_parse() {
        use clap::ValueEnum as _;
        for command in Command::value_variants() {
            let mut lines = super::examples(*command).peekable();
            assert!(lines.peek().is_some(), "{} has no example", command.name());
            for line in lines {
                let words: Vec<&str> = line.split_whitespace().collect();
                let parsed = parse(&words)
                    .unwrap_or_else(|error| panic!("stale example `dx {line}`: {error}"));
                assert_eq!(parsed.command, *command, "dx {line}");
            }
        }
    }

    #[test]
    fn every_spelling_of_help_prints_the_help_of_its_command() {
        let top = render_top_help();
        let lint = render_command_help(Command::Lint);
        let clean = render_command_help(Command::Clean);
        for (words, want) in [
            (&["--help"][..], &top),
            (&["-h"], &top),
            (&["help"], &top),
            (&["help", "help"], &top),
            (&["lint", "--help"], &lint),
            (&["--help", "lint"], &lint),
            (&["help", "lint"], &lint),
            (&["lint", "--workspace", "clean", "--help"], &lint),
            (&["clean", "-h"], &clean),
            (&["help", "clean"], &clean),
        ] {
            assert_eq!(&help_of(words), want, "{words:?}");
        }
        for words in [&["help", "bogus"][..], &["Help"], &["HELP"]] {
            let name = words[words.len() - 1];
            assert_usage(words, parse(&strings(words)).unwrap_err(), &[name]);
        }
    }

    #[test]
    fn command_help_says_its_description_once_and_covers_each_section() {
        use clap::ValueEnum as _;
        for command in Command::value_variants() {
            let name = command.name();
            let text = help_of(&[name, "--help"]);
            let (about, rest) = text.split_once("\n\n").unwrap_or((&text, ""));
            assert_eq!(about, command.describe(), "{name}:\n{text}");
            assert!(!rest.contains(command.describe()), "{name}:\n{text}");
            let usage = format!("Usage: dx {name} ");
            for section in [
                usage.as_str(),
                "Scopes:",
                "Exit codes:",
                "Output:",
                "NO_COLOR=",
                "BUILD_WORKSPACE_DIRECTORY=",
            ] {
                assert!(rest.contains(section), "{name}: no {section:?}:\n{text}");
            }
        }
    }

    #[test]
    fn top_help_names_every_environment_variable() {
        let text = help_of(&["--help"]);
        for env in [
            "NO_COLOR",
            "BUILD_WORKSPACE_DIRECTORY",
            "BUILD_WORKING_DIRECTORY",
        ] {
            assert!(text.contains(&format!("  {env}=<")), "{env}:\n{text}");
        }
        for (env, flag, shape) in ENV_DEFAULTS {
            assert!(
                text.contains(&format!("  {env}=<{shape}>")),
                "top help never names {env}"
            );
            assert!(
                text.contains(&format!("Default for {flag}.")),
                "top help never says {env} defaults {flag}"
            );
        }
    }

    #[test]
    fn help_names_no_page_that_only_rules_dx_has() {
        for entry in super::super::command::COMMANDS {
            let text = render_command_help(entry.command);
            let local = text
                .split(|ch: char| ch.is_whitespace() || matches!(ch, '(' | '`'))
                .find(|word| word.starts_with("docs/"));
            assert_eq!(local, None, "{}", entry.name);
        }
    }

    #[test]
    fn only_commands_whose_usage_takes_scopes_describe_a_scope_positional() {
        use super::super::command::COMMANDS;
        for entry in COMMANDS {
            let text = render_command_help(entry.command);
            let takes_scopes =
                entry.usage.contains("[scope ...]") || entry.usage.contains("[<label>]");
            assert!(
                takes_scopes || !text.contains("Scopes to run on"),
                "{}:\n{text}",
                entry.name
            );
        }
    }

    fn completing_words(command: Command) -> Vec<String> {
        let owned = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect();
        match command {
            Command::Upgrade => owned(&["--to", "0.2.0"]),
            Command::Completion => owned(&["bash"]),
            Command::Watch => owned(&["lint"]),
            Command::Add | Command::Remove => owned(&["crates:anyhow"]),
            Command::Security
            | Command::License
            | Command::Lint
            | Command::Typecheck
            | Command::Format
            | Command::Generate
            | Command::Build
            | Command::Test
            | Command::Coverage
            | Command::Bench
            | Command::Run
            | Command::Deploy
            | Command::Check
            | Command::Clean
            | Command::Lock
            | Command::Update
            | Command::Sync
            | Command::Init
            | Command::Status
            | Command::Docs
            | Command::Worktree
            | Command::Fuzz
            | Command::Config
            | Command::Fetch
            | Command::Explain => Vec::new(),
        }
    }

    fn accepts_output(command: Command, mode: &str) -> bool {
        let mut words = vec![command.name().to_owned()];
        words.push(format!("--output={mode}"));
        words.extend(completing_words(command));
        parse(&words).is_ok()
    }

    #[test]
    fn output_line_names_only_accepted_modes_and_registry_reports() {
        use clap::ValueEnum as _;
        for command in Command::value_variants() {
            let command_second = *command;
            let help = render_command_help(command_second);
            let line = help
                .lines()
                .find(|line| line.starts_with("Output: "))
                .unwrap_or_else(|| panic!("dx {} help has no Output line", command_second.name()));
            let mut modes = vec!["text"];
            {
                let mode = "json";
                if accepts_output(command_second, mode) {
                    modes.push(mode);
                }
            }
            let reports = reports::format_names(plan::spec(command_second).reports);
            let report = if reports.is_empty() {
                "--report has no standard format for this command.".to_owned()
            } else {
                format!("--report {}=<destination> (repeatable).", reports.join("|"))
            };
            let want = if accepts_output(command_second, "text") {
                {
                    let streamed = if command_second.output_caps().streamed {
                        " (json streams events while the command runs)"
                    } else {
                        ""
                    };
                    format!("Output: --output {}{streamed}; {report}", modes.join("|"))
                }
            } else {
                format!("Output: text only; {report}")
            };
            assert_eq!(line, want, "dx {} output line", command_second.name());
        }
    }

    #[test]
    fn config_does_not_run_bazel() {
        assert!(!super::runs_bazel(Command::Config));
        assert!(super::runs_bazel(Command::Build));
    }
}
