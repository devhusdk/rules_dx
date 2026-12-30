#[cfg(test)]
mod tests {
    use dx_adopt::dependency_sets::{MODULE_BAZEL, discover_with_dirs};
    use dx_ecosystems::lock_owner;
    use std::collections::{BTreeMap, BTreeSet};
    use std::io;

    const LOCK_SUFFIXES: [&str; 3] = [".lock", ".lock.json", "maven_install.json"];

    const EXCLUDED: &[(&str, &str)] = &[
        (
            "*/testdata/",
            "tests only read it, and no build fetches its packages",
        ),
        (
            "*.stale.",
            "it is out of date so that the conformance tests see the lock check fail",
        ),
        (
            "*/conformance/stale/",
            "it is out of date so that the conformance tests see the lock check fail",
        ),
        (
            "MODULE.bazel.lock",
            "it pins Bazel modules, not packages of a hub",
        ),
        (
            "core/quality/artifacts/tools.lock.json",
            "it pins tool archives, not packages of a hub",
        ),
        (
            "deploy/private/sbom_demo/",
            "the release tests read it, and no build fetches its packages",
        ),
        (
            "go/tests/fixtures/adopt_go/",
            "the depcheck tests read it, and no build fetches its packages",
        ),
        (
            "helm/tests/conformance/Chart.lock",
            "it locks no chart, and the conformance tests read it as a file of the chart",
        ),
        (
            "java/tests/fixtures/maven_lock/golden.lock.json",
            "it is the text the lock writer must produce, and no build fetches its packages",
        ),
        (
            "javascript/tests/fixtures/adopt_js_ts/",
            "the dx adopt tests copy it, and no build fetches its packages",
        ),
        (
            "javascript/tests/fixtures/deno/deno.lock",
            "dx security has no reader for the deno.lock format",
        ),
        (
            "python/tests/fixtures/adopt_python/",
            "the dx adopt tests copy it, and no build fetches its packages",
        ),
        (
            "ruby/tests/fixtures/adopt_ruby/",
            "the dx adopt tests copy it, and no build fetches its packages",
        ),
        (
            "ruby/tests/fixtures/builder_gems/",
            "it names only gems and a crate that the test builds itself",
        ),
        (
            "ruby/tests/fixtures/native_gem/",
            "it names only gems that the test builds itself",
        ),
        (
            "rust/tests/fixtures/adopt_rust/",
            "the dx adopt tests copy it, and no build fetches its packages",
        ),
        (
            "terraform/tests/fixtures/lock/.terraform.lock.hcl",
            "the terraform.lock.json beside it locks the same providers",
        ),
        (
            "tools/testing/fixtures/consumer_maven/",
            "the Maven pin tests copy it into a consumer workspace",
        ),
        (
            "tools/testing/consumer/python_version_uv.lock",
            "the Python version test copies it into a consumer workspace",
        ),
        (
            "tools/docs/components/tests/fixture/",
            "tests only read it, and no build fetches its packages",
        ),
    ];

    fn is_lock(path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        lock_owner(name).is_some() || LOCK_SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
    }

    fn is_excluded_by(lock: &str, pattern: &str) -> bool {
        pattern
            .strip_prefix('*')
            .map_or_else(|| lock.starts_with(pattern), |part| lock.contains(part))
    }

    fn entries(paths: &[&str], dir: &str, folders: bool) -> Vec<String> {
        let prefix = match dir {
            "" | "." => String::new(),
            _ => format!("{dir}/"),
        };
        let names: BTreeSet<&str> = paths
            .iter()
            .filter_map(|path| path.strip_prefix(prefix.as_str()))
            .filter_map(|rest| match rest.split_once('/') {
                Some((folder, _)) => folders.then_some(folder),
                None => (!folders).then_some(rest),
            })
            .collect();
        names.into_iter().map(str::to_owned).collect()
    }

    fn read_by_dx_security(paths: &[&str], texts: &BTreeMap<String, String>) -> BTreeSet<String> {
        let known: BTreeSet<&str> = paths.iter().copied().collect();
        let read = |path: &str| match texts.get(path) {
            Some(text) => Ok(text.clone()),
            None if known.contains(path) => Ok(String::new()),
            None => Err(io::ErrorKind::NotFound.into()),
        };
        discover_with_dirs(
            &texts[MODULE_BAZEL],
            &read,
            &|dir: &str| Ok(entries(paths, dir, true)),
            &|dir: &str| Ok(entries(paths, dir, false)),
        )
        .expect("the hubs of MODULE.bazel")
        .expect("MODULE.bazel declares hubs")
        .sets
        .into_iter()
        .flat_map(|set| set.locks)
        .collect()
    }

    fn problems(
        paths: &[&str],
        listed: &BTreeSet<String>,
        excluded: &[(&str, &str)],
    ) -> Vec<String> {
        let unread: Vec<&str> = paths
            .iter()
            .copied()
            .filter(|path| is_lock(path) && !listed.contains(*path))
            .collect();
        let unlisted = unread
            .iter()
            .filter(|lock| !excluded.iter().any(|(pattern, _)| is_excluded_by(lock, pattern)))
            .map(|lock| {
                format!("dx security does not read {lock}: declare its hub in MODULE.bazel, or exclude it with a reason")
            });
        let stale = excluded
            .iter()
            .filter(|(pattern, _)| !unread.iter().any(|lock| is_excluded_by(lock, pattern)))
            .map(|(pattern, reason)| {
                format!(
                    "{pattern} is excluded ({reason}) but holds no lock that dx security leaves out"
                )
            });
        unlisted.chain(stale).collect()
    }

    #[test]
    fn dx_security_reads_every_lock_or_says_why_not() {
        let all_paths = dx_testing::read(&dx_testing::env_file("DX_ALL_PATHS_JSON"));
        let paths: Vec<&str> = serde_json::from_str(&all_paths).expect("all_paths.json parses");
        let files = dx_testing::read(&dx_testing::env_file("DX_FILES_JSON"));
        let texts: BTreeMap<String, String> =
            serde_json::from_str(&files).expect("files.json parses");
        let found = problems(&paths, &read_by_dx_security(&paths, &texts), EXCLUDED);
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    #[test]
    fn a_declared_hub_brings_its_locks() {
        let module = r#"hex = use_extension("//elixir:extensions.bzl", "hex")
hex.lock(name = "deps", lock = "//app:hex.lock.json")
"#;
        let paths = ["app/hex.lock.json", "app/mix.exs", "app/mix.lock"];
        let texts = BTreeMap::from([(MODULE_BAZEL.to_owned(), module.to_owned())]);
        let listed = read_by_dx_security(&paths, &texts);
        assert_eq!(problems(&paths, &listed, &[]), Vec::<String>::new());
    }

    #[test]
    fn an_unread_lock_and_a_stale_exclusion_are_problems() {
        let listed = BTreeSet::from(["app/uv.lock".to_owned()]);
        let excluded = [("broken/", "a broken lock")];
        let count = |paths: &[&str]| problems(paths, &listed, &excluded).len();
        let known = ["app/uv.lock", "app/uv.lock.md", "broken/uv.lock"];
        assert_eq!(count(&known), 0);
        for lock in [
            "new/uv.lock",
            "new/deps.lock.json",
            "new/app_maven_install.json",
        ] {
            assert_eq!(count(&[known.as_slice(), &[lock]].concat()), 1, "{lock}");
        }
        assert_eq!(count(&["app/uv.lock"]), 1);
        assert_eq!(count(&["app/uv.lock", "broken/README.md"]), 1);
    }
}
