use std::collections::BTreeSet;
use std::ffi::OsString;

use clap::{Args, Parser, ValueEnum};

use super::command::COMMANDS;
use super::invocation::ReportRequest;
use crate::platform::supported_execution_keys;
use std::env;
use std::io;
use std::path::PathBuf;
use std::sync::OnceLock;

macro_rules! flag_group {
    (const $(#[$group_attr:meta])* $name:ident, { $(#[$attr:meta])* $field:ident : $ty:ty $(,)? }) => {
        $(#[$group_attr])*
        #[derive(Args)]
        pub(crate) struct $name {
            $(#[$group_attr])*
            $(#[$attr])*
            pub $field: $ty,
        }

        impl $name {
            pub(crate) const fn put(self, flags: &mut Flags) {
                flags.$field = self.$field;
            }
        }
    };
    ($(#[$group_attr:meta])* $name:ident, { $(#[$attr:meta])* $field:ident : $ty:ty $(,)? }) => {
        $(#[$group_attr])*
        #[derive(Args)]
        pub(crate) struct $name {
            $(#[$group_attr])*
            $(#[$attr])*
            pub $field: $ty,
        }

        impl $name {
            pub(crate) fn put(self, flags: &mut Flags) {
                flags.$field = self.$field;
            }
        }
    };
}

macro_rules! composite_group {
    ($(#[$group_attr:meta])* $name:ident, { $( $(#[$attr:meta])* $field:ident : $ty:ty ),* $(,)? }) => {
        $(#[$group_attr])*
        #[derive(Args)]
        pub(crate) struct $name {
            $( $(#[$attr])* #[command(flatten)] pub $field: $ty, )*
        }

        impl $name {
            pub(crate) fn put(self, flags: &mut Flags) {
                $( self.$field.put(flags); )*
            }
        }
    };
}

macro_rules! command_args {
    ($(
        $(#[$group_attr:meta])*
        $variant:ident => $index:expr, $tail:ident, { $( $(#[$attr:meta])* $field:ident : $ty:ty ),* $(,)? };
    )*) => {
        $(
            $(#[$group_attr])*
            #[derive(Args)]
            pub(crate) struct $variant {
                #[command(flatten)]
                pub common: CommonArgs,
                $(
                    $(#[$attr])*
                    #[command(flatten)]
                    pub $field: $ty,
                )*
                #[command(flatten)]
                pub tail: $tail,
            }

            impl $variant {
                pub(crate) fn split(self) -> (Flags, Vec<OsString>, Vec<String>) {
                    let Self { common, tail, $($field,)* } = self;
                    let (targets, passthrough) = tail.split();
                    let mut flags = Flags::default();
                    common.put(&mut flags);
                    $( $field.put(&mut flags); )*
                    (flags, targets, passthrough)
                }
            }
        )*

        #[derive(clap::Subcommand)]
        pub(crate) enum Verb {
            $(
                #[command(
                    name = COMMANDS[$index].name,
                    about = COMMANDS[$index].describe,
                    override_usage = usage_of(super::command::Command::$variant),
                    after_help = after_help_of(super::command::Command::$variant),
                )]
                $variant($variant),
            )*
        }

        impl Verb {
            pub(crate) fn into_parts(self) -> (super::command::Command, Flags, Vec<OsString>, Vec<String>) {
                match self {
                    $(
                        Verb::$variant(args) => {
                            let (flags, targets, passthrough) = args.split();
                            (super::command::Command::$variant, flags, targets, passthrough)
                        }
                    )*
                }
            }
        }

        pub(crate) fn subcommand_args(command: super::command::Command) -> clap::Command {
            match command {
                $(
                    super::command::Command::$variant => <$variant>::augment_args(
                        clap::Command::new(COMMANDS[$index].name),
                    ),
                )*
            }
        }
    }
}

/// Agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Agent {
    /// Claude.
    Claude,
    /// Codex.
    Codex,
    /// Copilot.
    Copilot,
    /// Gemini.
    Gemini,
}

impl Agent {
    /// All.
    pub const ALL: [Self; 4] = [Self::Claude, Self::Codex, Self::Gemini, Self::Copilot];

    /// Name.
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Gemini => "gemini",
            Self::Copilot => "copilot",
        }
    }
}

/// Ci.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Ci {
    /// Github.
    Github,
    /// Gitlab.
    Gitlab,
    /// None.
    None,
}

#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent on/off options, one per command line flag"
)]
pub(crate) struct Flags {
    pub accept: Vec<String>,
    pub accept_license: Vec<String>,
    pub add_missing: bool,
    pub affected: bool,
    pub agents: Vec<Agent>,
    pub allow_major: bool,
    pub apply: bool,
    pub automerge: Option<String>,
    pub base: Option<String>,
    pub bases: bool,
    pub bazel_options: Vec<String>,
    pub bazel_startup_options: Vec<String>,
    pub breaking_against: Option<String>,
    pub budget: Option<String>,
    pub build_slots: Option<String>,
    pub build_slots_wait: Option<String>,
    pub bundle: Option<String>,
    pub capabilities: bool,
    pub cases: bool,
    pub check: bool,
    pub ci: Option<Ci>,
    pub clean_bazel: bool,
    pub color: Option<String>,
    pub compare: Option<String>,
    pub coverage: bool,
    pub create: Option<String>,
    pub debug: bool,
    pub diff: bool,
    pub disk: bool,
    pub download_age: Option<u32>,
    pub expires: Option<String>,
    pub expunge: bool,
    pub fail_on: Option<String>,
    pub files: bool,
    pub force: bool,
    pub frozen: bool,
    pub here: bool,
    pub host: Option<String>,
    pub include_edits: bool,
    pub jobs: Option<u16>,
    pub lint_scope: Option<String>,
    pub max_findings: Option<u32>,
    pub max_prs: Option<u16>,
    pub max_regression: Option<u32>,
    pub min_age: Option<u32>,
    pub no_generate: bool,
    pub offline: bool,
    pub online: bool,
    pub open: bool,
    pub outdated: bool,
    pub output: Option<String>,
    pub path_only: bool,
    pub plan_only: bool,
    pub platforms: Vec<String>,
    pub poll: bool,
    pub port: Option<u16>,
    pub pr: bool,
    pub prune: bool,
    pub quiet: bool,
    pub reason: Option<String>,
    pub release: bool,
    pub repo: Option<String>,
    pub report: Vec<ReportRequest>,
    pub serve: bool,
    pub since: Option<String>,
    pub timings: bool,
    pub to: Option<String>,
    pub unsafe_fixes: bool,
    pub vendor: Option<String>,
    pub verbose: bool,
    pub verify: Option<String>,
    pub workspace: Option<OsString>,
}

#[derive(Args)]
pub(crate) struct BazelTail {
    /// Scopes to run on.
    #[arg(id = "targets", value_name = "TARGETS")]
    pub scopes: Vec<OsString>,
    /// Args after --.
    #[arg(id = "passthrough", last = true, value_name = "BAZEL_OPTIONS")]
    pub trailing: Vec<String>,
}

impl BazelTail {
    pub(crate) fn split(self) -> (Vec<OsString>, Vec<String>) {
        (self.scopes, self.trailing)
    }
}

#[derive(Args)]
pub(crate) struct AppTail {
    /// Targets to run.
    #[arg(id = "targets", value_name = "TARGET")]
    pub scopes: Vec<OsString>,
    /// Args after --.
    #[arg(id = "passthrough", last = true, value_name = "APP_ARGS")]
    pub trailing: Vec<String>,
}

impl AppTail {
    pub(crate) fn split(self) -> (Vec<OsString>, Vec<String>) {
        (self.scopes, self.trailing)
    }
}

#[derive(Args)]
pub(crate) struct NoPassthroughTail {
    /// Scopes to run on.
    #[arg(id = "targets", value_name = "TARGETS")]
    pub scopes: Vec<OsString>,
    /// Args after --.
    #[arg(hide = true, id = "passthrough", last = true)]
    pub trailing: Vec<String>,
}

impl NoPassthroughTail {
    pub(crate) fn split(self) -> (Vec<OsString>, Vec<String>) {
        (self.scopes, self.trailing)
    }
}

#[derive(Args)]
pub(crate) struct NoScopeTail {
    /// Stray scopes, collected only so they can be rejected.
    #[arg(hide = true, id = "targets")]
    pub scopes: Vec<OsString>,
    /// Args after --.
    #[arg(hide = true, id = "passthrough", last = true)]
    pub trailing: Vec<String>,
}

impl NoScopeTail {
    pub(crate) fn split(self) -> (Vec<OsString>, Vec<String>) {
        (self.scopes, self.trailing)
    }
}

#[derive(Parser)]
#[command(
    name = "dx",
    about = "Run Bazel workflows",
    long_about = "dx <command> [flags] [scope ...] [-- bazel-options ...]\n\nScopes: labels, patterns, files, or dirs. No scope means //... for commands that take scopes.\n\nExit codes: 0 success, 2 usage error, 1 failed check.",
    version = dx_adopt::DX_VERSION,
    disable_help_subcommand = true
)]
pub(crate) struct Cli {
    /// Command to run.
    #[command(subcommand)]
    pub verb: Option<Verb>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct OptionWord {
    pub name: String,
    pub used_next: bool,
    pub value: Option<String>,
}

flag_group! {
    /// Use this workspace dir.
    WorkspaceFlag, {
        #[arg(long, allow_negative_numbers = true, overrides_with = "workspace")]
        workspace: Option<OsString>,
    }
}

flag_group! {
    /// Hide summaries.
    QuietFlag, {
        #[arg(long, short = 'q', action = clap::ArgAction::SetTrue, overrides_with = "quiet")]
        quiet: bool,
    }
}

flag_group! {
    /// Show more logs.
    VerboseFlag, {
        #[arg(long, short = 'v', action = clap::ArgAction::SetTrue, overrides_with = "verbose")]
        verbose: bool,
    }
}

flag_group! {
    /// Set color output.
    ColorFlag, {
        #[arg(
            long,
            allow_negative_numbers = true,
            overrides_with = "color",
            value_parser = clap::builder::PossibleValuesParser::new(["auto", "always", "never"])
        )]
        color: Option<String>,
    }
}

flag_group! {
    /// Set output format.
    OutputFlag, {
        #[arg(
            long,
            short = 'o',
            overrides_with = "output",
            value_parser = clap::builder::PossibleValuesParser::new(["text", "json"])
        )]
        output: Option<String>,
    }
}

flag_group! {
    /// Print the edits as a patch.
    DiffFlag, {
        #[arg(long, overrides_with = "diff")]
        diff: bool,
    }
}

flag_group! {
    /// Poll for changes instead of using the platform watcher.
    PollFlag, {
        #[arg(long, overrides_with = "poll")]
        poll: bool,
    }
}

flag_group! {
    /// Print only the new worktree path.
    PathOnlyFlag, {
        #[arg(long = "path-only", overrides_with = "path_only")]
        path_only: bool,
    }
}

flag_group! {
    /// Pass one Bazel startup option (repeatable).
    BazelStartupOptionFlag, {
        #[arg(long = "bazel-startup-option", value_name = "TOKEN", allow_hyphen_values = true)]
        bazel_startup_options: Vec<String>,
    }
}

flag_group! {
    /// Pass one Bazel option to the build and the run (repeatable).
    BazelOptionFlag, {
        #[arg(long = "bazel-option", value_name = "TOKEN", allow_hyphen_values = true)]
        bazel_options: Vec<String>,
    }
}

flag_group! {
    /// Set build slots: auto, a count, or off.
    BuildSlotsFlag, {
        #[arg(
            long = "build-slots",
            value_name = "auto|n|off",
            allow_negative_numbers = true,
            overrides_with = "build_slots"
        )]
        build_slots: Option<String>,
    }
}

flag_group! {
    /// Give up waiting for a build slot after this long; 0 fails at once.
    BuildSlotsWaitFlag, {
        #[arg(
            long = "build-slots-wait",
            value_name = "duration",
            overrides_with = "build_slots_wait"
        )]
        build_slots_wait: Option<String>,
    }
}

flag_group! {
    /// Fail when a result is slower than the baseline by more than this percent.
    MaxRegressionFlag, {
        #[arg(long = "max-regression", value_name = "PCT", overrides_with = "max_regression")]
        max_regression: Option<u32>,
    }
}

flag_group! {
    /// Compare with a dx-bench/v1 file, or with the dx-bench artifact of the latest run on a ref.
    CompareFlag, {
        #[arg(
            long,
            value_name = "PATH|REF",
            overrides_with = "compare"
        )]
        compare: Option<String>,
    }
}

