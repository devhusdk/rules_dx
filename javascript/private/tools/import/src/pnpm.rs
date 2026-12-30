use alloc::collections::{BTreeMap, BTreeSet};
use dx_atomic_fs::path_io;
use dx_lock::{Error, RESOLVER_TIMEOUT, Scratch};
use serde_json::{Value, json};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::settings::{NPMRC, WORKSPACE_YAML};
use crate::workspace::{Manifest, PACKAGE_JSON, Workspace, join, read_optional};

pub(crate) const PNPM_LOCK: &str = "pnpm-lock.yaml";

const FETCH_LIMITS: [(&str, &str); 4] = [
    ("fetch-retries", "2"),
    ("fetch-retry-mintimeout", "1000"),
    ("fetch-retry-maxtimeout", "5000"),
    ("fetch-timeout", "30000"),
];

const PASSED: [&str; 5] = [
    "NODE_EXTRA_CA_CERTS",
    "PATH",
    "SSH_AUTH_SOCK",
    "SSL_CERT_DIR",
    "SSL_CERT_FILE",
];

#[derive(Clone, Debug)]
pub struct Tools {
    pub env: Vec<(String, OsString)>,
    pub node: PathBuf,
    pub pnpm: PathBuf,
}

#[derive(Clone, Debug)]
pub(crate) struct Set<'run> {
    pub(crate) credentials: &'run [String],
    pub(crate) manifest: &'run str,
    pub(crate) patches: &'run [String],
    pub(crate) peers: &'run BTreeMap<String, BTreeMap<String, String>>,
    pub(crate) settings: &'run str,
    pub(crate) yarn_lock: &'run str,
}

impl Tools {
    #[must_use]
    pub(crate) fn new(node: PathBuf, pnpm: PathBuf) -> Self {
        let env = env::vars_os()
            .filter_map(|(name, value)| Some((name.into_string().ok()?, value)))
            .collect();
        Self { env, node, pnpm }
    }
    #[must_use]
    pub(crate) fn user_npmrc(&self) -> Option<PathBuf> {
        let named = |wanted: &str| {
            self.env
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
                .map(|(_, value)| PathBuf::from(value))
        };
        named("npm_config_userconfig")
            .or_else(|| {
                let home = named("HOME").or_else(|| named("USERPROFILE"))?;
                Some(home.join(NPMRC))
            })
            .filter(|path| path.is_file())
    }
}

fn is_passed(name: &str, npmrc: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("npm_config_")
        || lower.ends_with("_proxy")
        || PASSED
            .iter()
            .any(|passed| passed.eq_ignore_ascii_case(name))
        || npmrc.split("${").skip(1).any(|rest| {
            rest.strip_prefix(name)
                .is_some_and(|after| after.starts_with(['}', '-', ':']))
        })
}

fn inside(dir: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                let _parent = parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn local(range: &str) -> Option<&str> {
    let path = ["file:", "link:"]
        .iter()
        .find_map(|protocol| range.strip_prefix(protocol))
        .or_else(|| (range.starts_with("./") || range.starts_with("../")).then_some(range))?;
    (!path.starts_with('/')).then_some(path)
}

fn fetch_limits(env: &[(String, OsString)], npmrc: &str) -> Vec<(String, &'static str)> {
    FETCH_LIMITS
        .iter()
        .filter_map(|&(key, value)| {
            let variable = format!("npm_config_{}", key.replace('-', "_"));
            let in_env = env
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(&variable));
            let in_npmrc = npmrc.lines().any(|line| {
                line.split_once('=')
                    .is_some_and(|(name, _)| name.trim() == key)
            });
            (!in_env && !in_npmrc).then_some((variable, value))
        })
        .collect()
}

struct Copies<'run> {
    root: &'run Path,
    set: &'run Path,
    seen: BTreeSet<String>,
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    path.parent()
        .map_or(Ok(()), path_io::create_dir_all)
        .and_then(|()| path_io::write_scratch(path, bytes))
        .map_err(|error| Error::new(error.to_string()))
}

impl Copies<'_> {
    fn locals(&mut self, manifest: &Manifest) -> Result<Vec<Manifest>, Error> {
        let mut found = Vec::new();
        for (_, range) in manifest.dependencies() {
            let Some(rel) = local(range).and_then(|path| inside(&manifest.dir, path)) else {
                continue;
            };
            if !self.seen.insert(rel.clone()) {
                continue;
            }
            let from = self.root.join(&rel);
            if from.is_dir() {
                if let Some(next) = Manifest::read(self.root, &rel)? {
                    write(&self.set.join(next.path()), next.text.as_bytes())?;
                    found.push(next);
                }
            } else if from.is_file() {
                let bytes =
                    fs::read(&from).map_err(|error| Error::new(format!("{rel}: {error}")))?;
                write(&self.set.join(&rel), &bytes)?;
            } else {
                return Err(Error::new(format!(
                    "{} needs {rel}, which does not exist",
                    manifest.path()
                )));
            }
        }
        Ok(found)
    }
}
fn seeded(manifest: &str, peers: &BTreeMap<String, String>) -> Result<String, Error> {
    let failed = |error: serde_json::Error| Error::new(error.to_string());
    let mut value: Value =
        serde_json::from_str(manifest.trim_start_matches('\u{feff}')).map_err(failed)?;
    let dev = value
        .as_object_mut()
        .map(|fields| fields.entry("devDependencies").or_insert(json!({})));
    if let Some(dev) = dev.and_then(Value::as_object_mut) {
        for (name, version) in peers {
            let _new = dev.insert(name.clone(), json!(version));
        }
    }
    serde_json::to_string(&value).map_err(failed)
}

