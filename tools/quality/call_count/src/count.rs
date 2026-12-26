use alloc::collections::BTreeMap;
use core::fmt;
use core::time::Duration;
use std::ffi::OsString;
use std::fs;
use std::path::{self, Path, PathBuf};
use std::process::Command;

use dx_process_core::capture;

use crate::calls::{self, Call};

const GENERATE_TIMEOUT: Duration = Duration::from_mins(30);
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
}

impl Count {
    fn add(&mut self, written: Vec<Call>, restored: Vec<Call>) {
        let mut left: BTreeMap<Call, usize> = BTreeMap::new();
        for call in restored {
            let count = left.entry(call).or_default();
            *count = count.saturating_add(1);
        }
        for call in written {
            self.total = self.total.saturating_add(1);
            if call.function == "package" {
                continue;
            }
            if let Some(count) = left.get_mut(&call).filter(|count| **count > 0) {
                *count = count.saturating_sub(1);
                self.generated = self.generated.saturating_add(1);
                if call
                    .name
                    .is_some_and(|name| SOURCE_LIST_NAMES.contains(&name.as_str()))
                {
                    self.source_lists = self.source_lists.saturating_add(1);
                }
            }
        }
    }
}

impl fmt::Display for Count {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let &Self {
            total,
            generated,
            source_lists,
        } = self;
        let by_hand = total.saturating_sub(generated);
        writeln!(f, "{by_hand} hand-written calls in BUILD files")?;
        writeln!(
            f,
            "{total} calls in total, {generated} generated, {source_lists} of those named {}",
            SOURCE_LIST_NAMES.join(" or ")
        )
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

    fn count_in(&self, checkout: &Path, copy: &Path) -> Result<Count, String> {
        let mut written = Vec::new();
        for file in tracked_files(checkout)? {
            let from = checkout.join(&file);
            let to = copy.join(&file);
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
            }
            if is_build_file(&file) {
                let build = calls::read(&file, &read(&from)?)?;
                fs::write(&to, build.without_calls)
                    .map_err(|error| format!("cannot write {}: {error}", to.display()))?;
                written.push((file, build.calls));
            } else {
                let _bytes = fs::copy(&from, &to)
                    .map_err(|error| format!("cannot copy {}: {error}", from.display()))?;
            }
        }
        self.run(copy)?;
        let mut count = Count::default();
        for (file, calls) in written {
            let restored = calls::read(&file, &read(&copy.join(&file))?)?;
            count.add(calls, restored.calls);
        }
        Ok(count)
    }

    fn run(&self, copy: &Path) -> Result<(), String> {
        let program = path::absolute(&self.program)
            .map_err(|error| format!("cannot find {}: {error}", self.program.display()))?;
        let ran = capture::run_captured(
            Command::new(program)
                .args(&self.args)
                .current_dir(copy)
                .env("BUILD_WORKSPACE_DIRECTORY", copy)
                .env("BUILD_WORKING_DIRECTORY", copy),
            GENERATE_TIMEOUT,
        )
        .map_err(|error| format!("the generator did not finish: {error}"))?;
        if ran.code == Some(0) {
            Ok(())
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

    fn script(body: &str) -> impl FnOnce(&std::path::Path) -> PathBuf {
        move |work| {
            let path = work.join("generator");
            shell_script(&path, body);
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
        ] {
            let error = count(&[("BUILD.bazel", text)], script(generator), &[]).unwrap_err();
            assert!(error.contains(message), "{error}");
        }
    }

    #[test]
    fn the_real_generator_restores_a_target_whose_import_only_a_hand_written_call_provides() {
        let files = [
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
        ];
        let real = |_: &std::path::Path| dx_testing::env_file("PARTIAL_GAZELLE");
        assert_eq!(
            count(&files, real, &REAL_ARGS),
            Ok(Count {
                total: 3,
                generated: 1,
                source_lists: 0,
            })
        );
    }

    #[test]
    fn a_language_that_stops_for_more_than_an_import_fails_the_count() {
        let files = [
            ("MODULE.bazel", "module(name = \"shop\")\n"),
            ("cart/cart.ts", "export {};\n"),
        ];
        let real = |_: &std::path::Path| dx_testing::env_file("PARTIAL_GAZELLE");
        let error = count(&files, real, &REAL_ARGS).unwrap_err();
        assert!(
            error.contains("typescript: cart: no tsconfig.json"),
            "{error}"
        );
    }

    #[test]
    fn the_hand_written_calls_are_the_first_line() {
        let count = Count {
            total: 9,
            generated: 4,
            source_lists: 2,
        };
        assert_eq!(
            count.to_string(),
            "5 hand-written calls in BUILD files\n9 calls in total, 4 generated, 2 of those named corpus_sources or module_srcs\n"
        );
    }
}
