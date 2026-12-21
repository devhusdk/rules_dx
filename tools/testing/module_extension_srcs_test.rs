extern crate alloc;

#[path = "module_srcs_closure.rs"]
mod closure;
use closure::{Bzl, in_runfiles, loads, missing_from_runfiles, resolve};
use std::env;
use std::fs;
use std::path::Path;

fn statements(module: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut chars = module.chars();
    while let Some(ch) = chars.next() {
        if let Some(open) = quote {
            current.push(ch);
            if ch == '\\' {
                current.extend(chars.next());
            } else if ch == open {
                quote = None;
            }
            continue;
        }
        match ch {
            '#' => {
                for skipped in chars.by_ref() {
                    if skipped == '\n' {
                        break;
                    }
                }
                if depth == 0i32 && !current.trim().is_empty() {
                    statements.push(core::mem::take(&mut current).trim().to_owned());
                }
                continue;
            }
            '"' | '\'' => quote = Some(ch),
            '(' | '[' | '{' => depth += 1i32,
            ')' | ']' | '}' => depth -= 1i32,
            '\n' if depth == 0i32 => {
                if !current.trim().is_empty() {
                    statements.push(core::mem::take(&mut current).trim().to_owned());
                }
                current.clear();
                continue;
            }
            _ => {}
        }
        current.push(ch);
    }
    if !current.trim().is_empty() {
        statements.push(current.trim().to_owned());
    }
    statements
}

fn non_dev_statements(module: &str) -> Vec<String> {
    let mut dev_proxies = alloc::collections::BTreeSet::new();
    let mut kept = Vec::new();
    for statement in statements(module) {
        let call = statement.split('(').next().unwrap_or("").trim();
        let (binding, callee) = match call.split_once('=') {
            Some((binding, callee)) => (Some(binding.trim().to_owned()), callee.trim()),
            None => (None, call),
        };
        let dev = statement.contains("dev_dependency = True");
        if dev {
            if let Some(binding) = binding {
                let _unused = dev_proxies.insert(binding);
            }
            continue;
        }
        let receiver = callee.split_once('.').map(|(receiver, _)| receiver);
        if callee.ends_with("_override")
            || receiver.is_some_and(|receiver| dev_proxies.contains(receiver))
            || dev_proxies.contains(callee)
        {
            continue;
        }
        kept.push(statement);
    }
    kept
}

fn root_labels(statement: &str) -> Vec<String> {
    statement
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|literal| literal.starts_with("//"))
        .map(str::to_owned)
        .collect()
}

fn non_dev_labels(module: &str) -> Vec<String> {
    non_dev_statements(module)
        .iter()
        .filter_map(|statement| {
            let (_, call) = statement.split_once("use_extension(")?;
            root_labels(call).into_iter().next()
        })
        .collect()
}

