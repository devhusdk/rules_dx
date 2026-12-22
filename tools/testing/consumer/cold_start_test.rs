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

    fn text(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|&(name, content)| (name.to_owned(), content.to_owned()))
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

    fn repo_owners(
        files: &BTreeMap<String, String>,
        manifests: &BTreeMap<String, Value>,
    ) -> RepoOwners {
        assert!(!manifests.is_empty(), "files.json has no <lang>/lang.json");
        let module = files
            .get("MODULE.bazel")
            .unwrap_or_else(|| panic!("files.json has no MODULE.bazel"));
        RepoOwners::new(module, manifests).unwrap_or_else(|error| panic!("{error}"))
    }

    fn check_problems(lists: &BTreeMap<String, String>, owners: &RepoOwners) -> Vec<String> {
        let mut problems = Vec::new();
        for (stem, text) in lists {
            let Some(lang) = stem.strip_suffix("_check") else {
                continue;
            };
            let Some(build) = lists.get(lang) else {
                problems.push(format!(
                    "{stem}: there is no {lang} list to compare it with"
                ));
                continue;
            };
            let known = BTreeSet::from_iter(entries(build));
            for repo in entries(text) {
                if !known.contains(repo)
                    && let Some(owner) = owners.canonical_owner(repo)
                    && owner != lang
                {
                    problems.push(format!("{stem}: dx check adds {repo} ({owner})"));
                }
            }
        }
        problems
    }

    fn scopes(manifests: &BTreeMap<String, Value>, command_targets: &[&str]) -> Vec<Scope> {
        let mut scopes: Vec<Scope> = command_targets
            .iter()
            .map(|&target| {
                let label =
                    Label::parse(target).unwrap_or_else(|| panic!("{target} is not a label"));
                Scope {
                    file: Label {
                        name: "BUILD.bazel",
                        ..label
                    }
                    .file_path(),
                    lang: None,
                    name: target.to_owned(),
                }
            })
            .collect();
        for (lang, manifest) in manifests {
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
        limits: &str,
    ) -> Vec<String> {
        let manifests = manifests(files);
        let owners = repo_owners(files, &manifests);
        let limits = lazy_repos(limits).unwrap_or_else(|error| panic!("limits.txt: {error}"));
        let scopes = scopes(&manifests, command_targets);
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
    fn a_check_adds_no_repository_of_another_language_to_the_build() {
        let files = snapshot("DX_FILES_JSON");
        let problems = check_problems(&recorded_lists(), &repo_owners(&files, &manifests(&files)));
        assert_eq!(problems, Vec::<String>::new());
    }

    #[test]
    fn a_repository_of_another_language_that_only_the_check_fetches_is_reported() {
        let files = text(&[
            ("MODULE.bazel", ""),
            ("go/lang.json", "{}"),
            ("java/lang.json", "{}"),
        ]);
        let owners = repo_owners(&files, &manifests(&files));
        let check =
            "_main\nrules_java+\nrules_java++toolchains+jdk\ngo_lint+\nrules_dx++dx_tools+typos\n";
        assert_eq!(
            check_problems(
                &text(&[("go", "_main\nrules_java+\n"), ("go_check", check)]),
                &owners
            ),
            ["go_check: dx check adds rules_java++toolchains+jdk (java)"]
        );
        assert_eq!(
            check_problems(
                &text(&[("java", "_main\n"), ("java_check", "rules_java+\n")]),
                &owners
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            check_problems(&text(&[("go_check", check)]), &owners),
            ["go_check: there is no go list to compare it with"]
        );
    }

    #[test]
    fn no_scope_loads_a_repository_of_an_unrelated_language() {
        let problems = limit_problems(
            &snapshot("DX_FILES_JSON"),
            &snapshot("DX_SOURCES_JSON"),
            COMMAND_TARGETS,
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
        let files = text(&[
            (
                "MODULE.bazel",
                "cuda = use_extension(\"//cuda:extensions.bzl\", \"cuda\")\nuse_repo(cuda, \"nvcc\")\n",
            ),
            ("cuda/lang.json", "{}"),
            (
                "go/lang.json",
                "{\"quality\": {\"bzl\": \"go/private:quality.bzl\"}}",
            ),
        ]);
        let command_targets = ["@rules_dx//:dx", "@rules_dx//go:env"];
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
        let by_command = "@rules_dx//:dx fetches @nvcc (cuda): BUILD.bazel -> cuda/defs.bzl -> core/shared/all.bzl -> @nvcc";
        let by_check =
            "check:go fetches @nvcc (cuda): go/private/quality.bzl -> core/shared/all.bzl -> @nvcc";
        assert_eq!(
            limit_problems(&files, &sources, &command_targets, "plain *  # any\n"),
            [by_command, by_check]
        );
        assert_eq!(
            limit_problems(
                &files,
                &sources,
                &command_targets,
                "nvcc build:go docs:go  # why\nplain build:cuda  # why\n"
            ),
            [
                "limits.txt: nvcc names no scope docs:go",
                by_command,
                "@rules_dx//:dx fetches @plain (no language owns it): BUILD.bazel -> cuda/defs.bzl -> core/shared/all.bzl -> core/other.bzl -> @plain",
                by_check,
                "check:go fetches @plain (no language owns it): go/private/quality.bzl -> core/shared/all.bzl -> core/other.bzl -> @plain",
            ]
        );
        assert_eq!(
            limit_problems(
                &files,
                &sources,
                &command_targets,
                "nvcc check:go @rules_dx//:dx  # why\nplain *  # any\nunused build:go  # a ceiling, not a count\n"
            ),
            Vec::<String>::new()
        );
    }
}
