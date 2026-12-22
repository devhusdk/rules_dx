#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cause {
    Analysis,
    Application,
    Bazel,
    Collection,
    Host,
    Input,
    Operational,
    Query,
    QueryLaunch,
    Report,
    Test,
    ToolUnavailable,
    Unknown,
}

impl Cause {
    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Analysis => "analysis",
            Self::Application => "application",
            Self::Bazel => "bazel",
            Self::Collection => "collection",
            Self::Host => "host",
            Self::Input => "input",
            Self::Operational => "operational",
            Self::Query => "query",
            Self::QueryLaunch => "query_launch",
            Self::Report => "report",
            Self::Test => "test",
            Self::ToolUnavailable => "tool_unavailable",
            Self::Unknown => "unknown",
        }
    }

    #[inline]
    #[must_use]
    pub fn of(code: &str) -> Self {
        ErrorCode::parse(code).map_or(Self::Operational, ErrorCode::cause)
    }
}

struct Entry {
    cause: Cause,
    explanation: &'static str,
    name: &'static str,
    next: &'static str,
    summary: &'static str,
}

macro_rules! error_codes {
    ($($code:ident = $name:literal {
        cause: $cause:ident,
        summary: $summary:literal,
        explanation: $explanation:literal,
        next: $next:literal,
    })+) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum ErrorCode {
            $($code,)+
        }

        impl ErrorCode {
            pub const ALL: &'static [Self] = &[$(Self::$code,)+];

            const fn entry(self) -> Entry {
                match self {
                    $(Self::$code => Entry {
                        cause: Cause::$cause,
                        explanation: $explanation,
                        name: $name,
                        next: concat!("next: ", $next),
                        summary: $summary,
                    },)+
                }
            }
        }
    };
}

