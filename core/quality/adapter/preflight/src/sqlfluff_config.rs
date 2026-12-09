use std::collections::BTreeMap;

/// A group of files that share one nested sqlfluff config chain.
#[derive(Debug, PartialEq, Eq)]
pub struct Group {
    /// Files in the group, sorted and de-duplicated.
    pub files: Vec<String>,
    /// Relative paths of the nested config files layered onto the bound config.
    pub layers: Vec<String>,
    /// The merged config text, or `None` when no nested config applies.
    pub merged: Option<String>,
}

type Leaves = BTreeMap<Vec<String>, String>;

fn parse(text: &str) -> Result<Leaves, String> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut leaves = Leaves::new();
    let mut section: Option<Vec<String>> = None;
    let mut current: Option<Vec<String>> = None;
    let mut in_key = false;
    let mut indent_level = 0usize;
    for (index, raw) in body.lines().enumerate() {
        let number = index + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        if in_key && indent > indent_level {
            if let Some(value) = current.as_ref().and_then(|path| leaves.get_mut(path)) {
                value.push('\n');
                value.push_str(line);
            }
            continue;
        }
        indent_level = indent;
        if let Some(rest) = line.strip_prefix('[') {
            let Some(name) = rest.strip_suffix(']') else {
                return Err(format!("line {number}: unterminated section"));
            };
            in_key = false;
            current = None;
            section = if name == "sqlfluff" {
                Some(vec!["core".to_owned()])
            } else {
                name.strip_prefix("sqlfluff:")
                    .map(|tail| tail.split(':').map(str::to_owned).collect())
            };
            continue;
        }
        let Some((raw_key, raw_value)) = line.split_once('=') else {
            return Err(format!("line {number}: expected `key = value`"));
        };
        let key = raw_key.trim();
        let value = raw_value.trim();
        in_key = true;
        let Some(base) = section.as_ref() else {
            current = None;
            continue;
        };
        let mut path = base.clone();
        path.extend(key.split('.').map(str::to_owned));
        if leaves.insert(path.clone(), value.to_owned()).is_some() {
            return Err(format!("line {number}: duplicate option `{key}`"));
        }
        current = Some(path);
    }
    Ok(leaves)
}

fn render(leaves: &Leaves) -> String {
    let mut sections: BTreeMap<String, Vec<(String, &String)>> = BTreeMap::new();
    for (path, value) in leaves {
        let (section, key) = match *path.as_slice() {
            [ref first, ref rest @ ..] if first == "core" => {
                ("sqlfluff".to_owned(), rest.join("."))
            }
            [ref head @ .., ref last] => (format!("sqlfluff:{}", head.join(":")), last.clone()),
            [] => continue,
        };
        sections.entry(section).or_default().push((key, value));
    }
    let mut out = String::new();
    for (section, keys) in sections {
        out.push_str(&["[", &section, "]\n"].concat());
        for (key, value) in keys {
            let text = value.replace('\n', "\n    ");
            if text.is_empty() {
                out.push_str(&[&key, " =\n"].concat());
            } else {
                out.push_str(&[&key, " = ", &text, "\n"].concat());
            }
        }
        out.push('\n');
    }
    out
}

/// Merges config layers in order, later layers overriding earlier keys.
///
/// # Errors
///
/// Returns an error when a layer is not valid sqlfluff config.
pub fn merge(layers: &[&str]) -> Result<String, String> {
    let mut merged = Leaves::new();
    for text in layers {
        merged.extend(parse(text)?);
    }
    Ok(render(&merged))
}

fn normalise(rel: &str) -> String {
    rel.replace('\\', "/").trim_start_matches("./").to_owned()
}

fn dir_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn depth(dir: &str) -> usize {
    if dir.is_empty() {
        0
    } else {
        dir.split('/').count()
    }
}