fn module_label_entry(label: &str) -> Option<Bzl> {
    if label.contains('%') || label.contains('{') {
        return None;
    }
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
        let module = "a = use_extension(\"//ruby:extensions.bzl\", \"ruby\")\nb = use_extension(\n    \"//zig:extensions.bzl\",\n    \"zig\",\n    dev_dependency = True,\n)\nc = use_extension(\"@rules_go//go:extensions.bzl\", \"go_sdk\")\nd = use_repo_rule(\"//cli/tests/entrypoint:repos.bzl\", \"r\")\n";
        assert_eq!(non_dev_labels(module), ["//ruby:extensions.bzl"]);
        let tagged = "a = use_extension(\"//a:e.bzl\", \"a\")\na.tag(manifests = [\"//cli/x:Cargo.toml\"])  # \"//c:d\"\nb = use_extension(\"//b:e.bzl\", \"b\", dev_dependency = True)\nb.tag(path = \"//dev:Cargo.toml\")\nregister_toolchains(\"//java/private/toolchain:all\")\nregister_toolchains(\"//dev:all\", dev_dependency = True)\nsingle_version_override(module_name = \"m\", patches = [\"//patches:m.patch\"])\n";
        let labels: Vec<String> = non_dev_statements(tagged)
            .iter()
            .flat_map(|statement| root_labels(statement))
            .collect();
        assert_eq!(
            labels,
            [
                "//a:e.bzl",
                "//cli/x:Cargo.toml",
                "//java/private/toolchain:all"
            ]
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
    fn module_srcs_carry_every_file_a_consumer_module_bazel_loads() {
        let module = fs::read_to_string(dx_testing::resolve_runfiles("MODULE.bazel"))
            .expect("MODULE.bazel is in //:module_srcs");
        let entries: Vec<(Bzl, String)> = non_dev_labels(&module)
            .iter()
            .map(|label| {
                (
                    resolve(label, "")
                        .expect("well-formed label")
                        .expect("//-labels stay in rules_dx"),
                    "MODULE.bazel".to_owned(),
                )
            })
            .collect();
        assert!(!entries.is_empty(), "no non-dev extension labels parsed");
        let report = missing_from_runfiles(entries);
        assert!(
            report.is_empty(),
            "//:module_srcs lacks files a consumer's MODULE.bazel loads; give their package a module_srcs, or list a test package in _SHIPPED_TEST_PACKAGES in //:BUILD.bazel:\n{}",
            report.join("\n")
        );
    }

    #[test]
    fn module_srcs_carry_every_source_of_the_dx_binary_and_a_generated_policy() {
        let closure = fs::read_to_string(dx_testing::resolve_runfiles(
            &env::var("DX_SOURCE_CLOSURE").expect("DX_SOURCE_CLOSURE is set"),
        ))
        .expect("the dx source closure is in runfiles");
        let mut missing = Vec::new();
        let mut packages = alloc::collections::BTreeSet::new();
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
            "//:module_srcs lacks files that build //cli/cli:dx, //cli/runtime:dx_runtime or a dx_generated_policy; give their package a module_srcs, or list a test package in _SHIPPED_TEST_PACKAGES in //:BUILD.bazel:\n{}",
            missing.join("\n")
        );
    }

    #[test]
    fn module_srcs_carry_every_package_a_consumer_module_bazel_names() {
        let module = fs::read_to_string(dx_testing::resolve_runfiles("MODULE.bazel"))
            .expect("MODULE.bazel is in //:module_srcs");
        let mut entries = alloc::collections::BTreeSet::new();
        let mut missing = Vec::new();
        for statement in non_dev_statements(&module) {
            for label in root_labels(&statement) {
                let Some(target) = module_label_entry(&label) else {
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
                    || (target.path.ends_with("BUILD.bazel")
                        && !target.path.ends_with(".BUILD.bazel"));
                if starlark {
                    let _queued = entries.insert((target, format!("{label} in MODULE.bazel")));
                } else if in_runfiles(&target.path).is_none() {
                    missing.push(format!(
                        "{} (needed by {label} in MODULE.bazel)",
                        target.path
                    ));
                }
            }
        }
        assert!(!entries.is_empty(), "no non-dev MODULE.bazel labels parsed");
        let mut report = missing_from_runfiles(entries.into_iter().collect());
        report.extend(missing);
        assert!(
            report.is_empty(),
            "//:module_srcs lacks packages a consumer's MODULE.bazel names; give their package a module_srcs, or list a test package in _SHIPPED_TEST_PACKAGES in //:BUILD.bazel:\n{}",
            report.join("\n")
        );
    }

    fn quoted_file_names(text: &str) -> alloc::collections::BTreeSet<String> {
        let mut names = alloc::collections::BTreeSet::new();
        for line in text
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
        {
            for (index, piece) in line.split('"').enumerate() {
                let plain = piece
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-' | '/'));
                if index % 2 == 1
                    && plain
                    && piece.contains('.')
                    && !Path::new(piece)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("bzl"))
                {
                    let _unused = names.insert(piece.to_owned());
                }
            }
        }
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
    fn quoted_file_names_skip_bzl_comments_and_labels() {
        let text = "# \"note.txt\"\nexports_files([\"a.mjs\", \"defs.bzl\", \"//x:y.cjs\", \"BUILD.bazel\"])\n";
        let names: Vec<String> = quoted_file_names(text).into_iter().collect();
        assert_eq!(names, ["BUILD.bazel", "a.mjs"]);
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
            for name in quoted_file_names(&build) {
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
