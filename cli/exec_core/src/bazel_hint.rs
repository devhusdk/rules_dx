use dx_bep::{FailureEvidence, LoadError, SourcePlace};
use dx_error::code::ErrorCode;
use dx_error::{Location, docs_url};
use dx_module_bazel::RULES_DX;
use dx_plan::resolve::no_targets;
use dx_process::bazel_place::{entry_around, error_around, first_error, place, toplevel_call};
use dx_process_core::bazel_errors;
use dx_process_core::bazel_prints::event_text;
use dx_tool_sys::text::strip_ansi;
use dx_worktree::bazelisk::release_pin;
use std::path::Path;

const NO_TOOLCHAIN: &str = "No matching toolchains found for target platform ";
const IN_TRANSITION: &str = "Errors encountered while applying Starlark transition";
const PROXY_DOCS: &str = docs_url!("proxy-and-ca");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    pub code: ErrorCode,
    pub location: Option<Location>,
    pub next: String,
    pub unmatched: Option<String>,
}

impl Hint {
    const fn new(code: ErrorCode, location: Option<Location>, next: String) -> Self {
        Self {
            code,
            location,
            next,
            unmatched: None,
        }
    }
}

struct Printed<'run> {
    errors: &'run [LoadError],
    stderr: &'run str,
    workspace: &'run Path,
}

impl Printed<'_> {
    fn place_of(&self, sign: impl Fn(&str) -> bool) -> Option<Location> {
        let line = self.stderr.lines().position(sign)?;
        error_around(self.stderr, line, self.workspace)
    }

    fn call_or_fetch(&self, line: usize) -> Option<Location> {
        let printed = entry_around(self.stderr, line)?;
        let entry = strip_ansi(&printed);
        entry
            .split_once("fetch of repository '")
            .and_then(|(_, after)| after.split_once('\''))
            .and_then(|(repository, _)| {
                let missing = format!("no such package '@@{repository}//");
                self.errors
                    .iter()
                    .filter(|error| error.message.contains(&missing))
                    .find_map(|error| error.location.as_ref())
            })
            .map(|at| self.source(at))
            .or_else(|| first_error(&entry, self.workspace))
    }

    fn transition(&self, call: usize) -> Option<Location> {
        let mut places = self
            .stderr
            .lines()
            .enumerate()
            .filter(|(_, line)| line.contains(IN_TRANSITION));
        let (at, _) = places.next()?;
        let failures = self.stderr.lines().take(at).filter(|line| is_error(line));
        (places.next().is_none() && call < at && failures.count() == 1)
            .then(|| error_around(self.stderr, at, self.workspace))?
    }

    fn load_error(&self, error: &LoadError, same: impl Fn(&str) -> bool) -> Option<Location> {
        let mut others = self.errors.iter().filter(|other| same(&other.message));
        let located = error
            .location
            .as_ref()
            .or_else(|| others.find_map(|other| other.location.as_ref()));
        if let Some(at) = located {
            return Some(self.source(at));
        }
        let mut lines = self.stderr.lines().enumerate();
        lines.find_map(|(at, line)| {
            same(line).then(|| error_around(self.stderr, at, self.workspace))?
        })
    }

    fn source(&self, at: &SourcePlace) -> Location {
        let line = usize::try_from(at.line).unwrap_or_default();
        place(&at.file, line, self.workspace)
    }
}

fn is_error(line: &str) -> bool {
    event_text(line).starts_with("ERROR: ")
}

fn has_any(line: &str, signs: &[&str]) -> bool {
    signs.iter().any(|sign| line.contains(sign))
}

fn classify(stderr: &str, evidence: &FailureEvidence, workspace: &Path) -> Option<Hint> {
    let errors = load_errors(stderr, evidence);
    let printed = &Printed {
        errors: &errors,
        stderr,
        workspace,
    };
    let built = format!("{}{stderr}", evidence.action_output);
    shm_full(printed)
        .or_else(|| path_too_long(printed))
        .or_else(|| bazel_not_downloaded(printed))
        .or_else(|| untrusted_certificate(printed))
        .or_else(|| module_not_found(printed))
        .or_else(|| failed_call(printed))
        .or_else(|| lockfile_drift(printed))
        .or_else(|| no_toolchain(printed, evidence))
        .or_else(|| unknown_label(&errors))
        .or_else(|| stale_generated(printed, &errors, &built))
        .or_else(|| swift_strict(&built))
        .or_else(|| warnings_as_errors(&built))
        .or_else(|| fetch_failed(printed))
}

#[inline]
#[must_use]
pub fn recorded() -> Option<Hint> {
    use dx_process::stderr_tail;
    explain(
        &stderr_tail::last_bazel_stderr(),
        &stderr_tail::last_bazel_evidence(),
        &stderr_tail::last_bazel_cwd(),
    )
}

pub(crate) fn recorded_as(code: ErrorCode) -> Option<Hint> {
    recorded().filter(|hint| hint.code == code)
}

fn explain(stderr: &str, evidence: &FailureEvidence, workspace: &Path) -> Option<Hint> {
    no_package(stderr, workspace)
        .or_else(|| classify(stderr, evidence, workspace))
        .or_else(|| other_bazel(stderr, workspace))
}

fn other_bazel(stderr: &str, workspace: &Path) -> Option<Hint> {
    const SERVER: &str = "Starting local Bazel server (";
    let printed = strip_ansi(stderr);
    let ran = printed
        .lines()
        .find_map(|line| line.split_once(SERVER)?.1.split_once(')'))?
        .0;
    let pin = release_pin(workspace)?;
    (!pin.accepts(ran)).then(|| Hint::new(
        ErrorCode::BazelFailed,
        first_error(stderr, workspace),
        format!(
            "next: Bazel {ran} ran, but the workspace pins Bazel {pin}; put Bazelisk on PATH as `bazel`, then run the command again."
        ),
    ))
}

fn load_errors(stderr: &str, evidence: &FailureEvidence) -> Vec<LoadError> {
    if !evidence.load_errors.is_empty() {
        return evidence.load_errors.clone();
    }
    stderr
        .lines()
        .map(|line| printed_error(&event_text(line)))
        .collect()
}

fn printed_error(line: &str) -> LoadError {
    let asked = bazel_errors::asked_missing_target(line);
    LoadError {
        command_line: asked.is_some(),
        location: None,
        message: asked.unwrap_or(line).to_owned(),
    }
}

fn no_package(stderr: &str, workspace: &Path) -> Option<Hint> {
    let error = no_targets(stderr, workspace)?;
    Some(Hint::new(
        ErrorCode::InvalidScope,
        None,
        format!(
            "next: name a folder that holds a Bazel package, then run the command again: {error}"
        ),
    ))
}

#[inline]
#[must_use]
pub fn refine(generic: ErrorCode) -> ErrorCode {
    recorded().map_or(generic, |hint| hint.code)
}

