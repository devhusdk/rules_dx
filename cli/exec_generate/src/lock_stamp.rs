use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use dx_path::state;

const FORMAT: &str = "dx-lock-check-v1";

const BAZEL_NAMES: [&str; 3] = [".bazelversion", "MODULE.bazel", "MODULE.bazel.lock"];

const BAZEL_SUFFIXES: [&str; 5] = [".MODULE.bazel", ".bazelrc", ".diff", ".patch", "pins.json"];

const OVERRIDE_MARKS: [&str; 2] = ["override_module", "override_repository"];

pub(super) struct LockTool {
    built_from_workspace: bool,
    id: &'static str,
    env: &'static [&'static str],
    home: &'static [&'static str],
    hooks: &'static [&'static str],
    names: &'static [&'static str],
    inspects: fn(&str) -> bool,
    refused: fn(&str, &[u8]) -> bool,
    suffixes: &'static [&'static str],
}

pub(super) const PNPM: LockTool = LockTool {
    built_from_workspace: false,
    id: "pnpm",
    env: &["DX_", "npm_config_", "pnpm_"],
    home: &[".bazelrc", ".npmrc"],
    hooks: &[".pnpmfile.cjs", ".pnpmfile.mjs"],
    names: &[
        ".npmrc",
        "package.json",
        "package.json5",
        "package.yaml",
        "pnpm-workspace.yaml",
    ],
    inspects: pnpm_inspects,
    refused: pnpm_reads_elsewhere,
    suffixes: &["pnpm-lock.yaml"],
};

pub(super) const UV: LockTool = LockTool {
    built_from_workspace: false,
    id: "uv",
    env: &["DX_", "uv_", "xdg_config_"],
    home: &[".bazelrc", ".config/uv/uv.toml"],
    hooks: &[],
    names: &[
        ".python-version",
        "pyproject.toml",
        "setup.cfg",
        "setup.py",
        "uv.toml",
    ],
    inspects: uv_inspects,
    refused: uv_reads_elsewhere,
    suffixes: &["uv.lock"],
};

pub(super) const RESOLVER: LockTool = LockTool {
    built_from_workspace: true,
    id: "resolver",
    env: &["DX_"],
    home: &[".bazelrc"],
    hooks: &[],
    names: &[],
    inspects: |_| false,
    refused: |_, _| false,
    suffixes: &[],
};

pub(super) struct LockStamps {
    accepted: Vec<Accepted>,
    shared: BTreeMap<&'static str, String>,
    digests: BTreeMap<PathBuf, Digest>,
    files: OnceCell<Option<Files>>,
    request: Vec<String>,
    vars: Vec<(OsString, OsString)>,
    workspace: PathBuf,
}

struct Accepted {
    tool: &'static LockTool,
    lock: String,
    inputs: Vec<String>,
    before: LockStamp,
}

struct Digest {
    hex: String,
    len: u64,
    modified: SystemTime,
}

struct Files {
    own_resolvers: bool,
    paths: Vec<String>,
}

pub(super) struct LockStamp {
    key: String,
    path: PathBuf,
}

impl LockStamps {
    pub(super) fn new(
        workspace: &Path,
        request: &[&[String]],
        vars: Vec<(OsString, OsString)>,
    ) -> Self {
        Self {
            accepted: Vec::new(),
            shared: BTreeMap::new(),
            digests: BTreeMap::new(),
            files: OnceCell::new(),
            request: request.iter().map(|words| words.join("\0")).collect(),
            vars,
            workspace: workspace.to_owned(),
        }
    }

    pub(super) fn stamp(
        &mut self,
        tool: &LockTool,
        lock: &str,
        inputs: &[String],
    ) -> Option<LockStamp> {
        let shared = if let Some(shared) = self.shared.get(tool.id) {
            shared.clone()
        } else {
            let shared = self.shared(tool)?;
            drop(self.shared.insert(tool.id, shared.clone()));
            shared
        };
        let mut own: Vec<&str> = inputs.iter().map(String::as_str).chain([lock]).collect();
        own.sort_unstable();
        own.dedup();
        let own_resolvers = self.files()?.own_resolvers;
        let mut text = [shared.as_str(), lock].join("\n");
        for file in own {
            let path = self.workspace.join(file);
            let digest = cached_digest(&mut self.digests, tool, own_resolvers, file, path)?;
            text.push('\n');
            text.push_str(file);
            text.push(' ');
            text.push_str(&digest);
        }
        let file = format!("lock-{}", dx_digest::sha256_hex(lock.as_bytes()));
        Some(LockStamp {
            key: dx_digest::sha256_hex(text.as_bytes()),
            path: state::local_dir(&self.workspace).join(file),
        })
    }

    fn files(&self) -> Option<&Files> {
        self.files
            .get_or_init(|| files(&self.workspace, &self.request))
            .as_ref()
    }

