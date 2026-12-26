extern crate alloc;

#[cfg(test)]
mod tests {
    use alloc::collections::{BTreeMap, BTreeSet};
    use configparser::ini::Ini;
    use core::cell::RefCell;
    use dx_path::state::{LOCAL_DIR, PRESET, REMOTE_CACHE_RC, USER_BAZELRC};
    use dx_rc::{Line, load_rc};
    use dx_testing::{read_runfiles, runfiles_root};
    use hcl_edit::expr::Expression;
    use hcl_edit::structure::{Block, Body};
    use starlark_syntax as _;
    use std::path::Path;
    use toml as _;

    const STARTER_CONFIGS: &[&str] = &["android"];
    const BAZELRC_COMMANDS: &[&str] = &["common", "always", "build", "test", "coverage", "run"];
    const WORKSPACE: &str = "/workspace";
    const TEST_CONFIGURATION_OPTIONS: &[&str] = &["--test_env"];
    const PLATFORM_CONFIGS: &[&str] = &["linux", "macos", "windows"];
    const INI_GLOBAL: &str = "default";

    const REASON_CLASSES: &[&str] = &[
        "preview",
        "deprecated",
        "formatter conflict",
        "contradicting pair",
        "project input",
    ];

    fn ini(text: &str) -> BTreeMap<String, BTreeMap<String, String>> {
        Ini::new_cs()
            .read(text.to_owned())
            .unwrap_or_else(|error| panic!("not INI: {error}"))
            .into_iter()
            .map(|(section, entries)| {
                let values = entries
                    .into_iter()
                    .filter_map(|(key, value)| Some((key, value?)))
                    .collect();
                (section, values)
            })
            .collect()
    }

    fn ini_value(text: &str, section: &str, key: &str) -> String {
        ini(text)
            .get(section)
            .and_then(|entries| entries.get(key))
            .unwrap_or_else(|| panic!("[{section}] {key} is unset"))
            .clone()
    }

    fn ini_keys_set_to(text: &str, wanted: &str) -> Vec<String> {
        ini(text)
            .into_values()
            .flat_map(BTreeMap::into_iter)
            .filter(|entry| entry.1 == wanted)
            .map(|entry| entry.0)
            .collect()
    }

