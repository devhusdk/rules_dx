//! Repository rule load closures.
//!
//! The repository contents cache keys every repository on the digest of each `.bzl` file in the
//! load closure of the file that defines its rule. A rule whose closure holds an aggregated pin
//! table gets a new key, and a full new copy of its download, every time any tool's pin changes.
#[cfg(test)]
mod tests {

    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::path::Path;

    const AGGREGATED: [&str; 2] = [
        "core/private/pins_data.bzl",
        "core/private/quality_pins_data.bzl",
    ];

    const SKIPPED_DIRS: [&str; 4] = ["fixtures", "testdata", "tests", "third_party"];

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

    fn defines_repository_rule(text: &str) -> bool {
        text.lines().any(|line| {
            !line.starts_with(char::is_whitespace) && line.contains("= repository_rule(")
        })
    }

    fn offenders(texts: &BTreeMap<String, String>) -> (usize, Vec<String>) {
        let mut rules = 0_usize;
        let mut found = Vec::new();
        for (file, text) in texts {
            if !defines_repository_rule(text) {
                continue;
            }
            rules = rules.saturating_add(1);
            let reached = closure(file, texts);
            for table in AGGREGATED {
                if reached.contains(table) {
                    found.push(format!("{file} loads {table}"));
                }
            }
        }
        (rules, found)
    }

    #[test]
    fn repository_rules_load_no_aggregated_pin_table() {
        let root = dx_testing::rules_dx_source().unwrap();
        let mut texts = BTreeMap::new();
        bzl_files(&root, "", &mut texts);
        let (rules, found) = offenders(&texts);
        assert!(
            rules > 0,
            "no .bzl file under {} defines a repository_rule",
            root.display()
        );
        assert!(
            found.is_empty(),
            "a pin bump for any tool would re-key these repository rules; load the entry from //core/private/pins:<name>.bzl instead:\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn a_table_reached_through_a_load_chain_is_found() {
        let texts = BTreeMap::from([
            (
                "lang/private/repos.bzl".to_owned(),
                "\"\"\"Repos.\"\"\"\n\nload(\":pins.bzl\", \"PINS\")\n\nlang_repo = repository_rule(implementation = _impl)\n".to_owned(),
            ),
            (
                "lang/private/pins.bzl".to_owned(),
                "\"\"\"Pins.\"\"\"\n\nload(\n    \"@rules_dx//core/private:pins_data.bzl\",\n    \"DATA\",\n)\n".to_owned(),
            ),
            (
                "lang/private/hub.bzl".to_owned(),
                "\"\"\"Hub.\"\"\"\n\nload(\"//core/private:quality_pins_data.bzl\", \"QUALITY_DATA\")\n".to_owned(),
            ),
        ]);
        let (rules, found) = offenders(&texts);
        assert_eq!(rules, 1);
        assert_eq!(
            found,
            ["lang/private/repos.bzl loads core/private/pins_data.bzl"]
        );
    }

    #[test]
    fn a_rule_that_loads_its_own_entry_passes() {
        let texts = BTreeMap::from([(
            "lang/private/repos.bzl".to_owned(),
            "\"\"\"Repos.\"\"\"\n\nload(\"//core/private/pins:dx_lang.bzl\", \"DATA\")\n\nlang_repo = repository_rule(implementation = _impl)\n".to_owned(),
        )]);
        assert_eq!(offenders(&texts), (1, Vec::new()));
    }
}