    fn shared(&mut self, tool: &LockTool) -> Option<String> {
        let files = self
            .files
            .get_or_init(|| files(&self.workspace, &self.request))
            .as_ref()?;
        if files
            .paths
            .iter()
            .any(|file| tool.hooks.contains(&name(file)))
        {
            return None;
        }
        let listed = files.paths.iter().filter(|file| {
            files.own_resolvers
                && tool.built_from_workspace
                && Path::new(file).extension().is_none_or(|end| end != "md")
                || BAZEL_NAMES.contains(&name(file))
                || tool.names.contains(&name(file))
                || BAZEL_SUFFIXES
                    .iter()
                    .chain(tool.suffixes)
                    .any(|suffix| file.ends_with(suffix))
        });
        let own_resolvers = files.own_resolvers;
        let mut text = FORMAT.to_owned();
        for part in &self.request {
            text.push('\n');
            text.push_str(part);
        }
        let mut home = None;
        let mut settings: Vec<String> = self
            .vars
            .iter()
            .filter_map(|(key, value)| {
                if key == "HOME" {
                    home = Some(PathBuf::from(value));
                }
                let key = key.to_string_lossy();
                let lower = key.to_ascii_lowercase();
                (key == "HOME"
                    || tool
                        .env
                        .iter()
                        .any(|prefix| lower.starts_with(&prefix.to_ascii_lowercase())))
                .then(|| format!("{key}={}", value.to_string_lossy()))
            })
            .collect();
        settings.sort();
        for setting in settings {
            text.push('\n');
            text.push_str(&setting);
        }
        let user = home.iter().flat_map(|home| {
            tool.home
                .iter()
                .map(move |file| (format!("~/{file}"), home.join(file)))
        });
        let read = listed
            .map(|file| (file.clone(), self.workspace.join(file)))
            .chain(user);
        for (label, path) in read {
            let digest = cached_digest(&mut self.digests, tool, own_resolvers, &label, path)?;
            text.push('\n');
            text.push_str(&label);
            text.push(' ');
            text.push_str(&digest);
        }
        Some(dx_digest::sha256_hex(text.as_bytes()))
    }

    pub(super) fn accept(
        &mut self,
        tool: &'static LockTool,
        lock: &str,
        inputs: Vec<String>,
        before: LockStamp,
    ) {
        self.accepted.push(Accepted {
            tool,
            lock: lock.to_owned(),
            inputs,
            before,
        });
    }

    pub(super) fn record_accepted(&mut self) {
        if self.accepted.is_empty() {
            return;
        }
        self.files = OnceCell::new();
        self.shared.clear();
        for accepted in std::mem::take(&mut self.accepted) {
            let after = self.stamp(accepted.tool, &accepted.lock, &accepted.inputs);
            accepted.before.record_if_unchanged(after.as_ref());
        }
    }
}

impl LockStamp {
    pub(super) fn holds(&self) -> bool {
        fs::read(&self.path).is_ok_and(|stored| stored == self.key.as_bytes())
    }

    pub(super) fn record_if_unchanged(&self, after: Option<&Self>) {
        if after.is_none_or(|after| after.key != self.key) {
            return;
        }
        let written = self.path.parent().map(|dir| {
            fs::create_dir_all(dir)?;
            dx_atomic_fs::write_scratch(&self.path, self.key.as_bytes())
        });
        drop(written);
    }
}

fn cached_digest(
    digests: &mut BTreeMap<PathBuf, Digest>,
    tool: &LockTool,
    own_resolvers: bool,
    label: &str,
    path: PathBuf,
) -> Option<String> {
    let inspected = label.ends_with(".bazelrc") || (tool.inspects)(label);
    let seen = (!inspected).then(|| seen(&path)).flatten();
    if let (Some(found), Some((len, modified))) = (digests.get(&path), seen)
        && found.len == len
        && found.modified == modified
    {
        return Some(found.hex.clone());
    }
    let hex = digest(tool, own_resolvers, label, &path)?;
    if let Some((len, modified)) = seen {
        let found = Digest {
            hex: hex.clone(),
            len,
            modified,
        };
        drop(digests.insert(path, found));
    }
    Some(hex)
}

fn files(workspace: &Path, request: &[String]) -> Option<Files> {
    let modules = dx_module_bazel::workspace_module_files(workspace).ok()?;
    let named = |call: &str, key: &str| {
        modules.iter().any(|file| {
            file.calls_named(call)
                .any(|found| found.str(key) == Some("rules_dx"))
        })
    };
    let own_resolvers = named("module", "name");
    if !own_resolvers
        && (named("local_path_override", "module_name")
            || request
                .iter()
                .any(|words| overridden(".bazelrc", words.as_bytes())))
    {
        return None;
    }
    Some(Files {
        own_resolvers,
        paths: dx_tree_digest::tree_paths(workspace).ok()?,
    })
}

