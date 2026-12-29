extern crate alloc;

#[path = "module_srcs_closure/mod.rs"]
mod closure;
use alloc::collections::BTreeSet;
use closure::{Bzl, in_runfiles, loads, missing_from_runfiles, resolve};
use dx_module_bazel::{Call, ModuleFile, Value};
use starlark_syntax::syntax::ast::{AstExpr, AstLiteral, ExprP};
use starlark_syntax::syntax::{AstModule, Dialect};
use std::env;
use std::fs;
use std::path::Path;

fn non_dev_calls(module: &ModuleFile) -> Vec<&Call> {
    let is_dev = |call: &Call| call.arg("dev_dependency").and_then(Value::as_ident) == Some("True");
    let dev_proxies: BTreeSet<&str> = module
        .calls()
        .iter()
        .filter(|call| is_dev(call))
        .filter_map(|call| call.binding.as_deref())
        .collect();
    let used_rules: BTreeSet<&str> = module
        .calls()
        .iter()
        .filter(|call| !is_dev(call))
        .map(|call| call.name.as_str())
        .collect();
    module
        .calls()
        .iter()
        .filter(|call| {
            let receiver = call
                .name
                .split_once('.')
                .map_or(call.name.as_str(), |(receiver, _)| receiver);
            let dev_rule = call.name == "use_repo_rule"
                && !call
                    .binding
                    .as_deref()
                    .is_some_and(|rule| used_rules.contains(rule));
            !is_dev(call)
                && !dev_rule
                && !call.name.ends_with("_override")
                && !dev_proxies.contains(receiver)
        })
        .collect()
}

fn root_labels<'value>(value: &'value Value, out: &mut BTreeSet<&'value str>) {
    match *value {
        Value::Str(ref literal) => {
            if literal.value.starts_with("//") {
                let _new = out.insert(&literal.value);
            }
        }
        Value::List(ref items) => {
            for item in items {
                root_labels(item, out);
            }
        }
        Value::Dict(ref entries) => {
            for entry in entries {
                root_labels(&entry.0, out);
                root_labels(&entry.1, out);
            }
        }
        Value::Computed { .. } | Value::Ident(_) | Value::Int(_) => {}
    }
}

fn non_dev_labels(module: &ModuleFile) -> BTreeSet<&str> {
    let mut labels = BTreeSet::new();
    for call in non_dev_calls(module) {
        for value in call
            .positional
            .iter()
            .chain(call.named.iter().map(|entry| &entry.1))
        {
            root_labels(value, &mut labels);
        }
    }
    labels
}

