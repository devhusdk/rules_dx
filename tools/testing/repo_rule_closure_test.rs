#[cfg(test)]
mod tests {

    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::Path;

    const AGGREGATE_HEADER: &str = "\"\"\"Generated from every ";

    const CACHED: &str = "repo_metadata(reproducible = True)";

    const PINS_DATA: &str = "core/private/pins_data.bzl";

    const PIN_ENTRIES: &str = "core/private/pins";

    const TRIPLE_QUOTES: [&str; 2] = ["\"\"\"", "'''"];

    const CLOSURES: &[(&str, &[&str])] = &[
        (
            "android/private/sdk/archives.bzl",
            &["core/fetch.bzl", "core/host.bzl"],
        ),
        (
            "android/private/sdk/repos.bzl",
            &[
                "core/cells.bzl",
                "core/host.bzl",
                "core/modules/platform_keys.bzl",
                "core/platform_table.bzl",
                "core/private/pins/dx_android.bzl",
            ],
        ),
        (
            "android/private/toolchain/repos.bzl",
            &[
                "android/private/platforms/defs.bzl",
                "android/private/platforms/validate.bzl",
                "android/private/sdk/archives.bzl",
                "android/private/sdk/repos.bzl",
                "core/cell_archive.bzl",
                "core/cells.bzl",
                "core/fetch.bzl",
                "core/ghcr.bzl",
                "core/host.bzl",
                "core/modules/platform_keys.bzl",
                "core/modules/platforms.bzl",
                "core/platform_table.bzl",
                "core/private/pins/dx_android.bzl",
                "core/private/toolchain_target.bzl",
                "core/toolchain_hub.bzl",
            ],
        ),
        (
            "ansible/private/lock/collections_repo.bzl",
            &["core/fetch.bzl"],
        ),
        (
            "appimage/private/repos.bzl",
            &[
                "appimage/private/pins.bzl",
                "core/fetch.bzl",
                "core/host.bzl",
                "core/private/pins/dx_appimage.bzl",
            ],
        ),
        ("avro/extensions.bzl", &[]),
        ("bicep/private/registry.bzl", &["core/fetch.bzl"]),
        (
            "cc/private/toolchain/gcc_repo/archives.bzl",
            &["core/fetch.bzl"],
        ),
        (
            "cc/private/toolchain/gcc_repo/defs.bzl",
            &[
                "cc/private/toolchain/gcc_repo/archives.bzl",
                "core/fetch.bzl",
                "core/private/platform_constraints.bzl",
                "core/private/toolchain_target.bzl",
            ],
        ),
        ("cc/private/toolchain/hub_repo.bzl", &[]),
        (
            "cc/private/toolchain/runtime_notice.bzl",
            &["core/fetch.bzl"],
        ),
        (
            "cli/bep/proto/repo.bzl",
            &["core/fetch.bzl", "tools/bazelisk/release.bzl"],
        ),
        ("cli/sbom/schema/extensions.bzl", &["core/fetch.bzl"]),
        ("cli/tests/entrypoint/repos.bzl", &["cli/prebuilt/pins.bzl"]),
        ("config/rust_settings.bzl", &[]),
        (
            "core/cell_archive.bzl",
            &["core/fetch.bzl", "core/ghcr.bzl"],
        ),
        ("core/lock_repo.bzl", &["core/fetch.bzl"]),
        ("core/msys2/sh/extensions.bzl", &[]),
        ("core/pinned_archive.bzl", &["core/fetch.bzl"]),
        ("core/quality/artifacts/tests/hub/repos.bzl", &[]),
        (
            "core/quality/artifacts/tool_repo.bzl",
            &["core/fetch.bzl", "core/quality/artifacts/acquire.bzl"],
        ),
        ("cuda/private/license.bzl", &[]),
        (
            "d/private/toolchain/archives.bzl",
            &[
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/host.bzl",
                "core/jammy_runtime.bzl",
                "core/private/pins/dx_d.bzl",
                "core/private/pins/dx_seven_zip.bzl",
                "core/private/platform_constraints.bzl",
                "core/seven_zip.bzl",
                "d/private/toolchain/pins.bzl",
            ],
        ),
        (
            "deploy/private/release/inventory_texts.bzl",
            &["core/fetch.bzl"],
        ),
        ("elixir/private/hex.bzl", &["core/fetch.bzl"]),
        ("elixir/private/lock/hex_repo.bzl", &["core/fetch.bzl"]),
        (
            "elixir/private/toolchain/repos.bzl",
            &[
                "core/fetch.bzl",
                "core/private/pins/dx_elixir.bzl",
                "elixir/private/hex.bzl",
                "elixir/private/toolchain/pins.bzl",
            ],
        ),
        (
            "erlang/private/toolchain/archives.bzl",
            &[
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/jammy_runtime.bzl",
                "core/private/pins/dx_erlang.bzl",
                "core/private/platform_constraints.bzl",
                "erlang/private/toolchain/pins.bzl",
            ],
        ),
        (
            "fortran/private/toolchain/repos.bzl",
            &[
                "core/fetch.bzl",
                "core/private/pins/dx_fortran.bzl",
                "core/private/platform_constraints.bzl",
                "fortran/private/toolchain/pins.bzl",
            ],
        ),
        (
            "haskell/private/toolchain/hackage_package.bzl",
            &[
                "core/fetch.bzl",
                "core/private/pins/dx_haskell.bzl",
                "core/private/platform_constraints.bzl",
                "haskell/private/toolchain/packages.bzl",
                "haskell/private/toolchain/pins.bzl",
            ],
        ),
        (
            "haskell/private/toolchain/repos.bzl",
            &[
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/host.bzl",
                "core/private/pins/dx_haskell.bzl",
                "core/private/platform_constraints.bzl",
                "haskell/private/toolchain/package_db.bzl",
                "haskell/private/toolchain/pins.bzl",
            ],
        ),
        ("javascript/private/dev_hub.bzl", &[]),
        ("ocaml/private/quality/repos.bzl", &["core/fetch.bzl"]),
        (
            "ocaml/private/toolchain/archives.bzl",
            &[
                "core/fetch.bzl",
                "core/private/pins/dx_ocaml.bzl",
                "ocaml/private/toolchain/pins.bzl",
            ],
        ),
        ("perl/private/hub.bzl", &[]),
        ("php/private/coverage/repos.bzl", &["core/fetch.bzl"]),
        ("php/private/toolchain/archives.bzl", &["core/fetch.bzl"]),
        (
            "python/private/interpreters.bzl",
            &[
                "core/cell_archive.bzl",
                "core/fetch.bzl",
                "core/ghcr.bzl",
                "core/modules/platform_keys.bzl",
                "core/platform_table.bzl",
                "core/private/toolchain_target.bzl",
                "core/root_only.bzl",
                "core/toolchain_hub.bzl",
                "python/private/pbs_stripped.bzl",
            ],
        ),
        ("python/tests/sdist_cargo_vendor.bzl", &["core/fetch.bzl"]),
        (
            "qt/private/toolchain/archives.bzl",
            &[
                "core/fetch.bzl",
                "core/host.bzl",
                "core/private/pins/dx_qt.bzl",
                "core/private/pins/dx_seven_zip.bzl",
                "core/seven_zip.bzl",
                "qt/private/toolchain/layout_linux.bzl",
                "qt/private/toolchain/layout_macos.bzl",
                "qt/private/toolchain/layout_windows.bzl",
                "qt/private/toolchain/linux_arm64.bzl",
                "qt/private/toolchain/linux_x86_64.bzl",
                "qt/private/toolchain/macos_arm64.bzl",
                "qt/private/toolchain/pins.bzl",
                "qt/private/toolchain/windows.bzl",
                "qt/private/toolchain/windows_arm64.bzl",
                "qt/private/toolchain/windows_x86_64.bzl",
            ],
        ),
        ("qt/private/toolchain/hub_repo.bzl", &[]),
        (
            "ruby/private/coverage/repos.bzl",
            &[
                "core/fetch.bzl",
                "core/private/pins/dx_ruby.bzl",
                "ruby/private/coverage/pins.bzl",
            ],
        ),
        (
            "ruby/private/gems_repo.bzl",
            &["core/fetch.bzl", "core/private/pins/dx_ruby.bzl"],
        ),
        ("rust/private/crate_licenses_repo.bzl", &[]),
        (
            "scala/private/toolchain/config_extension.bzl",
            &[
                "core/cell_archive.bzl",
                "core/fetch.bzl",
                "core/ghcr.bzl",
                "core/hub.bzl",
                "core/modules/platform_keys.bzl",
                "core/platform_table.bzl",
                "core/private/toolchain_target.bzl",
                "core/toolchain_hub.bzl",
            ],
        ),
        ("swift/private/toolchain/archives.bzl", &["core/fetch.bzl"]),
        (
            "swift/private/toolchain/repos.bzl",
            &[
                "core/fetch.bzl",
                "core/host.bzl",
                "swift/private/toolchain/archives.bzl",
            ],
        ),
        ("terraform/private/provider_repo.bzl", &["core/fetch.bzl"]),
        ("tools/bazelrc/repos.bzl", &[]),
        ("tools/ci/repos.bzl", &[]),
        ("tools/docs/ruby/repos.bzl", &["core/fetch.bzl"]),
        ("tools/docs/site/browser/archives.bzl", &["core/fetch.bzl"]),
        (
            "typescript/private/playwright/archives.bzl",
            &[
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/jammy_runtime.bzl",
                "typescript/private/playwright/closure.bzl",
            ],
        ),
    ];