pub(crate) fn import(
    tools: &Tools,
    root: &Path,
    workspace: &Workspace,
    set: &Set<'_>,
) -> Result<String, Error> {
    let scratch = Scratch::new()?;
    let mut copies = Copies {
        root,
        seen: workspace.members.keys().cloned().collect(),
        set: scratch.set(),
    };
    for (dir, manifest) in &workspace.members {
        write(
            &scratch.set().join(join(dir, PACKAGE_JSON)),
            manifest.text.as_bytes(),
        )?;
        let mut open = copies.locals(manifest)?;
        while let Some(next) = open.pop() {
            open.extend(copies.locals(&next)?);
        }
    }
    for patch in set.patches {
        let rel = inside("", patch)
            .ok_or_else(|| Error::new(format!("the patch {patch} is outside the repository")))?;
        let bytes =
            fs::read(root.join(&rel)).map_err(|error| Error::new(format!("{patch}: {error}")))?;
        write(&scratch.set().join(rel), &bytes)?;
    }
    let mut npmrc = read_optional(root, NPMRC)?.unwrap_or_default();
    for line in set.credentials {
        npmrc.push('\n');
        npmrc.push_str(line);
    }
    for (name, text) in [
        (PACKAGE_JSON, set.manifest),
        (WORKSPACE_YAML, set.settings),
        ("yarn.lock", set.yarn_lock),
        (NPMRC, &npmrc),
    ] {
        write(&scratch.set().join(name), text.as_bytes())?;
    }
    let user = tools.user_npmrc();
    let user_text = match &user {
        Some(path) => {
            path_io::read_to_string(path).map_err(|error| Error::new(error.to_string()))?
        }
        None => String::new(),
    };
    npmrc.push_str(&user_text);
    let run = |args: &[&str]| {
        let passed = tools.env.iter().filter(|(name, _)| is_passed(name, &npmrc));
        let mut command = scratch.command(&tools.node);
        let _command = command
            .arg("--use-system-ca")
            .arg(tools.pnpm.join("dist").join("pnpm.cjs"))
            .args(args)
            .envs(passed.map(|(name, value)| (name, value)))
            .envs(user.as_ref().map(|path| ("npm_config_userconfig", path)))
            .envs(fetch_limits(&tools.env, &npmrc))
            .envs([
                ("CI", "true"),
                ("npm_config_manage_package_manager_versions", "false"),
                ("npm_config_update_notifier", "false"),
            ]);
        Scratch::run(&mut command, RESOLVER_TIMEOUT)
    };
    let manifest = |dir: &str| match workspace.members.get(dir) {
        Some(member) if !dir.is_empty() => member.text.as_str(),
        _ => set.manifest,
    };
    for (dir, peers) in set.peers {
        let path = scratch.set().join(join(dir, PACKAGE_JSON));
        write(&path, seeded(manifest(dir), peers)?.as_bytes())?;
    }
    let _imported = run(&["import"])?;
    if !set.peers.is_empty() {
        for dir in set.peers.keys() {
            let path = scratch.set().join(join(dir, PACKAGE_JSON));
            write(&path, manifest(dir).as_bytes())?;
        }
        let _settled = run(&[
            "install",
            "--lockfile-only",
            "--ignore-scripts",
            "--no-frozen-lockfile",
        ])?;
    }
    path_io::read_to_string(&scratch.set().join(PNPM_LOCK))
        .map_err(|error| Error::new(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::{fetch_limits, inside, is_passed, local};

    #[test]
    fn local_packages_are_found_only_below_the_root() {
        for (dir, range, want) in [
            ("web", "file:../lib/a.tgz", Some("lib/a.tgz")),
            ("", "link:./lib", Some("lib")),
            ("a/b", "../c", Some("a/c")),
            ("web", "file:../../out", None),
            ("web", "file:/abs", None),
            ("web", "^1.0.0", None),
        ] {
            let found = local(range).and_then(|path| inside(dir, path));
            assert_eq!(found.as_deref(), want, "{range}");
        }
    }

    #[test]
    fn an_unreachable_registry_is_given_up_on_unless_you_set_your_own_limits() {
        let env = [("NPM_CONFIG_FETCH_RETRIES".to_owned(), "5".into())];
        let npmrc = "fetch-timeout = 90000\n";
        let set: Vec<String> = fetch_limits(&env, npmrc)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(
            set,
            [
                "npm_config_fetch_retry_mintimeout",
                "npm_config_fetch_retry_maxtimeout"
            ]
        );
    }

    #[test]
    fn pnpm_gets_the_proxy_npm_settings_and_the_variables_an_npmrc_names() {
        let npmrc = "//a/:_authToken=${TOKEN}\n//b/:_authToken=${OTHER:-x}\n";
        for (name, want) in [
            ("https_proxy", true),
            ("NPM_CONFIG_REGISTRY", true),
            ("Path", true),
            ("TOKEN", true),
            ("OTHER", true),
            ("TOK", false),
            ("AWS_SECRET_ACCESS_KEY", false),
        ] {
            assert_eq!(is_passed(name, npmrc), want, "{name}");
        }
    }
}
