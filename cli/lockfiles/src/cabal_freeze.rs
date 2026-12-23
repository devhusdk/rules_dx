use crate::cabal_fields::{Items, Line, field, is_name, lines};
use crate::{Error, Pin, checked, version_range};

const CONSTRAINTS: &str = "constraints";

const SECTIONS: [&str; 9] = [
    "elif",
    "else",
    "if",
    "package",
    "program-locations",
    "program-options",
    "remote-repository-cache",
    "repository",
    "source-repository-package",
];

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Freeze {
    pub after: String,
    pub before: String,
    pub constraints: Vec<Constraint>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Constraint {
    pub name: String,
    pub scope: String,
    pub value: String,
}

impl Constraint {
    #[inline]
    #[must_use]
    pub fn versions(&self) -> Vec<&str> {
        version_range::exact(&self.value).unwrap_or_default()
    }
}

#[inline]
pub fn freeze(text: &str) -> Result<Freeze, Error> {
    let mut found = Freeze::default();
    let mut fields: Vec<Items<'_>> = Vec::new();
    let mut open = false;
    for line in lines(checked(text)?) {
        let value = (line.indent == 0)
            .then(|| field(line.code, CONSTRAINTS))
            .flatten();
        if let Some(first) = value {
            let mut items = Items::default();
            items.extend(&line, first);
            if items.closes_unopened_brace() {
                return Err(Error::unreadable("line", line.code, line.number));
            }
            fields.push(items);
            open = true;
            continue;
        }
        if open && (line.code.is_empty() || line.indent > 0) {
            if let Some(items) = fields.last_mut() {
                items.extend(&line, line.code);
                if items.closes_unopened_brace() {
                    return Err(Error::unreadable("line", line.code, line.number));
                }
            }
            continue;
        }
        if !is_other(&line) {
            return Err(Error::unreadable("line", line.code, line.number));
        }
        open = false;
        if fields.is_empty() {
            found.before.push_str(line.raw);
        } else {
            found.after.push_str(line.raw);
        }
    }
    for item in fields.iter().flat_map(Items::iter) {
        found
            .constraints
            .push(constraint(&item.text()).ok_or_else(|| item.unreadable(CONSTRAINTS))?);
    }
    Ok(found)
}

#[inline]
pub fn pins(text: &str) -> Result<Vec<Pin>, Error> {
    let found = freeze(text)?;
    if found.constraints.is_empty() {
        return Err(Error::new("missing constraints"));
    }
    Ok(found
        .constraints
        .iter()
        .flat_map(|item| {
            item.versions().into_iter().map(|version| Pin {
                name: item.name.clone(),
                version: version.to_owned(),
            })
        })
        .collect())
}

fn constraint(text: &str) -> Option<Constraint> {
    let end = text
        .find(|ch: char| ch.is_whitespace() || matches!(ch, '<' | '>' | '=' | '^' | '(' | '+'))?;
    let (target, rest) = text.split_at_checked(end)?;
    let name = target.rsplit(['.', ':']).next()?;
    let scope = target.strip_suffix(name)?;
    let value = rest.trim_start();
    (is_name(name) && is_property(value)).then(|| Constraint {
        name: name.to_owned(),
        scope: scope.to_owned(),
        value: value.to_owned(),
    })
}

fn is_property(value: &str) -> bool {
    matches!(value, "installed" | "source" | "test" | "bench")
        || version_range::exact(value).is_some()
        || value.starts_with(['+', '-'])
            && value
                .split_whitespace()
                .all(|flag| flag.len() > 1 && flag.starts_with(['+', '-']))
}

fn is_other(line: &Line<'_>) -> bool {
    let code = line.code;
    if line.indent > 0 {
        return field(code, CONSTRAINTS).is_none();
    }
    let word = code.split_whitespace().next().unwrap_or_default();
    code.is_empty()
        || SECTIONS
            .iter()
            .any(|section| word.eq_ignore_ascii_case(section))
        || code
            .split_once(':')
            .is_some_and(|(key, _)| is_name(key.trim_end()))
            && constraint(code).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_freeze_lists_every_locked_version() {
        let cases: &[(&str, &[(&str, &str)])] = &[
            (
                "active-repositories: hackage.haskell.org:merge\nconstraints: any.base ==4.20.2.0,\n             any.safe ==0.3.21,\n             any.split ==0.2.5\nindex-state: hackage.haskell.org 2026-09-30T23:43:34Z\n",
                &[("base", "4.20.2.0"), ("safe", "0.3.21"), ("split", "0.2.5")],
            ),
            (
                "constraints: any.aeson ==2.2.3.0,\n             aeson +ordered-keymap,\n             any.foo -bar +baz,\n             any.ghc installed,\n             any.old >=1 && <2,\n             any.text ==2.1.2\n",
                &[("aeson", "2.2.3.0"), ("text", "2.1.2")],
            ),
            (
                "constraints: base ==4.1,\n  foo:setup.Cabal==3.0,\n  setup.happy == 2.0\n",
                &[("base", "4.1"), ("Cabal", "3.0"), ("happy", "2.0")],
            ),
            (
                "constraints: any.a ==1.0 || ==1.1\n",
                &[("a", "1.0"), ("a", "1.1")],
            ),
            (
                "constraints: any.a =={1.0, 1.1},\n  any.b ==2\npackage b\n  flags: +x\n",
                &[("a", "1.0"), ("a", "1.1"), ("b", "2")],
            ),
            (
                "\u{feff}Constraints:\r\n  any.a ==1,\r\n  -- any.old ==1,\r\n-- any.older ==1,\r\n\r\n  any.b\r\n    ==2 -- pinned\r\nindex-state: x\r\nconstraints: any.c ==3\r\n",
                &[("a", "1"), ("b", "2"), ("c", "3")],
            ),
            ("constraints: any.ghc installed\n", &[]),
        ];
        for &(text, want) in cases {
            let found = pins(text).expect(text);
            let listed: Vec<_> = found
                .iter()
                .map(|pin| (pin.name.as_str(), pin.version.as_str()))
                .collect();
            assert_eq!(listed, want, "{text}");
        }
    }

    #[test]
    fn a_freeze_keeps_scopes_flags_and_the_other_fields() {
        let constraint = |scope: &str, name: &str, value: &str| Constraint {
            name: name.to_owned(),
            scope: scope.to_owned(),
            value: value.to_owned(),
        };
        assert_eq!(
            freeze("a: 1\nconstraints: any.x ==1,\n  x -f +g\nindex-state: y\n"),
            Ok(Freeze {
                after: "index-state: y\n".to_owned(),
                before: "a: 1\n".to_owned(),
                constraints: vec![constraint("any.", "x", "==1"), constraint("", "x", "-f +g")],
            })
        );
    }

    #[test]
    fn a_freeze_that_cannot_be_read_is_an_error() {
        for (text, message, line) in [
            ("", "missing constraints", None),
            ("index-state: x\n", "missing constraints", None),
            (
                "{\"packages\": []}",
                "cannot read the line \"{\\\"packages\\\": []}\"",
                Some(1),
            ),
            (
                "constraints: any.a ==1\n  any.b ==2\n",
                "cannot read the constraints entry \"any.a ==1 any.b ==2\"",
                Some(1),
            ),
            (
                "constraints: any.a ==1,\n  any.b\n",
                "cannot read the constraints entry \"any.b\"",
                Some(2),
            ),
            (
                "constraints: any.a ==\n",
                "cannot read the constraints entry \"any.a ==\"",
                Some(1),
            ),
            (
                "constraints: any.a ==1.0)\n",
                "cannot read the constraints entry \"any.a ==1.0)\"",
                Some(1),
            ),
            (
                "constraints: any.z ==1,\n  any.a ==1.0 ==1.1\n",
                "cannot read the constraints entry \"any.a ==1.0 ==1.1\"",
                Some(2),
            ),
            (
                "constraints: any.a ==1 }, any.b ==2\n",
                "cannot read the line \"constraints: any.a ==1 }, any.b ==2\"",
                Some(1),
            ),
            (
                "constraints: any.a ==1,\nany.b ==2\n",
                "cannot read the line \"any.b ==2\"",
                Some(2),
            ),
            (
                "constraints: any.a ==1,\nb installed\n",
                "cannot read the line \"b installed\"",
                Some(2),
            ),
            (
                "constraints: any.a ==1,\nb:setup.c ==2\n",
                "cannot read the line \"b:setup.c ==2\"",
                Some(2),
            ),
            (
                "constraints: any.a ==1\nif os(linux)\n  constraints: any.b ==2\n",
                "cannot read the line \"constraints: any.b ==2\"",
                Some(3),
            ),
            (
                "constraints: any.a ==1,\n=======\n  any.b ==2\n",
                "cannot read the line \"=======\"",
                Some(2),
            ),
        ] {
            let error = pins(text).expect_err(text);
            assert!(error.to_string().starts_with(message), "{text}: {error}");
            assert_eq!(error.line(), line, "{text}");
        }
    }
}