error_codes! {
    AmbiguousRunnable = "ambiguous_runnable" {
        cause: Input,
        summary: "More than one executable target owns the file or directory you passed.",
        explanation: "`dx run` runs one target. The scope you passed belongs to several executable targets, and dx does not guess which one you mean. The error lists them.",
        next: "run `dx run <label>` with one of the targets listed above.",
    }
    AnalysisFailed = "analysis_failed" {
        cause: Analysis,
        summary: "Bazel could not analyze the targets, so nothing was built.",
        explanation: "Bazel loads BUILD files and runs rules before it builds. A mistake in a BUILD or .bzl file, a missing dependency or an unknown target stops it here. Bazel's own `ERROR:` line names the file and line.",
        next: "fix the Bazel analysis error above and run the command again.",
    }
    ApplicationFailed = "application_failed" {
        cause: Application,
        summary: "The program that `dx run` started exited with an error.",
        explanation: "The build worked and dx started your program. dx exits with the program's own exit code, or with 128 plus the signal number when a signal stopped it.",
        next: "fix the program error above and run the command again.",
    }
    AuditFailed = "audit_failed" {
        cause: Operational,
        summary: "The security or license audit found a problem or could not finish.",
        explanation: "The lines above name each finding and what stopped the audit. To accept a finding after a review, use `dx security --accept <advisory>` or `dx license --accept <package>` with `--reason` and `--expires`. dx writes the exception to `security.toml` or `license.toml`.",
        next: "fix or accept the findings above and run the command again.",
    }
    BazelFailed = "bazel_failed" {
        cause: Bazel,
        summary: "Bazel exited with an error.",
        explanation: "dx ran Bazel, and Bazel failed. Bazel's own `ERROR:` lines say what went wrong. dx uses this code when it knows no more specific one.",
        next: "fix the Bazel error above and run the command again.",
    }
    BazelSignalled = "bazel_signalled" {
        cause: Unknown,
        summary: "A signal stopped Bazel before it finished.",
        explanation: "Something outside dx stopped the Bazel process: another person or program, the end of a CI job, or the operating system when memory ran out.",
        next: "check that the machine has free memory and run the command again.",
    }
    Cancelled = "cancelled" {
        cause: Operational,
        summary: "A signal, such as Ctrl-C, stopped dx.",
        explanation: "dx stopped the programs it had started and exited with 128 plus the signal number. The results are incomplete.",
        next: "run the command again.",
    }
    ChangedLineBelowMinimum = "changed_line_coverage_below_minimum" {
        cause: Operational,
        summary: "Too few of the lines you added are covered by tests.",
        explanation: "`min_changed_lines` in the `[coverage]` table of `dx.toml` sets the minimum for lines added since the merge base with your base branch. Each `changed_line_uncovered` line names a file and line that no test ran.",
        next: "add tests for the uncovered lines listed above and run the command again.",
    }
    ChangedLineIncomplete = "changed_line_coverage_incomplete" {
        cause: Operational,
        summary: "The coverage data does not cover every source file you changed.",
        explanation: "dx cannot say how many of your added lines are covered, because a changed source file is missing from the coverage data. That happens when no test depends on the file.",
        next: "add a test that depends on the files listed above and run the command again.",
    }
    ChangedLineUnavailable = "changed_line_coverage_unavailable" {
        cause: Operational,
        summary: "dx could not work out which lines you changed.",
        explanation: "`min_changed_lines` compares your work with the merge base of `HEAD` and your base branch. The base branch is `base` in the `[git]` table of `dx.toml`, else the default branch. A shallow clone or a missing base branch hides the merge base.",
        next: "fetch the full Git history (`git fetch --unshallow` in a shallow clone), check `[git] base` in dx.toml and run the command again.",
    }
    CleanFailed = "clean_failed" {
        cause: Operational,
        summary: "dx could not remove its files from the workspace.",
        explanation: "`dx clean` removes the state dx can rebuild, such as the `.dx` directory. A file it may not delete, or one another program holds open, stops it.",
        next: "check that the workspace and .dx are readable and writable and run the command again.",
    }
    CollectionFailed = "collection_failed" {
        cause: Collection,
        summary: "dx could not collect the results of the build.",
        explanation: "Bazel ran, but dx could not read all the files the build made. The results it shows can be missing entries.",
        next: "results are incomplete; run the command again.",
    }
    CommitsUnavailable = "commits_unavailable" {
        cause: Operational,
        summary: "dx could not read the commits it has to check.",
        explanation: "With `commits = \"conventional\"` in the `[check]` table of `dx.toml`, `dx check` reads every commit since the merge base with your base branch. A shallow clone, or a `[git] base` that names no commit, hides them.",
        next: "fetch the full Git history (`git fetch --unshallow` in a shallow clone), check `[git] base` in dx.toml and run the command again.",
    }
    CompletionFailed = "completion_failed" {
        cause: Input,
        summary: "The shell asked dx for completions in a way dx does not know.",
        explanation: "The completion script in your shell calls dx to list commands, flags and targets. A script for another shell or from another dx version can send a request this dx cannot read.",
        next: "install the script again with `dx completion <shell>` and open a new shell.",
    }
    CoverageBelowMinimum = "coverage_below_minimum" {
        cause: Operational,
        summary: "The tests cover fewer lines than the workspace asks for.",
        explanation: "`min` in the `[coverage]` table of `dx.toml` is the lowest line coverage the run accepts, in percent.",
        next: "add tests for the uncovered lines and run the command again.",
    }
    CoverageSourcesIncomplete = "coverage_sources_incomplete" {
        cause: Operational,
        summary: "A production source file is missing from the coverage data.",
        explanation: "Every production source counts towards the minimum in the `[coverage]` table of `dx.toml`. A source that no test depends on has no coverage data, so dx cannot judge the total.",
        next: "add a test that depends on the files listed above and run the command again.",
    }
    DiffFailed = "diff_failed" {
        cause: Operational,
        summary: "dx could not show the difference between a file and its new content.",
        explanation: "dx compares each file on disk with the content a tool wants. A file that changed, disappeared or cannot be read during the run stops the comparison.",
        next: "check that the file named above is readable and run the command again.",
    }
    DiskFull = "disk_full" {
        cause: Host,
        summary: "The disk has no space left.",
        explanation: "Bazel or dx could not write a file. Bazel keeps its outputs and caches outside the workspace, so the full disk can be the one that holds your home directory. `dx worktree prune --apply` removes dx worktrees that nobody uses.",
        next: "free disk space (try `dx worktree prune --apply`) and run the command again.",
    }
    FetchFailed = "fetch_failed" {
        cause: Bazel,
        summary: "Bazel could not download a file the build needs.",
        explanation: "The first build downloads toolchains and dependencies. No network, a proxy, an unknown company certificate or a dead URL stops it. `docs/proxy-and-ca.md` shows how to set up a proxy and a certificate.",
        next: "check the network and proxy settings (HTTPS_PROXY) and run the command again.",
    }
    GenerationFailed = "generation_failed" {
        cause: Operational,
        summary: "A step of `dx generate` failed.",
        explanation: "`dx generate` runs one step per kind of generated file. The error names the step that failed.",
        next: "fix the error above and run `dx generate` again.",
    }
    InternalError = "internal_error" {
        cause: Operational,
        summary: "dx hit a bug in itself and stopped.",
        explanation: "This is a fault in dx, not in your workspace. The message names the place in the dx source.",
        next: "run `dx version` and report the bug with its output and the error above.",
    }
    InvalidArguments = "invalid_arguments" {
        cause: Input,
        summary: "dx does not accept the command line.",
        explanation: "A command, flag or value is unknown, missing, or does not go together with another one. The message names it. dx changed nothing.",
        next: "run the command with `--help` to see what it accepts.",
    }
    InvalidBep = "invalid_bep" {
        cause: Collection,
        summary: "dx could not understand the build events Bazel wrote.",
        explanation: "Bazel reports its progress to dx in a file of build events. An event dx cannot read usually means that Bazel stopped halfway through the file.",
        next: "results are incomplete; run the command again.",
    }
    InvalidConfig = "invalid_config" {
        cause: Operational,
        summary: "A configuration file has a mistake in it.",
        explanation: "dx reads `dx.toml`, `MODULE.bazel` and the manifests and lock files they name. The message names the file and the value dx cannot use.",
        next: "fix the configuration named above and run the command again.",
    }
    InvalidResult = "invalid_result" {
        cause: Collection,
        summary: "A result does not have the shape dx expects.",
        explanation: "dx checks each result before it shows or saves it. A tool wrote a result that is broken or cut off, so dx left it out.",
        next: "results are incomplete; run the command again.",
    }
    InvalidScope = "invalid_scope" {
        cause: Input,
        summary: "dx cannot use the target or path you passed.",
        explanation: "A scope is a label such as `//app:server`, a pattern such as `//app/...`, or a file or directory in the workspace. The message says why this one does not work.",
        next: "check the target or path scope and run the command again.",
    }
    LaunchFailed = "launch_failed" {
        cause: ToolUnavailable,
        summary: "dx could not start Bazel.",
        explanation: "dx runs the program named `bazel` on your PATH. Bazelisk is a small launcher that downloads the Bazel version the workspace asks for.",
        next: "install Bazelisk as `bazel` and put it on PATH.",
    }
    LockFailed = "lock_failed" {
        cause: Operational,
        summary: "Bazel could not check or update `MODULE.bazel.lock`.",
        explanation: "`dx lock` runs `bazel mod deps`. A failed download, a registry out of reach or a mistake in `MODULE.bazel` stops it.",
        next: "fix the Bazel error above and run `dx lock` again.",
    }
    LockMissing = "lock_missing" {
        cause: Operational,
        summary: "The workspace has no `MODULE.bazel.lock`.",
        explanation: "`MODULE.bazel.lock` records which versions of your Bazel modules the build uses. Commit it, so every machine uses the same ones.",
        next: "run `dx lock` and commit MODULE.bazel.lock.",
    }
    LockStale = "lock_stale" {
        cause: Operational,
        summary: "`MODULE.bazel.lock` does not match `MODULE.bazel`.",
        explanation: "The lock file goes stale when `MODULE.bazel` changes. `dx lock --check` only checks. `dx lock` updates the file.",
        next: "run `dx lock` and commit MODULE.bazel.lock.",
    }
    LockfileDrift = "lockfile_drift" {
        cause: Bazel,
        summary: "The build stopped because `MODULE.bazel.lock` is out of date.",
        explanation: "The build may not change the lock file, and `MODULE.bazel` asks for something the lock file does not hold.",
        next: "run `dx lock` and run the command again.",
    }
    ManagedCommitFailed = "managed_commit_failed" {
        cause: Operational,
        summary: "dx could not save the environment it built.",
        explanation: "`dx sync` builds your development environment and then puts it in the `.dx` directory in one step. The last step failed, so the old environment stays in place.",
        next: "run `dx sync` again; if it still fails, check that .dx is writable.",
    }
    ModuleNotFound = "module_not_found" {
        cause: Bazel,
        summary: "A Bazel module is not in any configured registry.",
        explanation: "`MODULE.bazel` asks for a module or version that no registry has. A typo, a version that was never released or a missing `--registry` flag is the usual reason.",
        next: "check the module's name and version in MODULE.bazel and the --registry settings, then run the command again.",
    }
    NoCapability = "no_capability" {
        cause: Operational,
        summary: "The target has nothing for dx to sync.",
        explanation: "`dx sync` needs a target that provides a development environment or generated code. The scope you passed has neither.",
        next: "pick a target that has a dx environment or codegen and run the command again.",
    }
    NoCoverageCollector = "no_coverage_collector" {
        cause: Operational,
        summary: "A test uses a language that dx cannot measure coverage for.",
        explanation: "The rules for this test's language collect no coverage data. dx fails instead of leaving the test out of the total without a word.",
        next: "leave the tests named above out of the scope and run the command again.",
    }
    NoOwner = "no_owner" {
        cause: Input,
        summary: "No Bazel target lists the file you passed.",
        explanation: "dx turns a file into the targets that have it in `srcs`. A new file has no target until you add it to one. `dx generate --apply` does that for the languages it knows.",
        next: "check the target or path scope and run the command again.",
    }
    NoRunnable = "no_runnable" {
        cause: Input,
        summary: "No executable target owns the file or directory you passed.",
        explanation: "`dx run` needs a target that makes a program, such as a binary rule. A library does not count.",
        next: "run `dx run <label>` with the label of an executable target.",
    }
    NoTests = "no_tests" {
        cause: Input,
        summary: "No test belongs to the scope you passed.",
        explanation: "For a file, dx runs the tests that depend on it. For a pattern, it runs the tests the pattern matches. There are none, so nothing ran.",
        next: "check the target or path scope and run the command again.",
    }
    NoToolchain = "no_toolchain" {
        cause: Bazel,
        summary: "Bazel has no compiler or tool for the platform you build for.",
        explanation: "Each language needs a toolchain that fits both your machine and the target platform. A target can also say that it does not work on this platform.",
        next: "run `dx status` to see the toolchains and platforms dx pins, then run the command again.",
    }
    NotConverged = "not_converged" {
        cause: Operational,
        summary: "Two tools keep undoing each other's changes to a file.",
        explanation: "dx runs formatters and fixers again until the file stops changing. This one never did, so its result is not complete.",
        next: "fix the conflicting tool configuration and run the command again.",
    }
    NotDeployable = "not_deployable" {
        cause: Input,
        summary: "The target cannot be deployed.",
        explanation: "`dx deploy` takes one deployment target or one executable target. The target you passed is neither.",
        next: "run `dx deploy <label>` with a deployment target or an executable.",
    }
    PathTooLong = "path_too_long" {
        cause: Host,
        summary: "A file path is longer than Windows allows.",
        explanation: "Bazel puts its outputs in a deep directory tree, and many Windows programs stop at 260 characters. A short output root leaves more room.",
        next: "add `startup --output_user_root=C:/b` to .bazelrc and run the command again.",
    }
    QueryFailed = "query_failed" {
        cause: Query,
        summary: "Bazel could not look up the targets for your scope.",
        explanation: "dx asks Bazel which targets a scope means before it builds. A mistake in a BUILD file, or a target that does not exist, stops the question.",
        next: "check the scope in the query error above and run the command again.",
    }
    QueryLaunchFailed = "query_launch_failed" {
        cause: QueryLaunch,
        summary: "dx could not start Bazel to look up your targets.",
        explanation: "dx runs the program named `bazel` on your PATH to find the targets for a scope. Bazelisk is a small launcher that downloads the Bazel version the workspace asks for.",
        next: "install Bazelisk as `bazel` and put it on PATH.",
    }
    ReportFailed = "report_failed" {
        cause: Report,
        summary: "dx could not write a report you asked for.",
        explanation: "The path after `--report` is a directory, sits in a directory that does not exist, or is not writable.",
        next: "make the report destination writable and run the command again.",
    }
    ServerCrashed = "server_crashed" {
        cause: Host,
        summary: "The Bazel server stopped in the middle of the build.",
        explanation: "Bazel runs a server in the background. It crashed, or something ended it. The next command starts a new one.",
        next: "the Bazel server crashed; run the command again.",
    }
    ServerOutOfMemory = "server_out_of_memory" {
        cause: Host,
        summary: "The Bazel server ran out of memory.",
        explanation: "Bazel keeps the whole build graph in memory. A large scope such as `//...` can need more than its Java heap holds.",
        next: "the Bazel server ran out of its heap; narrow the scope (one package instead of `//...`) and run the command again, or free memory.",
    }
    StaleGenerated = "stale_generated" {
        cause: Bazel,
        summary: "The BUILD files do not match the source files.",
        explanation: "A package has no BUILD file, or a source uses something its target does not declare. That is common after you add a file or an import.",
        next: "run `dx generate --apply` and run the command again.",
    }
    TestsFailed = "tests_failed" {
        cause: Test,
        summary: "One or more tests failed.",
        explanation: "The build worked and the tests ran. dx lists each failed test with the path of its log.",
        next: "fix the failed tests listed above and run the command again.",
    }
    UnreadableBep = "unreadable_bep" {
        cause: Collection,
        summary: "dx could not read the build events Bazel wrote.",
        explanation: "Bazel reports its progress to dx in a file of build events. The file is missing or cannot be read, often because Bazel stopped before it wrote one.",
        next: "results are incomplete; run the command again.",
    }
    UnreadableWorkingDirectory = "unreadable_working_directory" {
        cause: Input,
        summary: "dx cannot read the directory you started it in.",
        explanation: "The directory was removed or replaced while your shell was in it, or you may not read it.",
        next: "change to a directory that exists and run the command again.",
    }
    UnresolvedWorkspace = "unresolved_workspace" {
        cause: Input,
        summary: "dx found no Bazel workspace here.",
        explanation: "dx looks for `MODULE.bazel` in the current directory and the directories above it. `--workspace <dir>` names a workspace somewhere else.",
        next: "run the command inside a Bazel workspace, pass `--workspace <dir>`, or start one with `dx init`.",
    }
    UnsupportedPlatform = "unsupported_platform" {
        cause: ToolUnavailable,
        summary: "dx does not run on this machine.",
        explanation: "dx works on a fixed set of operating systems and processors. The message names yours and what dx supports.",
        next: "run dx on a supported platform.",
    }
    UnwritableProfileDir = "unwritable_profile_dir" {
        cause: Operational,
        summary: "dx cannot write to its profile directory.",
        explanation: "dx saves a timing profile of each build there. `DX_PROFILE_DIR` names the directory.",
        next: "set DX_PROFILE_DIR to a directory you can write to and run the command again.",
    }
    UnwritableTemporaryDirectory = "unwritable_temporary_directory" {
        cause: Operational,
        summary: "dx cannot write to the temporary directory.",
        explanation: "Each run keeps short-lived files in a directory of its own below the system's temporary directory. `TMPDIR` names it, or `TMP` or `TEMP` on Windows.",
        next: "set TMPDIR (TMP or TEMP on Windows) to a directory you can write to and run the command again.",
    }
    VerificationFailed = "verification_failed" {
        cause: Operational,
        summary: "A phase still fails after dx applied its changes.",
        explanation: "With `--apply`, dx changes the files and then runs each phase again to check them. What it could not fix is listed above.",
        next: "fix the findings above by hand and run the command again.",
    }
}

impl ErrorCode {
    #[inline]
    #[must_use]
    pub const fn cause(self) -> Cause {
        self.entry().cause
    }

    #[inline]
    #[must_use]
    pub const fn explanation(self) -> &'static str {
        self.entry().explanation
    }

    #[inline]
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.entry().name
    }

    #[inline]
    #[must_use]
    pub const fn next(self) -> &'static str {
        self.entry().next
    }

    #[inline]
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|code| code.name() == name)
    }

    #[inline]
    #[must_use]
    pub const fn summary(self) -> &'static str {
        self.entry().summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_leads_back_to_its_own_code() {
        for &code in ErrorCode::ALL {
            assert_eq!(ErrorCode::parse(code.name()), Some(code));
        }
        assert_eq!(ErrorCode::parse("no_such_code"), None);
    }

    #[test]
    fn a_next_step_never_sends_the_reader_to_a_command_that_loses_work() {
        for &code in ErrorCode::ALL {
            let next = code.next();
            for banned in [
                "dry-run",
                "dx bazel",
                "dx verify",
                "rerun",
                "hooks",
                "setup",
                "clean",
                "reset",
            ] {
                assert!(!next.contains(banned), "{next}");
            }
        }
    }
}
