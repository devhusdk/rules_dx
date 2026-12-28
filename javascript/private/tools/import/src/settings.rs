use alloc::collections::BTreeMap;
use core::iter;
use dx_import::Unmoved;
use dx_lock::Error;
use dx_lockfiles::npm_registries::npmrc;
use std::path::Path;
use yaml_serde::{Mapping, Value};

use crate::workspace::{Manifest, Workspace, join, read_optional};

pub(crate) const NPMRC: &str = ".npmrc";
pub(crate) const USER_NPMRC: &str = "~/.npmrc";
pub(crate) const WORKSPACE_YAML: &str = "pnpm-workspace.yaml";

const PUBLIC: &str = "https://registry.npmjs.org/";
const PUBLIC_HOSTS: [&str; 2] = ["registry.npmjs.org", "registry.yarnpkg.com"];
const CREDENTIALS: [&str; 2] = ["npmAuthToken", "npmAuthIdent"];
const ALLOW_BUILDS: &str = "allowBuilds";
const OVERRIDES: &str = "overrides";
const PATCHES: &str = "patchedDependencies";
const REGISTRIES: &str = "registries";

type Choices = BTreeMap<(&'static str, String), (String, Value)>;

#[derive(Debug, Default)]
pub(crate) struct Settings {
    pub(crate) chosen: Choices,
    pub(crate) credentials: Vec<String>,
    pub(crate) unmoved: Vec<Unmoved>,
}

fn text_of(value: &Value) -> String {
    value.as_str().map_or_else(
        || serde_json::to_string(value).unwrap_or_default(),
        str::to_owned,
    )
}

fn plain(range: &str) -> &str {
    range
        .strip_prefix("npm:")
        .filter(|rest| !is_alias(rest))
        .unwrap_or(range)
}
#[must_use]
pub(crate) fn is_alias(target: &str) -> bool {
    target.get(1..).is_some_and(|rest| rest.contains('@'))
}

fn without_npm(value: &Value) -> Value {
    match value {
        Value::String(range) => Value::String(plain(range).to_owned()),
        Value::Mapping(map) => Value::Mapping(
            map.iter()
                .map(|(key, nested)| (key.clone(), without_npm(nested)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn resolution_path(key: &str) -> (Vec<String>, bool) {
    let mut names: Vec<String> = Vec::new();
    let mut is_deep = false;
    let mut scope: Option<&str> = None;
    for part in key.trim_start_matches("**/").split('/') {
        match scope.take() {
            Some(scope) => names.push(format!("{scope}/{part}")),
            None if part == "**" => is_deep = true,
            None if part.starts_with('@') => scope = Some(part),
            None => names.push(part.to_owned()),
        }
    }
    names.extend(scope.map(str::to_owned));
    let names = names
        .iter()
        .map(|name| match name.split_once("@npm:") {
            Some((name, range)) => format!("{name}@{range}"),
            None => name.clone(),
        })
        .collect();
    (names, is_deep)
}

fn credential_host(url: &str) -> String {
    let host = url.split_once("//").map_or(url, |(_, host)| host);
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    format!("//{}/", host.trim_end_matches('/'))
}

impl Settings {
    fn choose(&mut self, section: &'static str, key: &str, value: Value, file: &str) {
        let place = (section, key.to_owned());
        if let Some((first, kept)) = self.chosen.get(&place) {
            if *kept != value {
                let what = format!("{section} {key} is {}", text_of(&value));
                let next = format!("{first} has {}, which moved, so choose one", text_of(kept));
                self.leave(file, what, next);
            }
            return;
        }
        let _new = self.chosen.insert(place, (file.to_owned(), value));
    }

    fn credential(&mut self, file: &str, url: &str) {
        self.leave(
            file,
            format!("the credentials for {url}"),
            format!("put them in {USER_NPMRC}"),
        );
    }

    fn leave<W, N>(&mut self, file: &str, what: W, next: N)
    where
        W: Into<String>,
        N: Into<String>,
    {
        self.unmoved.push(Unmoved {
            file: file.to_owned(),
            line: None,
            next: next.into(),
            what: what.into(),
        });
    }

    fn npm_overrides(&mut self, manifest: &Manifest) {
        let Some(overrides) = manifest.value.get(OVERRIDES).and_then(Value::as_mapping) else {
            return;
        };
        for (key, value) in overrides {
            let key = key.as_str().unwrap_or_default();
            let Value::Mapping(nested) = value else {
                self.npm_override(manifest, key, value);
                continue;
            };
            for (child, target) in nested {
                match child.as_str().unwrap_or_default() {
                    "." => self.npm_override(manifest, key, target),
                    child => {
                        if target.is_string() {
                            self.direct_only(&manifest.path(), key, child);
                        }
                        self.npm_override(manifest, &format!("{key}>{child}"), target);
                    }
                }
            }
        }
    }

    fn npm_override(&mut self, manifest: &Manifest, selector: &str, value: &Value) {
        let file = manifest.path();
        let range = value
            .as_str()
            .and_then(|range| match range.strip_prefix('$') {
                Some(name) => manifest
                    .dependencies()
                    .find_map(|(dependency, direct)| (dependency == name).then_some(direct)),
                None => Some(range),
            });
        match range {
            Some(range) => self.choose(OVERRIDES, selector, Value::from(range), &file),
            None => self.by_hand(&file, OVERRIDES, selector, value),
        }
    }

    fn bun_manifest(&mut self, manifest: &Manifest) {
        let file = manifest.path();
        let entries = |at: Option<&Value>, key: &str| {
            let found = at.and_then(|at| at.get(key)?.as_mapping());
            found.cloned().into_iter().flatten().collect::<Vec<_>>()
        };
        let top = Value::Mapping(manifest.value.clone());
        for at in [top.get("workspaces"), Some(&top)] {
            for section in ["catalog", "catalogs"] {
                for (key, value) in entries(at, section) {
                    self.choose(section, key.as_str().unwrap_or_default(), value, &file);
                }
            }
        }
        for (key, path) in entries(Some(&top), PATCHES) {
            let path = join(&manifest.dir, path.as_str().unwrap_or_default());
            self.choose(
                PATCHES,
                key.as_str().unwrap_or_default(),
                Value::from(path),
                &file,
            );
        }
        let trusted = top.get("trustedDependencies").and_then(Value::as_sequence);
        for name in trusted.into_iter().flatten().filter_map(Value::as_str) {
            self.choose(ALLOW_BUILDS, name, Value::from(true), &file);
        }
    }

    fn bunfig(&mut self, file: &str, text: &str) -> Result<(), Error> {
        let settings: toml::Table =
            toml::from_str(text).map_err(|error| Error::new(format!("{file}: {error}")))?;
        let Some(install) = settings.get("install") else {
            return Ok(());
        };
        if let Some(entry) = install.get("registry") {
            self.bun_registry(file, None, entry);
        }
        let scopes = install.get("scopes").and_then(toml::Value::as_table);
        for (scope, entry) in scopes.into_iter().flatten() {
            let scope = format!("@{}", scope.trim_start_matches('@'));
            self.bun_registry(file, Some(&scope), entry);
        }
        Ok(())
    }

    fn bun_registry(&mut self, file: &str, scope: Option<&str>, entry: &toml::Value) {
        let field = |key: &str| entry.get(key).and_then(toml::Value::as_str);
        let url = entry.as_str().or_else(|| field("url"));
        if let Some(url) = url {
            self.registry(file, scope, url);
        }
        if !["token", "username", "password"]
            .iter()
            .any(|key| field(key).is_some())
        {
            return;
        }
        let host = credential_host(url.unwrap_or(PUBLIC));
        if let Some(token) = field("token") {
            let token = token
                .strip_prefix('$')
                .map_or_else(|| token.to_owned(), |name| format!("${{{name}}}"));
            self.credentials.push(format!("{host}:_authToken={token}"));
        }
        self.credential(file, &host);
    }

    #[must_use]
    pub(crate) fn patches(&self) -> Vec<String> {
        self.chosen
            .iter()
            .filter(|((section, _), _)| *section == PATCHES)
            .map(|(_, (_, path))| text_of(path))
            .collect()
    }

    fn by_hand(&mut self, file: &str, section: &str, key: &str, value: &Value) {
        self.leave(
            file,
            format!("{section} {key} is {}", text_of(value)),
            format!("write it under {OVERRIDES} in {WORKSPACE_YAML}"),
        );
    }

    fn direct_only(&mut self, file: &str, parent: &str, child: &str) {
        self.leave(
            file,
            format!("the override of {child} below {parent}"),
            format!("it now reaches only what {parent} itself depends on"),
        );
    }

    fn yarn_resolutions(&mut self, manifest: &Manifest) {
        const SECTION: &str = "resolutions";
        let Some(resolutions) = manifest.value.get(SECTION).and_then(Value::as_mapping) else {
            return;
        };
        let file = manifest.path();
        for (key, value) in resolutions {
            let key = key.as_str().unwrap_or_default();
            let (names, is_deep) = resolution_path(key);
            let name = names.last().map_or("", String::as_str);
            let range = value.as_str().unwrap_or_default();
            if let Some(next) = ["patch:", "portal:", "exec:"]
                .iter()
                .any(|protocol| range.starts_with(protocol))
                .then(|| crate::refused(name, range))
                .flatten()
            {
                self.leave(&file, format!("{SECTION} {key} is {range}"), next);
                continue;
            }
            if !value.is_string() || names.len() > 2 {
                self.by_hand(&file, SECTION, key, value);
                continue;
            }
            if let ([parent, child], true) = (names.as_slice(), is_deep) {
                self.direct_only(&file, parent, child);
            }
            self.choose(
                OVERRIDES,
                &names.join(">"),
                Value::from(plain(range)),
                &file,
            );
        }
    }

    fn registry(&mut self, file: &str, scope: Option<&str>, url: &str) {
        let key = scope.unwrap_or("default");
        let (scheme, rest) = url.split_once("://").unwrap_or(("https", url));
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        let (user, host) = match host.rsplit_once('@') {
            Some((_, host)) => (true, host),
            None => (false, host),
        };
        let clean = if PUBLIC_HOSTS.contains(&host) {
            PUBLIC.to_owned()
        } else {
            let path = path.trim_end_matches('/');
            let slash = if path.is_empty() { "" } else { "/" };
            format!("{scheme}://{host}/{path}{slash}")
        };
        if user {
            self.credential(file, &clean);
        }
        if clean.contains('$') {
            self.leave(
                file,
                format!("the {key} registry {clean}"),
                format!("write its full address under {REGISTRIES} in {WORKSPACE_YAML}"),
            );
            return;
        }
        self.choose(REGISTRIES, key, Value::from(clean), file);
    }

    fn npmrc(&mut self, file: &str, text: &str) {
        for found in npmrc(text) {
            self.registry(file, found.scope.as_deref(), &found.url);
        }
        if file == NPMRC {
            return;
        }
        for line in text.lines().map(str::trim) {
            if !line.starts_with("//") && !line.starts_with('_') {
                continue;
            }
            self.credentials.push(line.to_owned());
            let host = line
                .split_once("/:")
                .map_or("the registry", |(host, _)| host);
            self.credential(file, host);
        }
    }

    fn user_npmrc(&mut self, text: &str) {
        for found in npmrc(text) {
            let key = found.scope.as_deref().unwrap_or("default");
            let is_public = PUBLIC_HOSTS.iter().any(|host| found.url.contains(host));
            if is_public || self.chosen.contains_key(&(REGISTRIES, key.to_owned())) {
                continue;
            }
            self.leave(
                USER_NPMRC,
                format!("the {key} registry, which only you have"),
                format!("write it under {REGISTRIES} in {WORKSPACE_YAML} if the project needs it"),
            );
        }
    }

    fn yarnrc_classic(&mut self, file: &str, text: &str) {
        for line in text.lines() {
            let mut words = line.split_whitespace().map(|word| word.trim_matches('"'));
            let (Some(key), Some(url)) = (words.next(), words.next()) else {
                continue;
            };
            if key == "registry" {
                self.registry(file, None, url);
            }
            if let Some(scope) = key.strip_suffix(":registry") {
                self.registry(file, Some(scope), url);
            }
        }
    }

    fn yarnrc_berry(&mut self, file: &str, text: &str) -> Result<(), Error> {
        let settings: Option<Mapping> =
            yaml_serde::from_str(text).map_err(|error| Error::new(format!("{file}: {error}")))?;
        let settings = Value::Mapping(settings.unwrap_or_default());
        let entries = |key: &str| {
            settings
                .get(key)
                .and_then(Value::as_mapping)
                .into_iter()
                .flatten()
                .filter_map(|(name, entry)| Some((name.as_str()?, entry)))
        };
        let server = |entry: &Value| {
            entry
                .get("npmRegistryServer")
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let own = server(&settings);
        if let Some(url) = &own {
            self.registry(file, None, url);
        }
        self.yarn_token(file, own.as_deref().unwrap_or(PUBLIC), &settings);
        for (scope, entry) in entries("npmScopes") {
            let url = server(entry);
            if let Some(url) = &url {
                self.registry(file, Some(&format!("@{scope}")), url);
            }
            self.yarn_token(
                file,
                url.as_deref().or(own.as_deref()).unwrap_or(PUBLIC),
                entry,
            );
        }
        for (url, entry) in entries("npmRegistries") {
            self.yarn_token(file, url, entry);
        }
        for (key, value) in entries("packageExtensions") {
            self.choose("packageExtensions", key, without_npm(value), file);
        }
        for (key, value) in entries("catalog") {
            self.choose("catalog", key, without_npm(value), file);
        }
        for (key, value) in entries("catalogs") {
            self.choose("catalogs", key, without_npm(value), file);
        }
        let plugins = settings.get("plugins").and_then(Value::as_sequence);
        for plugin in plugins.into_iter().flatten() {
            let path = plugin.get("path").unwrap_or(plugin);
            self.leave(
                file,
                format!("the Yarn plugin {}", text_of(path)),
                "pnpm has no Yarn plugins, so replace what it did",
            );
        }
        Ok(())
    }

    fn yarn_token(&mut self, file: &str, url: &str, entry: &Value) {
        if !CREDENTIALS.iter().any(|key| entry.get(*key).is_some()) {
            return;
        }
        let host = credential_host(url);
        if let Some(token) = entry.get("npmAuthToken").and_then(Value::as_str) {
            self.credentials.push(format!("{host}:_authToken={token}"));
        }
        self.credential(file, &host);
    }
    pub(crate) fn read(
        root: &Path,
        workspace: &Workspace,
        projects: &BTreeMap<String, String>,
        user_npmrc: Option<&str>,
    ) -> Result<Self, Error> {
        let mut settings = Self::default();
        if let Some(text) = read_optional(root, NPMRC)? {
            settings.npmrc(NPMRC, &text);
        }
        for (dir, lock) in projects {
            if !dir.is_empty()
                && let Some(text) = read_optional(root, &join(dir, NPMRC))?
            {
                settings.npmrc(&join(dir, NPMRC), &text);
            }
            let is_yarn = lock.ends_with("yarn.lock");
            let is_npm = lock.ends_with("package-lock.json") || lock.ends_with("shrinkwrap.json");
            if let Some(manifest) = workspace.members.get(dir) {
                if !is_yarn {
                    settings.npm_overrides(manifest);
                }
                if !is_npm {
                    settings.yarn_resolutions(manifest);
                }
                settings.bun_manifest(manifest);
            }
            let bunfig = join(dir, "bunfig.toml");
            if let Some(text) = read_optional(root, &bunfig)? {
                settings.bunfig(&bunfig, &text)?;
            }
            if !is_yarn {
                continue;
            }
            let classic = join(dir, ".yarnrc");
            if let Some(text) = read_optional(root, &classic)? {
                settings.yarnrc_classic(&classic, &text);
            }
            let berry = join(dir, ".yarnrc.yml");
            if let Some(text) = read_optional(root, &berry)? {
                settings.yarnrc_berry(&berry, &text)?;
            }
        }
        if let Some(text) = user_npmrc {
            settings.user_npmrc(text);
        }
        Ok(settings)
    }
    pub(crate) fn yaml(&self, packages: &[String]) -> Result<String, Error> {
        let failed = |error: yaml_serde::Error| Error::new(error.to_string());
        let mut listed = vec!["packages:\n".to_owned()];
        for package in packages {
            let package = yaml_serde::to_string(package).map_err(failed)?;
            listed.push(format!("  - {}\n", package.trim_end()));
        }
        let mut rest = Mapping::new();
        if packages.len() > 1 {
            for key in ["linkWorkspacePackages", "preferWorkspacePackages"] {
                let _new = rest.insert(Value::from(key), Value::from(true));
            }
        }
        for ((section, key), (file, value)) in &self.chosen {
            let is_known = file == NPMRC || (key == "default" && value.as_str() == Some(PUBLIC));
            if *section == REGISTRIES && is_known {
                continue;
            }
            let entry = rest
                .entry(Value::from(*section))
                .or_insert_with(|| Value::Mapping(Mapping::new()));
            if let Value::Mapping(entry) = entry {
                let _new = entry.insert(Value::from(key.as_str()), value.clone());
            }
        }
        let _builds = rest
            .entry(Value::from(ALLOW_BUILDS))
            .or_insert_with(|| Value::Mapping(Mapping::new()));
        let mut sections = BTreeMap::from([("packages".to_owned(), listed.concat())]);
        for (key, value) in rest {
            let name = text_of(&key);
            let section = Mapping::from_iter([(key, value)]);
            let section = yaml_serde::to_string(&section).map_err(failed)?;
            let _new = sections.insert(name, section);
        }
        Ok(iter::once("---\n".to_owned())
            .chain(sections.into_values())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::Settings;
    use crate::workspace::Workspace;
    use alloc::collections::{BTreeMap, BTreeSet};
    use dx_test_scratch::{tempdir, write_file};

    fn read(
        files: &[(&str, &str)],
        locks: &[(&str, &str)],
        user: Option<&str>,
    ) -> (String, Vec<String>, Vec<String>) {
        let dir = tempdir("javascript-import-settings-");
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        let projects: BTreeMap<String, String> = locks
            .iter()
            .map(|(project, lock)| ((*project).to_owned(), (*lock).to_owned()))
            .collect();
        let dirs: BTreeSet<String> = projects.keys().cloned().collect();
        let workspace = Workspace::read(dir.path(), &dirs).unwrap();
        let settings = Settings::read(dir.path(), &workspace, &projects, user).unwrap();
        let unmoved = settings.unmoved.iter().map(ToString::to_string).collect();
        (
            settings.yaml(&workspace.packages).unwrap(),
            unmoved,
            settings.credentials,
        )
    }

    #[test]
    fn overrides_of_npm_and_resolutions_of_yarn_become_pnpm_overrides() {
        let (yaml, unmoved, _) = read(
            &[
                (
                    "package.json",
                    r#"{"dependencies": {"a": "^1.0.0"}, "overrides": {
                      "a": "$a", "gone": "$gone", "b@1": "npm:@s/b@2",
                      "p": {".": "3.0.0", "c": "4.0.0", "d": {"e": "1"}}}}"#,
                ),
                (
                    "web/package.json",
                    r#"{"resolutions": {
                      "**/a": "2.0.0", "p/c": "npm:4.0.0", "@s/p/**/@s/q": "npm:real@5",
                      "r@npm:^1": "1.2.0", "x/y/z": "1", "w": "patch:w@npm%3A1.0.0#./w.patch"}}"#,
                ),
            ],
            &[("", "package-lock.json"), ("web", "web/yarn.lock")],
            None,
        );
        assert_eq!(
            yaml,
            "---
allowBuilds: {}
linkWorkspacePackages: true
overrides:
  '@s/p>@s/q': npm:real@5
  a: ^1.0.0
  b@1: npm:@s/b@2
  p: 3.0.0
  p>c: 4.0.0
  r@^1: 1.2.0
packages:
  - .
  - web
preferWorkspacePackages: true
"
        );
        assert_eq!(
            unmoved,
            [
                "package.json: overrides gone is $gone; write it under overrides in pnpm-workspace.yaml",
                "package.json: the override of c below p; it now reaches only what p itself depends on",
                r#"package.json: overrides p>d is {"e":"1"}; write it under overrides in pnpm-workspace.yaml"#,
                "web/package.json: overrides a is 2.0.0; package.json has ^1.0.0, which moved, so choose one",
                "web/package.json: the override of @s/q below @s/p; it now reaches only what @s/p itself depends on",
                "web/package.json: resolutions x/y/z is 1; write it under overrides in pnpm-workspace.yaml",
                "web/package.json: resolutions w is patch:w@npm%3A1.0.0#./w.patch; write its version there, and after the import add the patch to patchedDependencies in pnpm-workspace.yaml",
            ]
        );
    }

    #[test]
    fn catalogs_patches_trust_and_registries_of_bun_move() {
        let (yaml, unmoved, credentials) = read(
            &[
                (
                    "web/package.json",
                    r#"{"workspaces": {"packages": [], "catalog": {"a": "^1"},
                      "catalogs": {"old": {"a": "^0.9"}}},
                      "overrides": {"b": "2"}, "resolutions": {"c": "3"},
                      "patchedDependencies": {"d@4.0.0": "patches/d.patch"},
                      "trustedDependencies": ["e"]}"#,
                ),
                (
                    "web/bunfig.toml",
                    r#"[install]
registry = "https://one.example/npm"
[install.scopes]
two = { url = "https://two.example/npm/", token = "$TWO" }
"@three" = { url = "https://three.example", username = "u", password = "p" }
four = "https://$HOST/"
"#,
                ),
            ],
            &[("web", "web/bun.lock")],
            None,
        );
        assert_eq!(
            yaml,
            "---
allowBuilds:
  e: true
catalog:
  a: ^1
catalogs:
  old:
    a: ^0.9
linkWorkspacePackages: true
overrides:
  b: '2'
  c: '3'
packages:
  - .
  - web
patchedDependencies:
  d@4.0.0: web/patches/d.patch
preferWorkspacePackages: true
registries:
  '@three': https://three.example/
  '@two': https://two.example/npm/
  default: https://one.example/npm/
"
        );
        assert_eq!(
            unmoved,
            [
                "web/bunfig.toml: the credentials for //three.example/; put them in ~/.npmrc",
                "web/bunfig.toml: the @four registry https://$HOST/; write its full address under registries in pnpm-workspace.yaml",
                "web/bunfig.toml: the credentials for //two.example/npm/; put them in ~/.npmrc",
            ]
        );
        assert_eq!(credentials, ["//two.example/npm/:_authToken=${TWO}"]);
    }

    #[test]
    fn registries_move_without_their_credentials() {
        let (yaml, unmoved, credentials) = read(
            &[
                (
                    ".npmrc",
                    "@root:registry=https://root.example/\n//root.example/:_authToken=kept\n",
                ),
                ("package.json", "{}"),
                (
                    ".yarnrc",
                    "# x\nregistry \"https://registry.yarnpkg.com\"\n\"@one:registry\" \"https://user:secret@one.example/npm\"\n",
                ),
                ("web/package.json", "{}"),
                (
                    "web/.npmrc",
                    "//web.example/:_authToken=${WEB}\nregistry=https://web.example\n@env:registry=https://${HOST}/\n",
                ),
                (
                    "web/.yarnrc.yml",
                    "npmScopes:\n  two:\n    npmRegistryServer: https://two.example/npm/\n    npmAuthToken: secret\npackageExtensions:\n  x@*:\n    dependencies:\n      y: npm:^1\ncatalog:\n  z: npm:^2\nplugins:\n  - path: .yarn/p.cjs\n",
                ),
            ],
            &[("", "yarn.lock"), ("web", "web/yarn.lock")],
            Some("@me:registry=https://me.example/\n//me.example/:_authToken=mine\n"),
        );
        assert_eq!(
            yaml,
            "---
allowBuilds: {}
catalog:
  z: ^2
linkWorkspacePackages: true
packageExtensions:
  x@*:
    dependencies:
      y: ^1
packages:
  - .
  - web
preferWorkspacePackages: true
registries:
  '@one': https://one.example/npm/
  '@two': https://two.example/npm/
"
        );
        assert_eq!(
            unmoved,
            [
                ".yarnrc: the credentials for https://one.example/npm/; put them in ~/.npmrc",
                "web/.npmrc: registries default is https://web.example/; .yarnrc has https://registry.npmjs.org/, which moved, so choose one",
                "web/.npmrc: the @env registry https://${HOST}/; write its full address under registries in pnpm-workspace.yaml",
                "web/.npmrc: the credentials for //web.example; put them in ~/.npmrc",
                "web/.yarnrc.yml: the credentials for //two.example/npm/; put them in ~/.npmrc",
                "web/.yarnrc.yml: the Yarn plugin .yarn/p.cjs; pnpm has no Yarn plugins, so replace what it did",
                "~/.npmrc: the @me registry, which only you have; write it under registries in pnpm-workspace.yaml if the project needs it",
            ]
        );
        assert_eq!(
            credentials,
            [
                "//web.example/:_authToken=${WEB}",
                "//two.example/npm/:_authToken=secret"
            ]
        );
    }
}