fn digest(tool: &LockTool, own_resolvers: bool, label: &str, path: &Path) -> Option<String> {
    if path.is_dir() {
        let target = fs::read_link(path).ok()?;
        return Some(dx_digest::sha256_hex(target.as_os_str().as_encoded_bytes()));
    }
    let Some(bytes) = dx_atomic_fs::path_io::if_exists(fs::read(path)).ok()? else {
        return Some("-".to_owned());
    };
    let refused = !own_resolvers && overridden(label, &bytes) || (tool.refused)(label, &bytes);
    (!refused).then(|| dx_digest::sha256_hex(&bytes))
}

fn seen(path: &Path) -> Option<(u64, SystemTime)> {
    let found = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
    Some((found.len(), found.modified().ok()?))
}

fn pnpm_inspects(label: &str) -> bool {
    let base = name(label);
    base.ends_with("pnpm-lock.yaml") || base == ".npmrc" || base == "pnpm-workspace.yaml"
}

fn uv_inspects(label: &str) -> bool {
    name(label).ends_with("uv.lock")
}

fn name(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

fn overridden(label: &str, bytes: &[u8]) -> bool {
    label.ends_with(".bazelrc") && {
        let text = String::from_utf8_lossy(bytes);
        OVERRIDE_MARKS.iter().any(|mark| text.contains(mark))
    }
}

fn pnpm_reads_elsewhere(label: &str, bytes: &[u8]) -> bool {
    if !pnpm_inspects(label) {
        return false;
    }
    let lock = label.ends_with("pnpm-lock.yaml");
    let text = String::from_utf8_lossy(bytes);
    ["pnpmfile", "Pnpmfile"]
        .iter()
        .any(|mark| text.contains(mark))
        || lock
            && ["directory: ..", "directory: /", "directory: '.."]
                .iter()
                .any(|mark| text.contains(mark))
}

fn uv_reads_elsewhere(label: &str, bytes: &[u8]) -> bool {
    uv_inspects(label) && {
        let text = String::from_utf8_lossy(bytes);
        ["\"../", "directory = \"/", "editable = \"/", "path = \"/"]
            .iter()
            .any(|mark| text.contains(mark))
    }
}

#[cfg(test)]
mod tests {
    use super::{LockStamp, LockStamps, LockTool, RESOLVER, UV};
    use std::fs;
    use std::path::Path;

    fn stamp(workspace: &Path, tool: &LockTool, lock: &str) -> Option<LockStamp> {
        LockStamps::new(workspace, &[], Vec::new()).stamp(tool, lock, &[])
    }

    #[test]
    fn an_accepted_uv_lock_holds_until_an_input_changes() {
        let scratch = dx_test_scratch::tempdir("uv-lock-stamp-");
        let workspace = scratch.path();
        let write = |file: &str, content: &str| {
            fs::write(workspace.join(file), content).expect("write");
        };
        write("MODULE.bazel", "module(name = \"rules_dx\")\n");
        let outputs = dx_test_scratch::tempdir("uv-lock-stamp-outputs-");
        dx_os_sys_core::fs::link_dir(outputs.path(), &workspace.join("bazel-bin")).expect("link");
        write("uv.lock", "version = 1\n");
        let uv = || stamp(workspace, &UV, "uv.lock");
        let built = || stamp(workspace, &RESOLVER, "composer.lock.json");
        let first = uv().expect("stamp");
        assert!(!first.holds());
        first.record_if_unchanged(uv().as_ref());
        built()
            .expect("stamp")
            .record_if_unchanged(built().as_ref());
        for (file, content, uv_holds, built_holds) in [
            ("main.py", "x = 1\n", true, false),
            ("README.md", "about\n", true, true),
            ("pyproject.toml", "[project]\n", false, false),
            ("uv.lock", "version = 2\n", false, false),
        ] {
            write(file, content);
            for (found, holds) in [(uv(), uv_holds), (built(), built_holds)] {
                let next = found.expect("stamp");
                assert_eq!(next.holds(), holds, "{file}");
                next.record_if_unchanged(Some(&next));
            }
        }
        write("uv.lock", "source = { editable = \"../other\" }\n");
        assert!(uv().is_none());
    }

    #[test]
    fn a_stamp_cut_short_by_a_crash_does_not_hold() {
        let scratch = dx_test_scratch::tempdir("cut-lock-stamp-");
        let workspace = scratch.path();
        fs::write(workspace.join("MODULE.bazel"), "").expect("write");
        let stamp = stamp(workspace, &UV, "uv.lock").expect("stamp");
        stamp.record_if_unchanged(Some(&stamp));
        assert!(stamp.holds());
        let whole = fs::read(&stamp.path).expect("read");
        for kept in [0, whole.len() / 2] {
            fs::write(&stamp.path, &whole[..kept]).expect("write");
            assert!(!stamp.holds(), "{kept} bytes kept");
        }
    }
}