pub(crate) fn starlark_fail(stderr: &str) -> Option<Hint> {
    let lines = stderr.lines().collect::<Vec<_>>();
    let call = fail_line(&lines)?;
    let next = lines
        .get(..call)
        .and_then(failing_place)
        .map_or_else(
            || ErrorCode::StarlarkFail.next().to_owned(),
            |place| {
                format!(
                    "next: fix what the `Error:` line above says, starting at {place}, and run the command again."
                )
            },
        );
    Some(Hint::new(ErrorCode::StarlarkFail, None, next))
}

fn fail_line(lines: &[&str]) -> Option<usize> {
    lines.windows(2).position(
        |pair| matches!(pair, [call, error] if calls_fail(call) && error.starts_with("Error: ")),
    )
}

fn failed_call(printed: &Printed<'_>) -> Option<Hint> {
    let line = fail_line(&printed.stderr.lines().collect::<Vec<_>>())?;
    let hint = starlark_fail(printed.stderr)?;
    Some(Hint {
        location: printed
            .call_or_fetch(line)
            .or_else(|| printed.transition(line)),
        ..hint
    })
}

fn calls_fail(line: &str) -> bool {
    line.strip_prefix("\t\t").is_some_and(|source| {
        source
            .split_inclusive('(')
            .filter_map(|part| part.strip_suffix("fail("))
            .any(|before| {
                !before.ends_with(|ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '.'))
            })
    })
}

fn failing_place(lines: &[&str]) -> Option<String> {
    let trace = lines
        .iter()
        .rposition(|line| line.ends_with("Traceback (most recent call last):"))?;
    let (before, calls) = lines.split_at(trace + 1);
    let own_entry = before.last().is_some_and(|line| is_error(line));
    before
        .iter()
        .nth_back(1)
        .filter(|_| !own_entry)
        .and_then(|line| rule_place(line))
        .or_else(|| {
            let line = calls.first()?;
            toplevel_place(line)
        })
}

fn rule_place(line: &str) -> Option<String> {
    let (place, rule) = line.split_once("ERROR: ")?.1.split_once(": in ")?;
    rule.contains(" rule ").then(|| event_text(place))
}

fn toplevel_place(line: &str) -> Option<String> {
    let (file, at) = toplevel_call(line)?;
    Some(format!("{file}:{}", at.replace(", column ", ":")))
}

fn lockfile_drift(printed: &Printed<'_>) -> Option<Hint> {
    const SIGNS: &[&str] = &[
        "lockfile_mode=error",
        "MODULE.bazel.lock is no longer up-to-date",
    ];
    let stderr = printed.stderr;
    let drifted =
        has_any(stderr, SIGNS) || (stderr.contains("lockfile") && stderr.contains("out of date"));
    drifted.then(|| Hint::new(
        ErrorCode::LockfileDrift,
        printed.place_of(|line| has_any(line, SIGNS)),
        "next: MODULE.bazel.lock is out of date; run `dx update --apply` (or `bazel mod deps --lockfile_mode=update`) and run the command again.".to_owned(),
    ))
}

fn module_not_found(printed: &Printed<'_>) -> Option<Hint> {
    let sign = |line: &str| line.contains("not found in registries");
    let line = printed.stderr.lines().find(|line| sign(line))?;
    let before = line.split(": module ").nth(1)?.split(" not found").next()?;
    let (name, version) = before.split_once('@').unwrap_or((before, ""));
    let module = if version.is_empty() {
        name.to_owned()
    } else {
        format!("{name} {version}")
    };
    let checkout = if name == RULES_DX {
        format!(
            "; rules_dx is not in the Bazel Central Registry, so run `dx init --apply` to add the release's archive_override, or, for an unpublished version, get a rules_dx checkout and add `local_path_override(module_name = \"{RULES_DX}\", path = \"<the checkout>\")` to MODULE.bazel"
        )
    } else {
        String::new()
    };
    Some(Hint::new(
        ErrorCode::ModuleNotFound,
        printed.place_of(sign),
        format!(
            "next: module {module} is not in the configured registries; check its name and version in MODULE.bazel and the --registry settings{checkout}, then run the command again."
        ),
    ))
}

fn unknown_label(errors: &[LoadError]) -> Option<Hint> {
    let label = errors
        .iter()
        .filter(|error| error.command_line)
        .find_map(|error| bazel_errors::missing_target(&error.message))?;
    Some(Hint::new(
        ErrorCode::InvalidScope,
        None,
        format!(
            "next: {label} names no target; check the label, which `bazel query <package>:all` lists, and run the command again."
        ),
    ))
}

fn stale_generated(printed: &Printed<'_>, errors: &[LoadError], built: &str) -> Option<Hint> {
    missing_package(printed, errors).or_else(|| missing_dependency(printed, errors, built))
}

fn missing_package(printed: &Printed<'_>, errors: &[LoadError]) -> Option<Hint> {
    let error = errors.iter().find(|error| {
        error.message.contains("no such package")
            && (error.message.contains("BUILD file not found") || error.message.contains(".dx/"))
    })?;
    let named = bazel_errors::missing_package(&error.message);
    let package = named.unwrap_or("a generated label");
    Some(Hint::new(
        ErrorCode::StaleGenerated,
        printed.load_error(error, |line| {
            named.is_some() && bazel_errors::missing_package(line) == named
        }),
        format!(
            "next: package {package} has no BUILD file, so generated files are missing or stale; run `dx generate --apply` and run the command again."
        ),
    ))
}

fn missing_dependency(printed: &Printed<'_>, errors: &[LoadError], built: &str) -> Option<Hint> {
    let undeclared = |line: &str| {
        has_any(
            line,
            &["undeclared inclusion(s) in rule", "[strict] Using type"],
        )
    };
    let missing = errors
        .iter()
        .find(|error| error.message.contains("no such target"));
    let (named, location) = if let Some(error) = missing {
        let named = bazel_errors::missing_target(&error.message);
        let same = |line: &str| named.is_some() && bazel_errors::missing_target(line) == named;
        (named, printed.load_error(error, same))
    } else if built.lines().any(undeclared) {
        (None, printed.place_of(undeclared))
    } else {
        return None;
    };
    let subject = named.unwrap_or("a dependency");
    Some(Hint::new(
        ErrorCode::StaleGenerated,
        location,
        format!(
            "next: {subject} is not a declared dependency, so the BUILD files are probably stale after a new import or include; run `dx generate --apply` and run the command again."
        ),
    ))
}

pub(crate) fn name_toolchain(message: &str, hint: Option<&Hint>) -> String {
    hint.and_then(|hint| hint.unmatched.as_deref()).map_or_else(
        || message.to_owned(),
        |subject| format!("no matching toolchain for {subject}; {message}"),
    )
}

fn unmatched(
    printed: &Printed<'_>,
    evidence: &FailureEvidence,
) -> Option<(String, Option<Location>)> {
    if let Some(toolchain) = missing_toolchain(printed.stderr) {
        return Some((
            toolchain,
            printed.place_of(|line| line.contains(NO_TOOLCHAIN)),
        ));
    }
    let incompatible = evidence
        .incompatible_target
        .clone()
        .or_else(|| incompatible_target(printed.stderr));
    if let Some(target) = incompatible {
        return Some((target, None));
    }
    let toolchain = evidence.unmatched_toolchain.clone()?;
    let location = evidence.location.as_ref().map(|at| printed.source(at));
    Some((toolchain, location))
}

