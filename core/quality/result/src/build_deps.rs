use std::collections::BTreeMap;

fn sub(text: &str, from: usize, to: usize) -> &str {
    text.get(from..to).unwrap_or_default()
}

fn from_(text: &str, at: usize) -> &str {
    text.get(at..).unwrap_or_default()
}

fn upto(text: &str, at: usize) -> &str {
    text.get(..at).unwrap_or_default()
}

fn inside_identifier(text: &str, at: usize) -> bool {
    upto(text, at)
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_alphanumeric() || ch == '_')
}

fn uncommented(text: &str) -> String {
    let mut code = String::with_capacity(text.len());
    let mut quote: Option<char> = None;
    let mut comment = false;
    let mut escaped = false;
    for ch in text.chars() {
        comment = comment && ch != '\n';
        if comment {
            code.extend(std::iter::repeat_n(' ', ch.len_utf8()));
            continue;
        }
        match quote {
            Some(open) => {
                if !escaped && (ch == open || ch == '\n') {
                    quote = None;
                }
                escaped = !escaped && ch == '\\';
            }
            None if ch == '#' => {
                comment = true;
                code.push(' ');
                continue;
            }
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None => {}
        }
        code.push(ch);
    }
    code
}

fn find_rule(text: &str, target: &str) -> Option<(usize, usize)> {
    let name = format!("name = \"{target}\"");
    let mut from = 0;
    while let Some(at) = from_(text, from).find(&name) {
        let rule = from + at;
        from = rule + name.len();
        if inside_identifier(text, rule) {
            continue;
        }
        let rule_end = from_(text, rule)
            .find("\n)")
            .map_or(text.len(), |offset| rule + offset);
        return Some((rule, rule_end));
    }
    None
}

fn find_list(
    text: &str,
    rule: usize,
    rule_end: usize,
    attr: &str,
) -> Option<(usize, usize, usize)> {
    let open = format!("{attr} = [");
    let mut from = rule;
    while let Some(at) = sub(text, from, rule_end).find(&open) {
        let key = from + at;
        from = key + open.len();
        if inside_identifier(text, key) {
            continue;
        }
        let close = sub(text, from, rule_end)
            .find(']')
            .map_or(rule_end, |offset| from + offset);
        return Some((key, from, close));
    }
    None
}

