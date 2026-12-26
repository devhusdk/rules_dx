use alloc::collections::{BTreeMap, BTreeSet};
use core::cmp::Reverse;
use core::fmt;
use core::mem;
use core::time::Duration;
use std::ffi::OsString;
use std::fs;
use std::path::{self, Path, PathBuf};
use std::process::Command;

use dx_process_core::capture;
use serde_json::{Value, json};

use crate::calls::{self, Call};

const GENERATE_TIMEOUT: Duration = Duration::from_mins(30);
const REPORT_ENV: &str = "PARTIAL_GAZELLE_REPORT";
const LIST_UPDATED: [&str; 2] = ["-lang=dx_dispatch", "-mode=print"];
const SHOWN_KINDS: usize = 10;
const SOURCE_LIST_NAMES: [&str; 2] = ["corpus_sources", "module_srcs"];

pub(crate) struct Generator {
    pub program: PathBuf,
    pub args: Vec<OsString>,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Count {
    pub total: usize,
    pub generated: usize,
    pub source_lists: usize,
    pub packages: usize,
    pub kinds: BTreeMap<String, usize>,
    pub not_counted: Failures,
}

type Failures = BTreeMap<String, BTreeSet<String>>;

struct Report {
    updated: BTreeSet<String>,
    failures: Failures,
}

impl Count {
    const fn by_hand(&self) -> usize {
        self.total.saturating_sub(self.generated)
    }

    pub(crate) fn to_json(&self) -> Value {
        let not_counted: Vec<Value> = self
            .not_counted
            .iter()
            .map(|(package, errors)| json!({"package": package, "errors": errors}))
            .collect();
        json!({
            "complete": self.not_counted.is_empty(),
            "hand_written": self.by_hand(),
            "total": self.total,
            "generated": self.generated,
            "source_lists": self.source_lists,
            "packages": self.packages,
            "kinds": self.kinds,
            "not_counted": not_counted,
        })
    }

    fn add(&mut self, written: Vec<Call>, restored: Vec<Call>) {
        self.packages = self.packages.saturating_add(1);
        let generated = find_generated(&written, restored);
        for (call, is_generated) in written.into_iter().zip(generated) {
            self.total = self.total.saturating_add(1);
            if is_generated {
                self.generated = self.generated.saturating_add(1);
                if call
                    .name
                    .is_some_and(|name| SOURCE_LIST_NAMES.contains(&name.as_str()))
                {
                    self.source_lists = self.source_lists.saturating_add(1);
                }
            } else {
                let count = self.kinds.entry(call.function).or_default();
                *count = count.saturating_add(1);
            }
        }
    }
}

fn find_generated(written: &[Call], mut restored: Vec<Call>) -> Vec<bool> {
    let mut generated = vec![false; written.len()];
    let mut renamed = BTreeMap::new();
    for same in [same_name, same_sources, same_sources] {
        for (call, is_generated) in written.iter().zip(&mut generated) {
            if *is_generated || call.function == "package" {
                continue;
            }
            if let Some(index) = restored.iter().position(|other| same(call, other)) {
                *is_generated = true;
                if let (Some(new), Some(kept)) = (restored.swap_remove(index).name, &call.name) {
                    let _old = renamed.insert(format!(":{new}"), format!(":{kept}"));
                }
            }
        }
        for call in &mut restored {
            call.sources = mem::take(&mut call.sources)
                .into_iter()
                .map(|source| renamed.get(&source).cloned().unwrap_or(source))
                .collect();
        }
    }
    generated
}

fn same_name(written: &Call, restored: &Call) -> bool {
    written.function == restored.function && written.name == restored.name
}

fn same_sources(written: &Call, restored: &Call) -> bool {
    written.function == restored.function
        && !written.sources.is_empty()
        && written.sources == restored.sources
}

impl fmt::Display for Count {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let &Self {
            total,
            generated,
            source_lists,
            packages,
            ref kinds,
            ref not_counted,
        } = self;
        let by_hand = self.by_hand();
        if not_counted.is_empty() {
            writeln!(f, "{by_hand} hand-written calls in {packages} packages")?;
        } else {
            writeln!(
                f,
                "INCOMPLETE: {by_hand} hand-written calls in {packages} packages, {} packages not counted",
                not_counted.len()
            )?;
        }
        writeln!(
            f,
            "{total} calls in total, {generated} generated, {source_lists} of those named {}",
            SOURCE_LIST_NAMES.join(" or ")
        )?;
        let mut kinds: Vec<_> = kinds.iter().collect();
        kinds.sort_by_key(|&(_, count)| Reverse(count));
        writeln!(f, "most hand-written:")?;
        for (function, count) in kinds.into_iter().take(SHOWN_KINDS) {
            writeln!(f, "  {count} {function}")?;
        }
        if !not_counted.is_empty() {
            writeln!(f, "not counted:")?;
        }
        for (package, errors) in not_counted {
            writeln!(f, "  //{package}")?;
            for error in errors {
                writeln!(f, "    {}", error.replace('\n', "\n    "))?;
            }
        }
        Ok(())
    }
}

