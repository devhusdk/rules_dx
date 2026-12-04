//! Consumer fixtures declare every repository their BUILD files reference.

#[cfg(test)]
mod tests {
    extern crate alloc;

    use alloc::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};

    use dx_module_bazel::{ModuleFile, Value};
    use dx_path::label::repo_of;
    use dx_testing::{read_text, runfiles_root};

    const DEFAULT_REPOS: &[&str] = &["my_dx", "rules_dx", "platforms", "bazel_tools"];

    fn label_repo(label: &str) -> Option<&str> {
        repo_of(label).filter(|name| !name.is_empty())
    }

    fn referenced(build: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for line in build.lines() {
            let code = line.split('#').next().unwrap_or_default();
            for piece in code.split(['"', '\'']).skip(1).step_by(2) {
                if let Some(name) = label_repo(piece) {
                    drop(found.insert(name.to_owned()));
                }
            }
        }
        found
    }

    fn declared(fragment: &str) -> BTreeSet<String> {
        let module = ModuleFile::parse(fragment).expect("fragment parses");
        let mut names = BTreeSet::new();
        for call in module.calls_named("bazel_dep") {
            if let Some(name) = call.str("repo_name").or_else(|| call.str("name")) {
                drop(names.insert(name.to_owned()));
            }
        }
        for call in module
            .calls_named("use_extension")
            .chain(module.calls_named("use_repo_rule"))
        {
            if let Some(&Value::Str(ref label)) = call.positional.first() {
                names.extend(label_repo(&label.value).map(str::to_owned));
            }
        }
        for call in module.calls_named("use_repo") {
            for value in call.positional.iter().skip(1) {
                if let &Value::Str(ref repo) = value {
                    drop(names.insert(repo.value.clone()));
                }
            }
            names.extend(call.named.iter().map(|&(ref alias, _)| alias.clone()));
        }
        for rule in module.calls_named("use_repo_rule") {
            let Some(ref binding) = rule.binding else {
                continue;
            };
            for call in module.calls_named(binding) {
                if let Some(name) = call.str("name") {
                    drop(names.insert(name.to_owned()));
                }
            }
        }
        names
    }

    fn build_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let entries =
            fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
        for entry in entries.map(|entry| entry.expect("directory entry").path()) {
            match (
                entry.is_dir(),
                entry.to_string_lossy().ends_with("BUILD.bazel"),
            ) {
                (true, _) => build_files(&entry, out),
                (false, true) => out.push(entry),
                (false, false) => {}
            }
        }
    }

    fn undeclared(consumer: &Path) -> Vec<String> {
        let names = declared(&read_text(&consumer.join("module_fragment.bazel")));
        let mut files = Vec::new();
        build_files(consumer, &mut files);
        let mut problems = Vec::new();
        for file in files {
            for repo in referenced(&read_text(&file)) {
                if !names.contains(&repo) && !DEFAULT_REPOS.contains(&repo.as_str()) {
                    let name = file.strip_prefix(consumer).unwrap_or(&file);
                    problems.push(format!("{}: @{repo}", name.display()));
                }
            }
        }
        problems
    }

    #[test]
    fn consumers_declare_the_repositories_they_reference() {
        let root = runfiles_root().join("tools/testing/hermetic/consumers");
        let mut problems = Vec::new();
        let mut count = 0_u32;
        for entry in fs::read_dir(&root).expect("consumers directory") {
            let consumer = entry.expect("consumer entry").path();
            if consumer.join("module_fragment.bazel").exists() {
                count = count.saturating_add(1);
                let name = consumer
                    .file_name()
                    .expect("consumer directory name")
                    .to_string_lossy()
                    .into_owned();
                problems.extend(
                    undeclared(&consumer)
                        .into_iter()
                        .map(|line| format!("{name}/{line}")),
                );
            }
        }
        assert!(count > 10_u32, "found only {count} consumers");
        assert!(
            problems.is_empty(),
            "a consumer references a repository its module_fragment.bazel does not declare:\n{}",
            problems.join("\n")
        );
    }

    #[test]
    fn an_undeclared_repository_is_found() {
        let build = "deps = [\"@rules_cc//cc:defs\", \"@rules_dx//x:y\", \"@@maven//:z\", \"//local:t\"]  # \"@commented//a\"";
        let found: Vec<_> = referenced(build).into_iter().collect();
        assert_eq!(found, ["maven", "rules_cc", "rules_dx"]);
        let fragment =
            "bazel_dep(name = \"rules_cc\", version = \"1\")\nuse_repo(maven, \"maven\")\n";
        assert_eq!(
            declared(fragment).into_iter().collect::<Vec<_>>(),
            ["maven", "rules_cc"]
        );
    }
}