fn module_label_entry(label: &str) -> Option<Bzl> {
    let rest = label.strip_prefix("//")?;
    let (package, name) = match rest.split_once(':') {
        Some((package, name)) => (package, Some(name)),
        None => (rest.strip_suffix("/...").unwrap_or(rest), None),
    };
    let package = package.to_owned();
    let path = match name.filter(|name| name.contains('.')) {
        Some(name) if package.is_empty() => name.to_owned(),
        Some(name) => format!("{package}/{name}"),
        None if package.is_empty() => "BUILD.bazel".to_owned(),
        None => format!("{package}/BUILD.bazel"),
    };
    Some(Bzl { package, path })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_parser_skips_dev_dependencies_and_other_repositories() {
        let tagged = "a = use_extension(\"//a:e.bzl\", \"a\")\na.tag(manifests = [\"//cli/x:Cargo.toml\"])  # \"//c:d\"\nb = use_extension(\n    \"//b:e.bzl\",\n    \"b\",\n    dev_dependency = True,\n)\nb.tag(path = \"//dev:Cargo.toml\")\nregister_toolchains(\"//java/private/toolchain:all\")\nregister_toolchains(\"//dev:all\", dev_dependency = True)\nsingle_version_override(module_name = \"m\", patches = [\"//patches:m.patch\"])\nc = use_extension(\"@rules_go//go:extensions.bzl\", \"go_sdk\")\nr = use_repo_rule(\"//dev:repos.bzl\", \"r\")\nr(name = \"x\", dev_dependency = True, src = \"//dev:x.txt\")\ns = use_repo_rule(\"//s:repos.bzl\", \"s\")\ns(name = \"y\", dev_dependency = True, src = \"//dev:y.txt\")\ns(name = \"z\")\ncrate.annotation(files = {\"y.txt\": \"//d:y.txt\"})\n";
        let parsed = ModuleFile::parse(tagged).expect("the sample parses");
        assert_eq!(
            non_dev_labels(&parsed),
            BTreeSet::from([
                "//a:e.bzl",
                "//cli/x:Cargo.toml",
                "//d:y.txt",
                "//java/private/toolchain:all",
                "//s:repos.bzl",
            ])
        );
        assert_eq!(
            module_label_entry("//java/private/toolchain:all"),
            Some(Bzl {
                package: "java/private/toolchain".to_owned(),
                path: "java/private/toolchain/BUILD.bazel".to_owned()
            })
        );
        assert_eq!(
            module_label_entry("//cli/x:Cargo.toml").map(|bzl| bzl.path),
            Some("cli/x/Cargo.toml".to_owned())
        );
        assert_eq!(loads("load(\"//a:b.bzl\", \"x\")\n").len(), 1);
    }

    #[test]
    fn module_srcs_carry_every_source_of_the_dx_binary_and_a_generated_policy() {
        let closure = fs::read_to_string(dx_testing::resolve_runfiles(
            &env::var("DX_SOURCE_CLOSURE").expect("DX_SOURCE_CLOSURE is set"),
        ))
        .expect("the dx source closure is in runfiles");
        let mut missing = Vec::new();
        let mut packages = BTreeSet::new();
        for line in closure.lines().filter(|line| !line.is_empty()) {
            let (kind, label) = line
                .rsplit_once(' ')
                .expect("label_kind lines end in a label");
            let target = resolve(label, "")
                .expect("well-formed label")
                .expect("the closure holds //-labels only");
            if kind == "source file" && in_runfiles(&target.path).is_none() {
                missing.push(format!("{} (a source of {label})", target.path));
            }
            let _unused = packages.insert(target.package);
        }
        assert!(!packages.is_empty(), "the dx source closure is empty");
        let entries = packages
            .into_iter()
            .map(|package| {
                let path = if package.is_empty() {
                    "BUILD.bazel".to_owned()
                } else {
                    format!("{package}/BUILD.bazel")
                };
                (Bzl { package, path }, "the dx source closure".to_owned())
            })
            .collect();
        missing.extend(missing_from_runfiles(entries));
        assert!(
            missing.is_empty(),
            "//:module_srcs lacks files that build //cli/cli:dx, //cli/runtime:dx_runtime or a dx_generated_policy; give their package a module_srcs, or add the module_srcs of a test package to the data of this test:\n{}",
            missing.join("\n")
        );
    }

    #[test]
    fn module_srcs_carry_every_package_a_consumer_module_bazel_names() {
        let module = ModuleFile::parse(
            &fs::read_to_string(dx_testing::resolve_runfiles("MODULE.bazel"))
                .expect("MODULE.bazel is in //:module_srcs"),
        )
        .expect("MODULE.bazel parses");
        let mut entries = BTreeSet::new();
        let mut missing = Vec::new();
        for label in non_dev_labels(&module) {
            let Some(target) = module_label_entry(label) else {
                continue;
            };
            let build = if target.package.is_empty() {
                "BUILD.bazel".to_owned()
            } else {
                format!("{}/BUILD.bazel", target.package)
            };
            let _unused = entries.insert((
                Bzl {
                    package: target.package.clone(),
                    path: build,
                },
                format!("{label} in MODULE.bazel"),
            ));
            let starlark = Path::new(&target.path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("bzl"))
                || (target.path.ends_with("BUILD.bazel") && !target.path.ends_with(".BUILD.bazel"));
            if starlark {
                let _queued = entries.insert((target, format!("{label} in MODULE.bazel")));
            } else if in_runfiles(&target.path).is_none() {
                missing.push(format!(
                    "{} (needed by {label} in MODULE.bazel)",
                    target.path
                ));
            }
        }
        assert!(!entries.is_empty(), "no non-dev MODULE.bazel labels parsed");
        let mut report = missing_from_runfiles(entries.into_iter().collect());
        report.extend(missing);
        assert!(
            report.is_empty(),
            "//:module_srcs lacks packages a consumer's MODULE.bazel names; give their package a module_srcs, and rename it if its path looks like a test package:\n{}",
            report.join("\n")
        );
    }

    fn file_names(build: &str) -> BTreeSet<String> {
        fn walk(expr: &AstExpr, names: &mut BTreeSet<String>) {
            if let ExprP::Literal(AstLiteral::String(ref literal)) = expr.node
                && literal.node.contains('.')
                && !Path::new(&literal.node)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("bzl"))
            {
                let _new = names.insert(literal.node.clone());
            }
            expr.visit_expr(|child| walk(child, names));
        }
        let ast = AstModule::parse("BUILD.bazel", build.to_owned(), &Dialect::Standard)
            .unwrap_or_else(|error| panic!("{error}"));
        let mut names = BTreeSet::new();
        ast.statement().visit_expr(|expr| walk(expr, &mut names));
        names
    }

    fn private_packages(root: &Path, dir: &Path, inside: bool, found: &mut Vec<String>) {
        let entries =
            fs::read_dir(dir).unwrap_or_else(|error| panic!("read {}: {error}", dir.display()));
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if !path.is_dir() || name.starts_with('.') || name.starts_with("bazel-") {
                continue;
            }
            let below = inside || name == "private";
            if below && path.join("BUILD.bazel").is_file() {
                let rel = path.strip_prefix(root).expect("a package below the root");
                found.push(dx_path::posix(rel));
            }
            if inside || dir == root || name == "private" {
                private_packages(root, &path, below, found);
            }
        }
    }

    #[test]
    fn file_names_reach_into_calls_and_skip_bzl_and_comments() {
        let text = "# \"note.txt\"\nload(\"//a:b.bzl\", \"x\")\nx(srcs = glob([\"c.py\"]) + [\"a.mjs\", \"defs.bzl\", \"plain\"])\n";
        assert_eq!(
            file_names(text),
            BTreeSet::from(["a.mjs".to_owned(), "c.py".to_owned()])
        );
    }

    fn segment_matches(pattern: &str, name: &str) -> bool {
        let Some((head, tail)) = pattern.split_once('*') else {
            return pattern == name;
        };
        name.strip_prefix(head).is_some_and(|rest| {
            rest.char_indices()
                .map(|(at, _)| at)
                .chain([rest.len()])
                .any(|at| {
                    rest.get(at..)
                        .is_some_and(|suffix| segment_matches(tail, suffix))
                })
        })
    }

    fn segments_match(pattern: &[&str], path: &[&str]) -> bool {
        match (pattern.split_first(), path.split_first()) {
            (None, None) => true,
            (Some((&"**", rest)), _) => {
                segments_match(rest, path)
                    || path
                        .split_first()
                        .is_some_and(|(_, tail)| segments_match(pattern, tail))
            }
            (Some((segment, rest)), Some((name, tail))) => {
                segment_matches(segment, name) && segments_match(rest, tail)
            }
            _ => false,
        }
    }

    fn glob_matches(pattern: &str, path: &str) -> bool {
        let pattern: Vec<&str> = pattern.split('/').collect();
        let path: Vec<&str> = path.split('/').collect();
        segments_match(&pattern, &path)
    }

    #[test]
    fn glob_matches_follows_bazel_glob_segments() {
        assert!(glob_matches("**/*_test.*", "resolve_test.rs"));
        assert!(glob_matches("**/*_test.*", "src/x/lib_test.rs"));
        assert!(glob_matches("**/testdata/**", "testdata/golden.lock.json"));
        assert!(glob_matches("**/tests/**", "a/tests/b/c.txt"));
        assert!(!glob_matches("**/*_test.*", "windows_test_console.cc"));
        assert!(!glob_matches("**/tests/**", "tests.rs"));
        assert!(!glob_matches("**/testdata/**", "my_testdata/x.txt"));
    }

    #[test]
    fn module_srcs_carry_every_non_starlark_file_a_private_package_references() {
        let root = dx_testing::rules_dx_source().unwrap();
        let mut packages = Vec::new();
        private_packages(&root, &root, false, &mut packages);
        assert!(
            !packages.is_empty(),
            "no private packages found below {root:?}"
        );
        let excluded_text = dx_testing::env_text("DX_MODULE_SRCS_EXCLUDE");
        let excluded: Vec<&str> = excluded_text.split_whitespace().collect();
        assert!(!excluded.is_empty(), "DX_MODULE_SRCS_EXCLUDE is empty");
        let mut missing = Vec::new();
        for package in packages {
            if in_runfiles(&format!("{package}/BUILD.bazel")).is_none() {
                continue;
            }
            let build = fs::read_to_string(root.join(&package).join("BUILD.bazel"))
                .unwrap_or_else(|error| panic!("{package}/BUILD.bazel: {error}"));
            for name in file_names(&build) {
                let rel = format!("{package}/{name}");
                if root.join(&rel).is_file()
                    && !excluded.iter().any(|pattern| glob_matches(pattern, &rel))
                    && in_runfiles(&rel).is_none()
                {
                    missing.push(format!("{rel} (referenced by {package}/BUILD.bazel)"));
                }
            }
        }
        assert!(
            missing.is_empty(),
            "a private package's module_srcs lacks files its rules reference; add them to that module_srcs:\n{}",
            missing.join("\n")
        );
    }
}