fn no_toolchain(printed: &Printed<'_>, evidence: &FailureEvidence) -> Option<Hint> {
    let (subject, location) = unmatched(printed, evidence)?;
    Some(Hint {
        code: ErrorCode::NoToolchain,
        location,
        next: format!(
            "next: no matching toolchain for {subject}; run `dx status --all` to see the toolchains and platforms dx pins, then run the command again."
        ),
        unmatched: Some(subject),
    })
}

fn missing_toolchain(stderr: &str) -> Option<String> {
    let mut lines = stderr.lines();
    let platform = lines.find_map(|line| {
        let (_, platform) = line.split_once(NO_TOOLCHAIN)?;
        Some(platform.trim_end().trim_end_matches(':'))
    })?;
    let toolchain = lines.next()?.split_whitespace().next()?;
    Some(format!(
        "{} on platform {platform}",
        toolchain.trim_end_matches(':')
    ))
}

fn incompatible_target(stderr: &str) -> Option<String> {
    stderr.lines().find_map(|line| {
        let (before, _) = line.split_once(" is incompatible and cannot be built")?;
        before.split_whitespace().next_back().map(str::to_owned)
    })
}

fn shm_full(printed: &Printed<'_>) -> Option<Hint> {
    const FULL: &str = "No space left on device";
    const SHM: &str = "/dev/shm";
    let stderr = printed.stderr;
    (stderr.contains(FULL) && stderr.contains(SHM)).then(|| Hint::new(
        ErrorCode::DiskFull,
        printed.place_of(|line| line.contains(FULL) && line.contains(SHM)),
        "next: /dev/shm is full; free it or pass `-- --sandbox_base=` to use the output base instead, then run the command again.".to_owned(),
    ))
}

fn path_too_long(printed: &Printed<'_>) -> Option<Hint> {
    const SIGNS: &[&str] = &[
        "The filename or extension is too long",
        "The file name is too long",
        "exceeds MAX_PATH",
    ];
    has_any(printed.stderr, SIGNS).then(|| Hint::new(
        ErrorCode::PathTooLong,
        printed.place_of(|line| has_any(line, SIGNS)),
        concat!(
            "next: a Windows path is too long; add `startup --output_user_root=C:/b` to .bazelrc for a short output root (see ",
            docs_url!("cli/commands/windows"),
            "), then run the command again."
        )
        .to_owned(),
    ))
}

fn swift_strict(stderr: &str) -> Option<Hint> {
    const SIGNS: &[&str] = &[
        "[#DeprecatedDeclaration]: <",
        "[#ExistentialAny]: <",
        "[#ExplicitSendable]: <",
        "[#MutableGlobalVariable]: <",
        "[#NoUsage]: <",
        "[#SendingClosureRisksDataRace]: <",
        "[#SendingRisksDataRace]: <",
        "[#StrictMemorySafety]: <",
        "[#VariableNeverMutated]: <",
        "because its parameter uses an internal type",
        "due to missing import of defining module",
    ];
    let stderr = strip_ansi(stderr);
    has_any(&stderr, SIGNS).then(|| Hint::new(
        ErrorCode::WarningsAsErrors,
        None,
        "next: fix the Swift errors above; to accept one warning, add `@diagnose(Group, as: ignored, reason: \"...\")` to its declaration, where Group is the name after `#`; an error that `@diagnose` does not silence needs a code change, or `features = [\"-swift.enable_v6\"]` and `warnings_as_errors = False` on its target; then run the command again.".to_owned(),
    ))
}

fn warnings_as_errors(stderr: &str) -> Option<Hint> {
    const SIGNS: &[&str] = &[
        "[-Werror",
        ", Werror=",
        ", -Werror=",
        "-Werror specified",
        "error C2220",
        "implied by `-D warnings`",
        "Error (warning ",
        "incurred under -Werror",
        "using the --warnings-as-errors option",
        "compile: warnings being treated as errors",
    ];
    let stderr = strip_ansi(stderr);
    let check = error_prone_check(&stderr);
    if check.is_none() && !has_any(&stderr, SIGNS) {
        return None;
    }
    let one_check = check.map_or_else(String::new, |name| {
        format!(" turn off one check of a target with `javacopts = [\"-Xep:{name}:OFF\"]`; or")
    });
    Some(Hint::new(
        ErrorCode::WarningsAsErrors,
        None,
        format!(
            "next: fix the compiler warnings above; or{one_check} allow warnings for one target with `warnings_as_errors = False` in its BUILD file; then run the command again."
        ),
    ))
}

fn error_prone_check(stderr: &str) -> Option<&str> {
    stderr.lines().find_map(|line| {
        let name = line
            .split_once(".java:")?
            .1
            .split_once(": error: [")?
            .1
            .split_once(']')?
            .0;
        stderr
            .contains(&format!("errorprone.info/bugpattern/{name})"))
            .then_some(name)
    })
}

fn is_warning(line: &str) -> bool {
    event_text(line).starts_with("WARNING: ")
}

fn untrusted_certificate(printed: &Printed<'_>) -> Option<Hint> {
    const SIGNS: &[&str] = &[
        "PKIX path building failed",
        "SSLHandshakeException",
        "unable to find valid certification path",
    ];
    let (named, location) = failed_download(printed, SIGNS)?;
    Some(Hint::new(
        ErrorCode::FetchFailed,
        location,
        format!(
            "next: Bazel does not trust the certificate for {named}; add your company CA to Bazel's Java trust store as {PROXY_DOCS} shows, then run the command again."
        ),
    ))
}

fn fetch_failed(printed: &Printed<'_>) -> Option<Hint> {
    const SIGNS: &[&str] = &[
        "UnknownHostException",
        "Unable to tunnel through proxy",
        "Connection refused",
        "Connect timed out",
        "Error downloading",
        "403 Forbidden",
        "404 Not Found",
        "GET returned 40",
    ];
    let (named, location) = failed_download(printed, SIGNS)?;
    Some(Hint::new(
        ErrorCode::FetchFailed,
        location,
        format!(
            "next: Bazel could not fetch {named}; check the network and proxy settings (HTTPS_PROXY) and the URL, or point at a populated cache with `--repository_cache`, then run the command again."
        ),
    ))
}

fn bazel_not_downloaded(printed: &Printed<'_>) -> Option<Hint> {
    let (named, location) = failed_download(printed, &["could not download Bazel"])?;
    Some(Hint::new(
        ErrorCode::FetchFailed,
        location,
        format!(
            "next: Bazel itself could not be downloaded from {named}; check the network, the proxy settings (HTTPS_PROXY) and your company CA as {PROXY_DOCS} shows, then run the command again."
        ),
    ))
}

fn failed_download(printed: &Printed<'_>, signs: &[&str]) -> Option<(String, Option<Location>)> {
    let failed = || {
        printed
            .stderr
            .lines()
            .enumerate()
            .filter(|(_, line)| !is_warning(line) && has_any(line, signs))
    };
    let (line, named) = failed()
        .find_map(|(at, line)| Some((at, first_url(line)?)))
        .or_else(|| Some((failed().next()?.0, "a download")))?;
    let location = printed.call_or_fetch(line);
    Some((named.to_owned(), location))
}

