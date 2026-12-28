use alloc::collections::{BTreeMap, BTreeSet};
use core::ops::Range;

use crate::cabal_fields::{Item, Items, field, is_name, lines};
use crate::{Error, checked, version_range};

const DEPENDS: &str = "build-depends";

const MODULES: &str = "exposed-modules";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Package {
    pub depends: Vec<Depend>,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Depend {
    pub bound: Range<usize>,
    pub constraint: String,
    pub dev: bool,
    pub field: usize,
    pub item: Range<usize>,
    pub name: String,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Stanza {
    Dev,
    #[default]
    Library,
    Other,
}

struct Field<'text> {
    at: usize,
    items: Items<'text>,
    stanza: Stanza,
}

#[inline]
pub fn package(text: &str) -> Result<Package, Error> {
    let body = checked(text)?;
    let skipped = text.len().saturating_sub(body.len());
    let mut depends = Vec::new();
    for field in &fields(body, DEPENDS) {
        for item in field.items.iter() {
            depends.push(depend(item, skipped, field).ok_or_else(|| item.unreadable(DEPENDS))?);
        }
    }
    let name = top_level(body, "name").unwrap_or_default();
    Ok(Package {
        depends,
        name: name.to_owned(),
    })
}

#[inline]
#[must_use]
pub fn project_packages(project: &str) -> Vec<&str> {
    let mut packages = Vec::new();
    let mut inside = false;
    for line in project.lines() {
        let text = line.trim_start();
        if text.is_empty() || text.starts_with("--") {
            continue;
        }
        let values = if line.starts_with([' ', '\t']) {
            line
        } else {
            let field = line.strip_prefix("packages:");
            inside = field.is_some();
            field.unwrap_or_default()
        };
        if inside {
            packages.extend(
                values
                    .split(|ch: char| ch == ',' || ch.is_whitespace())
                    .filter(|package| !package.is_empty()),
            );
        }
    }
    packages
}

#[inline]
pub fn spec_version(text: &str) -> Result<Option<u64>, Error> {
    Ok(
        top_level(checked(text)?, "cabal-version").and_then(|version| {
            version
                .trim_start_matches(|ch: char| !ch.is_ascii_digit())
                .split(|ch: char| !ch.is_ascii_digit())
                .next()?
                .parse()
                .ok()
        }),
    )
}

#[inline]
pub fn version(text: &str) -> Result<Vec<u64>, Error> {
    top_level(checked(text)?, "version")
        .and_then(|version| version.split('.').map(|part| part.parse().ok()).collect())
        .ok_or_else(|| Error::new("no version field with a number such as 1.2.3"))
}

fn top_level<'text>(body: &'text str, name: &str) -> Option<&'text str> {
    lines(body)
        .filter(|line| line.indent == 0)
        .filter_map(|line| field(line.code, name))
        .last()
        .map(str::trim)
}

#[inline]
pub fn exposed_modules(text: &str) -> Result<BTreeSet<String>, Error> {
    let mut modules = BTreeSet::new();
    for field in fields(checked(text)?, MODULES) {
        if field.stanza != Stanza::Library {
            continue;
        }
        for item in field.items.iter() {
            for module in item.text().split_whitespace() {
                if !module.split('.').all(is_module_part) {
                    return Err(item.unreadable(MODULES));
                }
                let _new = modules.insert(module.to_owned());
            }
        }
    }
    Ok(modules)
}

#[inline]
pub fn flag_defaults(text: &str) -> Result<BTreeMap<String, bool>, Error> {
    let mut flags = BTreeMap::new();
    let mut within: Option<String> = None;
    for line in lines(checked(text)?).filter(|line| !line.code.is_empty()) {
        if line.indent == 0 && stanza(line.code).is_some() {
            within = flag_name(line.code);
            if let Some(name) = &within {
                let _new = flags.insert(name.clone(), true);
            }
        }
        if let Some(name) = &within
            && let Some(value) = field(line.code, "default")
        {
            let word = value.trim_matches(|ch: char| ch.is_whitespace() || ch == '}');
            let _default = flags.insert(name.clone(), !word.eq_ignore_ascii_case("false"));
        }
    }
    Ok(flags)
}

fn flag_name(code: &str) -> Option<String> {
    let mut words = code.split('{').next()?.split_whitespace();
    let kind = words.next()?;
    let name = words.next()?;
    kind.eq_ignore_ascii_case("flag")
        .then(|| name.to_lowercase())
}

fn is_module_part(text: &str) -> bool {
    text.starts_with(char::is_uppercase)
        && text
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '\''))
}

