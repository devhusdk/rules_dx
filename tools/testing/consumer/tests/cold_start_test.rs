extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
    use dx_families::COMMAND_TARGETS;
    use dx_module_bazel::load_labels;
    use dx_path::label::Label;
    use prebuilt_guard::{ANY_LANG, lazy_repos};
    use repo_owners::RepoOwners;
    use serde_json::Value;
    use std::path::Path;

    const RULES_DX: &str = "rules_dx";

    struct Scope {
        file: String,
        lang: Option<String>,
        name: String,
    }

    fn entries(text: &str) -> Vec<&str> {
        text.lines()
            .map(|line| line.split('#').next().unwrap_or_default().trim())
            .filter(|line| !line.is_empty())
            .collect()
    }

    fn runfile(key: &str) -> String {
        let path =
            dx_testing::rlocation(key.trim()).unwrap_or_else(|error| panic!("{key}: {error}"));
        dx_testing::read(&path)
    }

    fn snapshot(variable: &str) -> BTreeMap<String, String> {
        serde_json::from_str(&runfile(&dx_testing::env_text(variable)))
            .unwrap_or_else(|error| panic!("{variable}: {error}"))
    }

    fn recorded_lists() -> BTreeMap<String, String> {
        dx_testing::env_text("DX_COLD_START_LISTS")
            .split_whitespace()
            .map(|key| {
                let stem = Path::new(key)
                    .file_stem()
                    .unwrap_or_else(|| panic!("{key} has no file name"))
                    .to_string_lossy()
                    .into_owned();
                (stem, runfile(key))
            })
            .collect()
    }

    fn list_problems(stem: &str, text: &str) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut problems = Vec::new();
        for name in entries(text) {
            if name.contains(['@', '/', ' ', '\t']) {
                problems.push(format!("{stem}: {name} is not a canonical repository name"));
            }
            if !seen.insert(name) {
                problems.push(format!("{stem}: {name} is listed twice"));
            }
        }
        if !seen.contains("_main") {
            problems.push(format!("{stem}: the main repository _main is missing"));
        }
        problems
    }

    fn manifests(files: &BTreeMap<String, String>) -> BTreeMap<String, Value> {
        files
            .iter()
            .filter_map(|(path, text)| Some((path.strip_suffix("/lang.json")?, text)))
            .map(|(lang, text)| {
                let manifest = serde_json::from_str(text)
                    .unwrap_or_else(|error| panic!("{lang}/lang.json: {error}"));
                (lang.to_owned(), manifest)
            })
            .collect()
    }

    fn build_file(target: &str) -> String {
        let label = Label::parse(target).unwrap_or_else(|| panic!("{target} is not a label"));
        match label.repo_name() {
            Some(repo) if repo != RULES_DX => format!("@{repo}"),
            _ => Label {
                name: "BUILD.bazel",
                ..label
            }
            .file_path(),
        }
    }

    fn registration_labels(toolchains: &Value) -> BTreeSet<&str> {
        let mut labels = BTreeSet::new();
        let mut pending = vec![toolchains];
        while let Some(value) = pending.pop() {
            match value {
                Value::Object(fields) => pending.extend(
                    fields
                        .iter()
                        .filter(|&(key, _)| key != "target")
                        .map(|(_, field)| field),
                ),
                Value::Array(items) => pending.extend(items),
                Value::String(text) if text.contains("//") => {
                    let _new = labels.insert(text.as_str());
                }
                _ => {}
            }
        }
        labels
    }

    fn scopes(
        manifests: &BTreeMap<String, Value>,
        command_targets: &[&str],
        reset_packages: &[&str],
    ) -> Vec<Scope> {
        let mut scopes: Vec<Scope> = command_targets
            .iter()
            .map(|&target| (target, target.to_owned()))
            .chain(
                reset_packages
                    .iter()
                    .map(|&package| (package, format!("reset:{package}"))),
            )
            .map(|(target, name)| Scope {
                file: build_file(target),
                lang: None,
                name,
            })
            .collect();
        for (lang, manifest) in manifests {
            if let Some(toolchains) = manifest.get("toolchains") {
                let files: BTreeSet<String> = registration_labels(toolchains)
                    .into_iter()
                    .map(build_file)
                    .collect();
                scopes.extend(files.into_iter().map(|file| Scope {
                    file,
                    lang: None,
                    name: format!("toolchains:{lang}"),
                }));
            }
            scopes.push(Scope {
                file: format!("{lang}/defs.bzl"),
                lang: Some(lang.clone()),
                name: format!("build:{lang}"),
            });
            for (kind, key) in [("check", "quality"), ("docs", "docs")] {
                if let Some(bzl) = manifest
                    .get(key)
                    .and_then(|section| section.get("bzl")?.as_str())
                {
                    scopes.push(Scope {
                        file: bzl.replacen(':', "/", 1),
                        lang: Some(lang.clone()),
                        name: format!("{kind}:{lang}"),
                    });
                }
            }
        }
        scopes
    }

    fn package<'path>(sources: &BTreeMap<String, String>, file: &'path str) -> &'path str {
        let mut dir = file;
        while let Some((parent, _)) = dir.rsplit_once('/') {
            if ["BUILD.bazel", "BUILD"]
                .iter()
                .any(|build| sources.contains_key(&format!("{parent}/{build}")))
            {
                return parent;
            }
            dir = parent;
        }
        ""
    }

    fn loads(sources: &BTreeMap<String, String>, file: &str) -> Vec<String> {
        let source = sources
            .get(file)
            .unwrap_or_else(|| panic!("{file} is loaded but is not in sources.json"));
        load_labels(source)
            .unwrap_or_else(|error| panic!("{file}: {error}"))
            .iter()
            .map(|load| {
                let label = Label::parse(load)
                    .unwrap_or_else(|| panic!("{file} loads {load}, not a label"));
                match label.repo_name() {
                    Some(repo) if repo != RULES_DX => format!("@{repo}"),
                    _ if label.relative => Label {
                        package: package(sources, file),
                        ..label
                    }
                    .file_path(),
                    _ => label.file_path(),
                }
            })
            .collect()
    }

    fn load_graph(
        sources: &BTreeMap<String, String>,
        scopes: &[Scope],
    ) -> BTreeMap<String, Vec<String>> {
        let mut graph = BTreeMap::new();
        let mut pending: Vec<String> = scopes.iter().map(|scope| scope.file.clone()).collect();
        while let Some(file) = pending.pop() {
            if file.starts_with('@') || graph.contains_key(&file) {
                continue;
            }
            let loaded = loads(sources, &file);
            pending.extend(loaded.iter().cloned());
            let _previous = graph.insert(file, loaded);
        }
        graph
    }

    fn loaded_repos(graph: &BTreeMap<String, Vec<String>>, root: &str) -> BTreeMap<String, String> {
        let mut loaded_by: BTreeMap<&str, Option<&str>> = BTreeMap::from([(root, None)]);
        let mut repos = BTreeMap::new();
        let mut queue = VecDeque::from([root]);
        while let Some(file) = queue.pop_front() {
            if let Some(repo) = file.strip_prefix('@') {
                let mut chain = vec![file];
                while let Some(&Some(parent)) = chain.last().and_then(|last| loaded_by.get(last)) {
                    chain.push(parent);
                }
                chain.reverse();
                let _previous = repos.insert(repo.to_owned(), chain.join(" -> "));
                continue;
            }
            for load in graph.get(file).into_iter().flatten() {
                if !loaded_by.contains_key(load.as_str()) {
                    let _previous = loaded_by.insert(load, Some(file));
                    queue.push_back(load);
                }
            }
        }
        repos
    }

    fn limit_problems(
        files: &BTreeMap<String, String>,
        sources: &BTreeMap<String, String>,
        command_targets: &[&str],
        reset_packages: &[&str],
        limits: &str,
    ) -> Vec<String> {
        let manifests = manifests(files);
        assert!(!manifests.is_empty(), "files.json has no <lang>/lang.json");
        let module = files
            .get("MODULE.bazel")
            .unwrap_or_else(|| panic!("files.json has no MODULE.bazel"));
        let owners = RepoOwners::new(module, &manifests).unwrap_or_else(|error| panic!("{error}"));
        let limits = lazy_repos(limits).unwrap_or_else(|error| panic!("limits.txt: {error}"));
        let scopes = scopes(&manifests, command_targets, reset_packages);
        let known: BTreeSet<String> = scopes
            .iter()
            .map(|scope| scope.name.clone())
            .chain([ANY_LANG.to_owned()])
            .collect();
        let mut problems: Vec<String> = limits
            .iter()
            .flat_map(|(repo, allowed)| {
                allowed
                    .difference(&known)
                    .map(move |scope| format!("limits.txt: {repo} names no scope {scope}"))
            })
            .collect();
        let graph = load_graph(sources, &scopes);
        for scope in &scopes {
            let name = &scope.name;
            for (repo, chain) in loaded_repos(&graph, &scope.file) {
                let owner = owners.owner(&repo);
                let listed = limits
                    .get(&repo)
                    .is_some_and(|allowed| allowed.contains(ANY_LANG) || allowed.contains(name));
                if (owner.is_none() || owner != scope.lang.as_deref()) && !listed {
                    problems.push(format!(
                        "{name} fetches @{repo} ({}): {chain}",
                        owner.unwrap_or("no language owns it")
                    ));
                }
            }
        }
        problems
    }

    #[test]
    fn every_recorded_list_names_each_canonical_repository_once() {
        let lists = recorded_lists();
        assert!(!lists.is_empty(), "DX_COLD_START_LISTS names no list");
        let problems: Vec<String> = lists
            .iter()
            .flat_map(|(stem, text)| list_problems(stem, text))
            .collect();
        assert_eq!(problems, Vec::<String>::new());
    }

    #[test]
    fn a_list_with_a_duplicate_a_label_or_no_main_repository_is_reported() {
        assert_eq!(
            list_problems("go", "# header\n_main\na+  # why\na+\n@b//c\n"),
            [
                "go: a+ is listed twice",
                "go: @b//c is not a canonical repository name",
            ]
        );
        assert_eq!(
            list_problems("go", "a+\n"),
            ["go: the main repository _main is missing"]
        );
    }

    #[test]
    fn no_scope_loads_a_repository_of_an_unrelated_language() {
        let problems = limit_problems(
            &snapshot("DX_FILES_JSON"),
            &snapshot("DX_SOURCES_JSON"),
            COMMAND_TARGETS,
            &entries(&runfile(&dx_testing::env_text("DX_SHARED_RESET_PACKAGES"))),
            &runfile(&dx_testing::env_text("DX_COLD_START_LIMITS")),
        );
        assert!(
            problems.is_empty(),
            "move the load out of the shared file, or list the repository with its reason in cold_start/limits.txt:\n{}",
            problems.join("\n")
        );
    }

    #[test]
    fn a_repository_reached_through_a_shared_file_is_reported_per_scope() {
        let text = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|&(path, content)| (path.to_owned(), content.to_owned()))
                .collect()
        };
        let files = text(&[
            (
                "MODULE.bazel",
                "cuda = use_extension(\"//cuda/private:extensions.bzl\", \"cuda\")\nuse_repo(cuda, \"nvcc\")\n",
            ),
            ("cuda/lang.json", "{}"),
            (
                "go/lang.json",
                "{\"quality\": {\"bzl\": \"go/private:quality.bzl\"}}",
            ),
        ]);
        let command_targets = ["@rules_dx//:lsp", "@rules_dx//go:env"];
        let sources = text(&[
            ("BUILD.bazel", "load(\"//cuda:defs.bzl\", \"x\")\n"),
            ("core/BUILD.bazel", ""),
            (
                "core/shared/all.bzl",
                "load(\":other.bzl\", \"y\")\nload(\"@nvcc//:x.bzl\", \"x\")\n",
            ),
            ("core/other.bzl", "load(\"@plain//:x.bzl\", \"x\")\n"),
            ("cuda/BUILD.bazel", ""),
            (
                "cuda/defs.bzl",
                "load(\"@rules_dx//core:shared/all.bzl\", \"x\")\n",
            ),
            ("go/BUILD.bazel", ""),
            ("go/defs.bzl", "load(\"@rules_go//go:def.bzl\", \"x\")\n"),
            ("go/private/BUILD.bazel", ""),
            (
                "go/private/quality.bzl",
                "load(\"//core:shared/all.bzl\", \"x\")\n",
            ),
        ]);
        let by_command = "@rules_dx//:lsp fetches @nvcc (cuda): BUILD.bazel -> cuda/defs.bzl -> core/shared/all.bzl -> @nvcc";
        let by_check =
            "check:go fetches @nvcc (cuda): go/private/quality.bzl -> core/shared/all.bzl -> @nvcc";
        assert_eq!(
            limit_problems(&files, &sources, &command_targets, &[], "plain *  # any\n"),
            [by_command, by_check]
        );
        assert_eq!(
            limit_problems(
                &files,
                &sources,
                &command_targets,
                &[],
                "nvcc build:go docs:go  # why\nplain build:cuda  # why\n"
            ),
            [
                "limits.txt: nvcc names no scope docs:go",
                by_command,
                "@rules_dx//:lsp fetches @plain (no language owns it): BUILD.bazel -> cuda/defs.bzl -> core/shared/all.bzl -> core/other.bzl -> @plain",
                by_check,
                "check:go fetches @plain (no language owns it): go/private/quality.bzl -> core/shared/all.bzl -> core/other.bzl -> @plain",
            ]
        );
        assert_eq!(
            limit_problems(
                &files,
                &sources,
                &command_targets,
                &[],
                "nvcc check:go @rules_dx//:lsp  # why\nplain *  # any\nunused build:go  # a ceiling, not a count\n"
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_packages_of_reset_settings_and_registered_toolchains_are_scopes_of_no_language() {
        let text = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|&(path, content)| (path.to_owned(), content.to_owned()))
                .collect()
        };
        let files = text(&[
            ("MODULE.bazel", ""),
            ("cuda/lang.json", "{}"),
            (
                "rust/lang.json",
                r#"{"toolchains": {
                    "type": "@rules_dx//rust/types:rust",
                    "target": "@rust_hub//:rustc",
                    "target_settings": ["@rules_dx//rust/types:stable"],
                    "extra": [{
                        "type": "@rules_rust//rust:cargo",
                        "target": "@cargo_hub//:cargo",
                        "variants": {"linker": {"bpf": {"target_settings": ["@rules_cuda//:bpf"]}}}
                    }]
                }}"#,
            ),
        ]);
        let sources = text(&[
            ("cuda/BUILD.bazel", "load(\"@rules_cuda//:x.bzl\", \"x\")\n"),
            ("cuda/defs.bzl", ""),
            ("rust/defs.bzl", ""),
            (
                "rust/types/BUILD.bazel",
                "load(\"@rules_rust//:x.bzl\", \"x\")\n",
            ),
        ]);
        assert_eq!(
            limit_problems(
                &files,
                &sources,
                &[],
                &["//cuda", "@rules_go+//go/config"],
                ""
            ),
            [
                "reset://cuda fetches @rules_cuda (cuda): cuda/BUILD.bazel -> @rules_cuda",
                "reset:@rules_go+//go/config fetches @rules_go+ (no language owns it): @rules_go+",
                "toolchains:rust fetches @rules_cuda (cuda): @rules_cuda",
                "toolchains:rust fetches @rules_rust (rust): @rules_rust",
                "toolchains:rust fetches @rules_rust (rust): rust/types/BUILD.bazel -> @rules_rust",
            ]
        );
    }
}