composite_group! {
    CommonArgs, {
        workspace: WorkspaceFlag,
        quiet: QuietFlag,
        verbose: VerboseFlag,
        color: ColorFlag,
        build_slots: BuildSlotsFlag,
        build_slots_wait: BuildSlotsWaitFlag,
        bazel_startup_option: BazelStartupOptionFlag,
    }
}

flag_group! {
    /// Write a report file.
    ReportFlag, {
        #[arg(long, allow_negative_numbers = true, value_parser = report_request)]
        report: Vec<ReportRequest>,
    }
}

flag_group! {
    /// Fail on this severity.
    FailOnFlag, {
        #[arg(
            long,
            allow_negative_numbers = true,
            overrides_with = "fail_on",
            value_parser = clap::builder::PossibleValuesParser::new(["info", "warning", "error"])
        )]
        fail_on: Option<String>,
    }
}

flag_group! {
    /// Include full edits in JSON change records (needs --output json).
    IncludeEditsFlag, {
        #[arg(long = "include-edits", overrides_with = "include_edits")]
        include_edits: bool,
    }
}

flag_group! {
    /// Print at most this many findings per tool in JSON output (default 50, 0 for no limit).
    MaxFindingsFlag, {
        #[arg(long = "max-findings", value_name = "n", overrides_with = "max_findings")]
        max_findings: Option<u32>,
    }
}

