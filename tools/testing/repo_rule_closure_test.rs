//! Repository rule load closures.
//!
//! The repository contents cache keys every cached repository on the digest of each `.bzl` file
//! in the load closure of the file that defines its rule. A file generated from every tool's or
//! every language's data changes whenever any one of them does, so a cached rule whose closure
//! holds one gets a new key, and a full new copy of its download, on every such change.
#[cfg(test)]
mod tests {

    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::Path;

    const AGGREGATE_HEADER: &str = "\"\"\"Generated from every ";

    const CACHED: &str = "repo_metadata(reproducible = True)";

    const PINS_DATA: &str = "core/private/pins_data.bzl";

    const PIN_ENTRIES: &str = "core/private/pins";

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

    fn loads(text: &str) -> Vec<&str> {
        text.split("\nload(")
            .enumerate()
            .filter_map(|(at, chunk)| {
                if at == 0 {
                    chunk.strip_prefix("load(")
                } else {
                    Some(chunk)
                }
            })
            .filter_map(|rest| rest.trim_start().strip_prefix('"'))
            .filter_map(|rest| rest.split('"').next())
            .collect()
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
}
