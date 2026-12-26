use nodejs_semver::{Range, Version};
use serde_json::Value as Json;
use yaml_serde::Mapping;

use super::{section, text_key};
use crate::Error;

const OMITTED: &str = "-";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Omissions {
    ignored_optional: Vec<String>,
    overrides: Vec<Override>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Override {
    parent: Option<Selector>,
    target: Selector,
    value: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Selector {
    name: String,
    range: String,
}

impl Selector {
    fn parse(text: &str) -> Self {
        let at = text.char_indices().skip(1).find(|&(_, ch)| ch == '@');
        let (name, range) = at
            .and_then(|(at, _)| text.split_at_checked(at))
            .map_or((text, ""), |(name, rest)| {
                (name, rest.strip_prefix('@').unwrap_or_default())
            });
        Self {
            name: name.to_owned(),
            range: range.to_owned(),
        }
    }

    fn is_project(&self, manifest: &Json) -> bool {
        let field = |name| manifest.get(name).and_then(Json::as_str);
        field("name") == Some(&self.name)
            && (self.range.is_empty()
                || field("version").is_some_and(|version| satisfies(version, &self.range)))
    }
}

impl Omissions {
    pub(super) fn read(&mut self, root: &Mapping) -> Result<(), Error> {
        for (key, value) in section(root, "overrides", "overrides")?
            .into_iter()
            .flatten()
        {
            let selector = text_key(key, "overrides")?;
            let text = value
                .as_str()
                .ok_or_else(|| Error::new(format!("overrides.{selector} must be a string")))?;
            let (parent, target) = split_parent(selector)
                .map_or((None, selector), |(parent, target)| (Some(parent), target));
            self.overrides.push(Override {
                parent: parent.map(Selector::parse),
                target: Selector::parse(target),
                value: text.to_owned(),
            });
        }
        let field = "ignoredOptionalDependencies";
        let Some(value) = root.get(field).filter(|value| !value.is_null()) else {
            return Ok(());
        };
        let patterns = value
            .as_sequence()
            .ok_or_else(|| Error::new(format!("{field} must be a list")))?;
        for pattern in patterns {
            let text = pattern
                .as_str()
                .ok_or_else(|| Error::new(format!("{field} has a non-string pattern")))?;
            self.ignored_optional.push(text.to_owned());
        }
        Ok(())
    }

    #[inline]
    #[must_use]
    pub fn cover(&self, manifest: &Json, name: &str) -> bool {
        let spec = |field| manifest.get(field)?.get(name)?.as_str();
        let optional = spec("optionalDependencies");
        let dev = spec("devDependencies");
        let Some(declared) = spec("dependencies").or(optional).or(dev) else {
            return false;
        };
        self.override_of(manifest, name, declared) == Some(OMITTED)
            || (optional.is_some() && dev.is_none() && self.ignores(name))
    }

    fn override_of(&self, manifest: &Json, name: &str, spec: &str) -> Option<&str> {
        let applying = |with_parent: bool| {
            self.overrides
                .iter()
                .filter(move |entry| {
                    entry.parent.is_some() == with_parent
                        && entry.target.name == name
                        && overlaps(&entry.target.range, spec)
                        && entry
                            .parent
                            .as_ref()
                            .is_none_or(|parent| parent.is_project(manifest))
                })
                // Why: of two overrides that fit, pnpm takes the later one when their ranges overlap.
                .reduce(|best, next| {
                    if overlaps(&next.target.range, &best.target.range) {
                        next
                    } else {
                        best
                    }
                })
        };
        applying(true)
            .or_else(|| applying(false))
            .map(|entry| entry.value.as_str())
    }

    // Why: pnpm sorts these patterns in the lock, so a name that both kinds match counts as kept.
    fn ignores(&self, name: &str) -> bool {
        let (kept, ignored): (Vec<&str>, Vec<&str>) = self
            .ignored_optional
            .iter()
            .map(String::as_str)
            .partition(|pattern| pattern.starts_with('!'));
        let is_kept = kept
            .iter()
            .filter_map(|pattern| pattern.strip_prefix('!'))
            .any(|pattern| matches(pattern, name));
        let is_ignored = if ignored.is_empty() {
            !kept.is_empty()
        } else {
            ignored.iter().any(|pattern| matches(pattern, name))
        };
        is_ignored && !is_kept
    }
}

fn split_parent(selector: &str) -> Option<(&str, &str)> {
    selector.match_indices('>').find_map(|(at, _)| {
        let (parent, rest) = selector.split_at_checked(at)?;
        let is_range = parent.is_empty() || parent.ends_with([' ', '|', '@']);
        (!is_range).then_some((parent, rest.strip_prefix('>')?))
    })
}

fn overlaps(range: &str, spec: &str) -> bool {
    range.is_empty()
        || range == spec
        || Range::parse(range)
            .and_then(|left| Ok(left.allows_any(&Range::parse(spec)?)))
            .unwrap_or(false)
}

fn satisfies(version: &str, range: &str) -> bool {
    Version::parse(version)
        .and_then(|parsed| Ok(Range::parse(range)?.satisfies(&parsed)))
        .unwrap_or(false)
}

fn matches(pattern: &str, name: &str) -> bool {
    pattern
        .split_once('*')
        .map_or(pattern == name, |(head, tail)| {
            name.strip_prefix(head).is_some_and(|rest| {
                rest.char_indices()
                    .map(|(at, _)| at)
                    .chain([rest.len()])
                    .filter_map(|at| rest.get(at..))
                    .any(|left| matches(tail, left))
            })
        })
}

#[cfg(test)]
mod tests {
    use super::super::lock;
    use serde_json::json;

    #[test]
    fn only_what_the_lock_says_pnpm_leaves_out_is_covered() {
        let plain = json!({"name": "web", "version": "1.2.0", "dependencies": {"a": "^2.0.0"}});
        let nameless = json!({"dependencies": {"a": "^2.0.0"}});
        let linked = json!({"dependencies": {"a": "workspace:*"}});
        let tagged = json!({"dependencies": {"a": "latest"}});
        let dev = json!({"devDependencies": {"a": "^2.0.0"}});
        let optional = json!({"optionalDependencies": {"a": "^2.0.0"}});
        let scoped = json!({"name": "@s/web", "optionalDependencies": {"@s/a-linux": "1.0.0"}});
        let both = json!({"dependencies": {"a": "1.0.0"}, "optionalDependencies": {"a": "1.0.0"}});
        let kept_as_dev =
            json!({"devDependencies": {"a": "1.0.0"}, "optionalDependencies": {"a": "1.0.0"}});
        for (recorded, manifest, name, covered) in [
            ("", &plain, "a", false),
            ("overrides: {a: '-'}", &plain, "a", true),
            ("overrides: {a: '-'}", &dev, "a", true),
            ("overrides: {a: '-'}", &optional, "a", true),
            ("overrides: {a: '-'}", &plain, "b", false),
            ("overrides: {a: 2.0.0}", &plain, "a", false),
            ("overrides: {ab: '-'}", &plain, "a", false),
            (
                "overrides: {'@s/a-linux': '-'}",
                &scoped,
                "@s/a-linux",
                true,
            ),
            ("overrides: {'a@2': '-'}", &plain, "a", true),
            ("overrides: {'a@>=2 <3': '-'}", &plain, "a", true),
            ("overrides: {'a@1': '-'}", &plain, "a", false),
            ("overrides: {'a@2': '-'}", &linked, "a", false),
            ("overrides: {'a@2': '-'}", &tagged, "a", false),
            ("overrides: {'web>a': '-'}", &plain, "a", true),
            ("overrides: {'web@1>a@2': '-'}", &plain, "a", true),
            ("overrides: {'web@>=1>a': '-'}", &plain, "a", true),
            (
                "overrides: {'@s/web>@s/a-linux': '-'}",
                &scoped,
                "@s/a-linux",
                true,
            ),
            ("overrides: {'web@2>a': '-'}", &plain, "a", false),
            ("overrides: {'web@1>a': '-'}", &nameless, "a", false),
            ("overrides: {'lib>a': '-'}", &plain, "a", false),
            ("overrides: {'a>web': '-'}", &plain, "a", false),
            ("overrides: {a: '-', 'web>a': 2.0.0}", &plain, "a", false),
            ("overrides: {'web>a': '-', a: 2.0.0}", &plain, "a", true),
            ("overrides: {a: 2.0.0, 'a@2': '-'}", &plain, "a", true),
            ("overrides: {'a@2': '-', a: 2.0.0}", &plain, "a", false),
            ("ignoredOptionalDependencies: [a]", &optional, "a", true),
            ("ignoredOptionalDependencies: [a]", &both, "a", true),
            ("ignoredOptionalDependencies: [a]", &plain, "a", false),
            ("ignoredOptionalDependencies: [a]", &kept_as_dev, "a", false),
            ("ignoredOptionalDependencies: [b]", &optional, "a", false),
            ("ignoredOptionalDependencies: ['*']", &optional, "a", true),
            (
                "ignoredOptionalDependencies: ['@s/*-linux']",
                &scoped,
                "@s/a-linux",
                true,
            ),
            (
                "ignoredOptionalDependencies: ['@s/*-mac']",
                &scoped,
                "@s/a-linux",
                false,
            ),
            ("ignoredOptionalDependencies: ['!b']", &optional, "a", true),
            ("ignoredOptionalDependencies: ['!a']", &optional, "a", false),
            (
                "ignoredOptionalDependencies: ['!b', '*']",
                &optional,
                "a",
                true,
            ),
            (
                "ignoredOptionalDependencies: ['!a', '*']",
                &optional,
                "a",
                false,
            ),
        ] {
            let found = lock(&format!("lockfileVersion: '9.0'\n{recorded}\n"))
                .expect(recorded)
                .expect(recorded);
            assert_eq!(
                found.omissions.cover(manifest, name),
                covered,
                "{recorded}: {name} in {manifest}"
            );
        }
    }

    #[test]
    fn a_record_dx_cannot_read_is_an_error() {
        for (recorded, message) in [
            ("overrides: [a]", "overrides must be a mapping"),
            ("overrides: {a: 1}", "overrides.a must be a string"),
            (
                "ignoredOptionalDependencies: a",
                "ignoredOptionalDependencies must be a list",
            ),
            (
                "ignoredOptionalDependencies: [1]",
                "ignoredOptionalDependencies has a non-string pattern",
            ),
        ] {
            let error = lock(&format!("lockfileVersion: '9.0'\n{recorded}\n")).expect_err(recorded);
            assert_eq!(error.to_string(), message);
        }
    }
}
