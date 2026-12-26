use alloc::collections::{BTreeMap, BTreeSet};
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
    Java,
    Mixed,
    Protobuf,
}

impl Mix {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        match name {
            "go" => Some(Self::Go),
            "java" => Some(Self::Java),
            "mixed" => Some(Self::Mixed),
            "protobuf" => Some(Self::Protobuf),
            _ => None,
        }
    }

    const fn languages(self) -> &'static [Language] {
        match self {
            Self::Go => &[Language::Go],
            Self::Java => &[Language::Java],
            Self::Mixed => &[
                Language::Files,
                Language::Go,
                Language::Python,
                Language::Rust,
            ],
            Self::Protobuf => &[Language::Protobuf],
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Language {
    Files,
    Go,
    Java,
    Protobuf,
    Python,
    Rust,
}

#[derive(Clone, Copy)]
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

    fn files(&self, deps: &[Self], salt: u64) -> [(&'static str, String); 3] {
        match self.language {
            Language::Files => self.file_libraries(salt),
            Language::Go => self.go(deps, salt),
            Language::Java => self.java(deps, salt),
            Language::Protobuf => self.protobuf(deps, salt),
            Language::Python => self.python(deps, salt),
            Language::Rust => self.rust(deps, salt),
        }
    }

    fn value_file(&self) -> String {
        let file = match self.language {
            Language::Files => "value.toml",
            Language::Go => "value.go",
            Language::Java => "Value.java",
            Language::Protobuf => "value.proto",
            Language::Python => "value.py",
            Language::Rust => "value.rs",
        };
        format!("{}/{file}", self.dir())
    }

    fn file_libraries(&self, salt: u64) -> [(&'static str, String); 3] {
        let name = self.name();
        [
            (
                "BUILD.bazel",
                format!(
                    r#"load("@rules_dx//core:defs.bzl", "toml_library", "yaml_library")

toml_library(
    name = "{name}",
    srcs = ["value.toml"],
)

yaml_library(
    name = "{name}_list",
    srcs = ["list.yaml"],
)
"#
                ),
            ),
            ("value.toml", format!("value = {salt}\n")),
            ("list.yaml", format!("name: {name}\nvalue: {salt}\n")),
        ]
    }

    fn go(&self, deps: &[Self], salt: u64) -> [(&'static str, String); 3] {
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

    fn java(&self, deps: &[Self], salt: u64) -> [(&'static str, String); 3] {
        let name = self.name();
        let package = self.dir().replace('/', ".");
        let calls = calls(deps, |dep| {
            format!("{}.Value.of(input)", dep.dir().replace('/', "."))
        });
        [
            (
                "BUILD.bazel",
                format!(
                    r#"load("@rules_dx//java:defs.bzl", "java_binary", "java_library")

java_library(
    name = "{name}",
    srcs = ["Value.java"],
    visibility = ["//visibility:public"],
{})

java_binary(
    name = "{name}_bin",
    srcs = ["Main.java"],
    main_class = "{package}.Main",
    deps = [":{name}"],
)
"#,
                    deps_attr(deps),
                ),
            ),
            (
                "Value.java",
                format!(
                    "package {package};\n\n/** The value of {name}. */\npublic final class Value {{\n  private Value() {{}}\n\n  /** Returns the value. */\n  public static int of(final int input) {{\n    return input + {salt}{calls};\n  }}\n}}\n"
                ),
            ),
            (
                "Main.java",
                format!(
                    "package {package};\n\n/** Prints the value of {name}. */\npublic final class Main {{\n  private Main() {{}}\n\n  /** Prints the value. */\n  public static void main(final String[] args) {{\n    System.out.println(Value.of(args.length));\n  }}\n}}\n"
                ),
            ),
        ]
    }

    fn protobuf(&self, deps: &[Self], salt: u64) -> [(&'static str, String); 3] {
        let name = self.name();
        let dir = self.dir();
        let package = dir.replace('/', ".");
        let mut imports = String::new();
        let mut fields = format!("  int32 value_{salt} = 1;\n");
        for (dep, number) in deps.iter().zip(2_u32..) {
            writeln!(imports, "import \"{}/value.proto\";", dep.dir()).unwrap_or_default();
            writeln!(
                fields,
                "  {}.Value {} = {number};",
                dep.dir().replace('/', "."),
                dep.name()
            )
            .unwrap_or_default();
        }
        if !deps.is_empty() {
            imports.push('\n');
        }
        [
            (
                "BUILD.bazel",
                format!(
                    r#"load("@rules_dx//protobuf:defs.bzl", "protobuf_library")

protobuf_library(
    name = "{name}",
    srcs = ["value.proto"],
    visibility = ["//visibility:public"],
{})

protobuf_library(
    name = "{name}_list",
    srcs = ["list.proto"],
    deps = [":{name}"],
)
"#,
                    deps_attr(deps),
                ),
            ),
            (
                "value.proto",
                format!(
                    "syntax = \"proto3\";\n\npackage {package};\n\n{imports}// The value of {name}.\nmessage Value {{\n{fields}}}\n"
                ),
            ),
            (
                "list.proto",
                format!(
                    "syntax = \"proto3\";\n\npackage {package};\n\nimport \"{dir}/value.proto\";\n\n// Many values of {name}.\nmessage ValueList {{\n  repeated Value values = 1;\n}}\n"
                ),
            ),
        ]
    }

    fn python(&self, deps: &[Self], salt: u64) -> [(&'static str, String); 3] {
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

    fn rust(&self, deps: &[Self], salt: u64) -> [(&'static str, String); 3] {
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

fn calls(deps: &[Package], call: impl Fn(&Package) -> String) -> String {
    let mut sum = String::new();
    for dep in deps {
        write!(sum, " + {}", call(dep)).unwrap_or_default();
    }
    sum
}

fn deps_attr(deps: &[Package]) -> String {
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

struct Node {
    deps: Vec<Package>,
    package: Package,
    salt: u64,
}

impl Node {
    fn files(&self, salt: u64) -> impl Iterator<Item = (String, String)> {
        let dir = self.package.dir();
        self.package
            .files(&self.deps, salt)
            .into_iter()
            .map(move |(file, text)| (format!("{dir}/{file}"), text))
    }

    fn edit(&self, dependents: usize) -> Option<Edit> {
        let file = self.package.value_file();
        let same_length = self.salt ^ 1;
        let (_, text) = self.files(same_length).find(|(path, _)| *path == file)?;
        Some(Edit {
            dependents,
            file,
            text,
        })
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Edit {
    pub dependents: usize,
    pub file: String,
    pub text: String,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Edits {
    pub hub: Edit,
    pub leaf: Edit,
}

fn nodes(targets: usize, mix: Mix) -> Vec<Node> {
    let mut random = Random(SEED);
    let mut nodes = Vec::new();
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
        let earlier: Vec<Package> = group
            .iter()
            .filter(|other| language != Language::Files && other.language == language)
            .copied()
            .collect();
        let mut deps: BTreeMap<usize, Package> = BTreeMap::new();
        for _ in 0..random.below(MAX_DEPS.saturating_add(1)) {
            if let Some(dep) = random.pick(&earlier) {
                let _known = deps.insert(dep.number, *dep);
            }
        }
        nodes.push(Node {
            deps: deps.into_values().collect(),
            package,
            salt: random.next() % 1000,
        });
        group.push(package);
    }
    nodes
}

pub(crate) fn sources(targets: usize, mix: Mix) -> BTreeMap<String, String> {
    nodes(targets, mix)
        .iter()
        .flat_map(|node| node.files(node.salt))
        .collect()
}

fn dependents(nodes: &[Node], number: usize) -> usize {
    let mut reached = BTreeSet::from([number]);
    for node in nodes {
        if node.deps.iter().any(|dep| reached.contains(&dep.number)) {
            let _new = reached.insert(node.package.number);
        }
    }
    reached.len().saturating_sub(1)
}

pub(crate) fn edits(targets: usize, mix: Mix) -> Option<Edits> {
    let nodes = nodes(targets, mix);
    let (hub, reach) = nodes
        .chunks(PACKAGES_PER_GROUP)
        .flat_map(|group| {
            group
                .iter()
                .map(move |node| (node, dependents(group, node.package.number)))
        })
        .max_by_key(|&(_, reach)| reach)
        .filter(|&(_, reach)| reach > 0)?;
    Some(Edits {
        hub: hub.edit(reach)?,
        leaf: nodes.last()?.edit(0)?,
    })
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
    use super::{Mix, edits, sources};
    use alloc::collections::{BTreeMap, BTreeSet};

    fn declared(text: &str) -> usize {
        text.matches("    name = ").count()
    }

    #[test]
    fn a_size_and_mix_always_give_the_same_files() {
        for mix in [Mix::Go, Mix::Java, Mix::Mixed, Mix::Protobuf] {
            assert_eq!(sources(500, mix), sources(500, mix), "{mix:?}");
        }
        assert_ne!(sources(500, Mix::Go), sources(500, Mix::Mixed));
        assert_ne!(sources(500, Mix::Go), sources(500, Mix::Java));
        assert_ne!(sources(500, Mix::Go), sources(500, Mix::Protobuf));
    }

    #[test]
    fn a_workspace_has_the_targets_it_is_asked_for() {
        for mix in [Mix::Go, Mix::Java, Mix::Mixed, Mix::Protobuf] {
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
    fn a_workspace_has_the_languages_of_its_mix() {
        let extensions = |mix| -> BTreeSet<String> {
            sources(200, mix)
                .keys()
                .filter_map(|path| Some(path.rsplit_once('.')?.1.to_owned()))
                .collect()
        };
        assert_eq!(
            extensions(Mix::Mixed),
            ["bazel", "go", "py", "rs", "toml", "yaml"]
                .map(str::to_owned)
                .into()
        );
        assert_eq!(
            extensions(Mix::Go),
            ["bazel", "go"].map(str::to_owned).into()
        );
        assert_eq!(
            extensions(Mix::Java),
            ["bazel", "java"].map(str::to_owned).into()
        );
        assert_eq!(
            extensions(Mix::Protobuf),
            ["bazel", "proto"].map(str::to_owned).into()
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

    #[test]
    fn an_edit_changes_one_file_and_names_every_package_that_depends_on_it() {
        for mix in [Mix::Go, Mix::Java, Mix::Mixed, Mix::Protobuf] {
            let files = sources(200, mix);
            let edits = edits(200, mix).expect("edits");
            assert_eq!(edits.leaf.dependents, 0, "{mix:?}");
            assert!(edits.hub.dependents > 1, "{mix:?}");
            for edit in [edits.leaf, edits.hub] {
                let before = &files[&edit.file];
                assert_ne!(before, &edit.text, "{}", edit.file);
                assert_eq!(before.len(), edit.text.len(), "{}", edit.file);
                let builds: BTreeMap<&str, &String> = files
                    .iter()
                    .filter_map(|(path, text)| Some((path.strip_suffix("/BUILD.bazel")?, text)))
                    .collect();
                let (edited, _) = edit.file.rsplit_once('/').expect("a directory");
                let mut reached = BTreeSet::from([edited]);
                let mut size = 0;
                while reached.len() > size {
                    size = reached.len();
                    let next: Vec<&str> = builds
                        .iter()
                        .filter(|(_, text)| {
                            reached
                                .iter()
                                .any(|dep| text.contains(&format!("\"//{dep}\"")))
                        })
                        .map(|(&dir, _)| dir)
                        .collect();
                    reached.extend(next);
                }
                assert_eq!(size - 1, edit.dependents, "{}", edit.file);
            }
        }
    }

    #[test]
    fn a_workspace_without_dependencies_has_no_edits() {
        assert_eq!(edits(2, Mix::Go), None);
    }
}