fn stanza(code: &str) -> Option<Stanza> {
    let head = code.split('{').next().unwrap_or_default();
    if head.contains(':') {
        return None;
    }
    let mut words = head.split_whitespace();
    let kind = words.next()?;
    let is_kind = |name: &str| kind.eq_ignore_ascii_case(name);
    Some(if is_kind("test-suite") || is_kind("benchmark") {
        Stanza::Dev
    } else if is_kind("library") && words.next().is_none() {
        Stanza::Library
    } else {
        Stanza::Other
    })
}

fn fields<'text>(body: &'text str, name: &str) -> Vec<Field<'text>> {
    let mut within = Stanza::default();
    let mut open = None;
    let mut fields: Vec<Field<'_>> = Vec::new();
    for line in lines(body).filter(|line| !line.code.is_empty()) {
        if open.is_some_and(|indent| line.indent > indent) {
            if let Some(last) = fields.last_mut() {
                last.items.extend(&line, line.code);
            }
            continue;
        }
        open = None;
        if line.indent == 0 {
            within = stanza(line.code).unwrap_or(within);
        }
        if let Some(value) = field(line.code, name) {
            open = Some(line.indent);
            let mut items = Items::default();
            items.extend(&line, value);
            let head = line.code.strip_suffix(value).unwrap_or_default();
            let key = head.rfind('{').map_or(head, |brace| {
                head.get(brace.saturating_add(1)..).unwrap_or_default()
            });
            let start = head.len().saturating_sub(key.trim_start().len());
            fields.push(Field {
                at: line.offset.saturating_add(start),
                items,
                stanza: within,
            });
        }
    }
    fields
}

fn depend(item: &Item<'_>, skipped: usize, field: &Field<'_>) -> Option<Depend> {
    let text = item.text();
    let (name, rest) = split_name(&text);
    let bound = match rest.strip_prefix(':') {
        Some(libraries) => after_libraries(libraries)?,
        None => rest,
    };
    let constraint = bound.trim_start();
    if !is_name(name) || !(constraint.is_empty() || version_range::exact(constraint).is_some()) {
        return None;
    }
    let start = item.offset(text.len().saturating_sub(constraint.len()));
    let end = item.end().saturating_add(skipped);
    Some(Depend {
        bound: start.saturating_add(skipped)..end,
        constraint: constraint.to_owned(),
        dev: field.stanza == Stanza::Dev,
        field: field.at.saturating_add(skipped),
        item: item.offset(0).saturating_add(skipped)..end,
        name: name.to_owned(),
    })
}