/// Groups files by the nested sqlfluff configs that apply to them.
///
/// # Errors
///
/// Returns an error when a nested config cannot be merged.
pub fn group(
    bound: &str,
    nested: &[(String, String)],
    files: &[String],
) -> Result<Vec<Group>, String> {
    let mut layers: Vec<(String, String, &str)> = nested
        .iter()
        .map(|row| {
            let rel = &row.0;
            let text = &row.1;
            let normal = normalise(rel);
            let dir = dir_of(&normal).to_owned();
            (dir, normal, text.as_str())
        })
        .collect();
    layers.sort_by(|left, right| (depth(&left.0), &left.1).cmp(&(depth(&right.0), &right.1)));
    let mut chains: BTreeMap<Vec<usize>, Vec<String>> = BTreeMap::new();
    for file in files {
        let normal = normalise(file);
        let chain: Vec<usize> = layers
            .iter()
            .enumerate()
            .filter(|entry| {
                let dir = &entry.1.0;
                dir.is_empty()
                    || normal
                        .strip_prefix(dir.as_str())
                        .is_some_and(|rest| rest.starts_with('/'))
            })
            .map(|(index, _)| index)
            .collect();
        chains.entry(chain).or_default().push(normal);
    }
    let mut groups = Vec::with_capacity(chains.len());
    for (chain, mut group_files) in chains {
        group_files.sort();
        group_files.dedup();
        let picked = chain
            .iter()
            .map(|&index| layers.get(index))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| "nested config layer index out of range".to_owned())?;
        let merged = if chain.is_empty() {
            None
        } else {
            let mut texts = vec![bound];
            texts.extend(picked.iter().map(|layer| layer.2));
            Some(merge(&texts)?)
        };
        groups.push(Group {
            files: group_files,
            layers: picked.iter().map(|layer| layer.1.clone()).collect(),
            merged,
        });
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUND: &str = "[sqlfluff]\ndialect = ansi\ntemplater = raw\n[sqlfluff:rules:capitalisation.keywords]\ncapitalisation_policy = upper\n";

    const FOREIGN_MULTILINE: &str = "[sqlfluff]\ndialect = ansi\n[testenv]\ndeps =\n    pytest\n    ruff\ncommands = pytest\n[sqlfluff:rules]\nmax_line_length = 80\n";

    fn nested(rel: &str, text: &str) -> (String, String) {
        (rel.to_owned(), text.to_owned())
    }

    #[test]
    fn child_overrides_a_key_and_inherits_the_rest() {
        let merged = merge(&[BOUND, "[sqlfluff]\ntemplater = placeholder\n"]).unwrap();
        assert!(merged.contains("dialect = ansi"));
        assert!(merged.contains("templater = placeholder"));
        assert!(!merged.contains("templater = raw"));
        assert!(merged.contains("capitalisation_policy = upper"));
    }

    #[test]
    fn dotted_key_collides_with_section_path() {
        let merged = merge(&["[sqlfluff:a:b]\nc = 1\n", "[sqlfluff:a]\nb.c = 2\n"]).unwrap();
        assert_eq!(
            merged.matches("c = ").count() + merged.matches("b.c = ").count(),
            1
        );
        assert!(merged.contains("= 2"));
    }

    #[test]
    fn continuation_lines_and_case_are_kept() {
        let text = "[sqlfluff]\nIgnore = a,\n    b\n\tc\nDialect = ansi\n";
        let leaves = parse(text).unwrap();
        assert_eq!(
            leaves[&vec!["core".to_owned(), "Ignore".to_owned()]],
            "a,\nb\nc"
        );
        assert!(leaves.contains_key(&vec!["core".to_owned(), "Dialect".to_owned()]));
        let again = parse(&render(&leaves)).unwrap();
        assert_eq!(again, leaves);
    }

    #[test]
    fn bom_crlf_and_foreign_sections() {
        let text = "\u{feff}[sqlfluff]\r\ndialect = ansi\r\n[pytest]\r\nmax = 3\r\n";
        let leaves = parse(text).unwrap();
        assert_eq!(leaves.len(), 1);
        assert_eq!(leaves.values().next().unwrap(), "ansi");
    }

    #[test]
    fn siblings_form_separate_groups() {
        let groups = group(
            BOUND,
            &[
                nested("a/.sqlfluff", "[sqlfluff]\ntemplater = jinja\n"),
                nested("b/.sqlfluff", "[sqlfluff]\ntemplater = placeholder\n"),
            ],
            &[
                "b/x.sql".into(),
                "a/y.sql".into(),
                "c/z.sql".into(),
                "a/w.sql".into(),
            ],
        )
        .unwrap();
        assert_eq!(groups.len(), 3);
        let by: Vec<_> = groups.iter().map(|group| group.files.clone()).collect();
        assert!(by.contains(&vec!["a/w.sql".to_owned(), "a/y.sql".to_owned()]));
        assert!(by.contains(&vec!["c/z.sql".to_owned()]));
        let plain = groups
            .iter()
            .find(|group| group.files == ["c/z.sql"])
            .unwrap();
        assert!(plain.merged.is_none());
    }

    #[test]
    fn bound_config_is_the_base_wherever_it_lives() {
        let groups = group(
            BOUND,
            &[nested("x/.sqlfluff", "[sqlfluff]\ntemplater = jinja\n")],
            &["x/q.sql".into()],
        )
        .unwrap();
        let merged = groups[0].merged.as_deref().unwrap();
        assert!(merged.contains("dialect = ansi"));
        assert!(merged.contains("templater = jinja"));
    }

    #[test]
    fn deep_chain_applies_shallowest_first() {
        let groups = group(
            BOUND,
            &[
                nested("a/b/.sqlfluff", "[sqlfluff]\ntemplater = placeholder\n"),
                nested("a/.sqlfluff", "[sqlfluff]\ntemplater = jinja\n"),
            ],
            &["a/b/f.sql".into(), "a/bc/g.sql".into()],
        )
        .unwrap();
        let deep = groups
            .iter()
            .find(|group| group.files == ["a/b/f.sql"])
            .unwrap();
        assert_eq!(deep.layers, ["a/.sqlfluff", "a/b/.sqlfluff"]);
        assert!(
            deep.merged
                .as_deref()
                .unwrap()
                .contains("templater = placeholder")
        );
        let near = groups
            .iter()
            .find(|group| group.files == ["a/bc/g.sql"])
            .unwrap();
        assert_eq!(near.layers, ["a/.sqlfluff"]);
    }

    #[test]
    fn bad_ini_is_an_error() {
        let _unused_pair = parse("[sqlfluff]\nnot a pair\n").unwrap_err();
        let _unused_duplicate = parse("[sqlfluff]\na = 1\na = 2\n").unwrap_err();
        let _unused_section = parse("[testenv]\n    pytest\n").unwrap_err();
    }

    #[test]
    fn foreign_multiline_values_are_skipped() {
        let leaves = parse(FOREIGN_MULTILINE).unwrap();
        assert_eq!(leaves.len(), 2);
        assert_eq!(
            leaves[&vec!["core".to_owned(), "dialect".to_owned()]],
            "ansi"
        );
        let merged = merge(&[FOREIGN_MULTILINE, "[sqlfluff]\ntemplater = raw\n"]).unwrap();
        assert!(merged.contains("dialect = ansi"));
        assert!(!merged.contains("pytest"));
    }
}
