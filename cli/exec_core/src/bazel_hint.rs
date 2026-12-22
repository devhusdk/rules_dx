use crate::failure::{
    CODE_DISK_FULL, CODE_FETCH_FAILED, CODE_LOCKFILE_DRIFT, CODE_MODULE_NOT_FOUND,
    CODE_NO_TOOLCHAIN, CODE_PATH_TOO_LONG, CODE_STALE_GENERATED,
};
use dx_error::code::ErrorCode;
use dx_error::docs_url;
use dx_module_bazel::RULES_DX;

const PROXY_DOCS: &str = docs_url!("proxy-and-ca");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    pub code: &'static str,
    pub next: String,
}

#[inline]
#[must_use]
pub fn classify(stderr: &str) -> Option<Hint> {
    shm_full(stderr)
        .or_else(|| path_too_long(stderr))
        .or_else(|| untrusted_certificate(stderr))
        .or_else(|| module_not_found(stderr))
        .or_else(|| starlark_fail(stderr))
        .or_else(|| lockfile_drift(stderr))
        .or_else(|| no_toolchain(stderr))
        .or_else(|| stale_generated(stderr))
        .or_else(|| fetch_failed(stderr))
}

#[inline]
#[must_use]
pub fn recorded() -> Option<Hint> {
    use dx_process::stderr_tail;
    classify(&stderr_tail::last_bazel_stderr())
}

#[inline]
#[must_use]
pub fn refine(generic: &'static str) -> &'static str {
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
        code: ErrorCode::StarlarkFail.name(),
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
        .then(|| without_colour(place).to_owned())
}

fn toplevel_place(line: &str) -> Option<String> {
    let (file, at) = line
        .strip_prefix("\tFile \"")?
        .strip_suffix(", in <toplevel>")?
        .split_once("\", line ")?;
    Some(format!("{file}:{}", at.replace(", column ", ":")))
}

fn lockfile_drift(stderr: &str) -> Option<Hint> {
    let drifted = stderr.contains("lockfile_mode=error")
        || stderr.contains("no longer up-to-date")
        || (stderr.contains("lockfile") && stderr.contains("out of date"));
    drifted.then(|| Hint {
        code: CODE_LOCKFILE_DRIFT,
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
            ", or, for an unpublished version, get a rules_dx checkout and add `local_path_override(module_name = \"{RULES_DX}\", path = \"<the checkout>\")` to MODULE.bazel"
        )
    } else {
        String::new()
    };
    Some(Hint {
        code: CODE_MODULE_NOT_FOUND,
        next: format!(
            "next: module {module} is not in the configured registries; check its name and version in MODULE.bazel and the --registry settings{checkout}, then run the command again."
        ),
    })
}

fn stale_generated(stderr: &str) -> Option<Hint> {
    missing_package(stderr).or_else(|| missing_dependency(stderr))
}

fn missing_package(stderr: &str) -> Option<Hint> {
    let line = stderr.lines().find(|line| {
        line.contains("no such package")
            && (line.contains("BUILD file not found") || line.contains(".dx/"))
    })?;
    let package = quoted_after(line, "no such package '").unwrap_or("a generated label");
    Some(Hint {
        code: CODE_STALE_GENERATED,
        next: format!(
            "next: package {package} has no BUILD file, so generated files are missing or stale; run `dx generate --apply` and run the command again."
        ),
    })
}

fn missing_dependency(stderr: &str) -> Option<Hint> {
    let line = stderr.lines().find(|line| {
        line.contains("no such target")
            || (line.contains("target '") && line.contains("not declared in package"))
            || line.contains("undeclared inclusion(s) in rule")
            || line.contains("[strict] Using type")
    })?;
    let subject = quoted_after(line, "no such target '")
        .or_else(|| quoted_after(line, "target '"))
        .map_or_else(|| "a dependency".to_owned(), str::to_owned);
    Some(Hint {
        code: CODE_STALE_GENERATED,
        next: format!(
            "next: {subject} is not a declared dependency, so the BUILD files are probably stale after a new import or include; run `dx generate --apply` and run the command again."
        ),
    })
}

fn quoted_after<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    line.split(prefix).nth(1)?.split('\'').next()
}