fn first_url(line: &str) -> Option<&str> {
    line.split(|ch: char| {
        ch.is_whitespace() || matches!(ch, '[' | ']' | '(' | ')' | '\'' | '"' | ',')
    })
    .find(|word| word.starts_with("http://") || word.starts_with("https://"))
    .map(|word| word.trim_end_matches(&[':', '.'][..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_module_bazel::ModuleFile;

    fn printed(stderr: &str) -> Option<Hint> {
        let found = classify(stderr, &FailureEvidence::default(), Path::new("/w"))?;
        Some(Hint::new(found.code, None, found.next))
    }

    fn code(stderr: &str) -> Option<ErrorCode> {
        printed(stderr).map(|hint| hint.code)
    }

    fn hint(code: ErrorCode, next: &str) -> Option<Hint> {
        Some(Hint::new(code, None, next.to_owned()))
    }

    fn undeclared(subject: &str) -> Option<Hint> {
        hint(
            ErrorCode::StaleGenerated,
            &format!(
                "next: {subject} is not a declared dependency, so the BUILD files are probably stale after a new import or include; run `dx generate --apply` and run the command again."
            ),
        )
    }

    fn untrusted(named: &str) -> Option<Hint> {
        hint(
            ErrorCode::FetchFailed,
            &format!(
                "next: Bazel does not trust the certificate for {named}; add your company CA to Bazel's Java trust store as https://devhusdk.github.io/rules_dx/docs/proxy-and-ca.html shows, then run the command again."
            ),
        )
    }

    fn unfetched(named: &str) -> Option<Hint> {
        hint(
            ErrorCode::FetchFailed,
            &format!(
                "next: Bazel could not fetch {named}; check the network and proxy settings (HTTPS_PROXY) and the URL, or point at a populated cache with `--repository_cache`, then run the command again."
            ),
        )
    }

    #[test]
    fn a_warning_that_stops_the_build_names_both_switches() {
        for output in [
            "kilo.c:168:5: error: discards qualifiers [-Werror,-Wincompatible-pointer-types-discards-qualifiers]",
            "\u{1b}[1mkilo.c:168:5: \u{1b}[31merror: \u{1b}[0munused variable [\u{1b}[1m-Werror=unused-variable\u{1b}[0m]",
            "a.c(3): error C2220: the following warning is treated as an error",
            "A.hs:3:1: error: [GHC-66111] [-Wunused-imports, Werror=unused-imports]",
            "A.hs:22:55: error: [GHC-63394] [-Wx-partial, -Werror=x-partial]",
            "error: warnings found and -Werror specified",
            "  = note: `-D unused-imports` implied by `-D warnings`",
            "Error (warning 32 [unused-value-declaration]): unused value x.",
            "Compilation failed due to warnings while using the --warnings-as-errors option",
            "error: No warnings can be incurred under -Werror.",
            "compile: warnings being treated as errors",
        ] {
            let stderr = format!(
                "ERROR: /w/BUILD.bazel:3:10: Compiling a failed: (Exit 1): compiler failed\n{output}\n"
            );
            assert_eq!(
                printed(&stderr),
                hint(
                    ErrorCode::WarningsAsErrors,
                    "next: fix the compiler warnings above; or allow warnings for one target with `warnings_as_errors = False` in its BUILD file; then run the command again.",
                ),
                "{output}"
            );
        }
        let error_prone = "A.java:7: error: [JavaUtilDate] Date has a bad API.\n    (see https://errorprone.info/bugpattern/JavaUtilDate)\n";
        assert_eq!(
            printed(error_prone),
            hint(
                ErrorCode::WarningsAsErrors,
                "next: fix the compiler warnings above; or turn off one check of a target with `javacopts = [\"-Xep:JavaUtilDate:OFF\"]`; or allow warnings for one target with `warnings_as_errors = False` in its BUILD file; then run the command again.",
            )
        );
        assert_eq!(printed(&error_prone.replace("error:", "warning:")), None);
        let strict_command = "ERROR: /w/BUILD.bazel:3:10: Compiling a.c failed: (Exit 1): clang failed: error executing CppCompile command clang -Wall -Werror -c a.c\na.c:1:1: error: unknown type name 'x'\n";
        assert_eq!(printed(strict_command), None);
    }

    #[test]
    fn a_swift_strictness_error_names_the_narrow_ignore() {
        for output in [
            "[#StrictMemorySafety]: <https://docs.swift.org/compiler/documentation/diagnostics/strict-memory-safety>",
            "[#ExistentialAny]: <https://docs.swift.org/compiler/documentation/diagnostics/existential-any>",
            "b/F.swift:7:13: \u{1b}[31merror: \u{1b}[0mfunction cannot be declared public because its parameter uses an internal type",
        ] {
            let stderr = format!(
                "ERROR: /w/BUILD.bazel:3:10: Compiling Swift module //b:b failed: (Exit 1): worker failed\n{output}\n"
            );
            assert_eq!(
                printed(&stderr),
                hint(
                    ErrorCode::WarningsAsErrors,
                    "next: fix the Swift errors above; to accept one warning, add `@diagnose(Group, as: ignored, reason: \"...\")` to its declaration, where Group is the name after `#`; an error that `@diagnose` does not silence needs a code change, or `features = [\"-swift.enable_v6\"]` and `warnings_as_errors = False` on its target; then run the command again.",
                ),
                "{output}"
            );
        }
        assert_eq!(
            printed("b/F.swift:1:1: error: cannot find 'x' in scope\n"),
            None
        );
    }

    #[test]
    fn a_folder_without_packages_is_an_invalid_scope() {
        let scratch = dx_test_scratch::tempdir("bazel-hint-no-package-");
        dx_test_scratch::write(scratch.path(), "app/BUILD.bazel", "").expect("package");
        for (stderr, want) in [
            (
                "ERROR: no targets found beneath 'ap'\n",
                hint(
                    ErrorCode::InvalidScope,
                    "next: name a folder that holds a Bazel package, then run the command again: no targets found for \"//ap/...\": Bazel finds no package under that path; did you mean //app?",
                ),
            ),
            ("ERROR: //app:t failed\n", None),
        ] {
            assert_eq!(no_package(stderr, scratch.path()), want, "{stderr}");
        }
    }

    #[test]
    fn a_folder_whose_package_does_not_load_is_not_an_invalid_scope() {
        let traceback = "Traceback (most recent call last):\n\tFile \"/w/app/b.bzl\", line 4, column 6, in <toplevel>\n\t\tx = f()\n\tFile \"/w/app/b.bzl\", line 2, column 9, in f\n\t\tfail(\"boom\")\nError: boom\n";
        for (red, reset) in [("", ""), ("\u{1b}[31m\u{1b}[1m", "\u{1b}[0m")] {
            let error = format!("{red}ERROR: {reset}");
            let load = format!("{error}error loading package 'app'");
            let marker = format!("{error}no targets found beneath 'app'\n");
            for (stderr, want) in [
                (
                    format!(
                        "{error}{traceback}{load}: initialization of module 'app/b.bzl' failed\n{marker}"
                    ),
                    Some(ErrorCode::StarlarkFail),
                ),
                (
                    format!("{load}: cannot load '//app:no.bzl': no such file\n{marker}"),
                    None,
                ),
                (marker.clone(), Some(ErrorCode::InvalidScope)),
            ] {
                assert_eq!(
                    explain(&stderr, &FailureEvidence::default(), Path::new("/w"))
                        .map(|hint| hint.code),
                    want,
                    "{stderr}"
                );
            }
        }
    }

    #[test]
    fn lockfile_drift_points_at_dx_update() {
        assert_eq!(
            printed(
                "ERROR: MODULE.bazel.lock is no longer up-to-date because: the root module file changed. Please run `bazel mod deps --lockfile_mode=update`",
            ),
            hint(
                ErrorCode::LockfileDrift,
                "next: MODULE.bazel.lock is out of date; run `dx update --apply` (or `bazel mod deps --lockfile_mode=update`) and run the command again."
            )
        );
    }

    #[test]
    fn a_missing_package_points_at_dx_generate() {
        assert_eq!(
            printed(
                "ERROR: no such package 'gen/app': BUILD file not found in any of the following directories. Add a BUILD file"
            ),
            hint(
                ErrorCode::StaleGenerated,
                "next: package gen/app has no BUILD file, so generated files are missing or stale; run `dx generate --apply` and run the command again."
            )
        );
    }

    #[test]
    fn a_mistyped_requested_label_asks_to_check_it() {
        for stderr in [
            "ERROR: no such target '//foo:typo': target 'typo' not declared in package 'foo' defined by /w/foo/BUILD",
            "ERROR: Skipping '//foo:typo': no such target '//foo:typo': target 'typo' not declared in package 'foo'",
        ] {
            assert_eq!(
                printed(stderr),
                hint(
                    ErrorCode::InvalidScope,
                    "next: //foo:typo names no target; check the label, which `bazel query <package>:all` lists, and run the command again."
                ),
                "{stderr}"
            );
        }
    }

    #[test]
    fn new_imports_without_generated_deps_point_at_dx_generate() {
        for (stderr, subject) in [
            (
                "ERROR: /w/a/BUILD:3:10: no such target '//lib:util': target 'util' not declared in package 'lib'",
                "//lib:util",
            ),
            (
                "ERROR: /w/a/BUILD:3:10: no such target '//lib:util'",
                "//lib:util",
            ),
            (
                "ERROR: /w/a/BUILD:1:11: undeclared inclusion(s) in rule '//a:a': this rule is missing dependency declarations",
                "a dependency",
            ),
            (
                "a/Main.java:3: error: [strict] Using type lib.Util from an indirect dependency",
                "a dependency",
            ),
        ] {
            assert_eq!(printed(stderr), undeclared(subject), "{stderr}");
        }
    }

    #[test]
    fn fetch_failures_name_the_url() {
        assert_eq!(
            printed(
                "ERROR: Error downloading [https://example.com/a/b.tar.gz] to /x: Unknown host example.com\njava.net.UnknownHostException",
            ),
            unfetched("https://example.com/a/b.tar.gz")
        );
        assert_eq!(
            printed("GET returned 403 Forbidden"),
            unfetched("a download")
        );
    }

    #[test]
    fn a_download_that_falls_back_is_not_the_failure() {
        let stderr = "WARNING: Download from https://ghcr.io/v2/homebrew/core/swift-format/blobs/sha256:a4 failed: class com.google.devtools.build.lib.bazel.repository.downloader.UnrecoverableHttpException GET returned 401 Unauthorized\nWARNING: Download from https://mirror.example/b.tar.gz failed: javax.net.ssl.SSLHandshakeException: PKIX path building failed\nERROR: /w/desk/BUILD.bazel:12:16: Processing and signing desk_app_bundle failed: ProcessAndSign spawn cannot be executed\nERROR: Build did NOT complete successfully";
        assert_eq!(code(stderr), None);
        assert_eq!(
            code(
                "\r\u{1b}[1A\u{1b}[K\u{1b}[35mWARNING: \u{1b}[0mDownload from https://ghcr.io/v2/x failed: GET returned 401 Unauthorized"
            ),
            None
        );
        assert_eq!(
            printed(&format!(
                "{stderr}\nERROR: Error downloading [https://example.com/c.tar.gz] to /x: GET returned 404 Not Found"
            )),
            unfetched("https://example.com/c.tar.gz")
        );
    }

    #[test]
    fn a_bazel_the_workspace_does_not_pin_is_named() {
        let dir = dx_test_scratch::tempdir("dx-hint-pin-");
        std::fs::write(dir.path().join(".bazelversion"), "devhusdk/10.0.0-dx15\n").expect("pin");
        let failed = |ran: &str| {
            let stderr = format!(
                "Starting local Bazel server ({ran}) and connecting to it...\nERROR: Unrecognized option: --nope\n"
            );
            explain(&stderr, &FailureEvidence::default(), dir.path()).map(|hint| hint.next)
        };
        assert_eq!(failed("10.0.0-dx15"), None);
        assert_eq!(
            failed("8.4.2").as_deref(),
            Some(
                "next: Bazel 8.4.2 ran, but the workspace pins Bazel 10.0.0-dx15; put Bazelisk on PATH as `bazel`, then run the command again."
            )
        );
    }

    #[test]
    fn the_url_named_is_the_one_that_failed() {
        let launched =
            "2026/12/29 17:27:45 Downloading https://example.com/bazel-linux-x86_64...\n";
        assert_eq!(
            printed(&format!(
                "{launched}ERROR: Error downloading [https://example.com/c.tar.gz] to /x: PKIX path building failed"
            )),
            untrusted("https://example.com/c.tar.gz")
        );
        assert_eq!(
            printed(&format!("{launched}ERROR: GET returned 404 Not Found")),
            unfetched("a download")
        );
    }

    #[test]
    fn a_bazel_that_cannot_be_downloaded_names_its_url() {
        let found = printed(
            "2026/12/29 17:27:29 Downloading https://example.com/bazel...\n2026/12/29 17:27:45 could not download Bazel: HTTP GET https://example.com/bazel failed: dial tcp: connect: network is unreachable",
        )
        .expect("a hint");
        assert_eq!(found.code, ErrorCode::FetchFailed);
        assert!(
            found.next.contains(" from https://example.com/bazel;"),
            "{}",
            found.next
        );
    }

    #[test]
    fn certificate_failures_point_at_the_ca_guide() {
        assert_eq!(
            printed(
                "ERROR: Error downloading [https://bcr.bazel.build/modules/x/MODULE.bazel] to /x: javax.net.ssl.SSLHandshakeException: PKIX path building failed: sun.security.provider.certpath.SunCertPathBuilderException: unable to find valid certification path to requested target",
            ),
            untrusted("https://bcr.bazel.build/modules/x/MODULE.bazel")
        );
        for stderr in [
            "PKIX path building failed",
            "javax.net.ssl.SSLHandshakeException: Remote host terminated the handshake",
        ] {
            assert_eq!(printed(stderr), untrusted("a download"), "{stderr}");
        }
    }

    #[test]
    fn a_fail_call_gets_its_code_and_the_place_to_fix() {
        for (stderr, place) in [
            (
                "ERROR: /w/a/BUILD.bazel:3:10: in dx_app rule //a:app: \nTraceback (most recent call last):\n\tFile \"/w/rules/app.bzl\", line 40, column 13, in _app_impl\n\t\t_check(ctx)\n\tFile \"/w/rules/app.bzl\", line 12, column 9, in _check\n\t\tfail(\nError: dx_app: set `main`\nERROR: /w/a/BUILD.bazel:3:10: Analysis of target '//a:app' failed",
                Some("/w/a/BUILD.bazel:3:10"),
            ),
            (
                "\r\u{1b}[1A\u{1b}[K\u{1b}[31m\u{1b}[1mERROR: \u{1b}[0mC:/w/a/BUILD.bazel:3:10: in //x:a.bzl%lint aspect on dx_app rule //a:app: \r\nTraceback (most recent call last):\r\n\tFile \"C:/w/x/a.bzl\", line 4, column 9, in _lint_impl\r\n\t\treturn x or fail(\"set `main`\")\r\nError: set `main`\r\n",
                Some("C:/w/a/BUILD.bazel:3:10"),
            ),
            (
                "ERROR: Traceback (most recent call last):\n\tFile \"/w/a/BUILD.bazel\", line 7, column 8, in <toplevel>\n\t\tdx_app(name = \"app\")\n\tFile \"/w/rules/defs.bzl\", line 5, column 13, in dx_app\n\t\tfail(\"the lockfile of //a:app is out of date\")\nError: the lockfile of //a:app is out of date\nERROR: error loading package 'a': Package 'a' contains errors",
                Some("/w/a/BUILD.bazel:7:8"),
            ),
            (
                "ERROR: /w/ext.bzl:9:13: Traceback (most recent call last):\n\tFile \"/w/ext.bzl\", line 9, column 13, in _ext_impl\n\t\tfail(\"two versions\")\nError: two versions\nERROR: error evaluating module extension //:ext.bzl%ext",
                None,
            ),
            (
                "ERROR: /w/repo.bzl:6:13: An error occurred during the fetch of repository 'tool':\n   Traceback (most recent call last):\n\tFile \"/w/repo.bzl\", line 6, column 13, in _tool_impl\n\t\tfail(\"no build for this host\")\nError: no build for this host",
                None,
            ),
            (
                "ERROR: /w/a/BUILD:3:1: in deps attribute of r rule //a:a: '//a:b' does not produce files\nERROR: Traceback (most recent call last):\n\tFile \"/w/r.bzl\", line 2, column 9, in _impl\n\t\tfail(\"no\")\nError: no\n",
                None,
            ),
            (
                "(12:00:00) ERROR: /w/a/BUILD:3:1: in deps attribute of r rule //a:a: '//a:b' does not produce files\n(12:00:00) ERROR: Traceback (most recent call last):\n\tFile \"/w/r.bzl\", line 2, column 9, in _impl\n\t\tfail(\"no\")\nError: no\n",
                None,
            ),
        ] {
            let found = printed(stderr).expect(stderr);
            assert_eq!(found.code, ErrorCode::StarlarkFail, "{stderr}");
            match place {
                Some(place) => assert!(
                    found.next.contains(&format!(" {place}, ")),
                    "{}\n{stderr}",
                    found.next
                ),
                None => assert_eq!(found.next, ErrorCode::StarlarkFail.next(), "{stderr}"),
            }
        }
    }

    #[test]
    fn a_mistake_in_starlark_code_is_not_a_fail_call() {
        for source in [
            "return \"a\" + 1",
            "soft_fail(1 + \"a\")",
            "native.fail(1 + \"a\")",
        ] {
            let stderr = format!(
                "ERROR: Traceback (most recent call last):\n\tFile \"/w/a/BUILD.bazel\", line 7, column 8, in <toplevel>\n\t\t{source}\nError: unsupported binary operation: string + int"
            );
            assert_eq!(code(&stderr), None, "{stderr}");
        }
    }

    #[test]
    fn a_full_dev_shm_says_how_to_move_the_sandbox() {
        assert_eq!(
            printed("ERROR: /dev/shm/bazel-sandbox.1/2/execroot: No space left on device"),
            hint(
                ErrorCode::DiskFull,
                "next: /dev/shm is full; free it or pass `-- --sandbox_base=` to use the output base instead, then run the command again."
            )
        );
        assert_eq!(printed("ERROR: /tmp/x: No space left on device"), None);
    }

    #[test]
    fn windows_long_paths_point_at_a_short_output_root() {
        for stderr in [
            "ERROR: C:/users/me/_bazel_me/abc/external/x/BUILD: java.io.IOException: CreateFile(): The filename or extension is too long.",
            "ERROR: no such package '@@x//a': java.nio.file.FileSystemException: C:/x: The file name is too long",
            "ERROR: CreateProcessW(\"C:/x/cl.exe\"): The filename or extension is too long.",
            "ERROR: path C:/very/long exceeds MAX_PATH",
        ] {
            assert_eq!(
                printed(stderr),
                hint(
                    ErrorCode::PathTooLong,
                    "next: a Windows path is too long; add `startup --output_user_root=C:/b` to .bazelrc for a short output root (see https://devhusdk.github.io/rules_dx/docs/cli/commands/windows.html), then run the command again."
                ),
                "{stderr}"
            );
        }
    }

    #[test]
    fn a_missing_toolchain_names_the_type_and_points_at_status() {
        assert_eq!(
            printed(
                "WARNING: ignoring //platforms:old\nERROR: /w/a/BUILD.bazel:1:5: While resolving toolchains for target //a:b (abc): No matching toolchains found for target platform @@platforms//host:host:\n  @@rules_cc//cc:toolchain_type\nTo debug, rerun with --toolchain_resolution_debug='@@rules_cc//cc:toolchain_type'\nERROR: Analysis of target '//a:b' failed; build aborted",
            ),
            hint(
                ErrorCode::NoToolchain,
                "next: no matching toolchain for @@rules_cc//cc:toolchain_type on platform @@platforms//host:host; run `dx status --all` to see the toolchains and platforms dx pins, then run the command again."
            )
        );
    }

    #[test]
    fn the_message_of_a_missing_toolchain_names_its_type_and_the_platform() {
        for (stderr, want) in [
            (
                "ERROR: /w/a/BUILD.bazel:1:5: While resolving toolchains for target //a:b (abc): No matching toolchains found for target platform @@rules_dx+//tools/platforms:linux_x86_64:\n  @@rules_cc+//cc:toolchain_type\nERROR: Analysis of target '//a:b' failed",
                "no matching toolchain for @@rules_cc+//cc:toolchain_type on platform @@rules_dx+//tools/platforms:linux_x86_64; Bazel generate failed with exit 1",
            ),
            ("", "Bazel generate failed with exit 1"),
        ] {
            let hint = classify(stderr, &FailureEvidence::default(), Path::new("/w"));
            assert_eq!(
                name_toolchain("Bazel generate failed with exit 1", hint.as_ref()),
                want
            );
        }
    }

    #[test]
    fn an_incompatible_target_names_the_target() {
        assert_eq!(
            printed(
                "ERROR: Analysis of target '//a:b' failed; build aborted: Target //a:b is incompatible and cannot be built, but was explicitly requested."
            ),
            hint(
                ErrorCode::NoToolchain,
                "next: no matching toolchain for //a:b; run `dx status --all` to see the toolchains and platforms dx pins, then run the command again."
            )
        );
    }

    #[test]
    fn a_missing_module_names_the_module_and_version() {
        assert_eq!(
            printed(
                "ERROR: Error computing the main repository mapping: in module dependency chain <root> -> nonexistent_mod@1.0: module nonexistent_mod@1.0 not found in registries:\n* https://raw.githubusercontent.com/x/MODULE.bazel: not found",
            ),
            hint(
                ErrorCode::ModuleNotFound,
                "next: module nonexistent_mod 1.0 is not in the configured registries; check its name and version in MODULE.bazel and the --registry settings, then run the command again."
            )
        );
    }

    #[test]
    fn a_missing_rules_dx_names_the_registries_then_an_override_that_module_bazel_accepts() {
        let hint = printed(
            "ERROR: Error computing the main repository mapping: in module dependency chain <root> -> rules_dx@1.2.3: module rules_dx@1.2.3 not found in registries:\n* https://bcr.bazel.build/modules/rules_dx/1.2.3/MODULE.bazel: not found",
        )
        .expect("a missing module has a hint");
        assert_eq!(hint.code, ErrorCode::ModuleNotFound);
        let [advice, command, _, snippet, _] = hint.next.split('`').collect::<Vec<_>>()[..] else {
            panic!("a command and a line to paste expected: {}", hint.next);
        };
        assert!(advice.contains("--registry"), "{advice}");
        assert_eq!(command, "dx init --apply");
        let module = ModuleFile::parse(snippet).expect("the line parses");
        let [call] = module.calls() else {
            panic!("one call expected: {snippet}");
        };
        assert_eq!(call.name, "local_path_override");
        assert_eq!(call.str("module_name"), Some(RULES_DX));
        assert!(call.str("path").is_some(), "{snippet}");
    }

    #[test]
    fn an_unrecognised_failure_gets_no_specific_hint() {
        assert_eq!(code("ERROR: //a:b: compilation failed"), None);
        assert_eq!(code(""), None);
    }

    #[test]
    fn the_build_events_decide_over_what_bazel_printed() {
        let missing = "no such target '//a:x': target 'x' not declared in package 'a'";
        let at = |package: &str, line| {
            Some(Location::new(format!("{package}/BUILD")).with_line(Some(line)))
        };
        let source = |file: &str, line| {
            Some(SourcePlace {
                file: file.to_owned(),
                line,
            })
        };
        let loading = |command_line, location| FailureEvidence {
            load_errors: vec![LoadError {
                command_line,
                location,
                message: missing.to_owned(),
            }],
            ..FailureEvidence::default()
        };
        let absent = |package: &str, command_line, location| LoadError {
            command_line,
            location,
            message: format!("no such package '{package}': BUILD file not found"),
        };
        let elsewhere = absent("lost", false, source("/w/a/BUILD", 3));
        let packages = |load_errors| FailureEvidence {
            load_errors,
            ..FailureEvidence::default()
        };
        let action = FailureEvidence {
            action_output: "a.c:1:1: error: unused [-Werror,-Wunused]\n".to_owned(),
            ..FailureEvidence::default()
        };
        let toolchain = |name: &str, file: &str, line| FailureEvidence {
            location: source(file, line),
            unmatched_toolchain: Some(name.to_owned()),
            ..FailureEvidence::default()
        };
        let incompatible = FailureEvidence {
            incompatible_target: Some("//c:mac".to_owned()),
            ..FailureEvidence::default()
        };
        let none = FailureEvidence::default();
        let no_x = "ERROR: /w/a/BUILD:3:1: While resolving toolchains for target //a:x: No matching toolchains found for target platform //p:p:\n  //t:x\n";
        let no_y = "ERROR: /w/b/BUILD:5:1: While resolving toolchains for target //b:y: No matching toolchains found for target platform //p:p:\n  //t:y\n";
        let fail = "ERROR: /w/a/BUILD:7:1: in r rule //a:bad: \nTraceback (most recent call last):\n\tFile \"/w/r.bzl\", line 2, column 9, in _r\n\t\tfail(\"no\")\nError: no\n";
        let broken = "ERROR: /w/a/BUILD:3:1: in r rule //a:broken: failed\n";
        let mac = "WARNING: Target //c:mac is incompatible and cannot be built, but was explicitly requested\n";
        let compile = "ERROR: /w/b/BUILD:9:1: Compiling b.c failed: (Exit 1): cc failed\n";
        let unused = "b.c:1:1: error: unused [-Werror,-Wunused]\n";
        let dependency = format!(
            "ERROR: /w/a/BUILD: {missing}\nERROR: /w/d/BUILD:4:1: {missing} and referenced by '//d:d'\n"
        );
        let fetch = "INFO: Repo +archive+x defined by rule archive in @@bazel_tools//:x.bzl\nERROR: /ob/external/bazel_tools/x.bzl:6:9: An error occurred during the fetch of repository '+archive+x':\nError in download: java.io.IOException: Error downloading [https://example.com/x] to /x: Connection refused\n";
        let no_url = "ERROR: /w/h/BUILD:3:1: //h:h depends on @@+archive+y//:y in repository @@+archive+y which failed to fetch. no such package '@@+archive+y//': java.io.IOException: Error downloading [file:///y] to /y\n";
        let requested = format!("ERROR: {missing}\n");
        let x = Some("//t:x on platform //p:p");
        let y = Some("//t:y on platform //p:p");
        let rule = || Some(Location::new("/ob/external/bazel_tools/x.bzl").with_line(Some(6)));
        let in_transition = |file: &str| {
            format!("ERROR: /w/{file}: Errors encountered while applying Starlark transition\n")
        };
        let a_in_transition = in_transition("a/BUILD:7:1");
        let b_in_transition = in_transition("b/BUILD:9:1");
        let apart = "ERROR: Traceback (most recent call last):\n\tFile \"/w/r.bzl\", line 2, column 9, in _impl\n\t\tfail(\"no\")\nError: no\n";
        let mistake = "ERROR: Traceback (most recent call last):\n\tFile \"/w/r.bzl\", line 5, column 9, in _impl\n\t\treturn 1 + \"a\"\nError: unsupported binary operation: int + string\n";
        let transition_event = FailureEvidence {
            load_errors: vec![LoadError {
                command_line: false,
                location: source("/w/t/BUILD", 3),
                message: "Errors encountered while applying Starlark transition".to_owned(),
            }],
            ..FailureEvidence::default()
        };
        let untrusted = "ERROR: no such package '@@+x+gone//': java.io.IOException: Error downloading [https://example.com/x] to /x: PKIX path building failed\n";
        let wrong_type =
            "ERROR: /w/r.bzl:9:5: transition function returned int, want dict or list of dicts\n";
        let aborted = "ERROR: Analysis of target '//a:a' failed; build aborted\n";
        let timed = [apart, &a_in_transition]
            .concat()
            .replace("ERROR: ", "(12:00:00) ERROR: ");
        let crashed = "FATAL: bazel crashed due to an internal error. Printing stack trace:\njava.io.IOException: /dev/shm/x (No space left on device)\n";
        let disk_full =
            "ERROR: /w/b/BUILD:9:1: in r rule //b:b: /out/x (No space left on device)\n";
        let shm_full = "ERROR: /dev/shm/s/x (No space left on device)\n";
        let lock_rule = "ERROR: /w/a/BUILD:3:1: in lock rule //a:lockfile: failed\n";
        let drifted = "ERROR: MODULE.bazel.lock is no longer up-to-date because x\n";
        for (stderr, evidence, code, location, unmatched) in [
            (
                vec![apart, &a_in_transition, aborted, broken],
                transition_event.clone(),
                ErrorCode::StarlarkFail,
                at("a", 7),
                None,
            ),
            (
                vec![timed.as_str()],
                transition_event.clone(),
                ErrorCode::StarlarkFail,
                at("a", 7),
                None,
            ),
            (
                vec![apart, &a_in_transition, apart, &b_in_transition],
                transition_event.clone(),
                ErrorCode::StarlarkFail,
                None,
                None,
            ),
            (
                vec![wrong_type, apart, &b_in_transition, &a_in_transition],
                transition_event.clone(),
                ErrorCode::StarlarkFail,
                None,
                None,
            ),
            (
                vec![wrong_type, apart, &b_in_transition],
                transition_event.clone(),
                ErrorCode::StarlarkFail,
                None,
                None,
            ),
            (
                vec![
                    wrong_type,
                    &b_in_transition,
                    mistake,
                    apart,
                    &b_in_transition,
                    &a_in_transition,
                ],
                transition_event.clone(),
                ErrorCode::StarlarkFail,
                None,
                None,
            ),
            (
                vec!["(12:00:00) ", requested.as_str()],
                none.clone(),
                ErrorCode::InvalidScope,
                None,
                None,
            ),
            (
                vec![broken, crashed],
                none.clone(),
                ErrorCode::DiskFull,
                None,
                None,
            ),
            (
                vec![disk_full, shm_full],
                none.clone(),
                ErrorCode::DiskFull,
                None,
                None,
            ),
            (
                vec![lock_rule, drifted],
                none.clone(),
                ErrorCode::LockfileDrift,
                None,
                None,
            ),
            (
                vec![apart, apart, &b_in_transition, &a_in_transition],
                transition_event.clone(),
                ErrorCode::StarlarkFail,
                None,
                None,
            ),
            (
                vec![mistake, apart, &b_in_transition],
                transition_event.clone(),
                ErrorCode::StarlarkFail,
                None,
                None,
            ),
            (
                vec![untrusted, apart, &a_in_transition],
                transition_event,
                ErrorCode::FetchFailed,
                None,
                None,
            ),
            (
                vec![],
                loading(true, None),
                ErrorCode::InvalidScope,
                None,
                None,
            ),
            (
                vec![requested.as_str()],
                loading(false, None),
                ErrorCode::StaleGenerated,
                None,
                None,
            ),
            (
                vec![],
                loading(false, source("/w/d/BUILD", 4)),
                ErrorCode::StaleGenerated,
                at("d", 4),
                None,
            ),
            (
                vec![],
                packages(vec![
                    absent("gone", true, None),
                    elsewhere.clone(),
                    absent("gone", false, source("/w/d/BUILD", 4)),
                ]),
                ErrorCode::StaleGenerated,
                at("d", 4),
                None,
            ),
            (
                vec![],
                packages(vec![absent("gone", true, None), elsewhere]),
                ErrorCode::StaleGenerated,
                None,
                None,
            ),
            (vec![], action, ErrorCode::WarningsAsErrors, None, None),
            (
                vec![],
                toolchain("//t:type", "/w/a/BUILD", 3),
                ErrorCode::NoToolchain,
                at("a", 3),
                Some("//t:type"),
            ),
            (
                vec![],
                incompatible.clone(),
                ErrorCode::NoToolchain,
                None,
                Some("//c:mac"),
            ),
            (
                vec![no_x, no_y],
                toolchain("//t:x", "/w/a/BUILD", 3),
                ErrorCode::NoToolchain,
                at("a", 3),
                x,
            ),
            (
                vec![no_y, no_x],
                toolchain("//t:x", "/w/a/BUILD", 3),
                ErrorCode::NoToolchain,
                at("b", 5),
                y,
            ),
            (
                vec![fail, no_y],
                toolchain("//t:y", "/w/b/BUILD", 5),
                ErrorCode::StarlarkFail,
                at("a", 7),
                None,
            ),
            (
                vec![no_y, fail],
                toolchain("//t:y", "/w/b/BUILD", 5),
                ErrorCode::StarlarkFail,
                at("a", 7),
                None,
            ),
            (
                vec![fail, mac],
                incompatible.clone(),
                ErrorCode::StarlarkFail,
                at("a", 7),
                None,
            ),
            (
                vec![mac, fail],
                incompatible,
                ErrorCode::StarlarkFail,
                at("a", 7),
                None,
            ),
            (
                vec![mac, broken, compile],
                none.clone(),
                ErrorCode::NoToolchain,
                None,
                Some("//c:mac"),
            ),
            (
                vec![compile, broken, mac],
                none.clone(),
                ErrorCode::NoToolchain,
                None,
                Some("//c:mac"),
            ),
            (
                vec![broken, compile, unused],
                none.clone(),
                ErrorCode::WarningsAsErrors,
                None,
                None,
            ),
            (
                vec![compile, unused, broken],
                none.clone(),
                ErrorCode::WarningsAsErrors,
                None,
                None,
            ),
            (
                vec![broken, dependency.as_str()],
                loading(false, None),
                ErrorCode::StaleGenerated,
                at("d", 4),
                None,
            ),
            (
                vec![dependency.as_str(), broken],
                loading(false, None),
                ErrorCode::StaleGenerated,
                at("d", 4),
                None,
            ),
            (
                vec![broken, fetch, no_url],
                none.clone(),
                ErrorCode::FetchFailed,
                rule(),
                None,
            ),
            (
                vec![no_url, fetch, broken],
                none,
                ErrorCode::FetchFailed,
                rule(),
                None,
            ),
        ] {
            let stderr = stderr.concat();
            let found = classify(&stderr, &evidence, Path::new("/w")).expect(&stderr);
            assert_eq!(
                (found.code, found.location, found.unmatched.as_deref()),
                (code, location, unmatched),
                "{stderr} {evidence:?}"
            );
        }
    }
}
