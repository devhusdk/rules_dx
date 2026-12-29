use dx_bep::{FailureEvidence, LoadError};
use dx_error::code::ErrorCode;
use dx_error::docs_url;
use dx_module_bazel::RULES_DX;
use dx_plan::resolve::no_targets;
use dx_process::bazel_place::toplevel_call;
use dx_process_core::bazel_errors;
use dx_tool_sys::text::strip_ansi;
use dx_worktree::bazelisk::release_pin;
use std::path::Path;

const PROXY_DOCS: &str = docs_url!("proxy-and-ca");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    pub code: ErrorCode,
    pub next: String,
}

#[inline]
#[must_use]
pub fn classify(stderr: &str, evidence: &FailureEvidence) -> Option<Hint> {
    let errors = load_errors(stderr, evidence);
    let built = format!("{}{stderr}", evidence.action_output);
    shm_full(stderr)
        .or_else(|| path_too_long(stderr))
        .or_else(|| bazel_not_downloaded(stderr))
        .or_else(|| untrusted_certificate(stderr))
        .or_else(|| module_not_found(stderr))
        .or_else(|| starlark_fail(stderr))
        .or_else(|| lockfile_drift(stderr))
        .or_else(|| no_toolchain(stderr, evidence))
        .or_else(|| unknown_label(&errors))
        .or_else(|| stale_generated(&errors, &built))
        .or_else(|| swift_strict(&built))
        .or_else(|| warnings_as_errors(&built))
        .or_else(|| fetch_failed(stderr))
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

fn explain(stderr: &str, evidence: &FailureEvidence, workspace: &Path) -> Option<Hint> {
    no_package(stderr, workspace)
        .or_else(|| classify(stderr, evidence))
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
    (!pin.accepts(ran)).then(|| Hint {
        code: ErrorCode::BazelFailed,
        next: format!(
            "next: Bazel {ran} ran, but the workspace pins Bazel {pin}; put Bazelisk on PATH as `bazel`, then run the command again."
        ),
    })
}

fn load_errors(stderr: &str, evidence: &FailureEvidence) -> Vec<LoadError> {
    if !evidence.load_errors.is_empty() {
        return evidence.load_errors.clone();
    }
    strip_ansi(stderr).lines().map(printed_error).collect()
}

fn printed_error(line: &str) -> LoadError {
    let asked = bazel_errors::asked_missing_target(line);
    LoadError {
        command_line: asked.is_some(),
        message: asked.unwrap_or(line).to_owned(),
    }
}

fn no_package(stderr: &str, workspace: &Path) -> Option<Hint> {
    let error = no_targets(stderr, workspace)?;
    Some(Hint {
        code: ErrorCode::InvalidScope,
        next: format!(
            "next: name a folder that holds a Bazel package, then run the command again: {error}"
        ),
    })
}

#[inline]
#[must_use]
pub fn refine(generic: ErrorCode) -> ErrorCode {
    recorded().map_or(generic, |hint| hint.code)
}

pub(crate) fn starlark_fail(stderr: &str) -> Option<Hint> {
    let lines = stderr.lines().collect::<Vec<_>>();
    let call = lines.windows(2).position(
        |pair| matches!(pair, [call, error] if calls_fail(call) && error.starts_with("Error: ")),
    )?;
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
    Some(Hint {
        code: ErrorCode::StarlarkFail,
        next,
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
    before
        .iter()
        .nth_back(1)
        .and_then(|line| rule_place(line))
        .or_else(|| {
            let line = calls.first()?;
            toplevel_place(line)
        })
}

fn rule_place(line: &str) -> Option<String> {
    let (place, rule) = line.split_once("ERROR: ")?.1.split_once(": in ")?;
    rule.contains(" rule ")
        .then(|| strip_ansi(place).trim_start_matches('\r').to_owned())
}

fn toplevel_place(line: &str) -> Option<String> {
    let (file, at) = toplevel_call(line)?;
    Some(format!("{file}:{}", at.replace(", column ", ":")))
}

fn lockfile_drift(stderr: &str) -> Option<Hint> {
    let drifted = stderr.contains("lockfile_mode=error")
        || stderr.contains("no longer up-to-date")
        || (stderr.contains("lockfile") && stderr.contains("out of date"));
    drifted.then(|| Hint {
        code: ErrorCode::LockfileDrift,
        next: "next: MODULE.bazel.lock is out of date; run `dx update --apply` (or `bazel mod deps --lockfile_mode=update`) and run the command again.".to_owned(),
    })
}

fn module_not_found(stderr: &str) -> Option<Hint> {
    let line = stderr
        .lines()
        .find(|line| line.contains("not found in registries"))?;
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
    Some(Hint {
        code: ErrorCode::ModuleNotFound,
        next: format!(
            "next: module {module} is not in the configured registries; check its name and version in MODULE.bazel and the --registry settings{checkout}, then run the command again."
        ),
    })
}

fn unknown_label(errors: &[LoadError]) -> Option<Hint> {
    let label = errors
        .iter()
        .filter(|error| error.command_line)
        .find_map(|error| bazel_errors::missing_target(&error.message))?;
    Some(Hint {
        code: ErrorCode::InvalidScope,
        next: format!(
            "next: {label} names no target; check the label, which `bazel query <package>:all` lists, and run the command again."
        ),
    })
}

fn stale_generated(errors: &[LoadError], built: &str) -> Option<Hint> {
    missing_package(errors).or_else(|| missing_dependency(errors, built))
}

fn missing_package(errors: &[LoadError]) -> Option<Hint> {
    let message = errors
        .iter()
        .map(|error| error.message.as_str())
        .find(|message| {
            message.contains("no such package")
                && (message.contains("BUILD file not found") || message.contains(".dx/"))
        })?;
    let package = bazel_errors::missing_package(message).unwrap_or("a generated label");
    Some(Hint {
        code: ErrorCode::StaleGenerated,
        next: format!(
            "next: package {package} has no BUILD file, so generated files are missing or stale; run `dx generate --apply` and run the command again."
        ),
    })
}

fn missing_dependency(errors: &[LoadError], built: &str) -> Option<Hint> {
    let line = errors
        .iter()
        .map(|error| error.message.as_str())
        .find(|message| message.contains("no such target"))
        .or_else(|| {
            built.lines().find(|line| {
                line.contains("undeclared inclusion(s) in rule")
                    || line.contains("[strict] Using type")
            })
        })?;
    let subject =
        bazel_errors::missing_target(line).map_or_else(|| "a dependency".to_owned(), str::to_owned);
    Some(Hint {
        code: ErrorCode::StaleGenerated,
        next: format!(
            "next: {subject} is not a declared dependency, so the BUILD files are probably stale after a new import or include; run `dx generate --apply` and run the command again."
        ),
    })
}

pub(crate) fn name_toolchain(message: &str, stderr: &str, evidence: &FailureEvidence) -> String {
    unmatched(stderr, evidence).map_or_else(
        || message.to_owned(),
        |subject| format!("no matching toolchain for {subject}; {message}"),
    )
}

fn unmatched(stderr: &str, evidence: &FailureEvidence) -> Option<String> {
    missing_toolchain(stderr)
        .or_else(|| evidence.incompatible_target.clone())
        // Why: under --keep_going the failure code no longer says why a target was not analyzed.
        .or_else(|| incompatible_target(stderr))
        .or_else(|| evidence.unmatched_toolchain.clone())
}

fn no_toolchain(stderr: &str, evidence: &FailureEvidence) -> Option<Hint> {
    let subject = unmatched(stderr, evidence)?;
    Some(Hint {
        code: ErrorCode::NoToolchain,
        next: format!(
            "next: no matching toolchain for {subject}; run `dx status --all` to see the toolchains and platforms dx pins, then run the command again."
        ),
    })
}

fn missing_toolchain(stderr: &str) -> Option<String> {
    let mut lines = stderr.lines();
    let platform = lines.find_map(|line| {
        let (_, platform) = line.split_once("No matching toolchains found for target platform ")?;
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

fn shm_full(stderr: &str) -> Option<Hint> {
    (stderr.contains("No space left on device") && stderr.contains("/dev/shm")).then(|| Hint {
        code: ErrorCode::DiskFull,
        next: "next: /dev/shm is full; free it or pass `-- --sandbox_base=` to use the output base instead, then run the command again.".to_owned(),
    })
}

fn path_too_long(stderr: &str) -> Option<Hint> {
    const SIGNS: &[&str] = &[
        "The filename or extension is too long",
        "The file name is too long",
        "exceeds MAX_PATH",
    ];
    SIGNS.iter().any(|sign| stderr.contains(sign)).then(|| Hint {
        code: ErrorCode::PathTooLong,
        next: concat!(
            "next: a Windows path is too long; add `startup --output_user_root=C:/b` to .bazelrc for a short output root (see ",
            docs_url!("cli/commands/windows"),
            "), then run the command again."
        )
        .to_owned(),
    })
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
    SIGNS.iter().any(|sign| stderr.contains(sign)).then(|| Hint {
        code: ErrorCode::WarningsAsErrors,
        next: "next: fix the Swift errors above; to accept one warning, add `@diagnose(Group, as: ignored, reason: \"...\")` to its declaration, where Group is the name after `#`; an error that `@diagnose` does not silence needs a code change, or `features = [\"-swift.enable_v6\"]` and `warnings_as_errors = False` on its target; then run the command again.".to_owned(),
    })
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
    if check.is_none() && !SIGNS.iter().any(|sign| stderr.contains(sign)) {
        return None;
    }
    let one_check = check.map_or_else(String::new, |name| {
        format!(" turn off one check of a target with `javacopts = [\"-Xep:{name}:OFF\"]`; or")
    });
    Some(Hint {
        code: ErrorCode::WarningsAsErrors,
        next: format!(
            "next: fix the compiler warnings above; or{one_check} allow warnings for one target with `warnings_as_errors = False` in its BUILD file; then run the command again."
        ),
    })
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

fn without_warnings(stderr: &str) -> String {
    stderr
        .lines()
        .filter(|line| !is_warning(line))
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_warning(line: &str) -> bool {
    strip_ansi(line)
        .trim_start_matches('\r')
        .starts_with("WARNING: ")
}

fn untrusted_certificate(stderr: &str) -> Option<Hint> {
    const SIGNS: &[&str] = &[
        "PKIX path building failed",
        "SSLHandshakeException",
        "unable to find valid certification path",
    ];
    let stderr = &without_warnings(stderr);
    if !SIGNS.iter().any(|sign| stderr.contains(sign)) {
        return None;
    }
    let named = failed_url(stderr, SIGNS);
    Some(Hint {
        code: ErrorCode::FetchFailed,
        next: format!(
            "next: Bazel does not trust the certificate for {named}; add your company CA to Bazel's Java trust store as {PROXY_DOCS} shows, then run the command again."
        ),
    })
}

fn fetch_failed(stderr: &str) -> Option<Hint> {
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
    let stderr = &without_warnings(stderr);
    if !SIGNS.iter().any(|sign| stderr.contains(sign)) {
        return None;
    }
    let named = failed_url(stderr, SIGNS);
    Some(Hint {
        code: ErrorCode::FetchFailed,
        next: format!(
            "next: Bazel could not fetch {named}; check the network and proxy settings (HTTPS_PROXY) and the URL, or point at a populated cache with `--repository_cache`, then run the command again."
        ),
    })
}

fn bazel_not_downloaded(stderr: &str) -> Option<Hint> {
    const SIGN: &str = "could not download Bazel";
    stderr.contains(SIGN).then(|| Hint {
        code: ErrorCode::FetchFailed,
        next: format!(
            "next: Bazel itself could not be downloaded from {}; check the network, the proxy settings (HTTPS_PROXY) and your company CA as {PROXY_DOCS} shows, then run the command again.",
            failed_url(stderr, &[SIGN])
        ),
    })
}

fn failed_url(stderr: &str, signs: &[&str]) -> String {
    stderr
        .lines()
        .filter(|line| signs.iter().any(|sign| line.contains(sign)))
        .find_map(first_url)
        .map_or_else(|| "a download".to_owned(), ToOwned::to_owned)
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
        classify(stderr, &FailureEvidence::default())
    }

    fn code(stderr: &str) -> Option<ErrorCode> {
        printed(stderr).map(|hint| hint.code)
    }

    fn hint(code: ErrorCode, next: &str) -> Option<Hint> {
        Some(Hint {
            code,
            next: next.to_owned(),
        })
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
        ] {
            let found = printed(stderr).expect(stderr);
            assert_eq!(found.code, ErrorCode::StarlarkFail, "{stderr}");
            match place {
                Some(place) => assert!(
                    found.next.contains(&format!(" {place}, ")),
                    "{}\n{stderr}",
                    found.next
                ),
                None => assert!(!found.next.contains(".bzl"), "{}\n{stderr}", found.next),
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
        assert_eq!(
            name_toolchain(
                "Bazel generate failed with exit 1",
                "ERROR: /w/a/BUILD.bazel:1:5: While resolving toolchains for target //a:b (abc): No matching toolchains found for target platform @@rules_dx+//tools/platforms:linux_x86_64:\n  @@rules_cc+//cc:toolchain_type\nERROR: Analysis of target '//a:b' failed",
                &FailureEvidence::default(),
            ),
            "no matching toolchain for @@rules_cc+//cc:toolchain_type on platform @@rules_dx+//tools/platforms:linux_x86_64; Bazel generate failed with exit 1"
        );
        assert_eq!(
            name_toolchain(
                "Bazel generate failed with exit 1",
                "",
                &FailureEvidence::default()
            ),
            "Bazel generate failed with exit 1"
        );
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
        let loading = |command_line| FailureEvidence {
            load_errors: vec![LoadError {
                command_line,
                message: missing.to_owned(),
            }],
            ..FailureEvidence::default()
        };
        let action = FailureEvidence {
            action_output: "a.c:1:1: error: unused [-Werror,-Wunused]\n".to_owned(),
            ..FailureEvidence::default()
        };
        let toolchain = FailureEvidence {
            unmatched_toolchain: Some("//t:type".to_owned()),
            ..FailureEvidence::default()
        };
        let incompatible = FailureEvidence {
            incompatible_target: Some("//a:mac".to_owned()),
            ..FailureEvidence::default()
        };
        let printed_as_requested = format!("ERROR: {missing}");
        for (stderr, evidence, want) in [
            ("", &loading(true), ErrorCode::InvalidScope),
            (
                printed_as_requested.as_str(),
                &loading(false),
                ErrorCode::StaleGenerated,
            ),
            ("", &action, ErrorCode::WarningsAsErrors),
            ("", &toolchain, ErrorCode::NoToolchain),
            ("", &incompatible, ErrorCode::NoToolchain),
        ] {
            assert_eq!(
                classify(stderr, evidence).map(|hint| hint.code),
                Some(want),
                "{stderr} {evidence:?}"
            );
        }
    }
}