    #[test]
    fn every_vale_config_resolves_its_marker_style() {
        for config in [
            "core/quality/configs/vale/config.ini",
            "core/quality/testdata/vale_test.ini",
        ] {
            let styles = ini_value(&read_runfiles(config), INI_GLOBAL, "StylesPath");
            let style = runfiles_root()
                .join(config)
                .with_file_name(&styles)
                .join("Dx/Markers.yml");
            assert!(
                style.is_file(),
                "{config} resolves StylesPath to {styles}, which ships no Dx/Markers.yml"
            );
        }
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

    fn ignored_dot_dirs(text: &str) -> Vec<String> {
        let mut dirs: Vec<String> = text
            .lines()
            .map(str::trim)
            .filter_map(|line| line.strip_prefix('"')?.split_once('"'))
            .filter(|(dir, _)| dir.starts_with('.'))
            .map(|(dir, _)| dir.to_owned())
            .collect();
        dirs.sort();
        dirs.dedup();
        dirs
    }

    #[test]
    fn dx_state_dir_is_ignored_by_git_and_bazel() {
        let gitignore = read_runfiles(".gitignore");
        let repo_bazel = read_runfiles("REPO.bazel");
        assert!(
            ignored_dir(&gitignore, LOCAL_DIR),
            ".gitignore never ignores {LOCAL_DIR}/"
        );
        assert!(
            ignored_dot_dirs(&repo_bazel)
                .iter()
                .any(|dir| Path::new(LOCAL_DIR).starts_with(dir)),
            "REPO.bazel never ignores {LOCAL_DIR}/"
        );
    }

    #[test]
    fn every_dot_dir_bazel_ignores_is_ignored_by_git() {
        let repo_bazel = read_runfiles("REPO.bazel");
        let gitignore = read_runfiles(".gitignore");
        let dirs = ignored_dot_dirs(&repo_bazel);
        assert!(!dirs.is_empty(), "REPO.bazel lists no dot dirs");
        for dir in dirs {
            assert!(
                dir == PRESET || ignored_dir(&gitignore, &dir),
                ".gitignore never ignores {dir}/ listed in REPO.bazel"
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

    const fn label_chars(ch: char) -> bool {
        ch.is_ascii_alphanumeric() || matches!(ch, '/' | ':' | '_' | '.' | '-')
    }

    fn preset_text() -> String {
        dx_preset::render("rules_dx")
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

    fn load_root(bazelrc: &str) -> (Vec<Line>, Vec<String>) {
        let workspace = Path::new(WORKSPACE);
        let preset = preset_text();
        let per_user = [
            workspace.join(USER_BAZELRC),
            workspace.join(LOCAL_DIR).join(REMOTE_CACHE_RC),
        ];
        let unknown = RefCell::new(Vec::new());
        let read = |path: &Path| {
            if path == workspace.join(".bazelrc") {
                Some(bazelrc.to_owned())
            } else if path == workspace.join(PRESET) {
                Some(preset.clone())
            } else {
                if !per_user.iter().any(|own| own == path) {
                    unknown.borrow_mut().push(dx_path::posix(path));
                }
                None
            }
        };
        let lines = load_rc(&|_| None, workspace, &read, false, &[]);
        (lines, unknown.into_inner())
    }

    fn rc_lines(bazelrc: &str) -> Vec<Line> {
        load_root(bazelrc).0
    }

    fn workspace_rc() -> Vec<Line> {
        rc_lines(&read_runfiles(".bazelrc"))
    }

    fn bazelrc_sections(lines: &[Line]) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = lines
            .iter()
            .filter_map(|line| Some((line.command().to_owned(), line.config()?.to_owned())))
            .collect();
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
            dx_testing::env_rootpaths("DX_ACTIONS")
                .iter()
                .map(ToString::to_string),
        );
        names
            .into_iter()
            .map(|name| {
                let document = ci_workflow::document(&name).unwrap();
                (name, document)
            })
            .collect()
    }

    fn root_flags(bazelrc: &str) -> Vec<(Option<String>, String)> {
        let preset: BTreeSet<String> = rc_lines(&format!("import %workspace%/{PRESET}\n"))
            .iter()
            .flat_map(flags_of)
            .collect();
        rc_lines(bazelrc)
            .iter()
            .filter(|line| line.source() != Path::new(WORKSPACE).join(PRESET))
            .flat_map(|line| {
                let optional = line
                    .config()
                    .filter(|config| !PLATFORM_CONFIGS.contains(config));
                flags_of(line)
                    .into_iter()
                    .map(move |flag| (optional.map(str::to_owned), flag))
            })
            .filter(|entry| !preset.contains(&entry.1))
            .collect()
    }

    fn flags_of(line: &Line) -> Vec<String> {
        line.tokens()
            .iter()
            .map(|token| format!("{} {token}", section(line)))
            .collect()
    }

    fn listed_names(entry: &serde_json::Value, key: &str) -> Vec<String> {
        match entry[key] {
            serde_json::Value::String(ref name) => vec![name.clone()],
            serde_json::Value::Array(ref names) => names
                .iter()
                .filter_map(|name| Some(name.as_str()?.to_owned()))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn root_flag_problems(bazelrc: &str, listed: &serde_json::Value) -> Vec<String> {
        let set = root_flags(bazelrc);
        let mut configs = BTreeSet::new();
        let mut flags = BTreeSet::new();
        let mut problems: Vec<String> = load_root(bazelrc)
            .1
            .iter()
            .map(|path| format!("imports a file this test does not read: {path}"))
            .collect();
        for entry in listed.as_array().expect("a list of reasons") {
            let named = listed_names(entry, "config");
            let given = listed_names(entry, "flags");
            if named.is_empty() == given.is_empty() {
                problems.push(format!("needs either config or flags: {entry}"));
            }
            if listed_names(entry, "reason").concat().trim().is_empty() {
                problems.push(format!("needs a reason: {entry}"));
            }
            for config in named {
                if !configs.insert(config.clone()) {
                    problems.push(format!("listed twice: config {config}"));
                }
            }
            for flag in given {
                if !flags.insert(flag.clone()) {
                    problems.push(format!("listed twice: {flag}"));
                }
            }
        }
        for entry in &set {
            let (config, flag) = (entry.0.as_deref(), entry.1.as_str());
            if !config.is_some_and(|name| configs.contains(name)) && !flags.contains(flag) {
                problems.push(format!("no reason: {flag}"));
            }
        }
        for config in configs {
            if !set.iter().any(|entry| entry.0.as_ref() == Some(&config)) {
                problems.push(format!("not an optional config of .bazelrc: {config}"));
            }
        }
        for flag in flags {
            if !set.iter().any(|entry| entry.1 == flag) {
                problems.push(format!("not a flag that only .bazelrc sets: {flag}"));
            }
        }
        problems
    }

    #[test]
    fn every_flag_only_the_root_bazelrc_sets_has_a_reason() {
        let listed: serde_json::Value =
            serde_json::from_str(&read_runfiles("tools/ci/root_flags.json"))
                .unwrap_or_else(|error| panic!("tools/ci/root_flags.json: {error}"));
        let problems = root_flag_problems(&read_runfiles(".bazelrc"), &listed);
        assert!(
            problems.is_empty(),
            "users do not get these flags; ship them in tools/bazelrc or the setup flags of a lang.json, or give a reason in tools/ci/root_flags.json:\n{}",
            problems.join("\n")
        );
    }

    #[test]
    fn a_root_flag_without_a_reason_and_a_stale_reason_are_found() {
        let shared = "test --test_verbose_timeout_warnings";
        assert!(
            preset_text().lines().any(|line| line == shared),
            "{shared} left the preset"
        );
        let bazelrc = format!(
            "try-import %workspace%/{PRESET}\ntry-import %workspace%/{USER_BAZELRC}\ntry-import %workspace%/{LOCAL_DIR}/{REMOTE_CACHE_RC}\ntry-import %workspace%/tools/more.bazelrc\n{shared}\nbuild:windows --a=1\nbuild --b --c\ntest:own --d\ntest:other --e\n"
        );
        let listed = serde_json::json!([
            {"flags": ["build --b", "build --gone"], "reason": "why"},
            {"flags": ["build --b"], "reason": " "},
            {"reason": "why"},
            {"config": "own", "reason": "why"},
            {"config": "windows", "reason": "why"},
        ]);
        assert_eq!(
            root_flag_problems(&bazelrc, &listed),
            [
                "imports a file this test does not read: /workspace/tools/more.bazelrc",
                r#"needs a reason: {"flags":["build --b"],"reason":" "}"#,
                "listed twice: build --b",
                r#"needs either config or flags: {"reason":"why"}"#,
                "no reason: build:windows --a=1",
                "no reason: build --c",
                "no reason: test:other --e",
                "not an optional config of .bazelrc: windows",
                "not a flag that only .bazelrc sets: build --gone",
            ]
        );
    }

    #[test]
    fn ci_cov_is_applied_only_under_coverage_ci() {
        let applied: Vec<String> = workspace_rc()
            .iter()
            .filter(|line| line.tokens().iter().any(|arg| arg == "--config=ci-cov"))
            .map(section)
            .collect();
        assert_eq!(
            applied,
            ["coverage:ci"],
            ".bazelrc must apply --config=ci-cov only under coverage:ci"
        );
    }

    #[test]
    fn every_ci_bazel_config_is_defined_for_the_command_it_reaches() {
        let sections = bazelrc_sections(&workspace_rc());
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

    fn section(line: &Line) -> String {
        match line.config() {
            Some(config) => format!("{}:{config}", line.command()),
            None => line.command().to_owned(),
        }
    }

    fn test_only_configuration_options(lines: &[Line]) -> Vec<String> {
        let mut offenders = Vec::new();
        for line in lines.iter().filter(|line| line.command() == "test") {
            for arg in line.tokens() {
                let name = arg.split_once('=').map_or(arg.as_str(), |(name, _)| name);
                if TEST_CONFIGURATION_OPTIONS.contains(&name) {
                    offenders.push(format!("{} {arg}", section(line)));
                }
            }
        }
        offenders
    }

    #[test]
    fn only_rc_sections_do_not_change_the_configuration() {
        let mut offenders = test_only_configuration_options(&workspace_rc());
        for entry in &ci_documents() {
            let name = &entry.0;
            for script in ci_workflow::strings(name).unwrap() {
                for (_, line) in user_bazelrc_lines(&script) {
                    offenders.extend(test_only_configuration_options(&rc_lines(&line)));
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
            test_only_configuration_options(&rc_lines(rc)),
            [
                "test --test_env=B=2",
                "test:ci --test_env=C=3",
                "test --test_env"
            ]
        );
    }

    fn comment_of(line: &str) -> &str {
        line.find(['#', ';', '%'])
            .and_then(|at| line.get(at..))
            .unwrap_or_default()
    }

    fn mentions(line: &str, rule: &str) -> bool {
        line.split(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '.' | '-' | '/')))
            .any(|token| token.trim_matches('-') == rule.trim_matches('-'))
    }

    fn has_words(text: &str) -> bool {
        text.contains(char::is_alphanumeric)
    }

    fn gives_reason(comment: &str) -> bool {
        REASON_CLASSES
            .iter()
            .filter_map(|class| comment.split_once(class))
            .filter_map(|(_, rest)| rest.strip_prefix([':', ',']))
            .any(has_words)
    }

    fn comments_for<'a>(lines: &[&'a str], at: usize) -> Vec<&'a str> {
        lines
            .iter()
            .take(at)
            .rev()
            .map(|line| line.trim_start())
            .take_while(|line| line.starts_with(['#', ';', '%']))
            .chain(lines.get(at).map(|line| comment_of(line)))
            .collect()
    }

    fn undocumented(text: &str, rules: &[String]) -> Vec<String> {
        let lines: Vec<&str> = text.lines().collect();
        let documented = |at: usize, line: &str, rule: &str| {
            let shared = rules
                .iter()
                .any(|other| other != rule && mentions(line, other));
            comments_for(&lines, at)
                .into_iter()
                .any(|comment| gives_reason(comment) && (!shared || mentions(comment, rule)))
        };
        rules
            .iter()
            .filter(|rule| {
                !lines
                    .iter()
                    .enumerate()
                    .filter(|(_, line)| !line.trim_start().starts_with(['#', ';', '%']))
                    .any(|(at, line)| mentions(line, rule) && documented(at, line, rule))
            })
            .cloned()
            .collect()
    }

    type DisabledRules<T> = fn(&str) -> T;

    fn shipped(path: &str) -> String {
        read_runfiles(&format!("core/quality/configs/{path}"))
    }

    fn checkmake_disabled(text: &str) -> Vec<String> {
        ini(text)
            .into_iter()
            .filter(|(_, entries)| entries.get("disabled").is_some_and(|value| value == "true"))
            .map(|(rule, _)| rule)
            .collect()
    }

    fn cmakelint_disabled(text: &str) -> Vec<String> {
        ini_value(text, INI_GLOBAL, "filter")
            .split(',')
            .filter_map(|entry| entry.strip_prefix('-'))
            .map(str::to_owned)
            .collect()
    }

    fn detekt_disabled(text: &str) -> Vec<String> {
        let inactive = |active: Option<&yaml_serde::Value>| {
            active.and_then(yaml_serde::Value::as_bool) == Some(false)
        };
        let sets: BTreeMap<String, BTreeMap<String, yaml_serde::Value>> =
            yaml_serde::from_str(text).unwrap();
        sets.into_iter()
            .flat_map(|(set, entries)| {
                let off = inactive(entries.get("active"));
                let rules = entries
                    .into_iter()
                    .filter(move |(_, rule)| inactive(rule.get("active")))
                    .map(|(name, _)| name);
                off.then_some(set).into_iter().chain(rules)
            })
            .collect()
    }

    fn tflint_disabled(text: &str) -> Vec<String> {
        let body: Body = text
            .parse()
            .unwrap_or_else(|error| panic!("not HCL: {error}"));
        let value = |block: &Block, key: &str| -> Option<Expression> {
            Some(block.body.get_attribute(key)?.value.clone())
        };
        body.blocks()
            .filter_map(|block| {
                if value(block, "enabled")?.as_bool()? {
                    return None;
                }
                Some(block.labels.first()?.as_str().to_owned())
            })
            .chain(
                body.get_blocks("config")
                    .filter_map(|block| value(block, "call_module_type"))
                    .filter(|kind| kind.as_str() == Some("none"))
                    .map(|_| "call_module_type".to_owned()),
            )
            .collect()
    }

    fn fsharplint_disabled(text: &str) -> BTreeSet<String> {
        let rules: BTreeMap<String, serde_json::Value> = serde_json::from_str(text).unwrap();
        rules
            .into_iter()
            .filter(|(_, rule)| {
                rule.get("enabled").and_then(serde_json::Value::as_bool) == Some(false)
            })
            .map(|(name, _)| name)
            .collect()
    }

    fn stylelint_disabled(text: &str) -> BTreeSet<String> {
        let config: serde_json::Value = serde_json::from_str(text).unwrap();
        let off = |block: &serde_json::Value| -> Vec<String> {
            block["rules"]
                .as_object()
                .unwrap()
                .iter()
                .filter(|(_, value)| value.is_null())
                .map(|(rule, _)| rule.clone())
                .collect()
        };
        let in_files = config["overrides"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|block| {
                let files = block["files"][0].as_str().unwrap();
                off(block)
                    .into_iter()
                    .map(move |rule| format!("{files} {rule}"))
            });
        off(&config).into_iter().chain(in_files).collect()
    }

    fn recorded(text: &str) -> Result<BTreeSet<String>, String> {
        text.lines()
            .map(|line| match line.split_once(": ") {
                Some((rule, reason))
                    if REASON_CLASSES
                        .iter()
                        .filter_map(|class| reason.strip_prefix(class)?.strip_prefix(", "))
                        .any(has_words) =>
                {
                    Ok(rule.to_owned())
                }
                _ => Err(line.to_owned()),
            })
            .collect()
    }

    #[test]
    fn every_disabled_rule_in_a_shipped_config_names_its_reason_class() {
        let cases: [(&str, DisabledRules<Vec<String>>); 5] = [
            ("checkmake/config.ini", checkmake_disabled),
            ("cmakelint/config.cmakelintrc", cmakelint_disabled),
            ("detekt/config.yml", detekt_disabled),
            ("qmllint/config.qmllint.ini", |text| {
                ini_keys_set_to(text, "disable")
            }),
            ("tflint/config.hcl", tflint_disabled),
        ];
        for (path, disabled) in cases {
            let text = shipped(path);
            let rules = disabled(&text);
            assert!(!rules.is_empty(), "{path} disables nothing");
            let missing = undocumented(&text, &rules);
            assert!(
                missing.is_empty(),
                "{path} disables {missing:?} without `<class>, <reason>` next to it; \
                 docs/design/quality-config.md names the classes: {REASON_CLASSES:?}"
            );
        }
    }

    #[test]
    fn every_disabled_rule_in_a_shipped_json_config_is_recorded_with_its_reason_class() {
        let cases: [(&str, DisabledRules<BTreeSet<String>>); 2] = [
            ("fsharplint", fsharplint_disabled),
            ("stylelint", stylelint_disabled),
        ];
        for (tool, disabled) in cases {
            assert_eq!(
                disabled(&shipped(&format!("{tool}/config.json"))),
                recorded(&shipped(&format!("{tool}/excluded.txt"))).unwrap(),
                "{tool}/excluded.txt lists exactly the rules config.json disables"
            );
        }
    }

    #[test]
    fn every_rule_the_shipped_zizmor_config_turns_off_is_recorded_with_its_reason_class() {
        let off: BTreeSet<String> = shipped("zizmor/config.txt")
            .lines()
            .skip(1)
            .map(str::to_owned)
            .collect();
        assert_eq!(off, recorded(&shipped("zizmor/excluded.txt")).unwrap());
    }

    #[test]
    fn sqlfluff_records_no_rule_it_also_selects() {
        let selected: BTreeSet<String> =
            ini_value(&shipped("sqlfluff/config.cfg"), "sqlfluff", "rules")
                .split(',')
                .map(str::to_owned)
                .collect();
        let excluded = recorded(&shipped("sqlfluff/excluded.txt")).unwrap();
        let both: Vec<_> = selected.intersection(&excluded).collect();
        assert!(both.is_empty(), "selected and excluded: {both:?}");
    }

    #[test]
    fn a_recorded_rule_without_a_reason_class_is_found() {
        assert_eq!(
            recorded("A1: project input, needs a list\nB2: too noisy\n"),
            Err("B2: too noisy".to_owned())
        );
        assert_eq!(recorded("C3\n"), Err("C3".to_owned()));
        assert_eq!(
            recorded("D4: project input, \n"),
            Err("D4: project input, ".to_owned())
        );
    }

    #[test]
    fn disabled_rules_are_read_from_each_syntax() {
        assert_eq!(
            checkmake_disabled("[a]\ndisabled=true\n[b]\ndisabled=false\n"),
            ["a"]
        );
        assert_eq!(cmakelint_disabled("filter=-a,+b,-c/d\n"), ["a", "c/d"]);
        assert_eq!(
            detekt_disabled(
                "kept:\n  active: true\n  A:\n    active: false\n  B:\n    active: true\n\
                 dropped:\n  active: false\n  C:\n    active: true\n"
            ),
            ["dropped", "A"]
        );
        assert_eq!(
            tflint_disabled(
                "config {\n  call_module_type = \"none\"\n}\nrule \"a\" {\n  enabled = true\n}\n\
                 rule \"b\" {\n  enabled=false\n}\nplugin \"c\" { enabled = false }\n"
            ),
            ["b", "c", "call_module_type"]
        );
    }

    #[test]
    fn a_disable_without_its_own_reason_is_found() {
        let cases: [(&str, &[&str], &[&str]); 5] = [
            (
                "\"A1\", # project input, a list\n\"B2\",\n",
                &["A1", "B2"],
                &["B2"],
            ),
            ("# project input: a list\nA1\nB2\n", &["A1", "B2"], &["B2"]),
            (
                "# project input\nA1\n# preview, \nB2\n",
                &["A1", "B2"],
                &["A1", "B2"],
            ),
            (
                "# a/b: preview, it moves\nfilter=-a/b,-a/c\n",
                &["a/b", "a/c"],
                &["a/c"],
            ),
            (
                "# a/b: preview, it moves\n# a/c: deprecated, a/d replaces it\nfilter=-a/b,-a/c\n",
                &["a/b", "a/c"],
                &[],
            ),
        ];
        for (text, rules, missing) in cases {
            let rules: Vec<String> = rules.iter().map(|rule| (*rule).to_owned()).collect();
            assert_eq!(undocumented(text, &rules), missing, "{text}");
        }
    }
}
