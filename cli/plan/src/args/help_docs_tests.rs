use super::super::command::Command;
use super::super::grammar::cli_command;
use clap::ValueEnum as _;

const README: &str = include_str!("../../../../docs/cli/commands/README.md");
const BENCH: &str = include_str!("../../../../docs/cli/commands/bench.md");
const AUDIT_UPDATE: &str = include_str!("../../../../docs/cli/commands/audit-update.md");
const BUILD_TEST_COVERAGE: &str =
    include_str!("../../../../docs/cli/commands/build-test-coverage.md");
const CHECK: &str = include_str!("../../../../docs/cli/commands/check.md");
const CLEAN: &str = include_str!("../../../../docs/cli/commands/clean.md");
const COMPLETION: &str = include_str!("../../../../docs/cli/commands/completion.md");
const CONFIG: &str = include_str!("../../../../docs/cli/commands/config.md");
const DEPLOY: &str = include_str!("../../../../docs/cli/commands/deploy.md");
const DOCS: &str = include_str!("../../../../docs/cli/commands/docs.md");
const FETCH: &str = include_str!("../../../../docs/cli/commands/fetch.md");
const FUZZ: &str = include_str!("../../../../docs/cli/commands/fuzz.md");
const GENERATE: &str = include_str!("../../../../docs/cli/commands/generate.md");
const INIT: &str = include_str!("../../../../docs/cli/commands/init.md");
const LOCK: &str = include_str!("../../../../docs/cli/commands/lock.md");
const QUALITY: &str = include_str!("../../../../docs/cli/commands/quality.md");
const STATUS: &str = include_str!("../../../../docs/cli/commands/status.md");
const SYNC: &str = include_str!("../../../../docs/cli/commands/sync.md");
const UPGRADE: &str = include_str!("../../../../docs/cli/commands/upgrade.md");
const WATCH: &str = include_str!("../../../../docs/cli/commands/watch.md");
const WORKTREE: &str = include_str!("../../../../docs/cli/commands/worktree.md");

const README_FLAGS: [&str; 17] = [
    "workspace",
    "quiet",
    "verbose",
    "color",
    "bazel-startup-option",
    "output",
    "report",
    "fail-on",
    "apply",
    "diff",
    "here",
    "affected",
    "since",
    "offline",
    "frozen",
    "debug",
    "release",
];

fn page(command: Command) -> &'static str {
    match command {
        Command::Bench => BENCH,
        Command::Build | Command::Coverage | Command::Run | Command::Test => BUILD_TEST_COVERAGE,
        Command::Check => CHECK,
        Command::Clean => CLEAN,
        Command::Completion => COMPLETION,
        Command::Config => CONFIG,
        Command::Deploy => DEPLOY,
        Command::Docs => DOCS,
        Command::Fetch => FETCH,
        Command::Format | Command::Lint | Command::Typecheck => QUALITY,
        Command::Fuzz => FUZZ,
        Command::Generate => GENERATE,
        Command::Init => INIT,
        Command::License | Command::Security | Command::Update => AUDIT_UPDATE,
        Command::Lock => LOCK,
        Command::Status => STATUS,
        Command::Sync => SYNC,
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

#[test]
fn every_help_long_flag_is_documented_on_its_command_page() {
    let mut root = cli_command();
    root.build();
    let mut missing = Vec::new();
    for command in Command::value_variants() {
        let sub = root
            .find_subcommand(command.name())
            .expect("every command is a subcommand");
        for arg in sub.get_arguments().filter(|arg| !arg.is_hide_set()) {
            let Some(flag) = arg.get_long() else {
                continue;
            };
            if flag == "help" || flag == "version" {
                continue;
            }
            let home = if README_FLAGS.contains(&flag) && !mentions(page(*command), flag) {
                README
            } else {
                page(*command)
            };
            if !mentions(home, flag) {
                missing.push(format!("dx {} --{flag}", command.name()));
            }
        }
    }
    assert!(missing.is_empty(), "undocumented flags: {missing:#?}");
}
