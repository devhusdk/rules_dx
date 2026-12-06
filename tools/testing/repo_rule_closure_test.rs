//! Repository rule load closures.
//!
//! The repository contents cache keys every cached repository on the digest of each `.bzl` file
//! in the load closure of the file that defines its rule. A file generated from every tool's or
//! every language's data changes whenever any one of them does, so a cached rule whose closure
//! holds one gets a new key, and a full new copy of its download, on every such change. The same
//! holds for any frequently changed core file, so every cached rule's transitive `.bzl` load set
//! is listed exactly in `CLOSURES`. The list fails when a set grows and when it shrinks, so it
//! only tightens. No cached rule's load set may read a JSON file outside the rule's own family.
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
            "android/private/sdk/repos.bzl",
            &[
                "core/cells.bzl",
                "core/fetch.bzl",
                "core/host.bzl",
                "core/modules/platforms.bzl",
                "core/platform_key.bzl",
                "core/private/pins/dx_android.bzl",
            ],
        ),
        (
            "ansible/private/lock/collections_repo.bzl",
            &["core/fetch.bzl"],
        ),
        ("avro/extensions.bzl", &[]),
        ("bicep/private/registry.bzl", &["core/fetch.bzl"]),
        (
            "cc/private/toolchain/gcc_repo/defs.bzl",
            &["core/fetch.bzl"],
        ),
        ("cc/private/toolchain/hub_repo.bzl", &[]),
        ("cc/private/toolchain/runtime_notice.bzl", &[]),
        ("cli/tests/entrypoint/repos.bzl", &["cli/prebuilt/pins.bzl"]),
        (
            "core/cell_archive.bzl",
            &["core/fetch.bzl", "core/ghcr.bzl"],
        ),
        ("core/lock_repo.bzl", &["core/fetch.bzl"]),
        ("core/pinned_archive.bzl", &["core/fetch.bzl"]),
        ("core/quality/artifacts/tests/hub/repos.bzl", &[]),
        (
            "core/quality/artifacts/tool_repo.bzl",
            &["core/fetch.bzl", "core/quality/artifacts/acquire.bzl"],
        ),
        ("cuda/private/license.bzl", &[]),
        (
            "d/private/toolchain/repos.bzl",
            &[
                "core/cell_archive.bzl",
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/ghcr.bzl",
                "core/host.bzl",
                "core/jammy_runtime.bzl",
                "core/private/pins/dx_d.bzl",
                "core/private/pins/dx_seven_zip.bzl",
                "core/seven_zip.bzl",
                "d/private/toolchain/pins.bzl",
            ],
        ),
        ("deploy/private/release/inventory_texts.bzl", &[]),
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
            "erlang/private/toolchain/repos.bzl",
            &[
                "core/cell_archive.bzl",
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/ghcr.bzl",
                "core/jammy_runtime.bzl",
                "core/private/pins/dx_erlang.bzl",
                "erlang/private/toolchain/pins.bzl",
            ],
        ),
        (
            "fortran/private/toolchain/repos.bzl",
            &[
                "core/fetch.bzl",
                "core/private/pins/dx_fortran.bzl",
                "fortran/private/toolchain/pins.bzl",
            ],
        ),
        (
            "haskell/private/toolchain/hackage_package.bzl",
            &[
                "core/fetch.bzl",
                "core/private/pins/dx_haskell.bzl",
                "haskell/private/toolchain/packages.bzl",
                "haskell/private/toolchain/pins.bzl",
            ],
        ),
        (
            "haskell/private/toolchain/repos.bzl",
            &[
                "core/cell_archive.bzl",
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/ghcr.bzl",
                "core/host.bzl",
                "core/private/pins/dx_haskell.bzl",
                "haskell/private/toolchain/pins.bzl",
            ],
        ),
        ("javascript/private/dev_hub.bzl", &[]),
        ("ocaml/private/quality/repos.bzl", &["core/fetch.bzl"]),
        (
            "ocaml/private/toolchain/repos.bzl",
            &[
                "core/cell_archive.bzl",
                "core/fetch.bzl",
                "core/ghcr.bzl",
                "core/modules/platforms.bzl",
                "core/platform_key.bzl",
                "core/private/pins/dx_ocaml.bzl",
                "core/toolchain_hub.bzl",
                "ocaml/private/toolchain/pins.bzl",
            ],
        ),
        ("php/private/coverage/repos.bzl", &["core/fetch.bzl"]),
        ("php/private/toolchain/repos.bzl", &["core/fetch.bzl"]),
        (
            "python/private/interpreters.bzl",
            &[
                "core/cell_archive.bzl",
                "core/fetch.bzl",
                "core/ghcr.bzl",
                "core/modules/platforms.bzl",
                "core/modules/toolchain_indexes.bzl",
                "core/platform_key.bzl",
                "core/root_only.bzl",
                "core/toolchain_hub.bzl",
            ],
        ),
        ("python/tests/sdist_cargo_vendor.bzl", &["core/fetch.bzl"]),
        ("qt/private/toolchain/hub_repo.bzl", &[]),
        (
            "qt/private/toolchain/repos.bzl",
            &[
                "core/fetch.bzl",
                "core/host.bzl",
                "core/hub.bzl",
                "core/modules/platforms.bzl",
                "core/platform_key.bzl",
                "core/private/pins/dx_seven_zip.bzl",
                "core/seven_zip.bzl",
                "qt/private/toolchain/layout_linux.bzl",
                "qt/private/toolchain/layout_macos.bzl",
                "qt/private/toolchain/layout_windows.bzl",
                "qt/private/toolchain/linux_arm64.bzl",
                "qt/private/toolchain/linux_x86_64.bzl",
                "qt/private/toolchain/macos_arm64.bzl",
                "qt/private/toolchain/pins.bzl",
                "qt/private/toolchain/sdk_pins.bzl",
                "qt/private/toolchain/windows.bzl",
                "qt/private/toolchain/windows_arm64.bzl",
                "qt/private/toolchain/windows_x86_64.bzl",
            ],
        ),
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
        (
            "scala/private/toolchain/config_extension.bzl",
            &[
                "core/cell_archive.bzl",
                "core/fetch.bzl",
                "core/ghcr.bzl",
                "core/hub.bzl",
                "core/modules/platforms.bzl",
                "core/platform_key.bzl",
                "core/toolchain_hub.bzl",
            ],
        ),
        (
            "swift/private/toolchain/repos.bzl",
            &["core/fetch.bzl", "core/host.bzl"],
        ),
        ("terraform/private/provider_repo.bzl", &["core/fetch.bzl"]),
        ("tools/bazelrc/repos.bzl", &[]),
        ("tools/ci/repos.bzl", &[]),
        ("tools/docs/ruby/repos.bzl", &["core/fetch.bzl"]),
        (
            "tools/docs/site/browser/repos.bzl",
            &[
                "core/fetch.bzl",
                "core/hub.bzl",
                "core/modules/platforms.bzl",
                "core/platform_key.bzl",
            ],
        ),
        (
            "typescript/private/playwright/repos.bzl",
            &[
                "core/deb_closure.bzl",
                "core/fetch.bzl",
                "core/hub.bzl",
                "core/jammy_runtime.bzl",
                "core/modules/platforms.bzl",
                "core/platform_key.bzl",
                "typescript/private/playwright/closure.bzl",
            ],
        ),
    ];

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
            } else if kind.is_file() && name.ends_with(".bzl") {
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

    /// The triple quote still open at the end of `line` when `open` was open before it. A triple
    /// quote inside a one-line string or a comment opens nothing.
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

    /// The `.bzl` files in the repository that `file` loads, directly or not, without itself.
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