fn split_name(text: &str) -> (&str, &str) {
    let end = text
        .find(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_')))
        .unwrap_or(text.len());
    text.split_at_checked(end).unwrap_or((text, ""))
}

fn after_libraries(text: &str) -> Option<&str> {
    if let Some(list) = text.strip_prefix('{') {
        let (names, rest) = list.split_once('}')?;
        return names
            .split(',')
            .all(|name| is_name(name.trim()))
            .then_some(rest);
    }
    let (name, rest) = split_name(text);
    is_name(name).then_some(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    type Entry = (&'static str, &'static str, bool);

    #[test]
    fn build_depends_are_read_with_their_bounds() {
        let cases: &[(&str, &[Entry])] = &[
            ("name: x\n", &[]),
            (
                "library\n  build-depends: base, safe ==0.3.21, split ==0.2.5\n  -- note, ignored\n  default-language: Haskell2010\n",
                &[
                    ("base", "", false),
                    ("safe", "==0.3.21", false),
                    ("split", "==0.2.5", false),
                ],
            ),
            (
                "library\n  build-depends:\n      base >=4 && <5\n    , aeson ^>=2.2 -- json, fast\n-- text\n\n    , text\nexecutable x\n  build-depends: containers ==0.6.*\n",
                &[
                    ("base", ">=4 && <5", false),
                    ("aeson", "^>=2.2", false),
                    ("text", "", false),
                    ("containers", "==0.6.*", false),
                ],
            ),
            (
                "\u{feff}library\r\n  Build-Depends : base>=4\r\n",
                &[("base", ">=4", false)],
            ),
            (
                "library\n  build-depends: base\n    >=4\n    && <5, text\n",
                &[("base", ">=4 && <5", false), ("text", "", false)],
            ),
            (
                "library\n  build-depends: foo:bar ^>=1, my-pkg:{a, b} >=2, network ^>= { 2.6, 2.7 }, old -any\n",
                &[
                    ("foo", "^>=1", false),
                    ("my-pkg", ">=2", false),
                    ("network", "^>= { 2.6, 2.7 }", false),
                    ("old", "-any", false),
                ],
            ),
            (
                "library {\n  if flag(x) {\n    build-depends: a >=1 }\n}\n",
                &[("a", ">=1", false)],
            ),
            (
                "library { build-depends: a >=1, b }\n",
                &[("a", ">=1", false), ("b", "", false)],
            ),
            (
                "Test-Suite spec\n  build-depends: hspec\nbenchmark b\n  build-depends: gauge\nlibrary\n  build-depends: base\n",
                &[
                    ("hspec", "", true),
                    ("gauge", "", true),
                    ("base", "", false),
                ],
            ),
        ];
        for &(text, want) in cases {
            let found = package(text).expect(text).depends;
            let listed: Vec<_> = found
                .iter()
                .map(|item| (item.name.as_str(), item.constraint.as_str(), item.dev))
                .collect();
            assert_eq!(listed, want, "{text}");
            for item in &found {
                let bound: Vec<_> = text[item.bound.clone()].split_whitespace().collect();
                assert_eq!(bound.join(" "), item.constraint, "{text}");
                assert!(text[item.item.clone()].starts_with(&item.name), "{text}");
                let field = &text[item.field..];
                assert!(field.to_ascii_lowercase().starts_with(DEPENDS), "{field}");
            }
        }
    }

    #[test]
    fn the_package_is_named_by_its_top_level_field() {
        let text = "Name:   hello\nlibrary\n  name: other\n";
        assert_eq!(package(text).expect(text).name, "hello");
    }

    #[test]
    fn the_version_is_the_numbers_of_its_top_level_field() {
        for (text, want) in [
            ("name: x\nVersion:  1.20.3 -- new\n", Some(vec![1, 20, 3])),
            ("version: 2\nflag f\n  version: 9\n", Some(vec![2])),
            ("name: x\n", None),
            ("version: 1.x\n", None),
        ] {
            assert_eq!(version(text).ok(), want, "{text}");
        }
    }

    #[test]
    fn the_exposed_modules_are_those_of_the_main_library() {
        let cases: &[(&str, &[&str])] = &[
            ("name: x\nexecutable y\n  main-is: Main.hs\n", &[]),
            (
                "library\n  Exposed-Modules : Data.B, Data.A\n    Data.C -- text\n  other-modules: Data.D\n",
                &["Data.A", "Data.B", "Data.C"],
            ),
            (
                "library\n  exposed-modules:\n      A\n    , B'\n\n  if os(windows)\n    exposed-modules: C.D_1\n  else\n    exposed-modules: E\n",
                &["A", "B'", "C.D_1", "E"],
            ),
            (
                "library {\n  exposed-modules: A\n    B }\nlibrary inner {\n  exposed-modules: C }\n",
                &["A", "B"],
            ),
            (
                "library inner\n  exposed-modules: Inner\ntest-suite t\n  exposed-modules: Test\nlibrary\n  exposed-modules: Outer\n",
                &["Outer"],
            ),
            (
                "name: old\nexposed-modules: Old.A, Old.B\nbuild-depends: base\n",
                &["Old.A", "Old.B"],
            ),
        ];
        for &(text, want) in cases {
            let found = exposed_modules(text).expect(text);
            assert_eq!(found.iter().collect::<Vec<_>>(), want, "{text}");
        }
        let error = exposed_modules("library\n  exposed-modules: A, b\n").expect_err("lower case");
        assert_eq!(
            error.to_string(),
            "cannot read the exposed-modules entry \"b\" on line 2"
        );
        assert_eq!(error.line(), Some(2));
    }

    #[test]
    fn a_project_lists_its_packages() {
        for (project, want) in [
            ("index-state: 2026-10-01T00:00:00Z\n", [].as_slice()),
            ("packages: hs\n", &["hs"]),
            (
                "packages: a, b/*.cabal\n  -- c\n\n  https://example.com/d-1.tar.gz\ntests: True\n  e\n",
                &["a", "b/*.cabal", "https://example.com/d-1.tar.gz"],
            ),
        ] {
            assert_eq!(project_packages(project), want, "{project}");
        }
    }

    #[test]
    fn an_entry_that_cannot_be_read_is_an_error() {
        for (text, message, line) in [
            (
                "library\n  build-depends: base,\n    text 2.0\n",
                "cannot read the build-depends entry \"text 2.0\"",
                Some(3),
            ),
            (
                "library\n  build-depends: a:{b\n",
                "cannot read the build-depends entry \"a:{b\"",
                Some(2),
            ),
            (
                "library\n  build-depends: >=1\n",
                "cannot read the build-depends entry \">=1\"",
                Some(2),
            ),
            (
                "library\n  build-depends:\n    network ^>= { 2.6, text >=1\n",
                "cannot read the build-depends entry \"network ^>= { 2.6, text >=1\"",
                Some(3),
            ),
            (
                "library\n  build-depends: a (>=1\n",
                "cannot read the build-depends entry \"a (>=1\"",
                Some(2),
            ),
            ("<<<<<<< HEAD\n", "merge conflict marker on line 1", None),
        ] {
            let error = package(text).expect_err(text);
            assert!(error.to_string().starts_with(message), "{text}: {error}");
            assert_eq!(error.line(), line, "{text}");
        }
    }
}
