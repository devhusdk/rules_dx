use core::ops::Range;

use crate::cabal_fields::{Item, Items, field, is_name, lines};
use crate::{Error, checked, version_range};

const DEPENDS: &str = "build-depends";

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

struct Field<'text> {
    at: usize,
    dev: bool,
    items: Items<'text>,
}

#[inline]
pub fn package(text: &str) -> Result<Package, Error> {
    let body = checked(text)?;
    let skipped = text.len().saturating_sub(body.len());
    let mut name = String::new();
    let mut dev = false;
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
            if let Some(value) = field(line.code, "name") {
                value.trim().clone_into(&mut name);
            }
            let stanza = line.code.split_whitespace().next().unwrap_or_default();
            dev = ["test-suite", "benchmark"]
                .iter()
                .any(|kind| stanza.eq_ignore_ascii_case(kind));
        }
        if let Some(value) = field(line.code, DEPENDS) {
            open = Some(line.indent);
            let mut items = Items::default();
            items.extend(&line, value);
            let head = line.code.strip_suffix(value).unwrap_or_default();
            let key = head.rfind('{').map_or(head, |brace| {
                head.get(brace.saturating_add(1)..).unwrap_or_default()
            });
            let start = head.len().saturating_sub(key.trim_start().len());
            fields.push(Field {
                at: line.offset.saturating_add(start).saturating_add(skipped),
                dev,
                items,
            });
        }
    }
    let mut depends = Vec::new();
    for field in &fields {
        for item in field.items.iter() {
            depends.push(depend(item, skipped, field).ok_or_else(|| item.unreadable(DEPENDS))?);
        }
    }
    Ok(Package { depends, name })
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
        dev: field.dev,
        field: field.at,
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
