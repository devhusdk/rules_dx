extern crate alloc;
use alloc::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub rlocation: String,
    pub target: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct MirrorPlan {
    pub copy: Vec<Entry>,
    pub empty: Vec<String>,
    pub link: Vec<Entry>,
}

fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('b') | None => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    out
}

fn escape_target(raw: &str) -> String {
    raw.replace('\\', "\\b").replace('\n', "\\n")
}

fn escape_key(raw: &str) -> String {
    escape_target(raw).replace(' ', "\\s")
}

pub(crate) fn parse_manifest(text: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let (rlocation, target) = line.strip_prefix(' ').map_or_else(
            || match line.split_once(' ') {
                Some((key, value)) => (key.to_owned(), value.to_owned()),
                None => (line.to_owned(), String::new()),
            },
            |escaped| match escaped.split_once(' ') {
                Some((key, value)) => (unescape(key), unescape(value)),
                None => (unescape(escaped), String::new()),
            },
        );
        entries.push(Entry {
            rlocation,
            target: if target.is_empty() {
                None
            } else {
                Some(target)
            },
        });
    }
    entries
}

pub(crate) fn render_manifest(entries: &[Entry], root: &str) -> String {
    let mut out = String::new();
    for entry in entries {
        let target = if entry.target.is_some() {
            format!("{}/{}", root, entry.rlocation)
        } else {
            String::new()
        };
        if entry.rlocation.contains([' ', '\n', '\\']) || target.contains(['\n', '\\']) {
            out.push(' ');
            out.push_str(&escape_key(&entry.rlocation));
            out.push(' ');
            out.push_str(&escape_target(&target));
        } else {
            out.push_str(&entry.rlocation);
            out.push(' ');
            out.push_str(&target);
        }
        out.push('\n');
    }
    out
}

pub(crate) fn plan(entries: &[Entry], copies: &BTreeSet<String>) -> MirrorPlan {
    let mut plan = MirrorPlan::default();
    for entry in entries {
        match entry.target {
            None => plan.empty.push(entry.rlocation.clone()),
            Some(_) if copies.contains(&entry.rlocation) => plan.copy.push(entry.clone()),
            Some(_) => plan.link.push(entry.clone()),
        }
    }
    plan
}

pub(crate) fn copy_set(entries: &[Entry], assemblies: &[String]) -> BTreeSet<String> {
    let present: BTreeSet<&str> = entries
        .iter()
        .map(|entry| entry.rlocation.as_str())
        .collect();
    let mut out = BTreeSet::new();
    for assembly in assemblies {
        out.extend([assembly.clone()]);
        if let Some(stem) = assembly
            .strip_suffix(".dll")
            .or_else(|| assembly.strip_suffix(".exe"))
        {
            let pdb = format!("{stem}.pdb");
            if present.contains(pdb.as_str()) {
                out.extend([pdb]);
            }
        }
    }
    out
}

pub(crate) fn parent(rlocation: &str) -> &str {
    rlocation.rsplit_once('/').map_or("", |(dir, _)| dir)
}

pub(crate) fn assembly_name(rlocation: &str) -> &str {
    let file = rlocation
        .rsplit_once('/')
        .map_or(rlocation, |(_, name)| name);
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(rlocation: &str, target: Option<&str>) -> Entry {
        Entry {
            rlocation: rlocation.to_owned(),
            target: target.map(str::to_owned),
        }
    }

    #[test]
    fn parses_plain_and_empty_lines() {
        let entries =
            parse_manifest("_main/a.dll /out/a.dll\n_main/__init__.py \n_repo_mapping /x/rm\n");
        assert_eq!(
            entries,
            vec![
                entry("_main/a.dll", Some("/out/a.dll")),
                entry("_main/__init__.py", None),
                entry("_repo_mapping", Some("/x/rm")),
            ]
        );
    }

    #[test]
    fn parses_escaped_lines() {
        let entries = parse_manifest(" _main/a\\sb.cs C:\\bout\\bspaced dir\\ba.cs\n");
        assert_eq!(
            entries,
            vec![entry("_main/a b.cs", Some("C:\\out\\spaced dir\\a.cs"))]
        );
    }

    #[test]
    fn renders_mirror_manifest_with_escapes() {
        let entries = vec![
            entry("_main/a.dll", Some("/out/a.dll")),
            entry("_main/a b.cs", Some("/out/a b.cs")),
            entry("_main/empty", None),
        ];
        let text = render_manifest(&entries, "/tmp/m");
        assert_eq!(
            text,
            "_main/a.dll /tmp/m/_main/a.dll\n _main/a\\sb.cs /tmp/m/_main/a b.cs\n_main/empty \n"
        );
        assert_eq!(
            parse_manifest(&text)[1],
            entry("_main/a b.cs", Some("/tmp/m/_main/a b.cs"))
        );
    }

    #[test]
    fn copies_only_instrumented_assemblies_and_their_pdbs() {
        let entries = vec![
            entry("_main/p/lib/lib.dll", Some("/o/lib.dll")),
            entry("_main/p/lib/lib.pdb", Some("/o/lib.pdb")),
            entry("_main/p/t/t.dll", Some("/o/t.dll")),
            entry("nuget/xunit.dll", Some("/o/xunit.dll")),
            entry("_main/p/empty", None),
        ];
        let copies = copy_set(
            &entries,
            &[
                "_main/p/lib/lib.dll".to_owned(),
                "_main/p/t/t.dll".to_owned(),
            ],
        );
        assert_eq!(
            copies.iter().map(String::as_str).collect::<Vec<_>>(),
            vec![
                "_main/p/lib/lib.dll",
                "_main/p/lib/lib.pdb",
                "_main/p/t/t.dll"
            ]
        );
        let plan = plan(&entries, &copies);
        assert_eq!(plan.copy.len(), 3);
        assert_eq!(
            plan.link,
            vec![entry("nuget/xunit.dll", Some("/o/xunit.dll"))]
        );
        assert_eq!(plan.empty, vec!["_main/p/empty".to_owned()]);
    }

    #[test]
    fn names_assemblies_and_parents() {
        assert_eq!(
            assembly_name("_main/p/net10.0/greeter_lib.dll"),
            "greeter_lib"
        );
        assert_eq!(parent("_main/p/net10.0/greeter_lib.dll"), "_main/p/net10.0");
        assert_eq!(parent("top.dll"), "");
    }
}
