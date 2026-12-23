use crate::cabal_fields::{Item, Items, field, is_name, lines};
use crate::{Error, Pin, checked, is_version};

const CONSTRAINTS: &str = "constraints";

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
        self.value
            .split("||")
            .map(|part| {
                part.trim()
                    .strip_prefix("==")
                    .map(str::trim)
                    .filter(|version| is_version(version))
            })
            .collect::<Option<_>>()
            .unwrap_or_default()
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
            fields.push(items);
            open = true;
            continue;
        }
        if open && (line.code.is_empty() || line.indent > 0) {
            if let Some(items) = fields.last_mut() {
                items.extend(&line, line.code);
            }
            continue;
        }
        if line.indent == 0 && line.code.starts_with(|ch: char| !ch.is_ascii_alphabetic()) {
            return Err(Error {
                line: Some(line.number),
                message: format!("cannot read the line {:?}", line.code),
            });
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
            .push(constraint(item).ok_or_else(|| item.unreadable(CONSTRAINTS))?);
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

fn constraint(item: &Item<'_>) -> Option<Constraint> {
    let text = item.text();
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
    if value.starts_with(['<', '>', '=', '^', '(']) {
        return value.contains(|ch: char| ch.is_ascii_digit())
            && value.chars().all(|ch| {
                ch.is_ascii_digit()
                    || ch.is_whitespace()
                    || matches!(
                        ch,
                        '.' | ',' | '*' | '<' | '>' | '=' | '^' | '&' | '|' | '(' | ')' | '{' | '}'
                    )
            });
    }
    matches!(value, "installed" | "source" | "test" | "bench")
        || value.starts_with(['+', '-'])
            && value
                .split_whitespace()
                .all(|flag| flag.len() > 1 && flag.starts_with(['+', '-']))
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