flag_group! {
    /// Apply the changes instead of only showing them.
    ApplyFlag, {
        #[arg(long, overrides_with = "apply")]
        apply: bool,
    }
}

flag_group! {
    /// With --apply or --diff, include fixes the tool marks unsafe.
    UnsafeFlag, {
        #[arg(long = "unsafe", overrides_with = "unsafe_fixes")]
        unsafe_fixes: bool,
    }
}

flag_group! {
    /// Lint for each listed host from this host.
    PlatformsFlag, {
        #[arg(
            long,
            value_delimiter = ',',
            value_name = "LIST",
            value_parser = host_key
        )]
        platforms: Vec<String>,
    }
}

flag_group! {
    /// Check external links too (lychee, needs network).
    OnlineFlag, {
        #[arg(long, overrides_with = "online")]
        online: bool,
    }
}

flag_group! {
    /// Also run buf breaking against the merge base with this ref (default origin/HEAD).
    BreakingAgainstFlag, {
        #[arg(
            long,
            value_name = "REF",
            num_args = 0..=1,
            require_equals = true,
            default_missing_value = "origin/HEAD",
            overrides_with = "breaking_against"
        )]
        breaking_against: Option<String>,
    }
}

flag_group! {
    /// Use debug build.
    DebugFlag, {
        #[arg(long, overrides_with = "debug", conflicts_with = "release")]
        debug: bool,
    }
}

flag_group! {
    /// Use release build (the deploy default).
    ReleaseFlag, {
        #[arg(long, overrides_with = "release", conflicts_with = "debug")]
        release: bool,
    }
}

flag_group! {
    /// Agent tools whose files init adds.
    AgentsFlag, {
        #[arg(long, value_enum, value_delimiter = ',', value_name = "LIST")]
        agents: Vec<Agent>,
    }
}

flag_group! {
    /// CI provider whose workflow init writes.
    CiFlag, {
        #[arg(long, value_enum, value_name = "PROVIDER", overrides_with = "ci")]
        ci: Option<Ci>,
    }
}

flag_group! {
    /// License ids `dx init` accepts in `MODULE.bazel`.
    AcceptLicenseFlag, {
        #[arg(long = "accept-license", value_name = "ID", value_parser = non_empty)]
        accept_license: Vec<String>,
    }
}

flag_group! {
    /// Skips the generate that `dx init --apply` ends with.
    NoGenerateFlag, {
        #[arg(long = "no-generate")]
        no_generate: bool,
    }
}

flag_group! {
    /// Version to pin; another version hands off to that version's dx.
    ToFlag, {
        #[arg(long, allow_negative_numbers = true, overrides_with = "to", value_parser = non_empty)]
        to: Option<String>,
    }
}

flag_group! {
    /// Use the current dir tree.
    HereFlag, {
        #[arg(long, overrides_with = "here")]
        here: bool,
    }
}

flag_group! {
    /// Select targets affected by git changes.
    AffectedFlag, {
        #[arg(long, overrides_with = "affected")]
        affected: bool,
    }
}

flag_group! {
    /// With --affected, compare against this ref instead of the default branch merge-base.
    SinceFlag, {
        #[arg(long, allow_negative_numbers = true, overrides_with = "since", value_name = "REF", value_parser = non_empty)]
        since: Option<String>,
    }
}

flag_group! {
    /// With --affected, take the merge-base with this branch instead of the default branch.
    BaseFlag, {
        #[arg(long, allow_negative_numbers = true, overrides_with = "base", conflicts_with = "since", value_name = "REF", value_parser = non_empty)]
        base: Option<String>,
    }
}

flag_group! {
    /// With --affected, lint the changed targets and their direct users (direct) or every reverse dependency (closure).
    LintScopeFlag, {
        #[arg(
            long,
            value_name = "SCOPE",
            overrides_with = "lint_scope",
            value_parser = clap::builder::PossibleValuesParser::new(["direct", "closure"])
        )]
        lint_scope: Option<String>,
    }
}

flag_group! {
    const
    /// With --affected, print the affected plan and exit without building.
    PlanOnlyFlag, {
        #[arg(long = "plan-only", overrides_with = "plan_only")]
        plan_only: bool,
    }
}

flag_group! {
    /// Serve docs locally.
    ServeFlag, {
        #[arg(long, overrides_with = "serve")]
        serve: bool,
    }
}

flag_group! {
    /// Docs serve port (needs --serve).
    PortFlag, {
        #[arg(
            long,
            allow_negative_numbers = true,
            overrides_with = "port",
            value_parser = clap::value_parser!(u16).range(1..)
        )]
        port: Option<u16>,
    }
}

flag_group! {
    /// Docs serve host (needs --serve).
    HostFlag, {
        #[arg(long, allow_negative_numbers = true, overrides_with = "host", value_parser = non_empty)]
        host: Option<String>,
    }
}

flag_group! {
    /// Open docs in a browser (needs --serve).
    OpenFlag, {
        #[arg(long, overrides_with = "open")]
        open: bool,
    }
}

flag_group! {
    /// Run without network; uses data already on disk or fails.
    OfflineFlag, {
        #[arg(long, overrides_with = "offline")]
        offline: bool,
    }
}

flag_group! {
    /// Never download; use only what dx fetch already fetched.
    BazelOfflineFlag, {
        #[arg(long, overrides_with = "offline")]
        offline: bool,
    }
}

flag_group! {
    /// Run bazel vendor into DIR (default vendor_src) instead of bazel fetch.
    VendorFlag, {
        #[arg(
            long,
            value_name = "DIR",
            num_args = 0..=1,
            require_equals = true,
            default_missing_value = "vendor_src",
            overrides_with = "vendor",
            value_parser = non_empty
        )]
        vendor: Option<String>,
    }
}

flag_group! {
    /// Keep manifest and lock resolution unchanged.
    FrozenFlag, {
        #[arg(long, overrides_with = "frozen")]
        frozen: bool,
    }
}

flag_group! {
    /// List packages whose newest stable version is outside the declared range.
    OutdatedFlag, {
        #[arg(long, overrides_with = "outdated")]
        outdated: bool,
    }
}

flag_group! {
    /// Also run `bazel clean`.
    CleanBazelFlag, {
        #[arg(long = "bazel", overrides_with = "clean_bazel")]
        clean_bazel: bool,
    }
}

flag_group! {
    /// Only check: exit 1 if the lock is stale; never write.
    CheckFlag, {
        #[arg(long, overrides_with = "check")]
        check: bool,
    }
}

flag_group! {
    /// Also run `bazel clean --expunge`.
    ExpungeFlag, {
        #[arg(long, overrides_with = "expunge")]
        expunge: bool,
    }
}

flag_group! {
    /// Remove unused dependencies from the manifests (needs --apply).
    PruneFlag, {
        #[arg(long, overrides_with = "prune")]
        prune: bool,
    }
}