#[must_use]
#[inline]
pub fn locate(text: &str, package: &str, target: &str, dependency: &str) -> Option<(usize, usize)> {
    let text = &uncommented(text);
    let (rule, rule_end) = find_rule(text, target)?;
    let wanted = Label::parse(dependency, package);
    let entries = |attr: &str| -> Vec<((usize, usize), Label<'_>)> {
        let Some((_, open, close)) = find_list(text, rule, rule_end, attr) else {
            return Vec::new();
        };
        literals(sub(text, open, close), open)
            .into_iter()
            .map(|(start, end)| {
                let label = Label::parse(sub(text, start + 1, end - 1), package);
                ((start, end), label)
            })
            .collect()
    };
    let deps = entries("deps");
    if let Some(&(place, _)) = deps.iter().find(|&&(_, label)| label == wanted) {
        return Some(place);
    }
    let maybe = |&&(_, label): &&((usize, usize), Label<'_>)| label.may_name(wanted);
    let mut named = deps.iter().filter(maybe);
    let &(place, _) = named.next()?;
    let alone =
        named.next().is_none() && !entries("proc_macro_deps").iter().any(|each| maybe(&each));
    alone.then_some(place)
}

#[must_use]
#[inline]
pub fn has_keep_tag(text: &str, target: &str) -> bool {
    let text = &uncommented(text);
    let Some((rule, rule_end)) = find_rule(text, target) else {
        return false;
    };
    let Some((_, open, close)) = find_list(text, rule, rule_end, "tags") else {
        return false;
    };
    literals(sub(text, open, close), open)
        .into_iter()
        .any(|(start, end)| sub(text, start, end) == "\"dx-keep\"")
}

fn literals(body: &str, offset: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    for (at, ch) in body.char_indices() {
        match (open, ch) {
            (Some(start), '"') => {
                out.push((offset + start, offset + at + 1));
                open = None;
            }
            (None, '"') => open = Some(at),
            _ => {}
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Repo<'text> {
    Apparent(&'text str),
    Canonical(&'text str),
}

const MAIN_REPO: Repo<'static> = Repo::Canonical("");

#[derive(Clone, Copy, PartialEq, Eq)]
struct Label<'text> {
    name: &'text str,
    package: &'text str,
    repo: Repo<'text>,
}

impl<'text> Label<'text> {
    fn parse(label: &'text str, own_package: &'text str) -> Self {
        let (outside, path) = label.split_once("//").unwrap_or((label, ""));
        let repo = if let Some(name) = outside.strip_prefix("@@") {
            Repo::Canonical(name)
        } else {
            match outside.strip_prefix('@') {
                Some(name) if !name.is_empty() => Repo::Apparent(name),
                _ => MAIN_REPO,
            }
        };
        let (package, name) = if outside.len() < label.len() {
            package_and_name(path)
        } else if label.starts_with('@') {
            ("", label.trim_start_matches('@'))
        } else {
            (own_package, label.trim_start_matches(':'))
        };
        Self {
            name,
            package,
            repo,
        }
    }

    fn may_name(self, wanted: Self) -> bool {
        matches!(self.repo, Repo::Apparent(_))
            && self.name == wanted.name
            && (wanted.repo != MAIN_REPO || self.package == wanted.package)
    }
}

fn package_and_name(path: &str) -> (&str, &str) {
    path.split_once(':')
        .unwrap_or_else(|| (path, path.rsplit('/').next().unwrap_or(path)))
}

#[must_use]
#[inline]
pub fn removal(text: &str, start: usize, end: usize) -> (usize, usize) {
    let mut cut_end = end;
    if from_(text, cut_end).starts_with(',') {
        cut_end += 1;
    }
    let line_start = upto(text, start).rfind('\n').map_or(0, |at| at + 1);
    let line_end = from_(text, cut_end)
        .find('\n')
        .map_or(text.len(), |at| cut_end + at + 1);
    let alone = sub(text, line_start, start).trim().is_empty()
        && sub(text, cut_end, line_end).trim().is_empty();
    if alone {
        return (line_start, line_end);
    }
    let spaces = from_(text, cut_end)
        .chars()
        .take_while(|ch| *ch == ' ')
        .count();
    (start, cut_end + spaces)
}

#[must_use]
#[inline]
pub fn locate_deps_list(text: &str, target: &str) -> Option<(usize, usize)> {
    let text = &uncommented(text);
    let (rule, rule_end) = find_rule(text, target)?;
    if let Some((key, open, _)) = find_list(text, rule, rule_end, "deps") {
        return Some((key, open));
    }
    let line_start = upto(text, rule).rfind('\n').map_or(0, |at| at + 1);
    let line_end = from_(text, rule)
        .find('\n')
        .map_or(text.len(), |at| rule + at);
    Some((line_start, line_end))
}

#[must_use]
#[inline]
pub fn insertion(text: &str, target: &str, label: &str) -> Option<(usize, String)> {
    let text = &uncommented(text);
    let (rule, rule_end) = find_rule(text, target)?;
    let (_, open, close) = find_list(text, rule, rule_end, "deps")?;
    let entries = literals(sub(text, open, close), open);
    if entries
        .iter()
        .any(|&(start, end)| sub(text, start + 1, end - 1) == label)
    {
        return None;
    }
    if !sub(text, open, close).contains('\n') {
        return Some(match entries.last() {
            Some(&(_, end)) => (end, format!(", \"{label}\"")),
            None => (open, format!("\"{label}\"")),
        });
    }
    let indent_of = |at: usize| -> String {
        let line = upto(text, at).rfind('\n').map_or(0, |n| n + 1);
        sub(text, line, at)
            .chars()
            .take_while(|ch| *ch == ' ' || *ch == '\t')
            .collect()
    };
    let Some(&(start, end)) = entries.last() else {
        let line_end = from_(text, open).find('\n').map_or(close, |at| open + at);
        return Some((line_end, format!("\n{}    \"{label}\",", indent_of(close))));
    };
    let indent = indent_of(start);
    let tail = sub(text, end, close);
    if tail.trim_start().starts_with(',') {
        let line_end = tail.find('\n').map_or(close, |at| end + at);
        Some((line_end, format!("\n{indent}\"{label}\",")))
    } else {
        Some((end, format!(",\n{indent}\"{label}\",")))
    }
}

#[must_use]
#[inline]
pub fn canonical_repo(label: &str) -> Option<&str> {
    let rest = label.strip_prefix("@@")?;
    let (repo, _) = rest.split_once("//")?;
    (!repo.is_empty()).then_some(repo)
}

#[must_use]
#[inline]
pub fn short_label(
    package: &str,
    label: &str,
    apparent: Option<&BTreeMap<String, String>>,
) -> Option<String> {
    if let Some(repo) = canonical_repo(label) {
        let name = apparent?.get(repo)?;
        let (_, rest) = label.split_once("//")?;
        return Some(format!("@{name}//{rest}"));
    }
    let rest = label
        .strip_prefix("@@")
        .or_else(|| label.strip_prefix('@'))
        .unwrap_or(label);
    let rest = rest.strip_prefix("//")?;
    let (pkg, name) = package_and_name(rest);
    if pkg == package {
        Some(format!(":{name}"))
    } else {
        Some(format!("//{pkg}:{name}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERDE: &str = "@@+crate+crates//:serde";

    fn serde() -> String {
        format!(
            "@{}//:serde",
            dx_families::hub("cargo")
                .expect("setup.hubs entry cargo")
                .hub
        )
    }

    fn lib_build() -> String {
        [
            "rust_library(\n",
            "    name = \"lib\",\n",
            "    srcs = [\"lib.rs\"],\n",
            "    deps = [\n",
            "        \"//util:used\",\n",
            &format!("        \"{}\",\n", serde()),
            "    ],\n",
            ")\n",
        ]
        .concat()
    }

    fn cut(text: &str, target: &str, dependency: &str) -> Option<String> {
        let (start, end) = locate(text, "p", target, dependency)?;
        let (from, to) = removal(text, start, end);
        let mut fixed = text.to_owned();
        fixed.replace_range(from..to, "");
        Some(fixed)
    }

    #[test]
    fn reads_the_dx_keep_tag_of_one_rule() {
        let text = "lib(\n    name = \"a\",\n    tags = [\"x\", \"dx-keep\"],\n)\nlib(\n    name = \"b\",\n    tags = [\"x\"],\n)\n";
        assert!(has_keep_tag(text, "a"));
        assert!(!has_keep_tag(text, "b"));
        assert!(!has_keep_tag(text, "c"));
    }

    #[test]
    fn edits_the_real_rule_and_not_a_commented_copy() {
        for old in [
            "# java_library(\n#     name = \"lib\",\n#     deps = [\n#         \"//a:a\",\n#     ],\n# )\n",
            "#     name = \"lib\", deps = [\"//a:a\"], tags = [\"dx-keep\"]\n",
        ] {
            let text = format!(
                "{old}java_library(\n    name = \"lib\",\n    # deps = [\"//a:a\"],\n    deps = [\n        \"//a:a\",  # not \"//c:c\" ]\n    ],\n)\n"
            );
            let real = old.len();
            let (start, _) = locate(&text, "p", "lib", "@@//a:a").expect("located");
            assert!(start > real, "{old}");
            let (at, _) = insertion(&text, "lib", "//c:c").expect("inserted");
            assert!(at > start, "{old}");
            let (deps, open) = locate_deps_list(&text, "lib").expect("located");
            assert_eq!(sub(&text, deps, open), "deps = [");
            assert!(deps > real, "{old}");
            assert!(!has_keep_tag(&text, "lib"), "{old}");
        }
        let only = "# lib(name = \"lib\", deps = [\"//a:a\"])\n";
        assert!(locate(only, "p", "lib", "@@//a:a").is_none());
        assert!(insertion(only, "lib", "//c:c").is_none());
    }

    #[test]
    fn skips_attributes_that_end_in_name() {
        let text = concat!(
            "rust_library(\n",
            "    name = \"lib\",\n",
            "    crate_name = \"bin\",\n",
            "    tags = [\"dx-keep\"],\n",
            "    deps = [\"//a:a\"],\n",
            ")\n",
            "rust_binary(\n",
            "    name = \"bin\",\n",
            "    deps = [\"//b:b\"],\n",
            ")\n",
        );
        assert!(!has_keep_tag(text, "bin"));
        assert!(locate(text, "p", "bin", "@@//a:a").is_none());
        let (start, end) = locate(text, "p", "bin", "@@//b:b").expect("located");
        assert_eq!(sub(text, start, end), "\"//b:b\"");
        let (deps, _) = locate_deps_list(text, "bin").expect("located");
        assert!(deps > text.find("rust_binary").expect("second rule"));
        let (at, _) = insertion(text, "bin", "//c:c").expect("inserted");
        assert!(at > deps);
        assert!(locate(text, "p", "missing", "@@//a:a").is_none());
    }

    #[test]
    fn finds_the_entry_and_removes_its_line() {
        let build = lib_build();
        let (start, end) = locate(&build, "p", "lib", SERDE).expect("located");
        assert_eq!(
            build.get(start..end).expect("string slice within bounds"),
            format!("\"{}\"", serde())
        );
        let fixed = cut(&build, "lib", SERDE).expect("cut");
        assert!(!fixed.contains("serde"));
        assert!(fixed.contains("\"//util:used\",\n    ],"));
    }

    #[test]
    fn removes_an_inline_entry_with_its_comma() {
        let build = "rust_library(name = \"lib\", deps = [\"//a:a\", \"//b:b\"])\n";
        assert_eq!(
            cut(build, "lib", "@@//a:a").expect("cut"),
            "rust_library(name = \"lib\", deps = [\"//b:b\"])\n"
        );
    }

    #[test]
    fn leaves_proc_macro_deps_alone() {
        let build = "rust_library(name = \"lib\", proc_macro_deps = [\"//a:a\"])\n";
        assert!(locate(build, "p", "lib", "@@//a:a").is_none());
    }

    #[test]
    fn matches_a_full_label_and_not_a_short_one() {
        let build = concat!(
            "java_library(\n",
            "    name = \"user\",\n",
            "    deps = [\n",
            "        \":kept_helper\",\n",
            "        \"//core/quality/testdata/jvm_owned:dropped_helper\",\n",
            "    ],\n",
            ")\n",
        );
        let dropped = "@@//core/quality/testdata/jvm_owned:dropped_helper";
        let (start, end) = locate(build, "p", "user", dropped).expect("located");
        assert_eq!(
            build.get(start..end).expect("string slice within bounds"),
            "\"//core/quality/testdata/jvm_owned:dropped_helper\""
        );
        let fixed = cut(build, "user", dropped).expect("cut");
        assert!(!fixed.contains("dropped_helper"));
        assert!(fixed.contains(":kept_helper"));
    }

    #[test]
    fn tells_entries_with_the_same_target_name_apart() {
        for (attrs, dependency, want) in [
            (
                r#"deps = ["//a:util", "//b:util"]"#,
                "@@//b:util",
                Some("//b:util"),
            ),
            (
                r#"deps = ["//a:util", "//b:util"]"#,
                "//a:util",
                Some("//a:util"),
            ),
            (
                r#"deps = ["//a:util", ":util"]"#,
                "@@//p:util",
                Some(":util"),
            ),
            (r#"deps = ["//a:util", "util"]"#, "@@//p:util", Some("util")),
            (
                r#"deps = ["@//a:util", "//b/util"]"#,
                "@@//b/util:util",
                Some("//b/util"),
            ),
            (
                r#"deps = ["//a:util", "@//b:util"]"#,
                "@@//b:util",
                Some("@//b:util"),
            ),
            (
                r#"deps = ["//a:util", "@@//b:util"]"#,
                "@@//b:util",
                Some("@@//b:util"),
            ),
            (
                r#"deps = ["//a:util", "@me//b:util"]"#,
                "@@//b:util",
                Some("@me//b:util"),
            ),
            (
                r#"deps = ["//a:util", "@x//:util"]"#,
                "@@x+//:util",
                Some("@x//:util"),
            ),
            (
                r#"deps = ["//a:util", "@util"]"#,
                "@@util+//:util",
                Some("@util"),
            ),
            (
                r#"deps = ["@@x+//:util", "@y//:util"]"#,
                "@@x+//:util",
                Some("@@x+//:util"),
            ),
            (r#"deps = ["//a:util", "//:alias"]"#, "@@//b:util", None),
            (r#"deps = ["@x//:util", "//:alias"]"#, "@@//b:util", None),
            (r#"deps = ["@x//:util", "@y//:util"]"#, "@@y+//:util", None),
            (
                r#"deps = ["//a:util"], proc_macro_deps = ["//b:util"]"#,
                "@@//b:util",
                None,
            ),
            (
                r#"deps = ["@x//:util"], proc_macro_deps = ["@y//:util"]"#,
                "@@y+//:util",
                None,
            ),
        ] {
            let text = format!("lib(\n    name = \"lib\",\n    {attrs},\n)\n");
            let found = locate(&text, "p", "lib", dependency)
                .map(|(start, end)| sub(&text, start + 1, end - 1));
            assert_eq!(found, want, "{dependency} in {attrs}");
        }
    }

    fn insert(text: &str, target: &str, label: &str) -> Option<String> {
        let (at, add) = insertion(text, target, label)?;
        let mut fixed = text.to_owned();
        fixed.insert_str(at, &add);
        Some(fixed)
    }

    #[test]
    fn inserts_into_a_multi_line_list() {
        let fixed = insert(&lib_build(), "lib", "//q:needed").expect("inserted");
        assert!(fixed.contains(&format!(
            "\"{}\",\n        \"//q:needed\",\n    ],",
            serde()
        )));
    }

    #[test]
    fn inserts_into_an_inline_list() {
        let build = "rust_library(name = \"lib\", deps = [\"//a:a\"])\n";
        assert_eq!(
            insert(build, "lib", "//b:b").expect("inserted"),
            "rust_library(name = \"lib\", deps = [\"//a:a\", \"//b:b\"])\n"
        );
        let empty = "rust_library(name = \"lib\", deps = [])\n";
        assert_eq!(
            insert(empty, "lib", "//b:b").expect("inserted"),
            "rust_library(name = \"lib\", deps = [\"//b:b\"])\n"
        );
    }

    #[test]
    fn does_not_insert_without_deps_or_a_second_time() {
        let build = "rust_library(name = \"lib\")\n";
        assert!(insert(build, "lib", "//b:b").is_none());
        assert!(insert(&lib_build(), "lib", "//util:used").is_none());
    }

    #[test]
    fn locates_the_deps_key_else_the_name_line() {
        let full = lib_build();
        let (start, end) = locate_deps_list(&full, "lib").expect("located");
        assert_eq!(
            full.get(start..end).expect("string slice within bounds"),
            "deps = ["
        );
        let build = "rust_library(\n    name = \"lib\",\n)\n";
        let (first, last) = locate_deps_list(build, "lib").expect("located");
        assert_eq!(
            build.get(first..last).expect("string slice within bounds"),
            "    name = \"lib\","
        );
    }

    #[test]
    fn shortens_main_repo_labels() {
        assert_eq!(short_label("p", "//p:a", None).as_deref(), Some(":a"));
        assert_eq!(short_label("p", "@//p:a", None).as_deref(), Some(":a"));
        assert_eq!(short_label("p", "@@//q:a", None).as_deref(), Some("//q:a"));
        assert_eq!(short_label("p", "@@x//:y", None), None);
        assert_eq!(short_label("p", "@x//:y", None), None);
        let hub = &dx_families::hub("maven")
            .expect("setup.hubs entry maven")
            .hub;
        let canonical = format!("+maven+{hub}");
        let apparent = BTreeMap::from([(canonical.clone(), hub.clone())]);
        assert_eq!(
            short_label("p", &format!("@@{canonical}//:guava"), Some(&apparent)),
            Some(format!("@{hub}//:guava"))
        );
        assert_eq!(short_label("p", "@@+other//:x", Some(&apparent)), None);
    }
}