impl Generator {
    pub(crate) fn count(&self, checkout: &Path, scratch: &Path) -> Result<Count, String> {
        let copy = tempfile::Builder::new()
            .prefix("call-count-")
            .tempdir_in(scratch)
            .map_err(|error| format!("cannot write below {}: {error}", scratch.display()))?;
        let count = self.count_in(checkout, copy.path());
        copy.close()
            .map_err(|error| format!("cannot remove the copy: {error}"))?;
        count
    }

    fn count_in(&self, checkout: &Path, scratch: &Path) -> Result<Count, String> {
        let copy = &scratch.join("checkout");
        let report = &scratch.join("report.json");
        let mut builds = Vec::new();
        for file in tracked_files(checkout)? {
            let from = checkout.join(&file);
            let to = copy.join(&file);
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
            }
            let _bytes = fs::copy(&from, &to)
                .map_err(|error| format!("cannot copy {}: {error}", from.display()))?;
            if is_build_file(&file) {
                let build = calls::read(&file, &read(&from)?)?;
                builds.push((file, build));
            }
        }
        let updated = self.run(copy, report, &LIST_UPDATED)?.updated;
        let is_updated = |file: &str| updated.contains(package_of(file));
        for (file, build) in &builds {
            if is_updated(file) {
                let to = copy.join(file);
                fs::write(&to, &build.without_calls)
                    .map_err(|error| format!("cannot write {}: {error}", to.display()))?;
            }
        }
        let packages: BTreeSet<_> = builds.iter().map(|(file, _)| package_of(file)).collect();
        let mut not_counted = self.run(copy, report, &[])?.failures;
        not_counted.retain(|package, _| packages.contains(package.as_str()));
        let mut count = Count {
            not_counted,
            ..Count::default()
        };
        for (file, build) in builds {
            if count.not_counted.contains_key(package_of(&file)) {
                continue;
            }
            let restored = if is_updated(&file) {
                calls::read(&file, &read(&copy.join(&file))?)?.calls
            } else {
                Vec::new()
            };
            count.add(build.calls, restored);
        }
        Ok(count)
    }

    fn run(&self, copy: &Path, report: &Path, more_args: &[&str]) -> Result<Report, String> {
        let program = path::absolute(&self.program)
            .map_err(|error| format!("cannot find {}: {error}", self.program.display()))?;
        let ran = capture::run_captured(
            Command::new(program)
                .args(&self.args)
                .args(more_args)
                .current_dir(copy)
                .env("BUILD_WORKSPACE_DIRECTORY", copy)
                .env(REPORT_ENV, report)
                .env("BUILD_WORKING_DIRECTORY", copy),
            GENERATE_TIMEOUT,
        )
        .map_err(|error| format!("the generator did not finish: {error}"))?;
        if ran.code == Some(0) {
            parse_report(&read(report)?)
        } else {
            Err(format!(
                "the generator failed, so nothing was counted:\n{}",
                String::from_utf8_lossy(&ran.stderr)
            ))
        }
    }
}

fn tracked_files(checkout: &Path) -> Result<Vec<String>, String> {
    let listed = capture::run_git(checkout, &["ls-files", "-z"])
        .map_err(|error| format!("cannot list the tracked files: {error}"))?;
    let listed = String::from_utf8(listed)
        .map_err(|error| format!("a tracked file has a name that is not UTF-8: {error}"))?;
    Ok(listed.split_terminator('\0').map(str::to_owned).collect())
}