flag_group! {
    /// Declare imported but undeclared dependencies at their latest version (needs --apply).
    AddMissingFlag, {
        #[arg(long = "add-missing", overrides_with = "add_missing")]
        add_missing: bool,
    }
}

flag_group! {
    /// Open or refresh one pull request per group of updates.
    PrFlag, {
        #[arg(long, overrides_with = "pr")]
        pr: bool,
    }
}

flag_group! {
    /// Auto-merge level: none, patch, minor or all (needs --pr; default patch).
    AutomergeFlag, {
        #[arg(
            long,
            value_name = "LEVEL",
            overrides_with = "automerge",
            value_parser = clap::builder::PossibleValuesParser::new(["none", "patch", "minor", "all"])
        )]
        automerge: Option<String>,
    }
}

flag_group! {
    /// Skip versions published fewer than this many days ago (needs --pr; default 7; max 36500).
    MinAgeFlag, {
        #[arg(
            long,
            value_name = "DAYS",
            overrides_with = "min_age",
            value_parser = clap::value_parser!(u32).range(..=36_500)
        )]
        min_age: Option<u32>,
    }
}

flag_group! {
    /// Include major version updates (needs --pr).
    AllowMajorFlag, {
        #[arg(long, overrides_with = "allow_major")]
        allow_major: bool,
    }
}

flag_group! {
    /// Open at most this many dx-update pull requests (needs --pr; default 5).
    MaxPrsFlag, {
        #[arg(
            long,
            value_name = "N",
            overrides_with = "max_prs",
            value_parser = clap::value_parser!(u16).range(1..)
        )]
        max_prs: Option<u16>,
    }
}

flag_group! {
    /// Append an exception for a finding (needs --reason and --expires).
    AcceptFlag, {
        #[arg(long, value_name = "FINDING", action = clap::ArgAction::Append, value_parser = non_empty)]
        accept: Vec<String>,
    }
}

flag_group! {
    /// Why the accepted finding is allowed (needs --accept).
    AcceptReasonFlag, {
        #[arg(long, value_name = "TEXT", overrides_with = "reason", value_parser = non_empty)]
        reason: Option<String>,
    }
}

flag_group! {
    /// The date the accepted finding must be reviewed again, YYYY-MM-DD (needs --accept).
    ExpiresFlag, {
        #[arg(long, value_name = "YYYY-MM-DD", overrides_with = "expires", value_parser = non_empty)]
        expires: Option<String>,
    }
}

composite_group! {
    AcceptArgs, {
        accept: AcceptFlag,
        reason: AcceptReasonFlag,
        expires: ExpiresFlag,
    }
}

flag_group! {
    /// Verify a downloaded asset against its Sigstore bundle and attestation (needs --repo).
    VerifyFlag, {
        #[arg(long, value_name = "FILE", overrides_with = "verify", value_parser = non_empty)]
        verify: Option<String>,
    }
}

flag_group! {
    /// The GitHub repository that must have signed the asset, OWNER/NAME (needs --verify).
    RepoFlag, {
        #[arg(long, value_name = "OWNER/NAME", overrides_with = "repo", value_parser = non_empty)]
        repo: Option<String>,
    }
}

flag_group! {
    /// The Sigstore bundle, default <FILE>.sigstore.json (needs --verify).
    BundleFlag, {
        #[arg(long, value_name = "FILE", overrides_with = "bundle", value_parser = non_empty)]
        bundle: Option<String>,
    }
}

composite_group! {
    VerifyArgs, {
        verify: VerifyFlag,
        repo: RepoFlag,
        bundle: BundleFlag,
    }
}

flag_group! {
    /// Start a new branch from this ref (add only).
    CreateFlag, {
        #[arg(long, value_name = "REF", value_parser = non_empty, overrides_with = "create")]
        create: Option<String>,
    }
}

flag_group! {
    /// Override another holder or discard unpushed work (add and release).
    ForceFlag, {
        #[arg(long, overrides_with = "force")]
        force: bool,
    }
}

flag_group! {
    /// Measure disk use per slot and mark slots past `DX_WORKTREE_MAX_SLOTS` prunable (list only, slow).
    DiskFlag, {
        #[arg(long, overrides_with = "disk")]
        disk: bool,
    }
}

flag_group! {
    const
    /// Trim repository cache downloads unused for this many days (prune only; default 30; max 36500).
    DownloadAgeFlag, {
        #[arg(
            long,
            value_name = "DAYS",
            overrides_with = "download_age",
            value_parser = clap::value_parser!(u32).range(..=36_500)
        )]
        download_age: Option<u32>,
    }
}

flag_group! {
    /// List or delete every free slot's output base (prune only).
    BasesFlag, {
        #[arg(long, overrides_with = "bases")]
        bases: bool,
    }
}

flag_group! {
    /// Add one record per file dx init writes (status only).
    FilesFlag, {
        #[arg(long, overrides_with = "files")]
        files: bool,
    }
}

flag_group! {
    /// Add one capability record per command (status only).
    CapabilitiesFlag, {
        #[arg(long, overrides_with = "capabilities")]
        capabilities: bool,
    }
}

composite_group! {
    BuildModeArgs, {
        debug: DebugFlag,
        release: ReleaseFlag,
    }
}

composite_group! {
    ServeArgs, {
        serve: ServeFlag,
        port: PortFlag,
        host: HostFlag,
        open: OpenFlag,
    }
}

flag_group! {
    /// With --affected, run the tests that take coverage under coverage.
    CoverageFlag, {
        #[arg(long, overrides_with = "coverage")]
        coverage: bool,
    }
}

flag_group! {
    /// Print where build time went.
    TimingsFlag, {
        #[arg(long = "timings", overrides_with = "timings")]
        timings: bool,
    }
}

flag_group! {
    /// Time budget per target, such as 90s, 5m or 1h (default 60s).
    BudgetFlag, {
        #[arg(long, value_name = "DURATION", overrides_with = "budget", value_parser = fuzz_duration)]
        budget: Option<String>,
    }
}

flag_group! {
    /// Jobs each fuzz runner may use.
    JobsFlag, {
        #[arg(
            long,
            value_name = "N",
            overrides_with = "jobs",
            value_parser = clap::value_parser!(u16).range(1..)
        )]
        jobs: Option<u16>,
    }
}

composite_group! {
    FuzzArgs, {
        budget: BudgetFlag,
        jobs: JobsFlag,
    }
}

