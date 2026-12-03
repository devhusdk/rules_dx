use dx_testing::{read_runfiles, resolve_runfiles, runfiles_root};
use starlark_syntax as _;
use yaml_serde as _;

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
    let prefix = format!("{key} = [");
    let start = text
        .lines()
        .position(|line| line.trim().starts_with(prefix.as_str()))
        .unwrap_or_else(|| panic!("{key} is unset"));
    let mut items = Vec::new();
    for (index, line) in text.lines().skip(start).enumerate() {
        let line = line.split('#').next().unwrap_or_default().trim();
        let line = if index == 0 {
            line.get(prefix.len()..)
                .expect("string slice within bounds")
        } else {
            line
        };
        let (body, done) = match line.split_once(']') {
            Some((body, _)) => (body, true),
            None => (line, false),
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
    items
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
    let open = start
        + text
            .get(start..)
            .expect("string slice within bounds")
            .find('{')
            .unwrap_or_else(|| panic!("{key} is no object"));
    let mut depth = 0_usize;
    for (offset, ch) in text
        .get(open..)
        .expect("string slice within bounds")
        .char_indices()
    {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return text
                        .get(open..open + offset + 1)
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
    let open = start
        + text
            .get(start..)
            .expect("string slice within bounds")
            .find('[')
            .unwrap_or_else(|| panic!("{key} is no array"));
    let close = open
        + text
            .get(open..)
            .expect("string slice within bounds")
            .find(']')
            .unwrap_or_else(|| panic!("{key} is unterminated"));
    text.get(open..close + 1)
        .expect("string slice within bounds")
        .to_owned()
}

fn json_strings(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('"') {
        rest = rest.get(start + 1..).expect("string slice within bounds");
        let end = rest
            .find('"')
            .unwrap_or_else(|| panic!("{text} has a dangling quote"));
        found.push(
            rest.get(..end)
                .expect("string slice within bounds")
                .to_owned(),
        );
        rest = rest.get(end + 1..).expect("string slice within bounds");
    }
    found
}

fn yaml_body(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

fn starlark_dict_keys(text: &str, name: &str) -> Vec<String> {
    let open = text
        .find(&format!("{name} = {{"))
        .unwrap_or_else(|| panic!("{name} is missing"))
        + name.len()
        + 4;
    let close = open
        + text
            .get(open..)
            .expect("string slice within bounds")
            .find('}')
            .expect("dict is unterminated");
    json_strings(text.get(open..close).expect("string slice within bounds"))
}

fn starlark_list_items(text: &str, name: &str) -> Vec<String> {
    let marker = format!("{name} = [");
    let open = text
        .find(&marker)
        .unwrap_or_else(|| panic!("{name} is missing"))
        + marker.len();
    let close = open
        + text
            .get(open..)
            .expect("string slice within bounds")
            .find(']')
            .expect("list is unterminated");
    json_strings(text.get(open..close).expect("string slice within bounds"))
}

fn runner_config_refusals(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = source;
    while let Some(at) = rest.find(" requires a config\"") {
        let head = rest.get(..at).expect("string slice within bounds");
        let open = head.rfind('"').expect("refusal literal opens with a quote");
        found.push(
            head.get(open + 1..)
                .expect("string slice within bounds")
                .to_owned(),
        );
        rest = rest.get(at + 1..).expect("string slice within bounds");
    }
    found.sort();
    found.dedup();
    found
}

fn runner_tier_base_tools(source: &str) -> Vec<String> {
    let marker = "const TIER_BASE_TOOLS: &[&str] = &[";
    let open = source.find(marker).expect("TIER_BASE_TOOLS is missing") + marker.len();
    let close = open
        + source
            .get(open..)
            .expect("string slice within bounds")
            .find(']')
            .expect("TIER_BASE_TOOLS is unterminated");
    json_strings(source.get(open..close).expect("string slice within bounds"))
}

fn bound_tier_base_tools(generated: &str) -> Vec<String> {
    let mut id = "";
    let mut found = Vec::new();
    for line in generated.lines().map(str::trim) {
        if let Some(value) = line.strip_prefix("id: \"") {
            id = value.trim_end_matches("\",");
        } else if line == "tier_base: true," {
            found.push(id.to_owned());
        }
    }
    found
}

#[test]
fn bound_tier_base_tools_reads_only_the_tier_base_ids() {
    let generated = "id: \"ruff\",\ntier_base: true,\nid: \"prettier\",\ntier_base: false,\n";
    assert_eq!(bound_tier_base_tools(generated), ["ruff"]);
}

#[test]
fn every_runner_tier_base_tool_has_a_bound_tier_base() {
    let runner = runner_tier_base_tools(&read_runfiles("core/quality/runner/src/real/staging.rs"));
    assert!(!runner.is_empty(), "no tier base tools parsed");
    let bound = bound_tier_base_tools(&read_runfiles("cli/generate/src/tools_gen.rs"));
    let unbound: Vec<&String> = runner.iter().filter(|tool| !bound.contains(tool)).collect();
    assert!(
        unbound.is_empty(),
        "TIER_BASE_TOOLS in core/quality/runner/src/real/staging.rs names tools without \
         tier_base in core/quality tool config metadata: {unbound:?}"
    );
}

#[test]
fn the_tools_the_runner_refuses_without_a_config_are_the_tools_it_cannot_default() {
    let real_dir = runfiles_root().join("core/quality/runner/src/real");
    let mut sources: Vec<_> = std::fs::read_dir(&real_dir)
        .expect("runner real sources directory")
        .map(|entry| entry.expect("directory entry").path())
        .collect();
    sources.sort();
    let joined: String = sources
        .iter()
        .map(|path| std::fs::read_to_string(path).expect("runner source"))
        .collect();
    let refusals = runner_config_refusals(&joined);
    let effective = refusals;
    assert_eq!(
        effective,
        starlark_list_items(
            &read_runfiles("core/quality/native_config_tests.bzl"),
            "_RUNNER_CONFIG_REQUIRED_TOOLS",
        ),
        "the tools the runner refuses without a config no longer match the set \
         core/quality/native_config_tests.bzl pins"
    );
    let required = starlark_dict_keys(
        &read_runfiles("core/quality/private/native_config_impl.bzl"),
        "CONFIG_REQUIRED_TOOLS",
    );
    for tool in &effective {
        assert!(
            required.contains(tool),
            "the runner refuses {tool} without a config, but CONFIG_REQUIRED_TOOLS lets the \
             aspect build the action anyway, so the failure lands on the action instead of analysis"
        );
    }
}

fn bazel_floor(module: &str) -> String {
    let list = module
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("bazel_compatibility = ["))
        .expect("bazel_compatibility is unset");
    list.split(']')
        .next()
        .expect("bazel_compatibility is unterminated")
        .trim()
        .trim_matches('"')
        .trim_start_matches(">=")
        .to_owned()
}

#[test]
fn bazel_floor_reads_the_compatibility_entry() {
    assert_eq!(
        bazel_floor("module(\n    bazel_compatibility = [\">=9.2.0\"],\n)"),
        "9.2.0"
    );
}

/// The official Bazel version of a `.bazelversion` pin: `[fork/]<base>[-<suffix>]`.
fn pin_base_version(pin: &str) -> &str {
    let version = pin.trim().rsplit_once('/').map_or(pin.trim(), |(_, v)| v);
    version.split_once('-').map_or(version, |(base, _)| base)
}

#[test]
fn pin_base_version_strips_fork_and_suffix() {
    assert_eq!(pin_base_version("devhusdk/9.3.3-dx1\n"), "9.3.3");
    assert_eq!(pin_base_version("9.3.3"), "9.3.3");
}

#[test]
fn bazel_compatibility_floor_matches_bazelversion() {
    assert_eq!(
        bazel_floor(&read_runfiles("MODULE.bazel")),
        pin_base_version(&read_runfiles(".bazelversion")),
        "MODULE.bazel bazel_compatibility and .bazelversion disagree"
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
fn ruff_policy_matches_the_hinted_fixture() {
    let workspace = read_runfiles("ruff.toml");
    let fixture = read_runfiles("core/quality/testdata/ruff.toml");
    assert_eq!(
        toml_scalar(&workspace, "target-version"),
        toml_scalar(&fixture, "target-version"),
        "ruff.toml and core/quality/testdata/ruff.toml disagree on the Python floor"
    );
    assert_eq!(
        toml_list(&workspace, "ignore"),
        toml_list(&fixture, "ignore"),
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
        yaml_body(&fixture),
        yaml_body(&corpus),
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

const SHELL_CONFIGS: [&str; 2] = [".editorconfig", ".shellcheckrc"];

fn named_files(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix('#'))
        .flat_map(|line| line.split_whitespace())
        .map(|token| token.trim_matches(|c: char| !c.is_ascii_alphanumeric() && !".-_".contains(c)))
        .filter(|token| {
            token.contains('/')
                && token
                    .rsplit('/')
                    .next()
                    .is_some_and(|name| name.contains('.'))
        })
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_shell_configs_name_only_files_the_workspace_ships() {
    let root = runfiles_root();
    for config in SHELL_CONFIGS {
        for name in named_files(&read_runfiles(config)) {
            assert!(
                root.join(&name).exists(),
                "{config} names {name}, which this workspace does not ship"
            );
        }
    }
}

fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with('#')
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
    for state in ["local", "bazelrc"] {
        let state = format!("{dir}/{state}");
        assert!(
            bazelignore
                .lines()
                .map(str::trim)
                .any(|line| line == state || line.starts_with(&format!("{state}/"))),
            ".bazelignore never ignores {state}/"
        );
    }
    assert!(
        biome.contains(&format!("\"!!**/{dir}\"")),
        "biome.json files.includes never force-ignores {dir}"
    );
}

#[test]
fn every_dot_dir_bazel_ignores_is_ignored_by_git_and_editors() {
    let bazelignore = read_runfiles(".bazelignore");
    let gitignore = read_runfiles(".gitignore");
    let biome = read_runfiles("biome.json");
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
            biome.contains(&format!("\"!!**/{top}\"")),
            "biome.json files.includes never force-ignores {dir} listed in .bazelignore"
        );
    }
}

fn workspace_overrides(rc: &str) -> Vec<(String, String)> {
    rc.lines()
        .filter(|line| !is_comment(line))
        .filter_map(|line| {
            line.split_once("--override_repository=")
                .map(|(_, value)| value)
        })
        .filter_map(|value| value.split_once("=%workspace%/"))
        .map(|(repo, dir)| (repo.to_string(), dir.trim().to_string()))
        .collect()
}

#[test]
fn windows_overrides_point_at_tracked_dirs() {
    let overrides = workspace_overrides(&read_runfiles(".bazelrc"));
    assert!(
        overrides
            .iter()
            .any(|(repo, _)| repo == "bazel_tools+winsdk_configure+local_config_winsdk"),
        ".bazelrc no longer replaces local_config_winsdk, so Windows jobs run vcvars again"
    );
    for (repo, dir) in overrides {
        for name in ["BUILD.bazel", "REPO.bazel"] {
            let file = resolve_runfiles(&format!("{dir}/{name}"));
            assert!(file.is_file(), "{} is not a file", file.display());
        }
        if repo.ends_with("local_config_winsdk") {
            let bzl = read_runfiles(&format!("{dir}/toolchains.bzl"));
            assert!(
                bzl.contains("def register_local_rc_exe_toolchains("),
                "{dir}/toolchains.bzl must define register_local_rc_exe_toolchains"
            );
        }
    }
}

#[test]
fn the_scalafmt_tiers_pin_the_version_the_toolchain_downloads() {
    let version_of = |text: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix("version = "))
            .expect("version is unset")
            .trim()
            .to_owned()
    };
    let lock: serde_json::Value =
        serde_json::from_str(&read_runfiles("core/quality/artifacts/lock.json"))
            .expect("lock.json is JSON");
    let shipped: Vec<&str> = lock["scalafmt"]
        .as_object()
        .expect("lock.json pins scalafmt")
        .values()
        .filter_map(|cell| cell["upstream_version"].as_str())
        .collect();
    for tier in ["standard", "strict"] {
        let path = format!("core/quality/tiers/scalafmt/{tier}.conf");
        let pinned = version_of(&read_runfiles(&path));
        assert_eq!(
            pinned,
            version_of(&read_runfiles(".scalafmt.conf")),
            "{path}"
        );
        assert!(
            shipped.contains(&pinned.as_str()),
            "{path} pins {pinned}, which core/quality/artifacts/lock.json does not ship"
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

/// The extension results and facts in `lock` that only one kind of host writes: CRLF line ends and
/// inputs at an absolute path.
fn host_dependent_values(lock: &serde_json::Value) -> Vec<String> {
    fn walk(at: &str, value: &serde_json::Value, found: &mut Vec<String>) {
        match value {
            serde_json::Value::String(text) => {
                let file = text.strip_prefix("FILE:").unwrap_or_default();
                let drive =
                    file.as_bytes().get(1..3) == Some(b":/") || file.get(1..3) == Some(":\\");
                if text.contains('\r') || file.starts_with('/') || drive {
                    found.push(at.to_owned());
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    walk(at, item, found);
                }
            }
            serde_json::Value::Object(fields) => {
                for (key, item) in fields {
                    walk(&format!("{at}/{key}"), item, found);
                }
            }
            serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
            }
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
    let mut locks = vec![(
        "MODULE.bazel.lock".to_owned(),
        read_runfiles("MODULE.bazel.lock"),
    )];
    locks.extend(dx_testing::env_files("DX_NESTED_LOCKS").iter().map(|path| {
        (
            dx_testing::path_text(path),
            std::fs::read_to_string(path).expect("read the nested lock"),
        )
    }));
    assert!(locks.len() > 1, "DX_NESTED_LOCKS names no nested lock");
    for (name, text) in locks {
        let lock: serde_json::Value =
            serde_json::from_str(&text).unwrap_or_else(|error| panic!("{name}: {error}"));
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

fn exec_crate_dirs(build: &str) -> std::collections::BTreeSet<String> {
    build
        .lines()
        .filter_map(|line| line.trim().strip_prefix("\"//cli/exec_"))
        .filter_map(|rest| rest.split_once(':'))
        .map(|(name, _)| format!("cli/exec_{name}"))
        .collect()
}

#[test]
fn the_cli_clippy_configs_extend_the_workspace_one() {
    let workspace = read_runfiles("tools/workspace/clippy.toml");
    let cli = read_runfiles("cli/cli/clippy.toml");
    assert!(
        cli.starts_with(&workspace),
        "cli/cli/clippy.toml must start with tools/workspace/clippy.toml and only append to it"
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

fn workflow_values() -> Vec<(String, String)> {
    let found: Vec<(String, String)> = dx_testing::workflow_files()
        .into_iter()
        .map(|name| {
            let text = ci_workflow::strings(&name).unwrap().join("\n");
            (name, text)
        })
        .collect();
    assert!(!found.is_empty(), "DX_WORKFLOWS names no workflow");
    found
}

fn label_chars(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '/' | ':' | '_' | '.' | '-')
}

fn preset_layers() -> Vec<(String, String)> {
    dx_preset::Layer::ALL
        .iter()
        .map(|layer| {
            let strict = (*layer == dx_preset::Layer::Correctness).then_some(true);
            (
                layer.file_name().to_owned(),
                dx_preset::render_layer_with(*layer, "rules_dx", strict),
            )
        })
        .collect()
}

fn preset_text() -> String {
    preset_layers().into_iter().map(|(_, text)| text).collect()
}

fn coverage_floors(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in text.lines() {
        if !line.contains("coverage") {
            continue;
        }
        let mut rest = line;
        while let Some(start) = rest.find("--min-coverage") {
            let tail = rest
                .get(start + "--min-coverage".len()..)
                .expect("string slice within bounds")
                .trim_start_matches([' ', '=']);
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
    }
    found.sort();
    found.dedup();
    found
}

fn toml_table(text: &str, table: &str) -> String {
    let header = format!("[{table}]");
    text.lines()
        .skip_while(|line| line.trim() != header)
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('['))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_coverage_floor_lives_only_in_dx_toml() {
    let config = read_runfiles("dx.toml");
    let floor = toml_scalar(&toml_table(&config, "coverage"), "min");
    assert!(
        floor.parse::<u8>().is_ok_and(|percent| percent <= 100),
        "dx.toml [coverage] min must be a whole percent, got {floor:?}"
    );
    for (workflow, text) in workflow_values() {
        let floors = coverage_floors(&text);
        assert!(
            floors.is_empty(),
            "{workflow} passes coverage floor {floors:?}; set [coverage] min in dx.toml instead"
        );
    }
    for workflow in dx_testing::workflow_files() {
        for (job, body) in ci_workflow::jobs(&workflow).unwrap() {
            for input in ["min_coverage", "min_changed_line_coverage"] {
                assert!(
                    body["with"][input].is_null(),
                    "{workflow} job {job} passes {input}; set [coverage] in dx.toml instead"
                );
            }
        }
    }
}

fn workflow_bazel_configs(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("--config=") {
        let tail = rest
            .get(start + "--config=".len()..)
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

fn bazelrc_configs(rc: &str) -> Vec<String> {
    let mut found: Vec<String> = bazelrc_sections(rc)
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    found.sort();
    found.dedup();
    found
}

fn config_needs_doc_stanza(config: &str, rc: &str, preset: &str) -> Result<bool, String> {
    if bazelrc_configs(preset).iter().any(|name| name == config) {
        return Ok(false);
    }
    if bazelrc_configs(rc).iter().any(|name| name == config) {
        return Ok(true);
    }
    Err(format!(
        "no .bazelrc or .dx/bazelrc preset layer line defines --config={config}"
    ))
}

const STARTER_CONFIGS: &[&str] = &["android"];

const REPO_ONLY_CONFIGS: &[&str] = &["ci-cov", "nested_record", "rbe"];

#[test]
fn every_workflow_bazel_config_is_defined_and_documented() {
    let rc = read_runfiles(".bazelrc");
    let preset = preset_text();
    let page = read_runfiles("docs/github-ci.md");
    let mut passes = 0;
    for (workflow, text) in workflow_values() {
        for config in workflow_bazel_configs(&text) {
            if STARTER_CONFIGS.contains(&config.as_str()) {
                continue;
            }
            let needs_stanza = config_needs_doc_stanza(&config, &rc, &preset)
                .unwrap_or_else(|err| panic!("{workflow} runs --config={config}; {err}"));
            assert!(
                !needs_stanza
                    || REPO_ONLY_CONFIGS.contains(&config.as_str())
                    || page.contains(&format!("common:{config} ")),
                "docs/github-ci.md never shows the common:{config} stanza --config={config} \
                 needs; only preset configs are exempt"
            );
            passes += 1;
        }
    }
    assert!(passes > 0, "no workflow passes a Bazel config");
}

fn bazel_parent(command: &str) -> Option<&'static str> {
    match command {
        "test" => Some("build"),
        "coverage" => Some("test"),
        "aquery" | "clean" | "config" | "cquery" | "info" | "mobile-install" | "print_action"
        | "run" => Some("build"),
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
    sections
        .iter()
        .any(|(scope, name)| name == config && scopes.contains(scope))
}

fn bazel_config_values(value: &serde_json::Value, found: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) => {
            for line in text.lines().filter(|line| line.contains("BAZEL_CONFIG=")) {
                found.extend(workflow_bazel_configs(line));
            }
        }
        serde_json::Value::Array(items) => {
            items
                .iter()
                .for_each(|item| bazel_config_values(item, found));
        }
        serde_json::Value::Object(map) => {
            for (key, item) in map {
                if let (true, Some(text)) = (key == "BAZEL_CONFIG", item.as_str()) {
                    found.extend(workflow_bazel_configs(text));
                }
                bazel_config_values(item, found);
            }
        }
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {}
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
        } else if let Some(rest) = line.strip_prefix("read -ra ") {
            carriers.extend(
                rest.split_whitespace()
                    .next()
                    .map(|name| format!("{name}[@]")),
            );
        } else if let Some((name, _)) = line.split_once("=(") {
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
            let command = tokens.find(|token| !token.starts_with('-'));
            if let Some(command) = command.filter(|command| {
                command
                    .chars()
                    .all(|ch| ch.is_ascii_lowercase() || matches!(ch, '_' | '-'))
            }) {
                found.push((command.to_owned(), line.to_owned()));
            }
        }
    }
    found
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
fn every_ci_bazel_config_is_defined_for_the_command_it_reaches() {
    let rc = format!("{}\n{}", read_runfiles(".bazelrc"), preset_text());
    let sections = bazelrc_sections(&rc);
    let documents = ci_documents();
    let mut shared = Vec::new();
    for (_, document) in &documents {
        bazel_config_values(document, &mut shared);
    }
    shared.sort();
    shared.dedup();
    assert!(
        rc.lines()
            .any(|line| line.trim() == "coverage:ci --config=ci-cov"),
        ".bazelrc must apply ci-cov under coverage:ci, since CI's --config=ci reaches dx coverage"
    );
    let mut checked = 0;
    let mut undefined = Vec::new();
    for (name, _) in &documents {
        for script in ci_workflow::strings(name).unwrap() {
            let carriers = bazel_config_carriers(&script);
            for (command, line) in bazel_invocations(&script) {
                let carries = line.contains("BAZEL_CONFIG")
                    || carriers
                        .iter()
                        .any(|carrier| line.contains(carrier.as_str()));
                let mut configs = workflow_bazel_configs(&line);
                if carries {
                    configs.extend(shared.iter().cloned());
                }
                for config in configs {
                    if STARTER_CONFIGS.contains(&config.as_str()) {
                        continue;
                    }
                    checked += 1;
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

fn pin_value(key: &str) -> String {
    let prefix = format!("{key}=");
    read_runfiles("tools/bazelisk/pin.env")
        .lines()
        .find_map(|line| line.strip_prefix(prefix.as_str()))
        .unwrap_or_else(|| panic!("pin.env sets no {key}"))
        .trim()
        .to_owned()
}

fn yaml_assignments(text: &str, key: &str) -> Vec<String> {
    let prefix = format!("{key}:");
    text.lines()
        .filter_map(|line| line.trim().strip_prefix(prefix.as_str()))
        .map(|value| value.trim().trim_matches('"').to_owned())
        .collect()
}

#[test]
fn bazelisk_pins_match_pin_env() {
    let version = pin_value("BAZELISK_VERSION");
    let sha = pin_value("BAZELISK_SHA256_LINUX_AMD64");
    let mut seen = 0;
    for name in dx_testing::workflow_files() {
        for value in yaml_assignments(&read_runfiles(&name), "BAZELISK_VERSION") {
            seen += 1;
            assert_eq!(value, version, "{name} pins BAZELISK_VERSION {value}");
        }
    }
    assert!(seen > 0, "no workflow sets BAZELISK_VERSION");
    assert_eq!(
        yaml_assignments(
            &read_runfiles("cli/adopt/templates/dx-update.yml"),
            "BAZELISK_VERSION"
        ),
        [version.clone()],
        "the dx init dx-update.yml template BAZELISK_VERSION differs from pin.env"
    );
    let gitlab = read_runfiles("ci/gitlab/dx.gitlab-ci.yml");
    assert_eq!(
        yaml_assignments(&gitlab, "BAZELISK_VERSION"),
        [version],
        "dx.gitlab-ci.yml BAZELISK_VERSION differs from pin.env"
    );
    assert_eq!(
        yaml_assignments(&gitlab, "BAZELISK_SHA256"),
        [sha],
        "dx.gitlab-ci.yml BAZELISK_SHA256 differs from pin.env"
    );
}

fn shell_commands(script: &str) -> Vec<Vec<String>> {
    let mut commands = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut depth = 0usize;
    let mut chars = script.chars().peekable();
    let end_word = |words: &mut Vec<String>, word: &mut String, in_word: &mut bool| {
        if *in_word {
            words.push(std::mem::take(word));
            *in_word = false;
        }
    };
    while let Some(ch) = chars.next() {
        match (quote, ch) {
            (Some(open), _) if ch == open => quote = None,
            (Some('"'), '\\') => word.extend(chars.next()),
            (Some(_), _) => word.push(ch),
            (None, '\'' | '"') if depth == 0 => {
                quote = Some(ch);
                in_word = true;
            }
            (None, '\\') => match chars.next() {
                Some('\n') | None => {}
                Some(next) => {
                    word.push(next);
                    in_word = true;
                }
            },
            (None, '$') if chars.peek() == Some(&'(') => {
                depth += 1;
                word.push(ch);
                in_word = true;
            }
            (None, ')') if depth > 0 => {
                depth -= 1;
                word.push(ch);
            }
            (None, _) if depth > 0 => word.push(ch),
            (None, '#') if !in_word => {
                while chars.peek().is_some_and(|next| *next != '\n') {
                    chars.next();
                }
            }
            (None, ' ' | '\t') => end_word(&mut words, &mut word, &mut in_word),
            (None, '\n' | ';' | '&' | '|' | '(' | ')') => {
                end_word(&mut words, &mut word, &mut in_word);
                if !words.is_empty() {
                    commands.push(std::mem::take(&mut words));
                }
            }
            (None, _) => {
                word.push(ch);
                in_word = true;
            }
        }
    }
    end_word(&mut words, &mut word, &mut in_word);
    if !words.is_empty() {
        commands.push(words);
    }
    for command in &mut commands {
        let keywords = [
            "if", "then", "else", "elif", "do", "while", "until", "!", "{", "}",
        ];
        let skip = command
            .iter()
            .take_while(|word| keywords.contains(&word.as_str()))
            .count();
        command.drain(..skip);
    }
    commands.retain(|command| !command.is_empty());
    commands
}

fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let valid = !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        && !name.starts_with(|ch: char| ch.is_ascii_digit());
    valid.then_some((name, value))
}

fn expand(text: &str, bound: &dyn Fn(&str) -> Option<String>, depth: usize) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let tail = tail.strip_prefix('$').unwrap_or(tail);
        let (name, after) = match tail.strip_prefix('{') {
            Some(braced) => match braced.split_once('}') {
                Some((name, after)) if !name.starts_with('{') => (name, after),
                _ => ("", tail),
            },
            None => {
                let end = tail
                    .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
                    .unwrap_or(tail.len());
                tail.split_at(end)
            }
        };
        match bound(name).filter(|_| depth < 8 && !name.is_empty()) {
            Some(value) => out.push_str(&expand(&value, bound, depth + 1)),
            None => {
                out.push('$');
                out.push_str(tail.get(..tail.len() - after.len()).unwrap_or_default());
            }
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn push_destinations(script: &str, env: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let mut assigned: Vec<(String, String)> = Vec::new();
    let mut found = Vec::new();
    for command in shell_commands(script) {
        if command.iter().all(|word| assignment(word).is_some()) {
            assigned.extend(
                command
                    .iter()
                    .filter_map(|word| assignment(word))
                    .map(|(name, value)| (name.to_owned(), value.to_owned())),
            );
            continue;
        }
        let mut words = command
            .iter()
            .map(String::as_str)
            .skip_while(|word| assignment(word).is_some());
        if words.next() != Some("git") {
            continue;
        }
        let mut words = words.peekable();
        while let Some(option) = words.next_if(|word| word.starts_with('-')) {
            if option == "-C" || option == "-c" {
                words.next();
            }
        }
        if words.next() != Some("push") {
            continue;
        }
        let positional: Vec<&str> = words.filter(|word| !word.starts_with('-')).collect();
        let bound = |name: &str| {
            assigned
                .iter()
                .rev()
                .find(|(bound, _)| bound == name)
                .map(|(_, value)| value.clone())
                .or_else(|| env(name))
        };
        match positional.split_first() {
            Some((_, refspecs)) if !refspecs.is_empty() => {
                for refspec in refspecs {
                    let refspec = refspec.trim_start_matches('+');
                    let destination = refspec.split_once(':').map_or(refspec, |(_, dst)| dst);
                    let destination = expand(destination, &bound, 0);
                    found.push(
                        destination
                            .strip_prefix("refs/heads/")
                            .unwrap_or(&destination)
                            .to_owned(),
                    );
                }
            }
            _ => found.push("the checked-out branch".to_owned()),
        }
    }
    found
}

fn targets_a_branch_of_its_own(destination: &str) -> bool {
    let compact: String = destination
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    let pull_request_head = [
        "${{github.head_ref}}",
        "${{github.event.pull_request.head.ref}}",
    ];
    if pull_request_head.contains(&compact.as_str()) {
        return true;
    }
    let literal = destination.split('$').next().unwrap_or_default();
    literal.contains('/')
}

fn env_of(scopes: &[&serde_json::Value]) -> impl Fn(&str) -> Option<String> {
    let scopes: Vec<serde_json::Value> = scopes.iter().map(|scope| (*scope).clone()).collect();
    move |name: &str| {
        scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get("env")?.get(name)?.as_str().map(str::to_owned))
    }
}

fn pushes_to_shared_branches(document: &serde_json::Value) -> Vec<String> {
    let mut found = Vec::new();
    let mut jobs = ci_workflow::jobs_of(document);
    if let Some(runs) = document.get("runs") {
        jobs.push(("runs", runs));
    }
    for (id, job) in jobs {
        for step in ci_workflow::steps_of(job) {
            let Some(script) = step.get("run").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let scopes = [document, job, step];
            let env = env_of(&scopes);
            found.extend(
                push_destinations(script, &env)
                    .into_iter()
                    .filter(|destination| !targets_a_branch_of_its_own(destination))
                    .map(|destination| format!("{id}: {destination}")),
            );
        }
    }
    found
}

#[test]
fn push_analysis_tells_pull_request_and_own_branches_from_main() {
    let cases = [
        ("git push origin HEAD:refs/heads/main", false),
        ("git push", false),
        (
            "git push origin \"HEAD:refs/heads/$GITHUB_REF_NAME\"",
            false,
        ),
        (
            "head=\"$(gh pr view 1 --json headRefName)\"\ngit push origin \"HEAD:refs/heads/$head\"",
            false,
        ),
        (
            "git commit -m x && git push origin \"HEAD:refs/heads/$HEAD_REF\"",
            true,
        ),
        (
            "branch=\"release/pins-$TAG\"\ngit -C . push origin \"HEAD:refs/heads/$branch\"",
            true,
        ),
        ("git push --force origin HEAD:refs/heads/lock/refresh", true),
        ("echo 'git push origin main' # git push origin main", true),
    ];
    for (script, own) in cases {
        let document = serde_json::json!({"jobs": {"j": {
            "env": {"HEAD_REF": "${{ github.event.pull_request.head.ref }}"},
            "steps": [{"run": script}],
        }}});
        assert_eq!(
            pushes_to_shared_branches(&document).is_empty(),
            own,
            "{script}"
        );
    }
}

#[test]
fn no_workflow_pushes_to_main() {
    for (name, document) in ci_documents() {
        let shared = pushes_to_shared_branches(&document);
        assert!(
            shared.is_empty(),
            "{name} pushes to {shared:?}; push only to the pull request branch or a branch of its own, and land on main through a pull request"
        );
    }
}

#[test]
fn the_pull_request_gate_does_not_wait_for_the_disk_cleanup() {
    let steps = ci_workflow::steps(".github/workflows/ci.yml", "check").unwrap();
    let setup = steps
        .iter()
        .find(|step| {
            step.get("uses").and_then(serde_json::Value::as_str)
                == Some("./.github/actions/setup-bazel")
        })
        .expect("check runs setup-bazel");
    let free = setup["with"]["free-disk"]
        .as_str()
        .expect("free-disk is an expression");
    for event in ["pull_request", "merge_group"] {
        assert!(
            free.contains(&format!("github.event_name != '{event}'")),
            "free-disk must be off for {event}: {free}"
        );
    }
}

#[test]
fn every_run_of_the_gate_saves_the_rule_graph_so_a_new_pull_request_restores_main_s() {
    let steps = ci_workflow::steps(".github/workflows/ci.yml", "check").unwrap();
    let setup = steps
        .iter()
        .find(|step| {
            step.get("uses").and_then(serde_json::Value::as_str)
                == Some("./.github/actions/setup-bazel")
        })
        .expect("check runs setup-bazel");
    let persist = &setup["with"]["persist-rule-graph"];
    assert!(
        persist.as_bool() == Some(true) || persist.as_str() == Some("true"),
        "persist-rule-graph must be on for every event, found {persist}"
    );
}