fn parse_report(text: &str) -> Result<Report, String> {
    let unreadable = || format!("the generator wrote a report in an unknown form: {text}");
    let mut report: BTreeMap<String, Value> =
        serde_json::from_str(text).map_err(|error| format!("{}: {error}", unreadable()))?;
    let mut take = |key: &str| report.remove(key).ok_or_else(unreadable);
    let updated = serde_json::from_value(take("updated")?)
        .map_err(|error| format!("{}: {error}", unreadable()))?;
    let listed: Vec<BTreeMap<String, String>> = serde_json::from_value(take("failures")?)
        .map_err(|error| format!("{}: {error}", unreadable()))?;
    let mut failures = Failures::new();
    for mut failure in listed {
        let package = failure.remove("package").ok_or_else(unreadable)?;
        let error = failure.remove("error").ok_or_else(unreadable)?;
        let _new = failures.entry(package).or_default().insert(error);
    }
    Ok(Report { updated, failures })
}

fn package_of(file: &str) -> &str {
    file.rsplit_once('/').map_or("", |(package, _)| package)
}

fn is_build_file(file: &str) -> bool {
    let name = file.rsplit_once('/').map_or(file, |(_, name)| name);
    matches!(name, "BUILD" | "BUILD.bazel")
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{Count, Generator};
    use alloc::collections::BTreeMap;
    use dx_testing::{shell_script, write};
    use std::fs;
    use std::path::PathBuf;

    const REAL_ARGS: [&str; 2] = ["update", "-bzlmod"];

    fn count(
        files: &[(&str, &str)],
        generator: impl FnOnce(&std::path::Path) -> PathBuf,
        args: &[&str],
    ) -> Result<Count, String> {
        let (_scratch, work) = dx_testing::canonical_tempdir("call_count");
        let checkout = work.join("checkout");
        for &(path, text) in files {
            write(&checkout.join(path), text);
        }
        dx_test_git::init_main(&checkout, &work);
        dx_test_git::commit_all(&checkout, &work, "files");
        write(&checkout.join("untracked/BUILD.bazel"), "a(name = \"u\")\n");
        let scratch = work.join("scratch");
        fs::create_dir_all(&scratch).expect("create the scratch");
        let result = Generator {
            program: generator(&work),
            args: args.iter().map(Into::into).collect(),
        }
        .count(&checkout, &scratch);
        assert_eq!(
            fs::read_dir(&scratch).expect("list the scratch").count(),
            0,
            "the copy is removed"
        );
        for &(path, text) in files {
            assert_eq!(
                fs::read_to_string(checkout.join(path)).expect("a source file"),
                text
            );
        }
        result
    }

    fn kinds<const N: usize>(counts: [(&str, usize); N]) -> BTreeMap<String, usize> {
        counts.map(|(kind, count)| (kind.to_owned(), count)).into()
    }

    fn script(body: &str) -> impl FnOnce(&std::path::Path) -> PathBuf {
        move |work| {
            let path = work.join("generator");
            shell_script(
                &path,
                &format!(
                    "echo '{{\"updated\":[\"\",\"sub\"],\"failures\":[]}}' > \"$PARTIAL_GAZELLE_REPORT\"\ncase \"$*\" in *-mode=print) exit 0 ;; esac\n{body}"
                ),
            );
            path
        }
    }

    #[test]
    fn a_call_is_generated_when_it_comes_back_in_its_file_with_its_function_and_name() {
        let files = [
            (
                "BUILD.bazel",
                "package(features = [])\na(name = \"x\")\na(name = \"y\")\nb(name = \"z\")\nmodule_srcs(name = \"module_srcs\")\nreal(name = \"corpus_sources\")\n",
            ),
            ("sub/BUILD", "a(name = \"x\")\ne([])\ne([1])\n"),
            ("sub/notes.txt", "kept"),
        ];
        let generator = r#"[ "$*" = "one two" ] && [ "$PWD" = "$BUILD_WORKSPACE_DIRECTORY" ] || exit 9
[ "$(cat sub/notes.txt)" = kept ] && [ ! -e untracked ] || exit 8
! grep -q '(name' BUILD.bazel sub/BUILD || exit 7
cat >> BUILD.bazel <<'EOF'
a(name = "x")
a(name = "z")
module_srcs(name = "module_srcs")
real(name = "corpus_sources")
new(name = "new")
EOF
echo 'e([2])' >> sub/BUILD
"#;
        assert_eq!(
            count(&files, script(generator), &["one", "two"]),
            Ok(Count {
                total: 9,
                generated: 4,
                source_lists: 2,
                packages: 2,
                kinds: kinds([("a", 2), ("b", 1), ("e", 1), ("package", 1)]),
                ..Count::default()
            })
        );
    }

    #[test]
    fn a_failed_generator_or_an_unreadable_file_fails_the_count() {
        for (text, generator, message) in [
            ("a(name = \"x\")\n", "echo broken >&2; exit 1\n", "broken"),
            ("a(name = \"x\")\n", "rm BUILD.bazel\n", "BUILD.bazel"),
            (
                "a(name = \"x\")\n",
                "echo 'a(' > BUILD.bazel\n",
                "BUILD.bazel",
            ),
            ("a(\n", "", "BUILD.bazel"),
            (
                "a(name = \"x\")\n",
                "echo '{\"updated\":[],\"failures\":[{}]}' > \"$PARTIAL_GAZELLE_REPORT\"\n",
                "unknown form",
            ),
        ] {
            let error = count(&[("BUILD.bazel", text)], script(generator), &[]).unwrap_err();
            assert!(error.contains(message), "{error}");
        }
    }

    #[test]
    fn the_real_generator_decides_which_calls_are_generated() {
        let counted = |total, generated, packages, by_hand| Count {
            total,
            generated,
            packages,
            kinds: by_hand,
            ..Count::default()
        };
        for (case, files, want) in [
            (
                "an import that only a hand-written call provides",
                vec![
                    ("MODULE.bazel", "module(name = \"shop\")\n"),
                    ("go.mod", "module example.com/shop\n\ngo 1.26\n"),
                    (
                        "cart/cart.go",
                        "package cart\n\nimport \"example.com/shop/prices\"\n\nvar Total = prices.Total\n",
                    ),
                    (
                        "cart/BUILD.bazel",
                        "load(\"@rules_dx//go:defs.bzl\", \"go_library\")\n\ngo_library(\n    name = \"cart\",\n    srcs = [\"cart.go\"],\n    importpath = \"example.com/shop/cart\",\n    deps = [\"//made:prices\"],\n)\n",
                    ),
                    (
                        "made/BUILD.bazel",
                        "load(\"@rules_dx//go:defs.bzl\", \"go_library\")\n\ngenrule(\n    name = \"prices_go\",\n    outs = [\"prices.go\"],\n    cmd = \"echo\",\n)\n\ngo_library(\n    name = \"prices\",\n    srcs = [\":prices_go\"],\n    importpath = \"example.com/shop/prices\",\n)\n",
                    ),
                ],
                counted(3, 1, 2, kinds([("genrule", 1), ("go_library", 1)])),
            ),
            (
                "packages the generator leaves alone",
                vec![
                    ("MODULE.bazel", "module(name = \"shop\")\n"),
                    (
                        "BUILD.bazel",
                        "load(\"@rules_dx//core/quality:fixtures.bzl\", \"real_source_target\")\n\n# gazelle:dx_rust_corpus true\n# gazelle:exclude excluded\n\nreal_source_target(\n    name = \"corpus_sources\",\n    starlark_srcs = [\"BUILD.bazel\"],\n    tags = [\"corpus\"],\n)\n",
                    ),
                    (
                        "excluded/BUILD.bazel",
                        "load(\"@bazel_skylib//:bzl_library.bzl\", \"starlark_library\")\n\nstarlark_library(\n    name = \"a\",\n    srcs = [\"a.bzl\"],\n    visibility = [\"//visibility:public\"],\n)\n",
                    ),
                    ("excluded/a.bzl", "A = 1\n"),
                    (
                        "ignored/BUILD.bazel",
                        "# gazelle:ignore\n\nfilegroup(name = \"b\")\n",
                    ),
                ],
                Count {
                    source_lists: 1,
                    ..counted(3, 1, 3, kinds([("filegroup", 1), ("starlark_library", 1)]))
                },
            ),
            (
                "a library and its test with names of their own, beside a second library of the same kind",
                vec![
                    ("MODULE.bazel", "module(name = \"shop\")\n"),
                    (
                        "prices/src/lib.rs",
                        "#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds() {}\n}\n",
                    ),
                    (
                        "prices/BUILD.bazel",
                        "load(\"@rules_dx//rust:defs.bzl\", \"rust_library\", \"rust_test\")\n\nrust_library(\n    name = \"dx_prices\",\n    srcs = [\"src/lib.rs\"],\n)\n\nrust_library(\n    name = \"dx_made\",\n    srcs = [\":made.rs\"],\n)\n\nrust_test(\n    name = \"dx_prices_test\",\n    crate = \":dx_prices\",\n)\n",
                    ),
                ],
                counted(3, 2, 1, kinds([("rust_library", 1)])),
            ),
            (
                "a directory without a BUILD file that the generator refuses",
                vec![
                    ("MODULE.bazel", "module(name = \"shop\")\n"),
                    ("shop/BUILD.bazel", "filegroup(name = \"cart\")\n"),
                    ("shop/bare/cart.ts", "export {};\n"),
                ],
                counted(1, 0, 1, kinds([("filegroup", 1)])),
            ),
        ] {
            let real = |_: &std::path::Path| dx_testing::env_file("PARTIAL_GAZELLE");
            assert_eq!(count(&files, real, &REAL_ARGS), Ok(want), "{case}");
        }
    }

    #[test]
    fn a_package_that_fails_is_not_counted_and_the_one_after_it_is() {
        let library = |rule: &str, name: &str, src: &str| {
            format!(
                "load(\"@rules_dx//{rule}:defs.bzl\", \"{rule}_library\")\n\n{rule}_library(\n    name = \"{name}\",\n    srcs = [\"{src}\"],\n)\n"
            )
        };
        let bad_ts = library("typescript", "cart", "cart.ts");
        let good_ts = library("typescript", "prices", "prices.ts");
        let bad_rust = library("rust", "bad", "src/lib.rs");
        let good_rust = library("rust", "good", "src/lib.rs");
        let crate_named = |name: &str| {
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n")
        };
        let broken = format!("{}\n[lib]\npath = \"src/gone.rs\"\n", crate_named("bad"));
        let whole = crate_named("good");
        for (files, failed, message) in [
            (
                [
                    ("MODULE.bazel", "module(name = \"shop\")\n"),
                    ("bad/cart.ts", "export {};\n"),
                    ("bad/BUILD.bazel", bad_ts.as_str()),
                    ("good/tsconfig.json", "{}\n"),
                    ("good/prices.ts", "export {};\n"),
                    ("good/BUILD.bazel", good_ts.as_str()),
                ],
                "bad",
                "no tsconfig.json",
            ),
            (
                [
                    ("bad/Cargo.toml", broken.as_str()),
                    ("bad/src/lib.rs", ""),
                    ("bad/BUILD.bazel", bad_rust.as_str()),
                    ("good/Cargo.toml", whole.as_str()),
                    ("good/src/lib.rs", ""),
                    ("good/BUILD.bazel", good_rust.as_str()),
                ],
                "bad",
                "src/gone.rs does not exist",
            ),
        ] {
            let real = |_: &std::path::Path| dx_testing::env_file("PARTIAL_GAZELLE");
            let count = count(&files, real, &REAL_ARGS).expect("a count");
            assert_eq!(
                (count.total, count.generated, count.packages),
                (1, 1, 1),
                "{count}"
            );
            let errors: Vec<_> = count.not_counted.iter().collect();
            assert!(
                matches!(errors.as_slice(), [(package, errors)] if *package == failed
                    && errors.iter().any(|error| error.contains(message))),
                "{count}"
            );
        }
    }

    #[test]
    fn the_output_says_whether_the_count_is_complete() {
        let mut count = Count {
            total: 9,
            generated: 4,
            source_lists: 2,
            packages: 3,
            kinds: kinds([("a", 1), ("b", 4)]),
            ..Count::default()
        };
        assert_eq!(
            count.to_string(),
            "5 hand-written calls in 3 packages\n9 calls in total, 4 generated, 2 of those named corpus_sources or module_srcs\nmost hand-written:\n  4 b\n  1 a\n"
        );
        assert_eq!(count.to_json()["complete"], true);
        count.not_counted = [("a/b".to_owned(), ["broken\nmore".to_owned()].into())].into();
        assert_eq!(
            count.to_string(),
            "INCOMPLETE: 5 hand-written calls in 3 packages, 1 packages not counted\n9 calls in total, 4 generated, 2 of those named corpus_sources or module_srcs\nmost hand-written:\n  4 b\n  1 a\nnot counted:\n  //a/b\n    broken\n    more\n"
        );
        assert_eq!(
            count.to_json(),
            serde_json::json!({
                "complete": false,
                "hand_written": 5,
                "total": 9,
                "generated": 4,
                "source_lists": 2,
                "packages": 3,
                "kinds": {"a": 1, "b": 4},
                "not_counted": [{"package": "a/b", "errors": ["broken\nmore"]}],
            })
        );
    }
}