    const NOT_REPRODUCIBLE: &[(&str, &str, &str)] = &[
        (
            "core/quality/artifacts/acquire_test/repos.bzl",
            "acquire_fixture_repo",
            "fails on the host PATH, an environment input",
        ),
        (
            "core/quality/bundle_repo.bzl",
            "dx_quality_repo",
            "reads DX_QUALITY_SET from the environment",
        ),
        (
            "core/repo.bzl",
            "hub_repo",
            "hubs are read while other repositories fetch, so they stay uncached",
        ),
        (
            "tools/testing/hermetic/host_facts.bzl",
            "dx_isolation_host",
            "lists host directories, which are environment inputs",
        ),
        (
            "haskell/private/toolchain/hub.bzl",
            "haskell_hub",
            "writes the hub for the host os and arch",
        ),
        (
            "platforms/private/hub.bzl",
            "platforms_hub",
            "writes the platform name of the host",
        ),
    ];

    const BANNED_COMMANDS: [&str; 3] = ["ln", "rm", "cp"];

    const PINNED_RULES: [&str; 1] = ["cuda_component"];

    const SKIPPED_DIRS: [&str; 3] = ["fixtures", "testdata", "third_party"];

    const CACHED_RULE: &str = "lang_repo = repository_rule(implementation = _impl)\n\ndef _impl(rctx):\n    return rctx.repo_metadata(reproducible = True)\n";

