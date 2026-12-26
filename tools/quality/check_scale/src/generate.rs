use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub(crate) const TARGETS_PER_PACKAGE: usize = 2;

const SEED: u64 = 23;
const PACKAGES_PER_GROUP: usize = 100;
const MAX_DEPS: usize = 3;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mix {
    Go,
    Mixed,
}

impl Mix {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        match name {
            "go" => Some(Self::Go),
            "mixed" => Some(Self::Mixed),
            _ => None,
        }
    }

    const fn languages(self) -> &'static [Language] {
        match self {
            Self::Go => &[Language::Go],
            Self::Mixed => &[Language::Go, Language::Python, Language::Rust],
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Language {
    Go,
    Python,
    Rust,
}

struct Package {
    group: usize,
    language: Language,
    number: usize,
}

impl Package {
    fn name(&self) -> String {
        format!("pkg{:05}", self.number)
    }

    fn dir(&self) -> String {
        format!("group{:03}/{}", self.group, self.name())
    }

    fn files(&self, deps: &[&Self], salt: u64) -> [(&'static str, String); 3] {
        match self.language {
            Language::Go => self.go(deps, salt),
            Language::Python => self.python(deps, salt),
            Language::Rust => self.rust(deps, salt),
        }
    }

    fn go(&self, deps: &[&Self], salt: u64) -> [(&'static str, String); 3] {
        let name = self.name();
        let mut imports = String::new();
        if !deps.is_empty() {
            imports.push_str("import (\n");
            for dep in deps {
                writeln!(imports, "\t\"example.com/scale/{}\"", dep.dir()).unwrap_or_default();
            }
            imports.push_str(")\n\n");
        }
        let calls = calls(deps, |dep| format!("{}.Value(input)", dep.name()));
        [
            (
                "BUILD.bazel",
                format!(
                    r#"load("@rules_dx//go:defs.bzl", "go_library", "go_test")

go_library(
    name = "{name}",
    srcs = ["value.go"],
    importpath = "example.com/scale/{}",
    visibility = ["//visibility:public"],
{})

go_test(
    name = "{name}_test",
    srcs = ["value_test.go"],
    embed = [":{name}"],
)
"#,
                    self.dir(),
                    deps_attr(deps),
                ),
            ),
            (
                "value.go",
                format!(
                    "package {name}\n\n{imports}func Value(input int) int {{\n\treturn input + {salt}{calls}\n}}\n"
                ),
            ),
            (
                "value_test.go",
                format!(
                    "package {name}\n\nimport \"testing\"\n\nfunc TestValue(t *testing.T) {{\n\tt.Parallel()\n\tif Value(1) <= Value(0) {{\n\t\tt.Fatal(\"Value does not grow\")\n\t}}\n}}\n"
                ),
            ),
        ]
    }

    fn python(&self, deps: &[&Self], salt: u64) -> [(&'static str, String); 3] {
        let name = self.name();
        let mut imports = String::new();
        for dep in deps {
            writeln!(
                imports,
                "from {}.value import value as {}_value",
                dep.dir().replace('/', "."),
                dep.name()
            )
            .unwrap_or_default();
        }
        if !deps.is_empty() {
            imports.push('\n');
        }
        let calls = calls(deps, |dep| format!("{}_value(number)", dep.name()));
        let module = self.dir().replace('/', ".");
        [
            (
                "BUILD.bazel",
                format!(
                    r#"load("@rules_dx//python:defs.bzl", "python_binary", "python_library")

python_library(
    name = "{name}",
    srcs = ["value.py"],
    visibility = ["//visibility:public"],
{})

python_binary(
    name = "{name}_bin",
    srcs = ["main.py"],
    main = "main.py",
    deps = [":{name}"],
)
"#,
                    deps_attr(deps),
                ),
            ),
            (
                "value.py",
                format!(
                    "\"\"\"Value of {name}.\"\"\"\n\n{imports}\ndef value(number: int) -> int:\n    \"\"\"Return the value.\"\"\"\n    return number + {salt}{calls}\n"
                ),
            ),
            (
                "main.py",
                format!(
                    "\"\"\"Print the value of {name}.\"\"\"\n\nfrom {module}.value import value\n\nif __name__ == \"__main__\":\n    print(value(1))\n"
                ),
            ),
        ]
    }

    fn rust(&self, deps: &[&Self], salt: u64) -> [(&'static str, String); 3] {
        let name = self.name();
        let calls = calls(deps, |dep| format!("{}::value(input)", dep.name()));
        [
            (
                "BUILD.bazel",
                format!(
                    r#"load("@rules_dx//rust:defs.bzl", "rust_library", "rust_test")

rust_library(
    name = "{name}",
    srcs = ["value.rs"],
    crate_root = "value.rs",
    visibility = ["//visibility:public"],
{})

rust_test(
    name = "{name}_test",
    srcs = ["value_test.rs"],
    crate_root = "value_test.rs",
    deps = [":{name}"],
)
"#,
                    deps_attr(deps),
                ),
            ),
            (
                "value.rs",
                format!(
                    "#[must_use]\npub fn value(input: u64) -> u64 {{\n    input + {salt}{calls}\n}}\n"
                ),
            ),
            (
                "value_test.rs",
                format!(
                    "#[test]\nfn value_grows() {{\n    assert!({name}::value(1) > {name}::value(0));\n}}\n"
                ),
            ),
        ]
    }
}

fn calls(deps: &[&Package], call: impl Fn(&Package) -> String) -> String {
    let mut sum = String::new();
    for dep in deps {
        write!(sum, " + {}", call(dep)).unwrap_or_default();
    }
    sum
}

fn deps_attr(deps: &[&Package]) -> String {
    if deps.is_empty() {
        return String::new();
    }
    let mut attr = "    deps = [\n".to_owned();
    for dep in deps {
        writeln!(attr, "        \"//{}\",", dep.dir()).unwrap_or_default();
    }
    attr.push_str("    ],\n");
    attr
}

struct Random(u64);

impl Random {
    const fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        u64::try_from(limit)
            .ok()
            .and_then(|size| self.next().checked_rem(size))
            .and_then(|value| usize::try_from(value).ok())
            .unwrap_or(0)
    }

    fn pick<'item, T>(&mut self, items: &'item [T]) -> Option<&'item T> {
        items.get(self.below(items.len()))
    }
}

pub(crate) fn sources(targets: usize, mix: Mix) -> BTreeMap<String, String> {
    let mut random = Random(SEED);
    let mut files = BTreeMap::new();
    let mut group: Vec<Package> = Vec::new();
    for number in 0..targets.div_ceil(TARGETS_PER_PACKAGE) {
        if number.is_multiple_of(PACKAGES_PER_GROUP) {
            group.clear();
        }
        let language = random
            .pick(mix.languages())
            .copied()
            .unwrap_or(Language::Go);
        let package = Package {
            group: number.div_euclid(PACKAGES_PER_GROUP),
            language,
            number,
        };
        let earlier: Vec<&Package> = group
            .iter()
            .filter(|other| other.language == language)
            .collect();
        let mut deps: BTreeMap<usize, &Package> = BTreeMap::new();
        for _ in 0..random.below(MAX_DEPS.saturating_add(1)) {
            if let Some(dep) = random.pick(&earlier) {
                let _known = deps.insert(dep.number, dep);
            }
        }
        let deps: Vec<&Package> = deps.into_values().collect();
        let salt = random.next() % 1000;
        for (file, text) in package.files(&deps, salt) {
            let _unique = files.insert(format!("{}/{file}", package.dir()), text);
        }
        group.push(package);
    }
    files
}

pub(crate) fn write_workspace(
    root: &Path,
    rules_dx: &Path,
    targets: usize,
    mix: Mix,
) -> Result<(), String> {
    let mut files = sources(targets, mix);
    let version = fs::read_to_string(rules_dx.join(".bazelversion"))
        .map_err(|error| format!("cannot read the .bazelversion of rules_dx: {error}"))?;
    files.extend(
        [
            (".bazelrc", format!("{}\n", dx_preset::import_line())),
            (".bazelversion", version),
            (
                "MODULE.bazel",
                format!(
                    "module(name = \"scale\")\n\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n{}",
                    dx_module_bazel::local_rules_dx(rules_dx)
                ),
            ),
            ("go.mod", "module example.com/scale\n\ngo 1.24\n".to_owned()),
            (
                dx_preset::PRESET_FILE,
                dx_preset::render(dx_preset::DEFAULT_REPO),
            ),
        ]
        .map(|(path, text)| (path.to_owned(), text)),
    );
    for (path, text) in files {
        let target = root.join(&path);
        target
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&target, text))
            .map_err(|error| format!("cannot write {path}: {error}"))?;
    }
    let patches = dx_adopt::plan_user_patches(root).map_err(|error| error.to_string())?;
    dx_adopt::user_patches::apply(root, &patches, &mut Vec::new())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Mix, sources};
    use alloc::collections::BTreeSet;

    fn declared(text: &str) -> usize {
        text.matches("    name = ").count()
    }

    #[test]
    fn a_size_and_mix_always_give_the_same_files() {
        for mix in [Mix::Go, Mix::Mixed] {
            assert_eq!(sources(500, mix), sources(500, mix), "{mix:?}");
        }
        assert_ne!(sources(500, Mix::Go), sources(500, Mix::Mixed));
    }

    #[test]
    fn a_workspace_has_the_targets_it_is_asked_for() {
        for mix in [Mix::Go, Mix::Mixed] {
            for targets in [2, 200, 1000] {
                let found: usize = sources(targets, mix)
                    .iter()
                    .filter(|(path, _)| path.ends_with("BUILD.bazel"))
                    .map(|(_, text)| declared(text))
                    .sum();
                assert_eq!(found, targets, "{mix:?}");
            }
        }
    }

    #[test]
    fn a_mixed_workspace_has_every_language() {
        let extensions = |mix| -> BTreeSet<String> {
            sources(200, mix)
                .keys()
                .filter_map(|path| Some(path.rsplit_once('.')?.1.to_owned()))
                .collect()
        };
        assert_eq!(
            extensions(Mix::Mixed),
            ["bazel", "go", "py", "rs"].map(str::to_owned).into()
        );
        assert_eq!(
            extensions(Mix::Go),
            ["bazel", "go"].map(str::to_owned).into()
        );
    }

    #[test]
    fn deps_name_earlier_packages_of_the_same_language() {
        let files = sources(1000, Mix::Mixed);
        let mut seen = BTreeSet::new();
        let mut edges = 0_usize;
        for (path, text) in &files {
            let Some(dir) = path.strip_suffix("/BUILD.bazel") else {
                continue;
            };
            let loaded = |build: &str| build.lines().next().map(str::to_owned);
            for dep in text
                .lines()
                .filter_map(|line| line.trim().strip_prefix("\"//")?.strip_suffix("\","))
                .filter(|label| label.starts_with("group"))
            {
                assert!(seen.contains(dep), "{dir} needs {dep}");
                assert_eq!(
                    loaded(&files[&format!("{dep}/BUILD.bazel")]),
                    loaded(text),
                    "{dir} needs {dep}"
                );
                edges += 1;
            }
            let _new = seen.insert(dir);
        }
        assert!(edges > 0, "no package has a dependency");
    }
}