fn no_toolchain(stderr: &str) -> Option<Hint> {
    let line = stderr.lines().find(|line| {
        line.contains("No matching toolchains found")
            || line.contains("is incompatible and cannot be built")
    })?;
    let subject = if let Some(types) = line.split("for types").nth(1) {
        format!(
            "for {}",
            types
                .trim_start_matches(':')
                .split_whitespace()
                .next()
                .unwrap_or("the requested type")
                .trim_end_matches(&[',', '.'][..])
        )
    } else {
        let target = line
            .split_whitespace()
            .find(|word| word.starts_with("//") || word.starts_with('@'))
            .unwrap_or("the target");
        format!("for {target}")
    };
    let platform = stderr
        .split_whitespace()
        .find(|word| word.contains("platforms//") || word.contains("//platforms"))
        .map(|word| {
            word.trim_matches(|ch: char| matches!(ch, '\'' | '"' | ',' | ':' | '.' | '(' | ')'))
        });
    let on = platform.map_or(String::new(), |platform| format!(" on platform {platform}"));
    Some(Hint {
        code: CODE_NO_TOOLCHAIN,
        next: format!(
            "next: no matching toolchain {subject}{on}; run `dx status` to see the toolchains and platforms dx pins, then run the command again."
        ),
    })
}

fn shm_full(stderr: &str) -> Option<Hint> {
    (stderr.contains("No space left on device") && stderr.contains("/dev/shm")).then(|| Hint {
        code: CODE_DISK_FULL,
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
        code: CODE_PATH_TOO_LONG,
        next: concat!(
            "next: a Windows path is too long; add `startup --output_user_root=C:/b` to .bazelrc for a short output root (see ",
            docs_url!("cli/commands/windows"),
            "), then run the command again."
        )
        .to_owned(),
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
    without_colour(line).starts_with("WARNING: ")
}

fn without_colour(line: &str) -> &str {
    let mut rest = line.trim_start_matches('\r');
    while let Some(sequence) = rest.strip_prefix("\u{1b}[") {
        let end = sequence
            .find(|ch: char| ('@'..='~').contains(&ch))
            .map_or(sequence.len(), |at| at + 1);
        rest = sequence
            .get(end..)
            .unwrap_or_default()
            .trim_start_matches('\r');
    }
    rest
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
    let named = first_url(stderr).map_or_else(|| "a download".to_owned(), ToOwned::to_owned);
    Some(Hint {
        code: CODE_FETCH_FAILED,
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
    let named = first_url(stderr).map_or_else(|| "a download".to_owned(), ToOwned::to_owned);
    Some(Hint {
        code: CODE_FETCH_FAILED,
        next: format!(
            "next: Bazel could not fetch {named}; check the network and proxy settings (HTTPS_PROXY) and the URL, or point at a populated cache with `--repository_cache`, then run the command again."
        ),
    })
}

fn first_url(stderr: &str) -> Option<&str> {
    stderr
        .split(|ch: char| {
            ch.is_whitespace() || matches!(ch, '[' | ']' | '(' | ')' | '\'' | '"' | ',')
        })
        .find(|word| word.starts_with("http://") || word.starts_with("https://"))
        .map(|word| word.trim_end_matches(&[':', '.'][..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dx_module_bazel::ModuleFile;

    fn code(stderr: &str) -> Option<&'static str> {
        classify(stderr).map(|hint| hint.code)
    }

    fn hint(code: &'static str, next: &str) -> Option<Hint> {
        Some(Hint {
            code,
            next: next.to_owned(),
        })
    }

    fn undeclared(subject: &str) -> Option<Hint> {
        hint(
            "stale_generated",
            &format!(
                "next: {subject} is not a declared dependency, so the BUILD files are probably stale after a new import or include; run `dx generate --apply` and run the command again."
            ),
        )
    }

    fn untrusted(named: &str) -> Option<Hint> {
        hint(
            "fetch_failed",
            &format!(
                "next: Bazel does not trust the certificate for {named}; add your company CA to Bazel's Java trust store as https://devhusdk.github.io/rules_dx/docs/proxy-and-ca.html shows, then run the command again."
            ),
        )
    }

    fn unfetched(named: &str) -> Option<Hint> {
        hint(
            "fetch_failed",
            &format!(
                "next: Bazel could not fetch {named}; check the network and proxy settings (HTTPS_PROXY) and the URL, or point at a populated cache with `--repository_cache`, then run the command again."
            ),
        )
    }

    #[test]
    fn lockfile_drift_points_at_dx_update() {
        assert_eq!(
            classify(
                "ERROR: MODULE.bazel.lock is no longer up-to-date because: the root module file changed. Please run `bazel mod deps --lockfile_mode=update`",
            ),
            hint(
                "lockfile_drift",
                "next: MODULE.bazel.lock is out of date; run `dx update --apply` (or `bazel mod deps --lockfile_mode=update`) and run the command again."
            )
        );
    }

    #[test]
    fn a_missing_package_points_at_dx_generate() {
        assert_eq!(
            classify(
                "ERROR: no such package 'gen/app': BUILD file not found in any of the following directories. Add a BUILD file"
            ),
            hint(
                "stale_generated",
                "next: package gen/app has no BUILD file, so generated files are missing or stale; run `dx generate --apply` and run the command again."
            )
        );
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
                "ERROR: a/BUILD:1:10: target 'util' not declared in package 'lib' defined by /w/lib/BUILD",
                "util",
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
            assert_eq!(classify(stderr), undeclared(subject), "{stderr}");
        }
    }

    #[test]
    fn fetch_failures_name_the_url() {
        assert_eq!(
            classify(
                "ERROR: Error downloading [https://example.com/a/b.tar.gz] to /x: Unknown host example.com\njava.net.UnknownHostException",
            ),
            unfetched("https://example.com/a/b.tar.gz")
        );
        assert_eq!(
            classify("GET returned 403 Forbidden"),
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
            classify(&format!(
                "{stderr}\nERROR: Error downloading [https://example.com/c.tar.gz] to /x: GET returned 404 Not Found"
            )),
            unfetched("https://example.com/c.tar.gz")
        );
    }

    #[test]
    fn certificate_failures_point_at_the_ca_guide() {
        assert_eq!(
            classify(
                "ERROR: Error downloading [https://bcr.bazel.build/modules/x/MODULE.bazel] to /x: javax.net.ssl.SSLHandshakeException: PKIX path building failed: sun.security.provider.certpath.SunCertPathBuilderException: unable to find valid certification path to requested target",
            ),
            untrusted("https://bcr.bazel.build/modules/x/MODULE.bazel")
        );
        for stderr in [
            "PKIX path building failed",
            "javax.net.ssl.SSLHandshakeException: Remote host terminated the handshake",
        ] {
            assert_eq!(classify(stderr), untrusted("a download"), "{stderr}");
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
            let found = classify(stderr).expect(stderr);
            assert_eq!(found.code, "starlark_fail", "{stderr}");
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
            classify("ERROR: /dev/shm/bazel-sandbox.1/2/execroot: No space left on device"),
            hint(
                "disk_full",
                "next: /dev/shm is full; free it or pass `-- --sandbox_base=` to use the output base instead, then run the command again."
            )
        );
        assert_eq!(classify("ERROR: /tmp/x: No space left on device"), None);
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
                classify(stderr),
                hint(
                    "path_too_long",
                    "next: a Windows path is too long; add `startup --output_user_root=C:/b` to .bazelrc for a short output root (see https://devhusdk.github.io/rules_dx/docs/cli/commands/windows.html), then run the command again."
                ),
                "{stderr}"
            );
        }
    }

    #[test]
    fn a_missing_toolchain_names_the_type_and_points_at_status() {
        assert_eq!(
            classify(
                "ERROR: While resolving toolchains for target //a:b (abc): No matching toolchains found for types @@rules_cc//cc:toolchain_type. Platform @@platforms//os:windows",
            ),
            hint(
                "no_toolchain",
                "next: no matching toolchain for @@rules_cc//cc:toolchain_type on platform @@platforms//os:windows; run `dx status` to see the toolchains and platforms dx pins, then run the command again."
            )
        );
    }

    #[test]
    fn an_incompatible_target_names_the_target() {
        assert_eq!(
            classify(
                "ERROR: Target //a:b is incompatible and cannot be built, but was explicitly requested."
            ),
            hint(
                "no_toolchain",
                "next: no matching toolchain for //a:b; run `dx status` to see the toolchains and platforms dx pins, then run the command again."
            )
        );
    }

    #[test]
    fn a_missing_module_names_the_module_and_version() {
        assert_eq!(
            classify(
                "ERROR: Error computing the main repository mapping: in module dependency chain <root> -> nonexistent_mod@1.0: module nonexistent_mod@1.0 not found in registries:\n* https://raw.githubusercontent.com/x/MODULE.bazel: not found",
            ),
            hint(
                "module_not_found",
                "next: module nonexistent_mod 1.0 is not in the configured registries; check its name and version in MODULE.bazel and the --registry settings, then run the command again."
            )
        );
    }

    #[test]
    fn a_missing_rules_dx_names_the_registries_then_an_override_that_module_bazel_accepts() {
        let hint = classify(
            "ERROR: Error computing the main repository mapping: in module dependency chain <root> -> rules_dx@1.2.3: module rules_dx@1.2.3 not found in registries:\n* https://bcr.bazel.build/modules/rules_dx/1.2.3/MODULE.bazel: not found",
        )
        .expect("a missing module has a hint");
        assert_eq!(hint.code, "module_not_found");
        let (advice, rest) = hint.next.split_once('`').expect("a line to paste");
        assert!(advice.contains("--registry"), "{advice}");
        let (snippet, _) = rest.split_once('`').expect("the line ends");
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
}