    fn bzl_files(root: &Path, rel: &str, out: &mut BTreeMap<String, String>) {
        let dir = root.join(rel);
        let entries =
            fs::read_dir(&dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
        for entry in entries {
            let entry = entry.unwrap_or_else(|error| panic!("{}: {error}", dir.display()));
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry
                .file_type()
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            let path = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if kind.is_dir() && !name.starts_with('.') && !SKIPPED_DIRS.contains(&name.as_str()) {
                bzl_files(root, &path, out);
            } else if entry
                .metadata()
                .unwrap_or_else(|error| panic!("{name}: {error}"))
                .is_file()
                && Path::new(&name).extension().is_some_and(|ext| ext == "bzl")
            {
                let text = fs::read_to_string(entry.path())
                    .unwrap_or_else(|error| panic!("{path}: {error}"));
                let _previous = out.insert(path, text);
            }
        }
    }

    fn after_first_char(text: &str) -> &str {
        let mut chars = text.chars();
        let _first = chars.next();
        chars.as_str()
    }

    fn after_string(mut rest: &str, quote: char) -> &str {
        while let Some(first) = rest.chars().next() {
            rest = after_first_char(rest);
            if first == quote {
                break;
            }
            if first == '\\' {
                rest = after_first_char(rest);
            }
        }
        rest
    }

    fn open_triple(line: &str, mut open: Option<&'static str>) -> Option<&'static str> {
        let mut rest = line;
        while let Some(first) = rest.chars().next() {
            if let Some(quotes) = open {
                if let Some(after) = rest.strip_prefix(quotes) {
                    open = None;
                    rest = after;
                } else if first == '\\' {
                    rest = after_first_char(after_first_char(rest));
                } else {
                    rest = after_first_char(rest);
                }
            } else if let Some((quotes, after)) = TRIPLE_QUOTES
                .into_iter()
                .find_map(|quotes| rest.strip_prefix(quotes).map(|after| (quotes, after)))
            {
                open = Some(quotes);
                rest = after;
            } else if first == '#' {
                break;
            } else if first == '"' || first == '\'' {
                rest = after_string(after_first_char(rest), first);
            } else {
                rest = after_first_char(rest);
            }
        }
        open
    }

    fn loads(text: &str) -> Vec<&str> {
        let mut open = None;
        let mut offset: usize = 0;
        let mut found = Vec::new();
        for line in text.split_inclusive('\n') {
            if open.is_none()
                && let Some(rest) = text
                    .get(offset.saturating_add("load(".len())..)
                    .filter(|_| line.starts_with("load("))
                && let Some(label) = rest
                    .trim_start()
                    .strip_prefix('"')
                    .and_then(|quoted| quoted.split('"').next())
            {
                found.push(label);
            }
            open = open_triple(line, open);
            offset = offset.saturating_add(line.len());
        }
        found
    }

    fn resolve(label: &str, file: &str) -> Option<String> {
        let label = label.strip_prefix("@rules_dx").unwrap_or(label);
        if let Some(rest) = label.strip_prefix("//") {
            let (package, name) = rest.split_once(':')?;
            return Some(if package.is_empty() {
                name.to_owned()
            } else {
                format!("{package}/{name}")
            });
        }
        let name = label.strip_prefix(':')?;
        Some(match file.rsplit_once('/') {
            Some((dir, _)) => format!("{dir}/{name}"),
            None => name.to_owned(),
        })
    }

    fn closure(start: &str, texts: &BTreeMap<String, String>) -> BTreeSet<String> {
        let mut seen = BTreeSet::from([start.to_owned()]);
        let mut stack = vec![start.to_owned()];
        while let Some(file) = stack.pop() {
            let Some(text) = texts.get(&file) else {
                continue;
            };
            for label in loads(text) {
                if let Some(loaded) = resolve(label, &file)
                    && seen.insert(loaded.clone())
                {
                    stack.push(loaded);
                }
            }
        }
        seen
    }

    fn defines_cached_repository_rule(text: &str) -> bool {
        text.contains(CACHED)
            && text.lines().any(|line| {
                !line.starts_with(char::is_whitespace) && line.contains("= repository_rule(")
            })
    }

    fn offenders(texts: &BTreeMap<String, String>) -> (usize, Vec<String>) {
        let aggregates: BTreeSet<&String> = texts
            .iter()
            .filter(|(_, text)| text.starts_with(AGGREGATE_HEADER))
            .map(|(file, _)| file)
            .collect();
        let mut rules = 0_usize;
        let mut found = Vec::new();
        for (file, text) in texts {
            if !defines_cached_repository_rule(text) {
                continue;
            }
            rules = rules.saturating_add(1);
            for reached in closure(file, texts) {
                if aggregates.contains(&reached) {
                    found.push(format!("{file} loads {reached}"));
                }
            }
        }
        (rules, found)
    }

    fn family(file: &str) -> Option<String> {
        let parts: Vec<&str> = file.split('/').collect();
        let depth = if parts.first() == Some(&"core") { 2 } else { 1 };
        (parts.len() > depth)
            .then(|| parts.get(..depth).map(|own| own.join("/")))
            .flatten()
    }

    fn cached_rule_files(texts: &BTreeMap<String, String>) -> Vec<&String> {
        texts
            .iter()
            .filter(|entry| defines_cached_repository_rule(entry.1))
            .map(|entry| entry.0)
            .collect()
    }

    fn load_set(file: &str, texts: &BTreeMap<String, String>) -> BTreeSet<String> {
        closure(file, texts)
            .into_iter()
            .filter(|reached| reached != file && texts.contains_key(reached))
            .collect()
    }

    fn closure_drift(
        texts: &BTreeMap<String, String>,
        expected: &[(&str, &[&str])],
    ) -> Vec<String> {
        let mut found = Vec::new();
        for file in cached_rule_files(texts) {
            let actual = load_set(file, texts);
            let Some(pair) = expected.iter().find(|pair| pair.0 == file.as_str()) else {
                found.push(format!(
                    "{file} is a cached repository rule missing from CLOSURES: {actual:?}"
                ));
                continue;
            };
            let allowed: BTreeSet<String> = pair.1.iter().map(|path| (*path).to_owned()).collect();
            for grown in actual.difference(&allowed) {
                found.push(format!("{file} now loads {grown}"));
            }
            for shrunk in allowed.difference(&actual) {
                found.push(format!(
                    "{file} no longer loads {shrunk}; remove it from CLOSURES"
                ));
            }
        }
        for pair in expected {
            let rule = pair.0;
            if !texts
                .get(rule)
                .is_some_and(|text| defines_cached_repository_rule(text))
            {
                found.push(format!(
                    "{rule} in CLOSURES is not a cached repository rule file; remove it"
                ));
            }
        }
        found
    }

    fn foreign_loads(texts: &BTreeMap<String, String>, rules: &[&str]) -> Vec<String> {
        let mut found = Vec::new();
        for rule in rules {
            let Some(file) = texts.iter().find_map(|(file, text)| {
                repository_rules(text)
                    .iter()
                    .any(|(name, _)| name == rule)
                    .then_some(file)
            }) else {
                found.push(format!("no file defines the repository rule {rule}"));
                continue;
            };
            for reached in closure(file, texts) {
                for label in texts
                    .get(&reached)
                    .map(|text| loads(text))
                    .unwrap_or_default()
                {
                    if label.starts_with('@') {
                        found.push(format!("{rule} ({file}): {reached} loads {label}"));
                    }
                }
            }
        }
        found
    }

    fn pinned_rule_texts() -> BTreeMap<String, String> {
        let keys = dx_testing::env_text("DX_PINNED_RULE_BZLS");
        let mut texts = BTreeMap::new();
        for key in keys.split_whitespace() {
            let path = dx_testing::rlocation(key).unwrap_or_else(|error| panic!("{key}: {error}"));
            let (_, rel) = key
                .split_once('/')
                .unwrap_or_else(|| panic!("{key} names no repository"));
            let _previous = texts.insert(rel.to_owned(), dx_testing::read(&path));
        }
        texts
    }

    fn json_labels(text: &str, file: &str) -> Vec<String> {
        text.split('"')
            .skip(1)
            .step_by(2)
            .filter(|quoted| {
                Path::new(quoted)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
            })
            .filter_map(|label| resolve(label, file))
            .collect()
    }

    fn foreign_json_reads(texts: &BTreeMap<String, String>) -> Vec<String> {
        let mut found = Vec::new();
        for rule in cached_rule_files(texts) {
            let own = family(rule);
            let mut files = load_set(rule, texts);
            let _new = files.insert(rule.clone());
            for file in files {
                let Some(text) = texts.get(&file) else {
                    continue;
                };
                for json in json_labels(text, &file) {
                    if family(&json) != own {
                        found.push(format!("{rule} reads {json} through {file}"));
                    }
                }
            }
        }
        found
    }

    fn stale_pin_entries(texts: &BTreeMap<String, String>) -> Vec<String> {
        let loaded: BTreeSet<String> = texts
            .get(PINS_DATA)
            .map(|text| {
                loads(text)
                    .into_iter()
                    .filter_map(|label| resolve(label, PINS_DATA))
                    .collect()
            })
            .unwrap_or_default();
        texts
            .keys()
            .filter(|file| {
                file.rsplit_once('/')
                    .is_some_and(|(dir, _)| dir == PIN_ENTRIES)
                    && !loaded.contains(*file)
            })
            .cloned()
            .collect()
    }

    fn identifier_prefix(text: &str) -> String {
        text.chars()
            .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
            .collect()
    }

    fn leading_identifier(text: &str) -> String {
        let trimmed = text.trim_start();
        let name = identifier_prefix(trimmed);
        let after = trimmed.get(name.len()..).unwrap_or_default();
        if after.starts_with([',', ')']) {
            name
        } else {
            String::new()
        }
    }

    fn repository_rules(text: &str) -> Vec<(String, String)> {
        let mut found = Vec::new();
        let mut lines = text.lines().peekable();
        while let Some(line) = lines.next() {
            let Some((name, after)) = line.split_once(" = repository_rule(") else {
                continue;
            };
            if line.starts_with(char::is_whitespace) {
                continue;
            }
            let mut implementation = if after.trim().is_empty() {
                lines
                    .peek()
                    .map(|next| leading_identifier(next))
                    .unwrap_or_default()
            } else {
                leading_identifier(after)
            };
            let mut body = after.to_owned();
            while let Some(next) = lines.peek() {
                if !next.starts_with(char::is_whitespace) && !next.is_empty() {
                    break;
                }
                body.push_str(next);
                body.push('\n');
                let _consumed = lines.next();
            }
            if let Some((_, named)) = body.split_once("implementation = ") {
                implementation = identifier_prefix(named);
            }
            found.push((name.to_owned(), implementation));
        }
        found
    }

    fn function_body(text: &str, name: &str) -> Option<String> {
        let header = format!("def {name}(");
        let mut lines = text.lines().skip_while(|line| !line.starts_with(&header));
        let first = lines.next()?;
        let mut in_string = first.matches(r#"""""#).count() % 2 == 1;
        let mut body = first.to_owned();
        for line in lines {
            let continues = in_string
                || line.trim().is_empty()
                || line.starts_with(char::is_whitespace)
                || line.starts_with(')');
            if !continues {
                break;
            }
            if line.matches(r#"""""#).count() % 2 == 1 {
                in_string = !in_string;
            }
            body.push('\n');
            body.push_str(line);
        }
        Some(body)
    }

    fn returns_reproducible(text: &str, function: &str, seen: &mut BTreeSet<String>) -> bool {
        if !seen.insert(function.to_owned()) {
            return false;
        }
        let Some(body) = function_body(text, function) else {
            return false;
        };
        if body.contains("reproducible = True") {
            return true;
        }
        text.lines()
            .filter_map(|line| line.strip_prefix("def "))
            .filter_map(|rest| rest.split_once('(').map(|header| header.0))
            .filter(|name| body.contains(&format!("{name}(")))
            .any(|name| returns_reproducible(text, name, seen))
    }

    fn banned_executes(text: &str) -> Vec<&'static str> {
        let mut found = Vec::new();
        for (at, _) in text.match_indices("execute(") {
            let args = text.get(at..).unwrap_or_default();
            let call = args.split_once(']').map_or(args, |split| split.0);
            let words = call
                .split(|ch: char| !(ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/' | '.')));
            for word in words {
                let command = word.rsplit('/').next().unwrap_or_default();
                if let Some(banned) = BANNED_COMMANDS.iter().find(|name| **name == command)
                    && !found.contains(banned)
                {
                    found.push(*banned);
                }
            }
        }
        found
    }

    fn cache_misses(
        texts: &BTreeMap<String, String>,
        allowed: &[(&str, &str, &str)],
    ) -> Vec<String> {
        let mut found = Vec::new();
        for (file, text) in texts {
            let rules = repository_rules(text);
            if rules.is_empty() {
                continue;
            }
            for (rule, implementation) in rules {
                let listed = allowed
                    .iter()
                    .any(|entry| entry.0 == file && entry.1 == rule);
                if !listed && !returns_reproducible(text, &implementation, &mut BTreeSet::new()) {
                    found.push(format!("{file} {rule} does not return reproducible = True"));
                }
            }
            for command in banned_executes(text) {
                found.push(format!("{file} executes {command}"));
            }
        }
        found
    }

    fn source_texts() -> (std::path::PathBuf, BTreeMap<String, String>) {
        let root = dx_testing::rules_dx_source().unwrap();
        let mut texts = BTreeMap::new();
        bzl_files(&root, "", &mut texts);
        (root, texts)
    }

    #[test]
    fn cached_repository_rules_load_no_aggregate() {
        let (root, texts) = source_texts();
        assert!(
            texts
                .values()
                .any(|text| text.starts_with(AGGREGATE_HEADER)),
            "no .bzl file under {} starts with {AGGREGATE_HEADER}",
            root.display()
        );
        let (rules, found) = offenders(&texts);
        assert!(
            rules > 0,
            "no .bzl file under {} defines a cached repository_rule",
            root.display()
        );
        assert!(
            found.is_empty(),
            "any tool's or language's change would re-key these cached repository rules; pass the one value the rule needs as an attribute from its module extension, or load the entry from //core/private/pins:<name>.bzl:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn cached_repository_rule_load_sets_match_the_allowlist() {
        let (_, texts) = source_texts();
        let found = closure_drift(&texts, CLOSURES);
        assert!(
            found.is_empty(),
            "a cached repository rule's key covers every .bzl file it loads, so each change below re-fetches the download whenever one of them changes; load less, or pass the value the rule needs as an attribute, then update CLOSURES to the exact set:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn no_cached_repository_rule_reads_another_families_json() {
        let (_, texts) = source_texts();
        let found = foreign_json_reads(&texts);
        assert!(
            found.is_empty(),
            "a cached repository rule's key covers every file it reads, so reading another family's JSON re-fetches it on every edit there; move the entry into a core/<name>/pins.json loaded as //core/private/pins:dx_<name>.bzl:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn every_repository_rule_is_reproducible_or_allowlisted() {
        let (_, texts) = source_texts();
        let found = cache_misses(&texts, NOT_REPRODUCIBLE);
        assert!(
            found.is_empty(),
            "a repository rule that is not reproducible misses the repository contents cache, and ln, rm and cp are not reproducible; return rctx.repo_metadata(reproducible = True) from pinned inputs, or list the rule in NOT_REPRODUCIBLE with its reason:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn pinned_repository_rules_load_only_their_own_repository() {
        let found = foreign_loads(&pinned_rule_texts(), &PINNED_RULES);
        assert!(
            found.is_empty(),
            "a cached repository rule's key covers every .bzl file it loads, so a load from another repository re-fetches its downloads whenever Bazel or that repository changes; move the rule into a file of its own that loads only what it reads:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn a_pinned_rule_reaching_another_repository_through_a_load_is_found() {
        let texts = texts(&[
            (
                "r/rule.bzl",
                "load(\":helper.bzl\", \"H\")\n\npinned = repository_rule(implementation = _impl)\n",
            ),
            ("r/helper.bzl", "load(\"@other//:x.bzl\", \"X\")\n"),
            (
                "r/clean.bzl",
                "load(\"//r:leaf.bzl\", \"L\")\n\nclean = repository_rule(implementation = _impl)\n",
            ),
            ("r/leaf.bzl", ""),
        ]);
        assert_eq!(
            foreign_loads(&texts, &["pinned", "clean", "missing"]),
            [
                "pinned (r/rule.bzl): r/helper.bzl loads @other//:x.bzl",
                "no file defines the repository rule missing",
            ]
        );
    }

    #[test]
    fn every_pin_entry_file_is_a_pins_data_entry() {
        let (_, texts) = source_texts();
        assert!(texts.contains_key(PINS_DATA), "{PINS_DATA} is missing");
        let stale = stale_pin_entries(&texts);
        assert!(
            stale.is_empty(),
            "these files are no dx_pins.data entry of {PINS_DATA}; delete them:\n{}",
            stale.join("\n")
        );
    }

    fn texts(files: &[(&str, &str)]) -> BTreeMap<String, String> {
        files
            .iter()
            .map(|(file, text)| ((*file).to_owned(), (*text).to_owned()))
            .collect()
    }

    #[test]
    fn an_aggregate_reached_through_a_load_chain_is_found() {
        let repos =
            format!("\"\"\"Repos.\"\"\"\n\nload(\":names.bzl\", \"NAMES\")\n\n{CACHED_RULE}");
        let uncached = "\"\"\"Uncached.\"\"\"\n\nload(\"//core/modules:langs.bzl\", \"LANGS\")\n\nother_repo = repository_rule(implementation = _impl)\n";
        let found = offenders(&texts(&[
            ("lang/private/repos.bzl", &repos),
            ("lang/private/uncached.bzl", uncached),
            (
                "lang/private/names.bzl",
                "\"\"\"Names.\"\"\"\n\nload(\n    \"@rules_dx//core/modules:langs.bzl\",\n    \"LANGS\",\n)\n",
            ),
            (
                "core/modules/langs.bzl",
                "\"\"\"Generated from every <lang>/lang.json by //core/modules:lang_projections.\"\"\"\n",
            ),
        ]));
        assert_eq!(
            found,
            (
                1,
                vec!["lang/private/repos.bzl loads core/modules/langs.bzl".to_owned()]
            )
        );
    }

    #[test]
    fn a_rule_that_loads_one_entry_or_one_source_passes() {
        let repos = format!(
            "\"\"\"Repos.\"\"\"\n\nload(\"//core/private/pins:dx_lang.bzl\", \"DATA\")\nload(\"//core/modules:platforms.bzl\", \"HOST_PLATFORMS\")\n\n{CACHED_RULE}"
        );
        let found = offenders(&texts(&[
            ("lang/private/repos.bzl", &repos),
            (
                "core/private/pins/dx_lang.bzl",
                "\"\"\"Generated by //core/modules:pins_data.\"\"\"\n",
            ),
            (
                "core/modules/platforms.bzl",
                "\"\"\"Generated from platforms/platforms.json by //core/modules:lang_projections.\"\"\"\n",
            ),
        ]));
        assert_eq!(found, (1, Vec::new()));
    }

    #[test]
    fn a_pin_entry_pins_data_no_longer_loads_is_stale() {
        let stale = stale_pin_entries(&texts(&[
            (
                PINS_DATA,
                "\"\"\"Generated from every dx_pins tag.\"\"\"\n\nload(\"//core/private/pins:dx_kept.bzl\", _dx_kept = \"DATA\")\n",
            ),
            ("core/private/pins/dx_kept.bzl", "DATA = {}\n"),
            ("core/private/pins/dx_gone.bzl", "DATA = {}\n"),
        ]));
        assert_eq!(stale, ["core/private/pins/dx_gone.bzl"]);
    }

    #[test]
    fn a_load_set_that_grows_or_shrinks_is_found() {
        let repos = format!(
            "\"\"\"Repos.\"\"\"\n\nload(\"//core:fetch.bzl\", \"fetch_pinned\")\nload(\"//core:toolchain.bzl\", \"pin_checks\")\nload(\":own.bzl\", \"Y\")\n\n{CACHED_RULE}"
        );
        let files = texts(&[
            ("lang/private/repos.bzl", &repos),
            (
                "lang/private/own.bzl",
                "\"\"\"Own.\"\"\"\nload(\"//core:deep.bzl\", \"D\")\n",
            ),
            ("core/fetch.bzl", "\"\"\"Stable.\"\"\"\n"),
            ("core/toolchain.bzl", "\"\"\"Churns.\"\"\"\n"),
            ("core/deep.bzl", "\"\"\"Deep.\"\"\"\n"),
        ]);
        let exact: &[&str] = &[
            "core/deep.bzl",
            "core/fetch.bzl",
            "core/toolchain.bzl",
            "lang/private/own.bzl",
        ];
        assert_eq!(
            closure_drift(&files, &[("lang/private/repos.bzl", exact)]),
            Vec::<String>::new()
        );
        let grown = closure_drift(
            &files,
            &[(
                "lang/private/repos.bzl",
                &["core/fetch.bzl", "core/deep.bzl", "lang/private/own.bzl"],
            )],
        );
        assert_eq!(
            grown,
            ["lang/private/repos.bzl now loads core/toolchain.bzl"]
        );
        let shrunk = closure_drift(
            &files,
            &[(
                "lang/private/repos.bzl",
                &[
                    "core/deep.bzl",
                    "core/fetch.bzl",
                    "core/gone.bzl",
                    "core/toolchain.bzl",
                    "lang/private/own.bzl",
                ],
            )],
        );
        assert_eq!(
            shrunk,
            ["lang/private/repos.bzl no longer loads core/gone.bzl; remove it from CLOSURES"]
        );
    }

    #[test]
    fn a_cached_rule_missing_from_or_wrongly_listed_in_the_allowlist_is_found() {
        let repos = format!("\"\"\"Repos.\"\"\"\n\n{CACHED_RULE}");
        let files = texts(&[
            ("lang/private/repos.bzl", &repos),
            ("lang/private/plain.bzl", "\"\"\"Plain.\"\"\"\n"),
        ]);
        let found = closure_drift(&files, &[("lang/private/plain.bzl", &[])]);
        assert_eq!(
            found,
            [
                "lang/private/repos.bzl is a cached repository rule missing from CLOSURES: {}",
                "lang/private/plain.bzl in CLOSURES is not a cached repository rule file; remove it"
            ]
        );
    }

    #[test]
    fn a_rule_reading_another_families_json_through_a_load_is_found() {
        let repos = format!(
            "\"\"\"Repos.\"\"\"\n\nload(\"//core:shared.bzl\", \"S\")\nload(\":own.bzl\", \"O\")\n\n{CACHED_RULE}"
        );
        let found = foreign_json_reads(&texts(&[
            ("lang/private/repos.bzl", &repos),
            (
                "lang/private/own.bzl",
                "\"\"\"Own.\"\"\"\nX = Label(\"//lang:pins.json\")\n",
            ),
            (
                "core/shared.bzl",
                "\"\"\"Shared.\"\"\"\nY = Label(\"//other:pins.json\")\n",
            ),
        ]));
        assert_eq!(
            found,
            ["lang/private/repos.bzl reads other/pins.json through core/shared.bzl"]
        );
    }

    #[test]
    fn a_repository_rule_without_repo_metadata_is_found() {
        let plain = "\"\"\"Plain.\"\"\"\n\nplain_repo = repository_rule(\n    implementation = _plain,\n)\n\ndef _plain(rctx):\n    rctx.file(\"BUILD.bazel\", \"\")\n";
        let files = texts(&[
            (
                "lang/private/repos.bzl",
                &format!("\"\"\"Repos.\"\"\"\n\n{CACHED_RULE}"),
            ),
            ("lang/private/plain.bzl", plain),
        ]);
        assert_eq!(
            cache_misses(&files, &[]),
            ["lang/private/plain.bzl plain_repo does not return reproducible = True"]
        );
        assert_eq!(
            cache_misses(
                &files,
                &[("lang/private/plain.bzl", "plain_repo", "reason")]
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_rule_returning_reproducible_through_a_helper_passes_and_false_does_not() {
        let helper = "\"\"\"Repos.\"\"\"\n\nr = repository_rule(implementation = _impl)\n\ndef _impl(rctx):\n    return _done(rctx)\n\ndef _done(rctx):\n    return rctx.repo_metadata(reproducible = True)\n";
        assert_eq!(
            cache_misses(&texts(&[("a.bzl", helper)]), &[]),
            Vec::<String>::new()
        );
        let off = helper.replace("True", "False");
        assert_eq!(
            cache_misses(&texts(&[("a.bzl", &off)]), &[]),
            ["a.bzl r does not return reproducible = True"]
        );
    }

    #[test]
    fn a_template_at_column_zero_does_not_end_the_implementation() {
        let template = "\"\"\"Repos.\"\"\"\n\nr = repository_rule(implementation = _impl)\n\ndef _impl(rctx):\n    rctx.file(\"BUILD.bazel\", \"\"\"load(\":a.bzl\", \"a\")\n\na(\n    name = \"a\",\n)\n\"\"\")\n    return rctx.repo_metadata(reproducible = True)\n";
        assert_eq!(
            cache_misses(&texts(&[("a.bzl", template)]), &[]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_repository_rule_executing_ln_rm_or_cp_is_found() {
        let repos = format!(
            "\"\"\"Repos.\"\"\"\n\n{CACHED_RULE}\ndef _link(rctx):\n    rctx.execute([\"/bin/ln\", \"-s\", \"a\", \"b\"])\n    rctx.execute([\"sh\", \"-c\", \"rm -rf x && cp a b\"])\n    rctx.execute([\"tar\", \"xf\", \"a.tar\"])\n"
        );
        assert_eq!(
            cache_misses(&texts(&[("lang/private/repos.bzl", &repos)]), &[]),
            [
                "lang/private/repos.bzl executes ln",
                "lang/private/repos.bzl executes rm",
                "lang/private/repos.bzl executes cp"
            ]
        );
    }

    #[test]
    fn a_triple_quote_inside_a_string_does_not_hide_the_next_load() {
        let text = "\"\"\"Repos.\"\"\"\n\nX = '\"\"\"'\n\nload(\":a.bzl\", \"A\")\n";
        assert_eq!(loads(text), [":a.bzl"]);
    }

    #[test]
    fn a_triple_quote_inside_a_comment_does_not_hide_the_next_load() {
        let text = "\"\"\"Repos.\"\"\"\n\n# a \"\"\" comment\n\nload(\":a.bzl\", \"A\")\n";
        assert_eq!(loads(text), [":a.bzl"]);
    }

    #[test]
    fn a_load_inside_a_docstring_or_template_is_not_a_load() {
        let text = "\"\"\"Repos.\"\"\"\n\nload(\":a.bzl\", \"A\")\n\nBUILD = \"\"\"\nload(\"//core:b.bzl\", \"B\")\n\"\"\"\n\nload(\n    \":c.bzl\",\n    \"C\",\n)\n";
        assert_eq!(loads(text), [":a.bzl", ":c.bzl"]);
    }
}