command_args! {
    Security => 0, BazelTail, {
        output: OutputFlag,
        offline: OfflineFlag,
        frozen: FrozenFlag,
        fail_on: FailOnFlag,
        accept: AcceptArgs,
        verify: VerifyArgs,
        report: ReportFlag,
        here: HereFlag,
        affected: AffectedFlag,
        since: SinceFlag,
        base: BaseFlag,
    };
    License => 1, NoPassthroughTail, {
        output: OutputFlag,
        offline: OfflineFlag,
        frozen: FrozenFlag,
        fail_on: FailOnFlag,
        accept: AcceptArgs,
        report: ReportFlag,
        here: HereFlag,
        affected: AffectedFlag,
        since: SinceFlag,
        base: BaseFlag,
    };
    Lint => 2, BazelTail, {
        output: OutputFlag,
        diff: DiffFlag,
        include_edits: IncludeEditsFlag,
        max_findings: MaxFindingsFlag,
        apply: ApplyFlag,
        unsafe_fixes: UnsafeFlag,
        online: OnlineFlag,
        platforms: PlatformsFlag,
        breaking_against: BreakingAgainstFlag,
        fail_on: FailOnFlag,
        report: ReportFlag,
        here: HereFlag,
        affected: AffectedFlag,
        since: SinceFlag,
        base: BaseFlag,
        lint_scope: LintScopeFlag,
    };
    Typecheck => 3, BazelTail, {
        output: OutputFlag,
        diff: DiffFlag,
        include_edits: IncludeEditsFlag,
        max_findings: MaxFindingsFlag,
        apply: ApplyFlag,
        unsafe_fixes: UnsafeFlag,
        fail_on: FailOnFlag,
        report: ReportFlag,
        here: HereFlag,
        affected: AffectedFlag,
        since: SinceFlag,
        base: BaseFlag,
    };
    Format => 4, BazelTail, {
        output: OutputFlag,
        diff: DiffFlag,
        include_edits: IncludeEditsFlag,
        max_findings: MaxFindingsFlag,
        apply: ApplyFlag,
        unsafe_fixes: UnsafeFlag,
        fail_on: FailOnFlag,
        here: HereFlag,
        affected: AffectedFlag,
        since: SinceFlag,
        base: BaseFlag,
    };
    Generate => 5, BazelTail, {
        output: OutputFlag,
        diff: DiffFlag,
        apply: ApplyFlag,
        here: HereFlag,
        affected: AffectedFlag,
    };
    Build => 6, BazelTail, {
        output: OutputFlag,
        offline: BazelOfflineFlag,
        own: BuildModeArgs,
        timings: TimingsFlag,
        report: ReportFlag,
        here: HereFlag,
        affected: AffectedFlag,
        since: SinceFlag,
        base: BaseFlag,
        plan_only: PlanOnlyFlag,
    };
    Test => 7, BazelTail, {
        output: OutputFlag,
        offline: BazelOfflineFlag,
        own: BuildModeArgs,
        timings: TimingsFlag,
        report: ReportFlag,
        here: HereFlag,
        affected: AffectedFlag,
        since: SinceFlag,
        base: BaseFlag,
        plan_only: PlanOnlyFlag,
    };
    Coverage => 8, BazelTail, {
        output: OutputFlag,
        fail_on: FailOnFlag,
        timings: TimingsFlag,
        report: ReportFlag,
        here: HereFlag,
        affected: AffectedFlag,
        since: SinceFlag,
        base: BaseFlag,
        plan_only: PlanOnlyFlag,
    };
    Bench => 9, BazelTail, {
        output: OutputFlag,
        max_regression: MaxRegressionFlag,
        compare: CompareFlag,
        here: HereFlag,
    };
    Run => 10, AppTail, {
        output: OutputFlag,
        own: BuildModeArgs,
        timings: TimingsFlag,
        bazel_option: BazelOptionFlag,
    };
    Deploy => 11, AppTail, {
        own: BuildModeArgs,
        apply: ApplyFlag,
        affected: AffectedFlag,
        since: SinceFlag,
        base: BaseFlag,
    };
    Check => 12, BazelTail, {
        output: OutputFlag,
        diff: DiffFlag,
        include_edits: IncludeEditsFlag,
        max_findings: MaxFindingsFlag,
        apply: ApplyFlag,
        unsafe_fixes: UnsafeFlag,
        fail_on: FailOnFlag,
        report: ReportFlag,
        here: HereFlag,
        affected: AffectedFlag,
        since: SinceFlag,
        base: BaseFlag,
        plan_only: PlanOnlyFlag,
        coverage: CoverageFlag,
        lint_scope: LintScopeFlag,
    };
    #[expect(clippy::struct_field_names, reason = "the fields are the clap argument ids")]
    Clean => 13, NoScopeTail, {
        output: OutputFlag,
        clean_bazel: CleanBazelFlag,
        expunge: ExpungeFlag,
    };
    Update => 14, NoPassthroughTail, {
        output: OutputFlag,
        fail_on: FailOnFlag,
        offline: OfflineFlag,
        frozen: FrozenFlag,
        apply: ApplyFlag,
        outdated: OutdatedFlag,
        prune: PruneFlag,
        add_missing: AddMissingFlag,
        pr: PrFlag,
        automerge: AutomergeFlag,
        min_age: MinAgeFlag,
        allow_major: AllowMajorFlag,
        max_prs: MaxPrsFlag,
    };
    Sync => 15, BazelTail, { output: OutputFlag, };
    Init => 16, NoPassthroughTail, {
        output: OutputFlag,
        apply: ApplyFlag,
        agents: AgentsFlag,
        ci: CiFlag,
        no_generate: NoGenerateFlag,
        accept_license: AcceptLicenseFlag,
    };
    Upgrade => 17, NoScopeTail, { output: OutputFlag, apply: ApplyFlag, own: ToFlag, };
    Status => 18, NoScopeTail, {
        output: OutputFlag,
        capabilities: CapabilitiesFlag,
        files: FilesFlag,
    };
    Watch => 19, BazelTail, {
        output: OutputFlag,
        diff: DiffFlag,
        include_edits: IncludeEditsFlag,
        max_findings: MaxFindingsFlag,
        apply: ApplyFlag,
        unsafe_fixes: UnsafeFlag,
        fail_on: FailOnFlag,
        report: ReportFlag,
        here: HereFlag,
        affected: AffectedFlag,
        since: SinceFlag,
        base: BaseFlag,
        poll: PollFlag,
        own: BuildModeArgs,
    };
    Completion => 20, NoPassthroughTail, {};
    Docs => 21, BazelTail, {
        output: OutputFlag,
        here: HereFlag,
        own: ServeArgs,
    };
    Worktree => 22, NoPassthroughTail, {
        output: OutputFlag,
        path_only: PathOnlyFlag,
        apply: ApplyFlag,
        create: CreateFlag,
        force: ForceFlag,
        disk: DiskFlag,
        bases: BasesFlag,
        download_age: DownloadAgeFlag,
    };
    Fuzz => 23, NoPassthroughTail, { output: OutputFlag, own: FuzzArgs, here: HereFlag, };
    Config => 24, NoPassthroughTail, { output: OutputFlag, };
    Fetch => 25, BazelTail, {
        output: OutputFlag,
        vendor: VendorFlag,
        own: BuildModeArgs,
        here: HereFlag,
        affected: AffectedFlag,
        since: SinceFlag,
        base: BaseFlag,
    };
    Lock => 26, NoScopeTail, { output: OutputFlag, check: CheckFlag, };
}

