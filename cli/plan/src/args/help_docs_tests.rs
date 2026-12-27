use super::super::command::Command;
use super::super::grammar::{cli_command, usage_of};
use super::super::help::exit_codes;
use clap::ValueEnum as _;

const README: &str = include_str!("../../../../docs/cli/commands/README.md");
const AUDIT: &str = include_str!("../../../../docs/cli/commands/audit.md");
const BENCH: &str = include_str!("../../../../docs/cli/commands/bench.md");
const BUILD: &str = include_str!("../../../../docs/cli/commands/build.md");
const CHECK: &str = include_str!("../../../../docs/cli/commands/check.md");
const CLEAN: &str = include_str!("../../../../docs/cli/commands/clean.md");
const COMPLETION: &str = include_str!("../../../../docs/cli/commands/completion.md");
const CONFIG: &str = include_str!("../../../../docs/cli/commands/config.md");
const COVERAGE: &str = include_str!("../../../../docs/cli/commands/coverage.md");
const DEPLOY: &str = include_str!("../../../../docs/cli/commands/deploy.md");
const DOCS: &str = include_str!("../../../../docs/cli/commands/docs.md");
const EXPLAIN: &str = include_str!("../../../../docs/cli/commands/explain.md");
const FETCH: &str = include_str!("../../../../docs/cli/commands/fetch.md");
const FUZZ: &str = include_str!("../../../../docs/cli/commands/fuzz.md");
const GENERATE: &str = include_str!("../../../../docs/cli/commands/generate.md");
const INIT: &str = include_str!("../../../../docs/cli/commands/init.md");
const LOCK: &str = include_str!("../../../../docs/cli/commands/lock.md");
const QUALITY: &str = include_str!("../../../../docs/cli/commands/quality.md");
const RUN: &str = include_str!("../../../../docs/cli/commands/run.md");
const STATUS: &str = include_str!("../../../../docs/cli/commands/status.md");
const SYNC: &str = include_str!("../../../../docs/cli/commands/sync.md");
const TEST: &str = include_str!("../../../../docs/cli/commands/test.md");
const ADD: &str = include_str!("../../../../docs/cli/commands/add.md");
const REMOVE: &str = include_str!("../../../../docs/cli/commands/remove.md");
const UPDATE: &str = include_str!("../../../../docs/cli/commands/update.md");
const UPGRADE: &str = include_str!("../../../../docs/cli/commands/upgrade.md");
const WATCH: &str = include_str!("../../../../docs/cli/commands/watch.md");
const WORKTREE: &str = include_str!("../../../../docs/cli/commands/worktree.md");

fn page(command: Command) -> &'static str {
    match command {
        Command::Bench => BENCH,
        Command::Build => BUILD,
        Command::Check => CHECK,
        Command::Clean => CLEAN,
        Command::Completion => COMPLETION,
        Command::Config => CONFIG,
        Command::Coverage => COVERAGE,
        Command::Deploy => DEPLOY,
        Command::Docs => DOCS,
        Command::Explain => EXPLAIN,
        Command::Fetch => FETCH,
        Command::Format | Command::Lint | Command::Typecheck => QUALITY,
        Command::Fuzz => FUZZ,
        Command::Generate => GENERATE,
        Command::Init => INIT,
        Command::License | Command::Security => AUDIT,
        Command::Lock => LOCK,
        Command::Run => RUN,
        Command::Status => STATUS,
        Command::Sync => SYNC,
        Command::Test => TEST,
        Command::Update => UPDATE,
        Command::Add => ADD,
        Command::Remove => REMOVE,
        Command::Upgrade => UPGRADE,
        Command::Watch => WATCH,
        Command::Worktree => WORKTREE,
    }
}

fn mentions(text: &str, flag: &str) -> bool {
    let needle = format!("--{flag}");
    text.match_indices(&needle).any(|(at, _)| {
        text[at + needle.len()..]
            .chars()
            .next()
            .is_none_or(|next| !(next.is_ascii_alphanumeric() || next == '-' || next == '_'))
    })
}

fn long_flags(command: &clap::Command) -> Vec<&str> {
    command
        .get_arguments()
        .filter(|arg| !arg.is_hide_set())
        .filter_map(clap::Arg::get_long)
        .filter(|flag| *flag != "help" && *flag != "version")
        .collect()
}

#[test]
fn every_help_long_flag_is_documented_on_its_page_or_shared_in_the_readme() {
    let mut root = cli_command();
    root.build();
    let subcommands: Vec<(Command, &clap::Command)> = Command::value_variants()
        .iter()
        .map(|command| {
            let sub = root
                .find_subcommand(command.name())
                .expect("every command is a subcommand");
            (*command, sub)
        })
        .collect();
    let mut owners = std::collections::BTreeMap::<&str, usize>::new();
    for flag in subcommands.iter().flat_map(|(_, sub)| long_flags(sub)) {
        let count = owners.entry(flag).or_default();
        *count = count.saturating_add(1);
    }
    let mut missing = Vec::new();
    for (command, sub) in &subcommands {
        for flag in long_flags(sub) {
            let shared = owners[flag] > 1;
            let documented = mentions(page(*command), flag) || (shared && mentions(README, flag));
            if !documented {
                missing.push(format!("dx {} --{flag}", command.name()));
            }
        }
    }
    assert!(missing.is_empty(), "undocumented flags: {missing:#?}");
}

#[test]
fn every_command_lists_the_infrastructure_code_in_its_help_and_on_its_page() {
    let missing: Vec<&str> = Command::value_variants()
        .iter()
        .filter(|command| {
            let help = exit_codes(**command);
            let in_help = help
                .trim_start_matches("Exit codes: ")
                .split("; ")
                .any(|entry| entry.starts_with("36 "));
            !in_help || !page(**command).contains("\n| `36` |")
        })
        .map(|command| command.name())
        .collect();
    assert_eq!(missing, Vec::<&str>::new());
}

#[test]
fn every_usage_line_that_lists_its_flags_names_unsafe_when_the_command_takes_it() {
    let missing: Vec<&str> = cli_command()
        .get_subcommands()
        .filter(|sub| long_flags(sub).contains(&"unsafe"))
        .filter_map(|sub| {
            Command::value_variants()
                .iter()
                .find(|command| command.name() == sub.get_name())
        })
        .filter(|command| {
            let usage = usage_of(**command);
            !usage.contains("[flags]") && !mentions(&usage, "unsafe")
        })
        .map(|command| command.name())
        .collect();
    assert_eq!(missing, Vec::<&str>::new());
}
