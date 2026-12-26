use alloc::collections::BTreeSet;
use nodejs_semver::{Range, Version};
use serde_json::Value as Json;
use yaml_serde::Mapping;

use super::{section, text_key};
use crate::Error;

const OMITTED: &str = "-";

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Omissions {
    excludes_links: bool,
    has_hook: bool,
    ignored_optional: Vec<String>,
    overrides: Vec<Override>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Absence {
    LeftOut,
    Unexplained,
    Unsure(Doubt),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Doubt {
    Hook,
    PatternOrder,
    WorkspaceLink,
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
        if let Some(value) = section(root, "settings", "settings")?
            .and_then(|settings| settings.get("excludeLinksFromLockfile"))
            .filter(|value| !value.is_null())
        {
            self.excludes_links |= value.as_bool().ok_or_else(|| {
                Error::new("settings.excludeLinksFromLockfile must be true or false")
            })?;
        }
        if let Some(value) = root
            .get("pnpmfileChecksum")
            .filter(|value| !value.is_null())
        {
            if !value.is_string() {
                return Err(Error::new("pnpmfileChecksum must be a string"));
            }
            self.has_hook = true;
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
    pub fn absence(
        &self,
        manifest: &Json,
        name: &str,
        projects: &BTreeSet<String>,
        is_project_dir: &dyn Fn(&str) -> bool,
    ) -> Absence {
        let spec = |field| manifest.get(field)?.get(name)?.as_str();
        let optional = spec("optionalDependencies");
        let dev = spec("devDependencies");
        let Some(declared) = spec("dependencies").or(optional).or(dev) else {
            return Absence::Unexplained;
        };
        let effective = self
            .override_of(manifest, name, declared)
            .unwrap_or(declared);
        let linked = if self.excludes_links {
            linked(name, effective, projects, is_project_dir)
        } else {
            Absence::Unexplained
        };
        if effective == OMITTED || linked == Absence::LeftOut {
            return Absence::LeftOut;
        }
        let ignored = if optional.is_some() && dev.is_none() {
            self.ignored(name)
        } else {
            Absence::Unexplained
        };
        let recorded = if ignored == Absence::Unexplained {
            linked
        } else {
            ignored
        };
        if recorded == Absence::Unexplained && self.has_hook {
            return Absence::Unsure(Doubt::Hook);
        }
        recorded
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

    // Why: pnpm applies these patterns in order but sorts them in the lock.
    fn ignored(&self, name: &str) -> Absence {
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
            !kept.is_empty() && !is_kept
        } else {
            ignored.iter().any(|pattern| matches(pattern, name))
        };
        match (is_ignored, is_kept) {
            (true, false) => Absence::LeftOut,
            (true, true) => Absence::Unsure(Doubt::PatternOrder),
            (false, _) => Absence::Unexplained,
        }
    }
}

fn linked(
    name: &str,
    spec: &str,
    projects: &BTreeSet<String>,
    is_project_dir: &dyn Fn(&str) -> bool,
) -> Absence {
    if spec.starts_with("link:") {
        return Absence::LeftOut;
    }
    if let Some(path) = spec.strip_prefix("file:") {
        return if is_project_dir(path) {
            Absence::LeftOut
        } else {
            Absence::Unexplained
        };
    }
    if ["./", "../", "/", "~/"]
        .iter()
        .any(|start| spec.starts_with(start))
    {
        let is_archive = [".tgz", ".tar.gz", ".tar"]
            .iter()
            .any(|end| spec.ends_with(end));
        return if is_archive {
            Absence::Unexplained
        } else {
            Absence::LeftOut
        };
    }
    let alias = spec.strip_prefix("npm:").map(Selector::parse);
    let is_plain = spec.starts_with("catalog:") || !spec.contains([':', '/']);
    let target = match alias {
        Some(ref found) => found.name.as_str(),
        None if is_plain => name,
        None => return Absence::Unexplained,
    };
    if projects.contains(target) {
        Absence::Unsure(Doubt::WorkspaceLink)
    } else {
        Absence::Unexplained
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
    use super::{Absence, Doubt};
    use alloc::collections::BTreeSet;
    use serde_json::json;

    #[test]
    fn only_what_the_lock_records_explains_a_missing_package() {
        const LINKS: &str = "settings: {excludeLinksFromLockfile: true}";
        let plain = json!({"name": "web", "version": "1.2.0", "dependencies": {"a": "^2.0.0"}});
        let nameless = json!({"dependencies": {"a": "^2.0.0"}});
        let linked = json!({"dependencies": {"a": "workspace:*"}});
        let link = json!({"dependencies": {"a": "link:../a"}});
        let tagged = json!({"dependencies": {"a": "latest"}});
        let dev = json!({"devDependencies": {"a": "^2.0.0"}});
        let optional = json!({"optionalDependencies": {"a": "^2.0.0"}});
        let scoped = json!({"name": "@s/web", "optionalDependencies": {"@s/a-linux": "1.0.0"}});
        let both = json!({"dependencies": {"a": "1.0.0"}, "optionalDependencies": {"a": "1.0.0"}});
        let kept_as_dev =
            json!({"devDependencies": {"a": "1.0.0"}, "optionalDependencies": {"a": "1.0.0"}});
        let pinned = json!({"dependencies": {"lib": "1.0.0"}});
        let catalog = json!({"dependencies": {"lib": "catalog:"}});
        let listed = json!({"dependencies": {"lib": "workspace:*"}});
        let hosted = json!({"dependencies": {"lib": "user/lib"}});
        let optional_lib = json!({"optionalDependencies": {"lib": "1.0.0"}});
        let renamed = json!({"dependencies": {
            "a": "npm:lib@1.0.0",
            "b": "npm:other@1.0.0",
            "c": "file:../lib",
            "d": "file:../out",
            "e": "../out",
            "f": "../out.tgz",
        }});
        let projects = BTreeSet::from(["lib".to_owned(), "web".to_owned()]);
        let is_project_dir = |path: &str| path == "../lib";
        for (recorded, manifest, name, absence) in [
            ("", &plain, "a", Absence::Unexplained),
            ("overrides: {a: '-'}", &plain, "a", Absence::LeftOut),
            ("overrides: {a: '-'}", &dev, "a", Absence::LeftOut),
            ("overrides: {a: '-'}", &optional, "a", Absence::LeftOut),
            ("overrides: {a: '-'}", &plain, "b", Absence::Unexplained),
            ("overrides: {a: 2.0.0}", &plain, "a", Absence::Unexplained),
            ("overrides: {ab: '-'}", &plain, "a", Absence::Unexplained),
            (
                "overrides: {'@s/a-linux': '-'}",
                &scoped,
                "@s/a-linux",
                Absence::LeftOut,
            ),
            ("overrides: {'a@2': '-'}", &plain, "a", Absence::LeftOut),
            (
                "overrides: {'a@>=2 <3': '-'}",
                &plain,
                "a",
                Absence::LeftOut,
            ),
            ("overrides: {'a@1': '-'}", &plain, "a", Absence::Unexplained),
            (
                "overrides: {'a@2': '-'}",
                &linked,
                "a",
                Absence::Unexplained,
            ),
            (
                "overrides: {'a@2': '-'}",
                &tagged,
                "a",
                Absence::Unexplained,
            ),
            ("overrides: {'web>a': '-'}", &plain, "a", Absence::LeftOut),
            (
                "overrides: {'web@1>a@2': '-'}",
                &plain,
                "a",
                Absence::LeftOut,
            ),
            (
                "overrides: {'web@>=1>a': '-'}",
                &plain,
                "a",
                Absence::LeftOut,
            ),
            (
                "overrides: {'@s/web>@s/a-linux': '-'}",
                &scoped,
                "@s/a-linux",
                Absence::LeftOut,
            ),
            (
                "overrides: {'web@2>a': '-'}",
                &plain,
                "a",
                Absence::Unexplained,
            ),
            (
                "overrides: {'web@1>a': '-'}",
                &nameless,
                "a",
                Absence::Unexplained,
            ),
            (
                "overrides: {'lib>a': '-'}",
                &plain,
                "a",
                Absence::Unexplained,
            ),
            (
                "overrides: {'a>web': '-'}",
                &plain,
                "a",
                Absence::Unexplained,
            ),
            (
                "overrides: {a: '-', 'web>a': 2.0.0}",
                &plain,
                "a",
                Absence::Unexplained,
            ),
            (
                "overrides: {'web>a': '-', a: 2.0.0}",
                &plain,
                "a",
                Absence::LeftOut,
            ),
            (
                "overrides: {a: 2.0.0, 'a@2': '-'}",
                &plain,
                "a",
                Absence::LeftOut,
            ),
            (
                "overrides: {'a@2': '-', a: 2.0.0}",
                &plain,
                "a",
                Absence::Unexplained,
            ),
            (
                "ignoredOptionalDependencies: [a]",
                &optional,
                "a",
                Absence::LeftOut,
            ),
            (
                "ignoredOptionalDependencies: [a]",
                &both,
                "a",
                Absence::LeftOut,
            ),
            (
                "ignoredOptionalDependencies: [a]",
                &plain,
                "a",
                Absence::Unexplained,
            ),
            (
                "ignoredOptionalDependencies: [a]",
                &kept_as_dev,
                "a",
                Absence::Unexplained,
            ),
            (
                "ignoredOptionalDependencies: [b]",
                &optional,
                "a",
                Absence::Unexplained,
            ),
            (
                "ignoredOptionalDependencies: ['*']",
                &optional,
                "a",
                Absence::LeftOut,
            ),
            (
                "ignoredOptionalDependencies: ['@s/*-linux']",
                &scoped,
                "@s/a-linux",
                Absence::LeftOut,
            ),
            (
                "ignoredOptionalDependencies: ['@s/*-mac']",
                &scoped,
                "@s/a-linux",
                Absence::Unexplained,
            ),
            (
                "ignoredOptionalDependencies: ['!b']",
                &optional,
                "a",
                Absence::LeftOut,
            ),
            (
                "ignoredOptionalDependencies: ['!a']",
                &optional,
                "a",
                Absence::Unexplained,
            ),
            (
                "ignoredOptionalDependencies: ['!b', '*']",
                &optional,
                "a",
                Absence::LeftOut,
            ),
            (
                "ignoredOptionalDependencies: ['!a', '*']",
                &optional,
                "a",
                Absence::Unsure(Doubt::PatternOrder),
            ),
            (
                "ignoredOptionalDependencies: ['!a', '*']",
                &plain,
                "a",
                Absence::Unexplained,
            ),
            (
                "ignoredOptionalDependencies: ['!a', '*']",
                &kept_as_dev,
                "a",
                Absence::Unexplained,
            ),
            (
                "ignoredOptionalDependencies: ['!a', 'b*']",
                &optional,
                "a",
                Absence::Unexplained,
            ),
            (
                "settings: {excludeLinksFromLockfile: true}",
                &link,
                "a",
                Absence::LeftOut,
            ),
            (
                "settings: {excludeLinksFromLockfile: false}",
                &link,
                "a",
                Absence::Unexplained,
            ),
            (
                "settings: {autoInstallPeers: true}",
                &link,
                "a",
                Absence::Unexplained,
            ),
            (
                "settings: {excludeLinksFromLockfile: true}",
                &linked,
                "a",
                Absence::Unexplained,
            ),
            (
                "settings: {excludeLinksFromLockfile: true}",
                &plain,
                "a",
                Absence::Unexplained,
            ),
            (
                "settings: {excludeLinksFromLockfile: true}\noverrides: {a: 'link:../a'}",
                &plain,
                "a",
                Absence::LeftOut,
            ),
            (
                "settings: {excludeLinksFromLockfile: true}\noverrides: {a: 2.0.0}",
                &link,
                "a",
                Absence::Unexplained,
            ),
            (
                "pnpmfileChecksum: sha256-a",
                &plain,
                "a",
                Absence::Unsure(Doubt::Hook),
            ),
            ("pnpmfileChecksum: null", &plain, "a", Absence::Unexplained),
            (
                "pnpmfileChecksum: sha256-a",
                &plain,
                "b",
                Absence::Unexplained,
            ),
            (
                "pnpmfileChecksum: sha256-a\noverrides: {a: '-'}",
                &plain,
                "a",
                Absence::LeftOut,
            ),
            (
                "pnpmfileChecksum: sha256-a\nignoredOptionalDependencies: ['!a', '*']",
                &optional,
                "a",
                Absence::Unsure(Doubt::PatternOrder),
            ),
            (LINKS, &pinned, "lib", Absence::Unsure(Doubt::WorkspaceLink)),
            (
                LINKS,
                &catalog,
                "lib",
                Absence::Unsure(Doubt::WorkspaceLink),
            ),
            (LINKS, &renamed, "a", Absence::Unsure(Doubt::WorkspaceLink)),
            (LINKS, &renamed, "b", Absence::Unexplained),
            (LINKS, &renamed, "c", Absence::LeftOut),
            (LINKS, &renamed, "d", Absence::Unexplained),
            (LINKS, &renamed, "e", Absence::LeftOut),
            (LINKS, &renamed, "f", Absence::Unexplained),
            (LINKS, &listed, "lib", Absence::Unexplained),
            (LINKS, &hosted, "lib", Absence::Unexplained),
            ("", &pinned, "lib", Absence::Unexplained),
            ("", &renamed, "c", Absence::Unexplained),
            ("", &renamed, "e", Absence::Unexplained),
            (
                "settings: {excludeLinksFromLockfile: true}\nignoredOptionalDependencies: [lib]",
                &optional_lib,
                "lib",
                Absence::LeftOut,
            ),
            (
                "settings: {excludeLinksFromLockfile: true}\npnpmfileChecksum: sha256-a",
                &pinned,
                "lib",
                Absence::Unsure(Doubt::WorkspaceLink),
            ),
        ] {
            let found = lock(&format!("lockfileVersion: '9.0'\n{recorded}\n"))
                .expect(recorded)
                .expect(recorded);
            assert_eq!(
                found
                    .omissions
                    .absence(manifest, name, &projects, &is_project_dir),
                absence,
                "{recorded}: {name} in {manifest}"
            );
        }
    }

    #[test]
    fn a_record_dx_cannot_read_is_an_error() {
        for (recorded, message) in [
            ("overrides: [a]", "overrides must be a mapping"),
            ("overrides: {a: 1}", "overrides.a must be a string"),
            ("settings: [a]", "settings must be a mapping"),
            (
                "settings: {excludeLinksFromLockfile: 'yes'}",
                "settings.excludeLinksFromLockfile must be true or false",
            ),
            ("pnpmfileChecksum: 1", "pnpmfileChecksum must be a string"),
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