fn report_request(raw: &str) -> Result<ReportRequest, dx_error::DxError> {
    match raw.split_once('=') {
        Some((format, destination)) if !format.is_empty() && !destination.is_empty() => {
            Ok(ReportRequest {
                format: format.to_owned(),
                destination: destination.to_owned(),
            })
        }
        _ => Err(dx_error::DxError::usage(format!(
            "want <format>=<destination>, got {raw:?}"
        ))),
    }
}

fn host_key(raw: &str) -> Result<String, dx_error::DxError> {
    let keys = supported_execution_keys();
    if keys.iter().any(|key| key == raw) {
        Ok(raw.to_owned())
    } else {
        Err(dx_error::DxError::usage(format!(
            "unknown host {raw:?}: want {}",
            keys.join("|")
        )))
    }
}

fn non_empty(raw: &str) -> Result<String, dx_error::DxError> {
    if raw.is_empty() {
        Err(dx_error::DxError::usage("want a value".to_owned()))
    } else {
        Ok(raw.to_owned())
    }
}

/// Fuzz seconds.
#[must_use]
#[inline]
pub fn fuzz_seconds(raw: &str) -> Option<u64> {
    let (digits, unit) = raw
        .strip_suffix(['s', 'm', 'h'])
        .map_or((raw, Some('s')), |digits| (digits, raw.chars().last()));
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let count: u64 = digits.parse().ok().filter(|count| *count > 0)?;
    let scale = match unit? {
        'm' => 60,
        'h' => 3600,
        _ => 1,
    };
    let max_seconds = u64::try_from(i32::MAX).ok()?;
    count
        .checked_mul(scale)
        .filter(|seconds| *seconds <= max_seconds)
}

fn fuzz_duration(raw: &str) -> Result<String, dx_error::DxError> {
    match fuzz_seconds(raw) {
        Some(_) => Ok(raw.to_owned()),
        None => Err(dx_error::DxError::usage(format!(
            "want a duration such as 90s, 5m or 1h, got {raw:?}"
        ))),
    }
}

fn usage_of(command: super::command::Command) -> String {
    let usage = command.meta().usage;
    usage.strip_prefix("Usage: ").unwrap_or(usage).to_owned()
}

fn after_help_of(command: super::command::Command) -> String {
    super::help::after_long_help(command)
}

/// Cli command.
#[must_use]
#[inline]
pub fn cli_command() -> clap::Command {
    use clap::CommandFactory as _;
    let cwd = dx_process::current_directory().unwrap_or_else(|_| PathBuf::from("."));
    let start = dx_process::workspace_start(&cwd);
    super::completion::with_scope_completers(Cli::command(), env::args_os().skip(1), &start, &cwd)
}

/// Man page.
#[inline]
///
/// # Errors
///
/// Returns an error when the operation fails.
pub fn man_page() -> io::Result<Vec<u8>> {
    let mut buffer = Vec::new();
    clap_mangen::Man::new(cli_command())
        .section("1")
        .render(&mut buffer)?;
    Ok(buffer)
}

pub(crate) fn value_options() -> &'static BTreeSet<String> {
    static OPTIONS: OnceLock<BTreeSet<String>> = OnceLock::new();
    OPTIONS.get_or_init(|| {
        let mut command = <Cli as clap::CommandFactory>::command();
        command.build();
        let mut options = BTreeSet::new();
        collect_value_options(&command, &mut options);
        options
    })
}

fn collect_value_options(command: &clap::Command, options: &mut BTreeSet<String>) {
    for arg in command.get_arguments().filter(|arg| takes_next_word(arg)) {
        if let Some(short) = arg.get_short() {
            options.extend([format!("-{short}")]);
        }
        if let Some(long) = arg.get_long() {
            options.extend([format!("--{long}")]);
        }
    }
    for sub in command.get_subcommands() {
        collect_value_options(sub, options);
    }
}

fn takes_next_word(arg: &clap::Arg) -> bool {
    !arg.is_require_equals_set()
        && arg.get_action().takes_values()
        && arg
            .get_num_args()
            .is_some_and(|range| range.min_values() >= 1)
}

pub(crate) fn short_flags() -> &'static [char] {
    static SHORTS: OnceLock<Vec<char>> = OnceLock::new();
    SHORTS.get_or_init(|| {
        let mut command = <Cli as clap::CommandFactory>::command();
        command.build();
        let mut letters = Vec::new();
        collect_shorts(&command, &mut letters);
        letters.sort_unstable();
        letters.dedup();
        letters
    })
}

fn collect_shorts(command: &clap::Command, letters: &mut Vec<char>) {
    letters.extend(command.get_arguments().filter_map(clap::Arg::get_short));
    for sub in command.get_subcommands() {
        collect_shorts(sub, letters);
    }
}

pub(crate) fn option_at(word: &str, next: Option<&str>) -> Option<OptionWord> {
    let raw = clap_lex::RawArgs::new([word]);
    let arg = raw.next(&mut raw.cursor())?;
    let (name, value) = if let Some((long, inline)) = arg.to_long() {
        let long_second = long.ok()?;
        let inline_second = inline.map(|text| text.to_string_lossy().into_owned());
        (format!("--{long_second}"), inline_second)
    } else {
        let mut cluster = arg.to_short()?;
        let mut found = None;
        while let Some(letter) = cluster.next_flag() {
            let letter_second = letter.ok()?;
            if !short_flags().contains(&letter_second) {
                return None;
            }
            let name = format!("-{letter_second}");
            if value_options().contains(&name) {
                let raw_rest = cluster.next_value_os().map(|rest| rest.to_string_lossy());
                let rest = raw_rest.map(|text| text.strip_prefix('=').unwrap_or(&text).to_owned());
                found = Some((name, rest));
                break;
            }
        }
        found?
    };
    let used_next = value.is_none()
        && value_options().contains(&name)
        && next.is_some_and(|following| next_is_value(&name, following));
    let resolved = match (value, used_next) {
        (None, true) => next.map(str::to_owned),
        (inline, _) => inline,
    };
    Some(OptionWord {
        name,
        value: resolved,
        used_next,
    })
}

fn next_is_value(name: &str, next: &str) -> bool {
    if next.is_empty() {
        return false;
    }
    if !next.starts_with('-') {
        return true;
    }
    let options = hyphen_value_options();
    let (hyphen, negative) = (&options.0, &options.1);
    hyphen.contains(name)
        || (negative.contains(name) && {
            let raw = clap_lex::RawArgs::new([next]);
            raw.next(&mut raw.cursor())
                .is_some_and(|arg| arg.is_negative_number())
        })
}

fn hyphen_value_options() -> &'static (BTreeSet<String>, BTreeSet<String>) {
    static OPTIONS: OnceLock<(BTreeSet<String>, BTreeSet<String>)> = OnceLock::new();
    OPTIONS.get_or_init(|| {
        let mut command = <Cli as clap::CommandFactory>::command();
        command.build();
        let mut sets = (BTreeSet::new(), BTreeSet::new());
        collect_hyphen_options(&command, &mut sets);
        sets
    })
}

