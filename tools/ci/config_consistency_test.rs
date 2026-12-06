//! Checks config consistency.

extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use dx_testing::{read_runfiles, runfiles_root};
    use starlark_syntax as _;

    const RUFF_BASE: &str = ".dx/config/ruff/base.toml";
    const STARTER_CONFIGS: &[&str] = &["android"];
    const BAZELRC_COMMANDS: &[&str] = &["common", "always", "build", "test", "coverage", "run"];
    /// Options that set the test configuration; in a test-only section they make dx test re-analyse.
    const TEST_CONFIGURATION_OPTIONS: &[&str] = &["--test_env"];

    const REASON_CLASSES: &[&str] = &[
        "preview",
        "deprecated",
        "formatter conflict",
        "contradicting pair",
        "project input",
    ];

    fn squeezed(text: &str) -> String {
        text.chars().filter(|ch| !ch.is_whitespace()).collect()
    }

    fn toml_scalar(text: &str, key: &str) -> String {
        let prefix = format!("{key} = ");
        text.lines()
            .map(str::trim)
            .find_map(|line| line.strip_prefix(prefix.as_str()))
            .unwrap_or_else(|| panic!("{key} is unset"))
            .trim()
            .trim_matches('"')
            .to_owned()
    }

    fn toml_list(text: &str, key: &str) -> Vec<String> {
        toml_list_opt(text, key).unwrap_or_else(|| panic!("{key} is unset"))
    }

    fn toml_list_opt(text: &str, key: &str) -> Option<Vec<String>> {
        let prefix = format!("{key} = [");
        let start = text
            .lines()
            .position(|line| line.trim().starts_with(prefix.as_str()))?;
        let mut items = Vec::new();
        for (index, line) in text.lines().skip(start).enumerate() {
            let code = line.split('#').next().unwrap_or_default().trim();
            let content = if index == 0 {
                code.get(prefix.len()..)?
            } else {
                code
            };
            let (body, done) = match content.split_once(']') {
                Some((body, _)) => (body, true),
                None => (content, false),
            };
            items.extend(
                body.split(',')
                    .map(|item| item.trim().trim_matches('"').to_owned())
                    .filter(|item| !item.is_empty()),
            );
            if done {
                break;
            }
        }
        items.sort();
        Some(items)
    }

    fn ruff_effective_ignore(text: &str, base: &str) -> Vec<String> {
        toml_list_opt(text, "ignore").unwrap_or_else(|| {
            assert_eq!(
                toml_scalar(text, "extend"),
                RUFF_BASE,
                "ruff config has no ignore list and does not extend {RUFF_BASE}"
            );
            toml_list(base, "ignore")
        })
    }

    fn ini_value(text: &str, key: &str) -> String {
        text.lines()
            .map(str::trim)
            .find_map(|line| line.strip_prefix(key))
            .unwrap_or_else(|| panic!("{key} is unset"))
            .trim_start_matches([' ', '='])
            .trim()
            .to_owned()
    }

    fn json_object(text: &str, key: &str) -> String {
        let marker = format!("\"{key}\"");
        let start = text
            .find(&marker)
            .unwrap_or_else(|| panic!("{key} is missing"));
        let open = start.saturating_add(
            text.get(start..)
                .expect("string slice within bounds")
                .find('{')
                .unwrap_or_else(|| panic!("{key} is no object")),
        );
        let mut depth = 0usize;
        for (offset, ch) in text
            .get(open..)
            .expect("string slice within bounds")
            .char_indices()
        {
            match ch {
                '{' => depth = depth.saturating_add(1),
                '}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return text
                            .get(open..open.saturating_add(offset).saturating_add(1))
                            .expect("string slice within bounds")
                            .to_owned();
                    }
                }
                _ => {}
            }
        }
        panic!("{key} is unterminated");
    }

    fn json_array(text: &str, key: &str) -> String {
        let marker = format!("\"{key}\":");
        let start = text
            .find(&marker)
            .unwrap_or_else(|| panic!("{key} is missing"));
        let open = start.saturating_add(
            text.get(start..)
                .expect("string slice within bounds")
                .find('[')
                .unwrap_or_else(|| panic!("{key} is no array")),
        );
        let close = open.saturating_add(
            text.get(open..)
                .expect("string slice within bounds")
                .find(']')
                .unwrap_or_else(|| panic!("{key} is unterminated")),
        );
        text.get(open..close.saturating_add(1))
            .expect("string slice within bounds")
            .to_owned()
    }

    fn json_strings(text: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('"') {
            rest = rest
                .get(start.saturating_add(1)..)
                .expect("string slice within bounds");
            let end = rest
                .find('"')
                .unwrap_or_else(|| panic!("{text} has a dangling quote"));
            found.push(
                rest.get(..end)
                    .expect("string slice within bounds")
                    .to_owned(),
            );
            rest = rest
                .get(end.saturating_add(1)..)
                .expect("string slice within bounds");
        }
        found
    }

    fn runner_base_tools(source: &str) -> Vec<String> {
        let marker = "const BASE_TOOLS: &[&str] = &[";
        let open = source
            .find(marker)
            .expect("BASE_TOOLS is missing")
            .saturating_add(marker.len());
        let close = open.saturating_add(
            source
                .get(open..)
                .expect("string slice within bounds")
                .find(']')
                .expect("BASE_TOOLS is unterminated"),
        );
        json_strings(source.get(open..close).expect("string slice within bounds"))
    }

    fn bound_base_tools(generated: &str) -> Vec<String> {
        let mut binds = false;
        let mut found = Vec::new();
        for line in generated.lines().map(str::trim) {
            match line.strip_prefix("id: \"") {
                Some(value) => {
                    if binds {
                        found.push(value.trim_end_matches("\",").to_owned());
                    }
                    binds = false;
                }
                None if line == "binds_base: true," => binds = true,
                None => {}
            }
        }
        found
    }

    #[test]
    fn bound_base_tools_reads_only_the_binds_base_ids() {
        let generated = "binds_base: true,\nid: \"ruff\",\nbinds_base: false,\nid: \"prettier\",\n";
        assert_eq!(bound_base_tools(generated), ["ruff"]);
    }

    #[test]
    fn every_runner_base_tool_has_a_bound_base() {
        let runner = runner_base_tools(&read_runfiles("core/quality/runner/src/real/staging.rs"));
        assert!(!runner.is_empty(), "no base tools parsed");
        let bound = bound_base_tools(&read_runfiles("cli/generate/tool_configs.rs"));
        let unbound: Vec<&String> = runner.iter().filter(|tool| !bound.contains(tool)).collect();
        assert!(
            unbound.is_empty(),
            "BASE_TOOLS in core/quality/runner/src/real/staging.rs names tools without \
         binds_base in core/quality tool config metadata: {unbound:?}"
        );
    }

    #[test]
    fn toml_list_reads_one_line_and_commented_lists() {
        assert_eq!(toml_list("select = [\"B\", \"A\"]\n", "select"), ["A", "B"]);
        assert_eq!(
            toml_list(
                "ignore = [\n  \"S101\", # tests assert\n  \"ARG001\",\n]\n",
                "ignore"
            ),
            ["ARG001", "S101"]
        );
    }

    #[test]
    fn ruff_effective_ignore_falls_back_to_the_extended_base() {
        let base = "[lint]\nignore = [\"S101\"]\n";
        assert_eq!(toml_list_opt("[lint]\nselect = [\"E\"]\n", "ignore"), None);
        assert_eq!(
            ruff_effective_ignore("[lint]\nignore = [\"B\"]\n", base),
            ["B"]
        );
        assert_eq!(
            ruff_effective_ignore("extend = \".dx/config/ruff/base.toml\"\n", base),
            ["S101"]
        );
    }

    #[test]
    fn ruff_policy_matches_the_hinted_fixture() {
        let workspace = read_runfiles("ruff.toml");
        let fixture = read_runfiles("core/quality/testdata/ruff.toml");
        let base = read_runfiles("core/quality/configs/ruff/config.toml");
        assert_eq!(
            toml_scalar(&workspace, "target-version"),
            toml_scalar(&fixture, "target-version"),
            "ruff.toml and core/quality/testdata/ruff.toml disagree on the Python floor"
        );
        assert_eq!(
            ruff_effective_ignore(&workspace, &base),
            ruff_effective_ignore(&fixture, &base),
            "ruff.toml and core/quality/testdata/ruff.toml disagree on the ignore list"
        );
    }

    #[test]
    fn buildifier_policy_matches_the_hinted_fixture() {
        let workspace = read_runfiles(".buildifier.json");
        let fixture = read_runfiles("core/quality/testdata/buildifier_cfg/.buildifier.json");
        let selected = json_strings(&json_array(&workspace, "warningsList"));
        assert!(!selected.is_empty(), ".buildifier.json enables no warning");
        assert_eq!(
            selected,
            json_strings(&json_array(&fixture, "warningsList")),
            ".buildifier.json and the hinted fixture disagree on warningsList"
        );
    }

    #[test]
    fn vale_policy_agrees_across_the_root_shim_the_corpus_and_the_fixture() {
        let shim = read_runfiles(".vale.ini");
        let corpus = read_runfiles("core/quality/corpus_vale.ini");
        let fixture = read_runfiles("core/quality/testdata/vale_test.ini");
        for key in ["MinAlertLevel", "BasedOnStyles"] {
            assert_eq!(
                ini_value(&shim, key),
                ini_value(&corpus, key),
                ".vale.ini and core/quality/corpus_vale.ini disagree on {key}"
            );
            assert_eq!(
                ini_value(&shim, key),
                ini_value(&fixture, key),
                ".vale.ini and core/quality/testdata/vale_test.ini disagree on {key}"
            );
        }
    }

    #[test]
    fn every_vale_config_resolves_its_marker_style() {
        for (config, declared, styles) in [
            (
                ".vale.ini",
                "core/quality/corpus_styles",
                "core/quality/corpus_styles",
            ),
            (
                "core/quality/corpus_vale.ini",
                "corpus_styles",
                "core/quality/corpus_styles",
            ),
            (
                "core/quality/testdata/vale_test.ini",
                "styles",
                "core/quality/testdata/styles",
            ),
        ] {
            assert_eq!(
                ini_value(&read_runfiles(config), "StylesPath"),
                declared,
                "{config} declares a StylesPath this workspace does not ship"
            );
            let style = runfiles_root().join(styles).join("Dx/Markers.yml");
            assert!(
                style.is_file(),
                "{config} resolves StylesPath to {styles}, which ships no Dx/Markers.yml"
            );
        }
    }

    #[test]
    fn the_hinted_marker_style_matches_the_corpus() {
        let fixture = read_runfiles("core/quality/testdata/styles/Dx/Markers.yml");
        let corpus = read_runfiles("core/quality/corpus_styles/Dx/Markers.yml");
        assert_eq!(
            yaml_serde::from_str::<yaml_serde::Value>(&fixture).expect("fixture style is YAML"),
            yaml_serde::from_str::<yaml_serde::Value>(&corpus).expect("corpus style is YAML"),
            "the hinted Dx.Markers style drifted from core/quality/corpus_styles"
        );
    }

    #[test]
    fn biome_policy_matches_the_hinted_fixture() {
        let workspace = read_runfiles("biome.json");
        let fixture = read_runfiles("core/quality/testdata/biome_cfg/biome.json");
        for key in ["linter", "formatter"] {
            assert_eq!(
                squeezed(&json_object(&workspace, key)),
                squeezed(&json_object(&fixture, key)),
                "biome.json and the hinted fixture disagree on {key}"
            );
        }
        let scoped = json_strings(&json_array(&json_object(&workspace, "files"), "includes"));
        for entry in json_strings(&json_array(&json_object(&fixture, "files"), "includes")) {
            assert!(
                scoped.contains(&entry),
                "biome.json files.includes no longer lists {entry}, which the hinted fixture runs"
            );
        }
    }

    fn dx_dir_name() -> String {
        const SOURCE: &str = "cli/path/src/state.rs";
        const PREFIX: &str = "pub const DX_DIR: &str = \"";
        read_runfiles(SOURCE)
            .lines()
            .find_map(|line| line.trim().strip_prefix(PREFIX)?.strip_suffix("\";"))
            .unwrap_or_else(|| panic!("{SOURCE} declares no DX_DIR string constant"))
            .to_owned()
    }

    fn ignored_dir(text: &str, dir: &str) -> bool {
        let wanted = format!("{dir}/");
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with(['#', '!']))
            .map(|line| line.trim_start_matches("**/").trim_start_matches('/'))
            .map(|line| line.trim_end_matches('*'))
            .filter(|line| line.ends_with('/'))
            .any(|line| wanted.starts_with(line))
    }

    fn biome_force_ignored(biome: &str) -> Vec<String> {
        let config: serde_json::Value = serde_json::from_str(biome).expect("biome.json is JSON");
        config["files"]["includes"]
            .as_array()
            .expect("biome.json files.includes is a list")
            .iter()
            .filter_map(|entry| entry.as_str().map(str::to_owned))
            .collect()
    }

    fn bazelignored_dirs(text: &str) -> Vec<String> {
        let mut dirs: Vec<String> = text
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with('.') && !line.starts_with(".."))
            .map(|line| line.trim_end_matches('/').to_owned())
            .collect();
        dirs.sort();
        dirs.dedup();
        dirs
    }

    #[test]
    fn dx_state_dir_is_ignored_by_git_bazel_and_editors() {
        let dir = dx_dir_name();
        let gitignore = read_runfiles(".gitignore");
        let bazelignore = read_runfiles(".bazelignore");
        let biome = read_runfiles("biome.json");
        let local = format!("{dir}/local");
        assert!(
            ignored_dir(&gitignore, &local),
            ".gitignore never ignores {local}/"
        );
        assert!(
            bazelignore
                .lines()
                .map(str::trim)
                .any(|line| line == local || line.starts_with(&format!("{local}/"))),
            ".bazelignore never ignores {local}/"
        );
        assert!(
            biome_force_ignored(&biome).contains(&format!("!!**/{dir}")),
            "biome.json files.includes never force-ignores {dir}"
        );
    }

    #[test]
    fn every_dot_dir_bazel_ignores_is_ignored_by_git_and_editors() {
        let bazelignore = read_runfiles(".bazelignore");
        let gitignore = read_runfiles(".gitignore");
        let biome = read_runfiles("biome.json");
        let force_ignored = biome_force_ignored(&biome);
        let dirs = bazelignored_dirs(&bazelignore);
        assert!(!dirs.is_empty(), ".bazelignore lists no dot dirs");
        let committed = format!("{}/bazelrc", dx_dir_name());
        for dir in dirs {
            assert!(
                dir == committed || ignored_dir(&gitignore, &dir),
                ".gitignore never ignores {dir}/ listed in .bazelignore"
            );
            let top = dir.split('/').next().unwrap_or(&dir);
            assert!(
                force_ignored.contains(&format!("!!**/{top}")),
                "biome.json files.includes never force-ignores {dir} listed in .bazelignore"
            );
        }
    }

    fn per_platform_entries(lock: &serde_json::Value) -> Vec<String> {
        lock["moduleExtensions"]
            .as_object()
            .into_iter()
            .flatten()
            .flat_map(|(extension, entries)| {
                entries
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(factors, _)| factors)
                    .filter(|factors| factors.as_str() != "general")
                    .map(move |factors| format!("{extension} ({factors})"))
            })
            .collect()
    }

    #[test]
    fn per_platform_entries_name_every_non_general_entry() {
        let lock = serde_json::json!({"moduleExtensions": {
            "//:a.bzl%a": {"general": {}},
            "//:b.bzl%b": {"general": {}, "os:linux,arch:amd64": {}},
        }});
        assert_eq!(
            per_platform_entries(&lock),
            ["//:b.bzl%b (os:linux,arch:amd64)"]
        );
    }

    /// Extension results and facts in `lock` that differ by host: CRLF text and absolute inputs.
    fn host_dependent_values(lock: &serde_json::Value) -> Vec<String> {
        fn walk(at: &str, value: &serde_json::Value, found: &mut Vec<String>) {
            match *value {
                serde_json::Value::String(ref text) => {
                    let file = text.strip_prefix("FILE:").unwrap_or_default();
                    let drive =
                        file.as_bytes().get(1..3) == Some(b":/") || file.get(1..3) == Some(":\\");
                    if text.contains('\r') || file.starts_with('/') || drive {
                        found.push(at.to_owned());
                    }
                }
                serde_json::Value::Array(ref items) => {
                    for item in items {
                        walk(at, item, found);
                    }
                }
                serde_json::Value::Object(ref fields) => {
                    for (key, item) in fields {
                        walk(&format!("{at}/{key}"), item, found);
                    }
                }
                serde_json::Value::Null
                | serde_json::Value::Bool(_)
                | serde_json::Value::Number(_) => {}
            }
        }
        let mut found = Vec::new();
        for field in ["moduleExtensions", "facts"] {
            walk(field, &lock[field], &mut found);
        }
        found
    }

    #[test]
    fn host_dependent_values_name_crlf_text_and_absolute_inputs() {
        let lock = serde_json::json!({
            "moduleExtensions": {"//:a.bzl%a": {"general": {
                "recordedInputs": ["FILE:@@//a.json abc", "FILE:/home/me/a.json abc", "FILE:C:/a.json abc"],
                "generatedRepoSpecs": {"crates": {"attributes": {"contents": {"defs.bzl": "a\r\nb\n"}}}},
            }}},
            "facts": {"//:b.bzl%b": {"x": "unix\n"}},
        });
        assert_eq!(
            host_dependent_values(&lock),
            [
                "moduleExtensions///:a.bzl%a/general/generatedRepoSpecs/crates/attributes/contents/defs.bzl",
                "moduleExtensions///:a.bzl%a/general/recordedInputs",
                "moduleExtensions///:a.bzl%a/general/recordedInputs",
            ]
        );
    }

    #[test]
    fn every_committed_lock_locks_each_extension_once_for_all_platforms() {
        let name = "MODULE.bazel.lock";
        let lock: serde_json::Value = serde_json::from_str(&read_runfiles(name))
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        {
            let per_platform = per_platform_entries(&lock);
            assert!(
                per_platform.is_empty(),
                "{name} should lock every extension once for all platforms, so one host records it, but has per-platform entries for {per_platform:?}"
            );
            let host_dependent = host_dependent_values(&lock);
            assert!(
                host_dependent.is_empty(),
                "{name} should hold the same bytes on every host, but these values depend on the host: {host_dependent:?}"
            );
        }
    }

    #[test]
    fn host_independent_extensions_have_one_general_lock_entry() {
        let lock: serde_json::Value = serde_json::from_str(&read_runfiles("MODULE.bazel.lock"))
            .expect("MODULE.bazel.lock is JSON");
        let extension = "@@rules_python+//python/extensions:python.bzl%python";
        let keys: Vec<&String> = lock["moduleExtensions"][extension]
            .as_object()
            .map(|entries| entries.keys().collect())
            .unwrap_or_default();
        assert_eq!(
            keys,
            ["general"],
            "MODULE.bazel.lock should hold one general {extension} entry; run `bazel mod deps --lockfile_mode=update`"
        );
    }

    fn exec_crate_dirs(build: &str) -> BTreeSet<String> {
        build
            .lines()
            .filter_map(|line| line.trim().strip_prefix("\"//cli/exec_"))
            .filter_map(|rest| rest.split_once(':'))
            .map(|(name, _)| format!("cli/exec_{name}"))
            .collect()
    }

    #[test]
    fn the_cli_clippy_configs_extend_the_workspace_one() {
        let workspace = read_runfiles("clippy.toml");
        let cli = read_runfiles("cli/cli/clippy.toml");
        assert!(
            cli.starts_with(&workspace),
            "cli/cli/clippy.toml must start with the root clippy.toml and only append to it"
        );
        let dirs = exec_crate_dirs(&read_runfiles("cli/cli/BUILD.bazel"));
        assert!(
            !dirs.is_empty(),
            "cli/cli/BUILD.bazel names no cli/exec_* crate"
        );
        for dir in dirs {
            let path = format!("{dir}/clippy.toml");
            assert_eq!(
                read_runfiles(&path),
                cli,
                "{path} must equal cli/cli/clippy.toml"
            );
        }
    }

    const fn label_chars(ch: char) -> bool {
        ch.is_ascii_alphanumeric() || matches!(ch, '/' | ':' | '_' | '.' | '-')
    }

    fn preset_text() -> String {
        dx_preset::render_with("rules_dx", Some(true))
    }

    fn workflow_bazel_configs(text: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find("--config=") {
            let tail = rest
                .get(start.saturating_add("--config=".len())..)
                .expect("string slice within bounds");
            let end = tail.find(|ch: char| !label_chars(ch)).unwrap_or(tail.len());
            if end > 0 {
                found.push(
                    tail.get(..end)
                        .expect("string slice within bounds")
                        .to_owned(),
                );
            }
            rest = tail.get(end..).expect("string slice within bounds");
        }
        found.sort();
        found.dedup();
        found
    }

    fn bazelrc_sections(rc: &str) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for line in rc.lines() {
            let trimmed = line.trim();
            let Some((command, rest)) = trimmed.split_once(':') else {
                continue;
            };
            if command.is_empty() || !command.chars().all(|ch| ch.is_ascii_lowercase()) {
                continue;
            }
            let name = rest.split(' ').next().unwrap_or_default();
            if !name.is_empty() {
                found.push((command.to_owned(), name.to_owned()));
            }
        }
        found.sort();
        found.dedup();
        found
    }

    fn bazel_parent(command: &str) -> Option<&'static str> {
        match command {
            "coverage" => Some("test"),
            "aquery" | "clean" | "config" | "cquery" | "info" | "mobile-install"
            | "print_action" | "run" | "test" => Some("build"),
            _ => None,
        }
    }

    fn config_defined_for(sections: &[(String, String)], command: &str, config: &str) -> bool {
        let mut scopes = vec!["common".to_owned(), "always".to_owned()];
        let mut current = Some(command);
        while let Some(scope) = current {
            scopes.push(scope.to_owned());
            current = bazel_parent(scope);
        }
        sections.iter().any(|entry| {
            let (scope, name) = (&entry.0, &entry.1);
            name == config && scopes.contains(scope)
        })
    }

    fn bazel_config_values(value: &serde_json::Value, found: &mut Vec<String>) {
        match *value {
            serde_json::Value::String(ref text) => {
                for line in text.lines().filter(|line| line.contains("BAZEL_CONFIG=")) {
                    found.extend(workflow_bazel_configs(line));
                }
            }
            serde_json::Value::Array(ref items) => {
                for item in items {
                    bazel_config_values(item, found);
                }
            }
            serde_json::Value::Object(ref map) => {
                for (key, item) in map {
                    if let (true, Some(text)) = (key == "BAZEL_CONFIG", item.as_str()) {
                        found.extend(workflow_bazel_configs(text));
                    }
                    bazel_config_values(item, found);
                }
            }
            serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
            }
        }
    }

    fn bazel_config_carriers(script: &str) -> Vec<String> {
        let mut carriers = Vec::new();
        for line in script.lines().map(str::trim) {
            if !line.contains("BAZEL_CONFIG") {
                continue;
            }
            if line.starts_with("set -- ") {
                carriers.push("$@".to_owned());
                continue;
            }
            if let Some(rest) = line.strip_prefix("read -ra ") {
                carriers.extend(
                    rest.split_whitespace()
                        .next()
                        .map(|name| format!("{name}[@]")),
                );
                continue;
            }
            if let Some((name, _)) = line.split_once("=(") {
                carriers.push(format!("{}[@]", name.trim_end_matches('+')));
            }
        }
        carriers
    }

    fn bazel_invocations(script: &str) -> Vec<(String, String)> {
        let joined = script.replace("\\\n", " ");
        let mut found = Vec::new();
        for line in joined.lines() {
            let mut tokens = line
                .split_whitespace()
                .map(|token| token.trim_start_matches(['$', '(', '"']));
            while tokens.any(|token| token == "bazel") {
                let candidate = tokens.find(|token| !token.starts_with('-'));
                if let Some(command) = candidate.filter(|name| {
                    name.chars()
                        .all(|ch| ch.is_ascii_lowercase() || matches!(ch, '_' | '.' | '-'))
                }) {
                    found.push((command.to_owned(), line.to_owned()));
                }
            }
        }
        found
    }

    fn user_bazelrc_lines(script: &str) -> Vec<(String, String)> {
        script
            .lines()
            .filter_map(|line| {
                let (_, quoted) = line.split_once("echo \"")?;
                let text = quoted.split('"').next()?;
                let command = text.split_whitespace().next()?;
                BAZELRC_COMMANDS
                    .contains(&command)
                    .then(|| (command.to_owned(), text.to_owned()))
            })
            .collect()
    }

    fn ci_documents() -> Vec<(String, serde_json::Value)> {
        let mut names = dx_testing::workflow_files();
        names.extend(
            dx_testing::env_text("DX_ACTIONS")
                .split_whitespace()
                .map(str::to_owned),
        );
        names
            .into_iter()
            .map(|name| {
                let document = ci_workflow::document(&name).unwrap();
                (name, document)
            })
            .collect()
    }

    #[test]
    fn ci_sends_build_events_to_the_host_of_the_remote_cache() {
        let rc = read_runfiles(".bazelrc");
        let value = |flag: &str| {
            rc.lines()
                .find_map(|line| line.trim().strip_prefix(&format!("common:ci --{flag}=")))
                .map(str::to_owned)
        };
        let cache = value("remote_cache").expect("common:ci sets a remote cache");
        assert_eq!(
            value("bes_backend"),
            Some(cache),
            "BES shares the cache host"
        );
        assert!(
            value("bes_results_url")
                .is_some_and(|url| url.starts_with("https://app.buildbuddy.io/")),
            "common:ci links results to BuildBuddy"
        );
    }

    #[test]
    fn ci_cov_is_applied_only_under_coverage_ci() {
        let rc = read_runfiles(".bazelrc");
        let applied: Vec<String> = rc
            .lines()
            .map(str::trim)
            .filter_map(|line| {
                let (section, rest) = line.split_once(' ')?;
                rest.split_whitespace()
                    .any(|flag| flag == "--config=ci-cov")
                    .then(|| section.to_owned())
            })
            .collect();
        assert_eq!(
            applied,
            ["coverage:ci"],
            ".bazelrc must apply --config=ci-cov only under coverage:ci"
        );
    }

    #[test]
    fn every_ci_bazel_config_is_defined_for_the_command_it_reaches() {
        let rc = format!("{}\n{}", read_runfiles(".bazelrc"), preset_text());
        let sections = bazelrc_sections(&rc);
        let documents = ci_documents();
        let mut shared = Vec::new();
        for entry in &documents {
            let document = &entry.1;
            bazel_config_values(document, &mut shared);
        }
        shared.sort();
        shared.dedup();
        let mut checked = 0usize;
        let mut undefined = Vec::new();
        for entry in &documents {
            let name = &entry.0;
            for script in ci_workflow::strings(name).unwrap() {
                let carriers = bazel_config_carriers(&script);
                let lines = bazel_invocations(&script)
                    .into_iter()
                    .chain(user_bazelrc_lines(&script));
                for (command, line) in lines {
                    let receives = line.contains("BAZEL_CONFIG")
                        || carriers
                            .iter()
                            .any(|carrier| line.contains(carrier.as_str()));
                    let mut configs = workflow_bazel_configs(&line);
                    if receives {
                        configs.extend(shared.iter().cloned());
                    }
                    for config in configs {
                        if STARTER_CONFIGS.contains(&config.as_str()) {
                            continue;
                        }
                        checked = checked.saturating_add(1);
                        if !config_defined_for(&sections, &command, &config) {
                            undefined.push(format!(
                                "{name}: `bazel {command}` gets --config={config}: {}",
                                line.trim()
                            ));
                        }
                    }
                }
            }
        }
        assert!(checked > 0, "no CI Bazel command receives a --config");
        assert!(
            undefined.is_empty(),
            "no common:, always: or command section of .bazelrc or the .dx/bazelrc preset defines \
         these configs for the command they reach:\n{}",
            undefined.join("\n")
        );
    }

    /// `test` and its `test:<config>` sections, as opposed to `build`, which `test` inherits from.
    fn is_test_only_section(section: &str) -> bool {
        section == "test" || section.starts_with("test:")
    }

    fn test_only_configuration_options(rc: &str) -> Vec<String> {
        let mut offenders = Vec::new();
        for line in rc.lines() {
            let trimmed = line.trim();
            let Some((section, rest)) = trimmed.split_once(char::is_whitespace) else {
                continue;
            };
            if !is_test_only_section(section) {
                continue;
            }
            for word in rest.split_whitespace() {
                let unquoted = word.trim_matches(['\'', '"']);
                let name = unquoted.split_once('=').map_or(unquoted, |(name, _)| name);
                if TEST_CONFIGURATION_OPTIONS.contains(&name) {
                    offenders.push(trimmed.to_owned());
                }
            }
        }
        offenders
    }

    #[test]
    fn only_rc_sections_do_not_change_the_configuration() {
        let rc = format!("{}\n{}", read_runfiles(".bazelrc"), preset_text());
        let mut offenders = test_only_configuration_options(&rc);
        for entry in &ci_documents() {
            let name = &entry.0;
            for script in ci_workflow::strings(name).unwrap() {
                for (_, line) in user_bazelrc_lines(&script) {
                    offenders.extend(test_only_configuration_options(&line));
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "set these under `build` (test inherits it); a test-only section gives test rules a \
         different configuration than build, so dx test and dx build each re-analyse:\n{}",
            offenders.join("\n")
        );
    }

    #[test]
    fn only_configuration_options_are_found_structurally() {
        let rc = "build --test_env=A=1\ntest --test_env=B=2\ntest:ci '--test_env=C=3'\n\
              test --test_output=errors\n# test --test_env=D=4\ntest --test_env E=5\n";
        assert_eq!(
            test_only_configuration_options(rc),
            [
                "test --test_env=B=2",
                "test:ci '--test_env=C=3'",
                "test --test_env E=5"
            ]
        );
    }

    fn comment_of(line: &str) -> &str {
        line.find(['#', ';', '%'])
            .and_then(|at| line.get(at..))
            .unwrap_or_default()
    }

    fn mentions(line: &str, rule: &str) -> bool {
        line.split(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '.' | '-')))
            .any(|token| token.trim_matches('-') == rule.trim_matches('-'))
    }

    fn names_reason_class(comment: &str) -> bool {
        REASON_CLASSES.iter().any(|class| comment.contains(class))
    }

    fn comment_above_names_reason_class(lines: &[&str], at: usize) -> bool {
        lines
            .iter()
            .take(at)
            .rev()
            .map(|line| line.trim_start())
            .take_while(|line| line.starts_with(['#', ';', '%']))
            .any(names_reason_class)
    }

    fn undocumented(text: &str, rules: &[String]) -> Vec<String> {
        let lines: Vec<&str> = text.lines().collect();
        rules
            .iter()
            .filter(|rule| {
                !lines.iter().enumerate().any(|(at, line)| {
                    mentions(line, rule)
                        && (names_reason_class(comment_of(line))
                            || comment_above_names_reason_class(&lines, at))
                })
            })
            .cloned()
            .collect()
    }

    fn keyed_lines(text: &str, separator: &str, value: &str) -> Vec<String> {
        text.lines()
            .map(|line| line.split(['#', ';']).next().unwrap_or_default().trim())
            .filter_map(|line| line.split_once(separator))
            .filter(|entry| {
                let found = &entry.1;
                found.trim().trim_matches('"') == value
            })
            .map(|(key, _)| key.trim().to_owned())
            .collect()
    }

    fn clang_tidy_disabled(text: &str) -> Vec<String> {
        text.lines()
            .map(str::trim)
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.strip_prefix('-'))
            .map(|name| name.trim_end_matches(',').to_owned())
            .collect()
    }

    fn elvis_disabled(text: &str) -> Vec<String> {
        text.lines()
            .filter(|line| line.contains(", disable}"))
            .filter_map(|line| line.split(',').nth(1))
            .map(|name| name.trim().to_owned())
            .collect()
    }

    #[test]
    fn every_disabled_rule_in_a_shipped_config_names_its_reason_class() {
        let config = |path: &str| read_runfiles(&format!("core/quality/configs/{path}"));
        let sqlfluff = config("sqlfluff/config.cfg");
        let cases = [
            (
                "ruff",
                config("ruff/config.toml"),
                toml_list(&config("ruff/config.toml"), "ignore"),
            ),
            (
                "fortitude",
                config("fortitude/config.toml"),
                toml_list(&config("fortitude/config.toml"), "ignore"),
            ),
            (
                "sqlfluff",
                sqlfluff.clone(),
                ini_value(&sqlfluff, "exclude_rules")
                    .split(',')
                    .map(str::to_owned)
                    .collect(),
            ),
            (
                "julialint",
                config("julialint/config.toml"),
                keyed_lines(&config("julialint/config.toml"), " = ", "off"),
            ),
            (
                "qmllint",
                config("qmllint/config.qmllint.ini"),
                keyed_lines(&config("qmllint/config.qmllint.ini"), "=", "disable"),
            ),
            (
                "vale",
                config("vale/config.ini"),
                keyed_lines(&config("vale/config.ini"), " = ", "NO"),
            ),
            (
                "clang_tidy",
                config("clang_tidy/config.clang-tidy"),
                clang_tidy_disabled(&config("clang_tidy/config.clang-tidy")),
            ),
            (
                "elvis",
                config("elvis/config.config"),
                elvis_disabled(&config("elvis/config.config")),
            ),
        ];
        for (tool, text, rules) in cases {
            assert!(!rules.is_empty(), "{tool} config disables nothing");
            let missing = undocumented(&text, &rules);
            assert!(
                missing.is_empty(),
                "{tool} disables {missing:?} without a reason class from \
                 docs/design/quality-config.md: {REASON_CLASSES:?}"
            );
        }
    }

    #[test]
    fn a_disable_without_a_reason_class_is_found() {
        let text = "ignore = [\n  \"A1\", # project input\n  \"B2\",\n]\n";
        assert_eq!(
            undocumented(text, &["A1".to_owned(), "B2".to_owned()]),
            ["B2"]
        );
    }

    #[test]
    fn a_reason_class_on_the_comment_line_above_documents_the_disable() {
        let text =
            "ignore = [\n  # project input\n  \"A1\",\n  \"B2\",\n  # preview\n  \"C3\",\n]\n";
        assert_eq!(
            undocumented(text, &["A1".to_owned(), "B2".to_owned(), "C3".to_owned()]),
            ["B2"]
        );
    }
}