fn collect_hyphen_options(
    command: &clap::Command,
    sets: &mut (BTreeSet<String>, BTreeSet<String>),
) {
    for arg in command.get_arguments().filter(|arg| takes_next_word(arg)) {
        let mut names = Vec::new();
        names.extend(arg.get_short().map(|short| format!("-{short}")));
        names.extend(arg.get_long().map(|long| format!("--{long}")));
        if arg.is_allow_hyphen_values_set() {
            sets.0.extend(names.iter().cloned());
        }
        if arg.is_allow_negative_numbers_set() {
            sets.1.extend(names);
        }
    }
    for sub in command.get_subcommands() {
        collect_hyphen_options(sub, sets);
    }
}

/// Advertised flags.
#[must_use]
#[inline]
pub fn advertised_flags(command: super::command::Command) -> Vec<String> {
    let sub = subcommand_args(command);
    let mut flags = Vec::new();
    for arg in sub.get_arguments() {
        if arg.is_hide_set() {
            continue;
        }
        for name in arg.get_long_and_visible_aliases().into_iter().flatten() {
            flags.push(name.to_owned());
        }
    }
    flags.sort();
    flags.dedup();
    flags
}

/// Accepts long.
#[must_use]
#[inline]
pub fn accepts_long(command: super::command::Command, long: &str) -> bool {
    subcommand_args(command)
        .get_arguments()
        .any(|arg| arg.get_long() == Some(long))
}

/// Advertises passthrough.
#[must_use]
#[inline]
pub fn advertises_passthrough(command: super::command::Command) -> bool {
    subcommand_args(command)
        .get_arguments()
        .any(|arg| arg.is_last_set() && !arg.is_hide_set())
}

pub(crate) fn takes_app_args(command: super::command::Command) -> bool {
    subcommand_args(command).get_arguments().any(|arg| {
        arg.is_last_set()
            && !arg.is_hide_set()
            && arg
                .get_value_names()
                .is_some_and(|names| names.iter().any(|name| name.as_str() == "APP_ARGS"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::parser;
    use clap::error::ErrorKind;
    use core::iter;

    fn tail_parts<T>(
        split: fn(T) -> (Vec<OsString>, Vec<String>),
        words: &[&str],
    ) -> (Vec<String>, Vec<String>)
    where
        T: Args + clap::FromArgMatches,
    {
        let matches = T::augment_args(clap::Command::new("probe"))
            .try_get_matches_from(iter::once("probe").chain(words.iter().copied()))
            .expect("tail words parse");
        let (scopes, trailing) = split(T::from_arg_matches(&matches).expect("tail matches"));
        (
            scopes
                .iter()
                .map(|scope| scope.to_string_lossy().into_owned())
                .collect(),
            trailing,
        )
    }

    #[test]
    fn tails_take_scopes_before_the_dash_dash_and_options_after_it() {
        let expected = (
            vec!["//a".to_owned(), "//b".to_owned()],
            vec!["--x".to_owned(), "y".to_owned()],
        );
        let words = ["//a", "//b", "--", "--x", "y"];
        assert_eq!(tail_parts(BazelTail::split, &words), expected);
        assert_eq!(tail_parts(AppTail::split, &words), expected);
        assert_eq!(tail_parts(NoPassthroughTail::split, &words), expected);
        assert_eq!(tail_parts(NoScopeTail::split, &words), expected);
    }

    fn kind_of(words: &[&str]) -> ErrorKind {
        Cli::try_parse_from(
            iter::once(OsString::from("dx")).chain(words.iter().map(OsString::from)),
        )
        .err()
        .map_or(ErrorKind::UnknownArgument, |error| error.kind())
    }

    #[test]
    fn every_grammar_index_names_its_own_command() {
        use clap::CommandFactory as _;
        let cli = Cli::command();
        for (index, entry) in COMMANDS.iter().enumerate() {
            let command = &entry.command;
            assert_eq!(
                subcommand_args(*command).get_name(),
                command.name(),
                "{command:?} grammar index {index}"
            );
            let sub = cli
                .find_subcommand(command.name())
                .unwrap_or_else(|| panic!("{command:?} has a subcommand"));
            assert_eq!(
                sub.get_about().map(ToString::to_string).as_deref(),
                Some(command.describe()),
                "{command:?} about"
            );
        }
    }

    #[test]
    fn takes_app_args_holds_for_run_and_deploy_only() {
        use super::super::command::Command;
        use clap::ValueEnum as _;
        for command in Command::value_variants() {
            assert_eq!(
                takes_app_args(*command),
                matches!(command, Command::Run | Command::Deploy),
                "{command:?}"
            );
        }
    }

    #[test]
    fn bazel_option_parses_only_under_run() {
        let parses = |words: &[&str]| {
            Cli::try_parse_from(
                iter::once(OsString::from("dx")).chain(words.iter().map(OsString::from)),
            )
            .is_ok()
        };
        assert!(parses(&["run", "--bazel-option=--jobs=4", "//a"]));
        assert!(parses(&["run", "--bazel-option", "--config=ci", "//a"]));
        for command in ["build", "test", "deploy", "watch", "lint"] {
            assert!(!parses(&[command, "--bazel-option=--jobs=4"]), "{command}");
        }
    }

    #[test]
    fn the_grammar_rejects_conflicting_value_types() {
        for words in [
            vec!["build", "--debug", "--release"],
            vec!["build", "--release", "--debug"],
        ] {
            assert_eq!(
                kind_of(&words),
                ErrorKind::ArgumentConflict,
                "words: {words:?}"
            );
        }
        for words in [
            vec!["lint", "--report=sarif"],
            vec!["docs", "--serve", "--port=0"],
            vec!["docs", "--serve", "--port=notanumber"],
            vec!["docs", "--serve", "--host="],
        ] {
            assert_eq!(
                kind_of(&words),
                ErrorKind::ValueValidation,
                "words: {words:?}"
            );
        }
        for words in [
            vec!["build", "--debug"],
            vec!["build", "--release"],
            vec!["lint", "--verbose"],
            vec!["lint", "--report=sarif=out.sarif"],
            vec!["docs", "--serve", "--port=1"],
            vec!["docs", "--serve", "--port=65535"],
            vec!["docs", "--serve", "--host=example.test"],
        ] {
            assert_eq!(
                kind_of(&words),
                ErrorKind::UnknownArgument,
                "words: {words:?}"
            );
            drop(
                Cli::try_parse_from(
                    iter::once(OsString::from("dx")).chain(words.iter().map(OsString::from)),
                )
                .unwrap_or_else(|error| panic!("words: {words:?} must parse: {error}")),
            );
        }
    }

    #[test]
    fn output_modes_follow_the_command_family() {
        let accepts = |words: &[&str]| kind_of(words) == ErrorKind::UnknownArgument;
        for words in [
            vec!["build", "-o", "json"],
            vec!["lint", "--diff"],
            vec!["lint", "-ojson"],
            vec!["security", "--output", "text"],
        ] {
            assert!(accepts(&words), "words: {words:?}");
        }
        for (words, kind) in [
            (vec!["build", "--diff"], ErrorKind::UnknownArgument),
            (vec!["security", "--diff"], ErrorKind::UnknownArgument),
            (
                vec!["completion", "bash", "-o", "json"],
                ErrorKind::UnknownArgument,
            ),
        ] {
            let got = Cli::try_parse_from(
                iter::once(OsString::from("dx")).chain(words.iter().map(OsString::from)),
            );
            assert_eq!(
                got.err().map(|error| error.kind()),
                Some(kind),
                "words: {words:?}"
            );
        }
    }

    #[test]
    fn short_clusters_parse_the_output_value() {
        for words in [
            vec!["lint", "-qojson"],
            vec!["lint", "-vo", "json"],
            vec!["lint", "-qvojson"],
            vec!["lint", "-qo=json"],
        ] {
            let cli = Cli::try_parse_from(
                iter::once(OsString::from("dx")).chain(words.iter().map(OsString::from)),
            )
            .unwrap_or_else(|error| panic!("words: {words:?} must parse: {error}"));
            let (_, flags, _, _) = cli.verb.expect("verb").into_parts();
            assert_eq!(flags.output.as_deref(), Some("json"), "words: {words:?}");
        }
    }

    #[test]
    fn value_options_list_every_value_taking_flag() {
        let mut command = <Cli as clap::CommandFactory>::command();
        command.build();
        let mut stack = vec![&command];
        let mut seen = 0i32;
        while let Some(visiting) = stack.pop() {
            for arg in visiting.get_arguments() {
                let expected = takes_next_word(arg);
                if let Some(letter) = arg.get_short() {
                    seen += 1i32;
                    assert!(
                        short_flags().contains(&letter),
                        "-{letter} is in short_flags"
                    );
                    assert_eq!(
                        value_options().contains(format!("-{letter}").as_str()),
                        expected,
                        "-{letter} in {} must match value_options",
                        visiting.get_name()
                    );
                }
                if let Some(long) = arg.get_long() {
                    assert_eq!(
                        value_options().contains(format!("--{long}").as_str()),
                        expected,
                        "--{long} in {} must match value_options",
                        visiting.get_name()
                    );
                }
            }
            stack.extend(visiting.get_subcommands());
        }
        assert!(seen > 0i32);
        for option in ["--output", "-o", "--workspace", "--bazel-option"] {
            assert!(value_options().contains(option), "{option} takes a value");
        }
        for flag in ["-q", "-v", "--verbose"] {
            assert!(!value_options().contains(flag), "{flag} takes no value");
        }
    }

    #[test]
    fn short_cluster_mirrors_clap() {
        let word = |name: &str, value: Option<&str>, used_next: bool| {
            Some(OptionWord {
                name: name.to_owned(),
                value: value.map(str::to_owned),
                used_next,
            })
        };
        assert_eq!(option_at("-qojson", None), word("-o", Some("json"), false));
        assert_eq!(
            option_at("-vo", Some("json")),
            word("-o", Some("json"), true)
        );
        assert_eq!(option_at("-qvojson", None), word("-o", Some("json"), false));
        assert_eq!(option_at("-qo=json", None), word("-o", Some("json"), false));
        assert_eq!(option_at("-o=", None), word("-o", Some(""), false));
        assert_eq!(
            option_at("-o", Some("text")),
            word("-o", Some("text"), true)
        );
        assert_eq!(option_at("-qo", None), word("-o", None, false));
        assert_eq!(option_at("-qo", Some("--quiet")), word("-o", None, false));
        assert_eq!(option_at("-qo", Some("")), word("-o", None, false));
        assert_eq!(
            option_at("--output", Some("json")),
            word("--output", Some("json"), true)
        );
        assert_eq!(
            option_at("--output=json", Some("json")),
            word("--output", Some("json"), false)
        );
        assert_eq!(
            option_at("--output", Some("--quiet")),
            word("--output", None, false)
        );
        assert_eq!(
            option_at("--bazel-option", Some("--config=ci")),
            word("--bazel-option", Some("--config=ci"), true)
        );
        assert_eq!(
            option_at("--apply", Some("json")),
            word("--apply", None, false)
        );
        assert_eq!(option_at("-q", Some("json")), None);
        assert_eq!(option_at("-q=false", None), None);
        assert_eq!(option_at("-json", None), None);
        assert_eq!(option_at("-qv", Some("json")), None);
        assert_eq!(option_at("-", Some("json")), None);
        assert_eq!(option_at("--", Some("json")), None);
        assert_eq!(option_at("lint", None), None);
    }

    #[test]
    fn early_output_flag_matches_clap() {
        for words in [
            "-qojson",
            "-vo json",
            "-qo=json",
            "--output json",
            "--output=json",
            "-o",
            "--bazel-option --config=ci",
            "-q=false",
        ] {
            let verb = if words.contains("bazel-option") {
                "run"
            } else {
                "lint"
            };
            let mut args = vec!["dx", verb];
            args.extend(words.split(' '));
            let early = parser::early_output_flag(&args[1..]);
            let expected = match Cli::try_parse_from(&args) {
                Ok(cli) => cli.verb.expect("verb").into_parts().1.output,
                Err(_) => None,
            };
            assert_eq!(early, expected, "words: {words}");
        }
    }

    #[test]
    fn the_grammar_rejects_the_prefix_flag_order() {
        for words in [
            vec!["--output=json", "lint"],
            vec!["--workspace", "/repo", "lint"],
            vec!["--quiet", "typecheck"],
            vec!["--verbose", "lint"],
            vec!["-v", "lint"],
        ] {
            assert_eq!(
                kind_of(&words),
                ErrorKind::UnknownArgument,
                "words: {words:?}"
            );
        }
    }

    #[test]
    fn fuzz_seconds_rejects_budgets_the_engines_cannot_use() {
        assert_eq!(fuzz_seconds("90"), Some(90));
        assert_eq!(fuzz_seconds("5m"), Some(300));
        assert_eq!(fuzz_seconds("1h"), Some(3600));
        assert_eq!(fuzz_seconds("2147483647"), Some(0x7FFF_FFFF));
        assert_eq!(fuzz_seconds("2147483648"), None);
        assert_eq!(fuzz_seconds("3000000000"), None);
        assert_eq!(fuzz_seconds("10000000000"), None);
        assert_eq!(fuzz_seconds("35791395m"), None);
        assert_eq!(fuzz_seconds("+5m"), None);
        assert_eq!(fuzz_seconds("+90"), None);
        assert_eq!(fuzz_seconds("-5m"), None);
        assert_eq!(fuzz_seconds("m"), None);
        assert_eq!(fuzz_seconds("0s"), None);
    }

    #[test]
    fn every_command_names_its_own_registry_entry() {
        let root = cli_command();
        for entry in &COMMANDS {
            let built = root
                .get_subcommands()
                .find(|sub| sub.get_name() == entry.name)
                .unwrap_or_else(|| panic!("dx {} is not a subcommand", entry.name));
            assert_eq!(
                built.get_about().map(ToString::to_string).as_deref(),
                Some(entry.describe),
                "dx {} about must come from its registry row",
                entry.name
            );
        }
    }
}
