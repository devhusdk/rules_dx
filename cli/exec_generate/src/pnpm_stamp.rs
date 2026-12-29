use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use dx_path::state;

const FORMAT: &str = "dx-pnpm-lock-v1";

const INPUT_NAMES: [&str; 8] = [
    ".bazelversion",
    ".npmrc",
    "MODULE.bazel",
    "MODULE.bazel.lock",
    "package.json",
    "package.json5",
    "package.yaml",
    "pnpm-workspace.yaml",
];

const INPUT_SUFFIXES: [&str; 4] = [".MODULE.bazel", ".diff", ".patch", "pnpm-lock.yaml"];

const HOOK_NAMES: [&str; 2] = [".pnpmfile.cjs", ".pnpmfile.mjs"];

const HOOK_MARKS: [&str; 2] = ["pnpmfile", "Pnpmfile"];

const OUTSIDE_MARKS: [&str; 3] = ["directory: ..", "directory: /", "directory: '.."];

pub(super) struct PnpmStamp {
    key: String,
    path: PathBuf,
}

impl PnpmStamp {
    pub(super) fn new(
        workspace: &Path,
        lock: &str,
        manifests: &[String],
        request: &[String],
        vars: Vec<(OsString, OsString)>,
    ) -> Option<Self> {
        let mut files = dx_tree_digest::tree_paths(workspace).ok()?;
        if files.iter().any(|file| HOOK_NAMES.contains(&name(file))) {
            return None;
        }
        files.retain(|file| {
            INPUT_NAMES.contains(&name(file))
                || INPUT_SUFFIXES.iter().any(|suffix| file.ends_with(suffix))
        });
        files.extend(manifests.iter().cloned());
        files.sort();
        files.dedup();
        let mut text = [FORMAT, lock].join("\n");
        for part in request {
            text.push('\n');
            text.push_str(part);
        }
        let mut home = None;
        let mut settings: Vec<String> = vars
            .into_iter()
            .filter_map(|(key, value)| {
                if key == "HOME" {
                    home = Some(PathBuf::from(&value));
                }
                let key = key.to_string_lossy().into_owned();
                let lower = key.to_ascii_lowercase();
                (key == "HOME" || lower.starts_with("npm_config_") || lower.starts_with("pnpm_"))
                    .then(|| format!("{key}={}", value.to_string_lossy()))
            })
            .collect();
        settings.sort();
        for setting in settings {
            text.push('\n');
            text.push_str(&setting);
        }
        let user = home.map(|home| home.join(".npmrc"));
        let inputs = files
            .iter()
            .map(|file| (file.as_str(), workspace.join(file)))
            .chain(user.map(|path| ("~/.npmrc", path)));
        for (label, path) in inputs {
            let content = dx_atomic_fs::path_io::if_exists(fs::read(path)).ok()?;
            if content.as_deref().is_some_and(|bytes| hooked(label, bytes)) {
                return None;
            }
            let digest =
                content.map_or_else(|| "-".to_owned(), |bytes| dx_digest::sha256_hex(&bytes));
            text.push('\n');
            text.push_str(label);
            text.push(' ');
            text.push_str(&digest);
        }
        let file = format!("pnpm-{}", dx_digest::sha256_hex(lock.as_bytes()));
        Some(Self {
            key: dx_digest::sha256_hex(text.as_bytes()),
            path: state::local_dir(workspace).join(file),
        })
    }

    pub(super) fn holds(&self) -> bool {
        fs::read(&self.path).is_ok_and(|stored| stored == self.key.as_bytes())
    }

    pub(super) fn record(&self) {
        let written = self.path.parent().map(|dir| {
            fs::create_dir_all(dir)?;
            dx_atomic_fs::write_dx_file(&self.path, self.key.as_bytes())
        });
        drop(written);
    }
}

fn name(file: &str) -> &str {
    file.rsplit('/').next().unwrap_or(file)
}

fn hooked(label: &str, bytes: &[u8]) -> bool {
    let base = name(label);
    let lock = base.ends_with("pnpm-lock.yaml");
    if !lock && base != ".npmrc" && base != "pnpm-workspace.yaml" {
        return false;
    }
    let text = String::from_utf8_lossy(bytes);
    HOOK_MARKS.iter().any(|mark| text.contains(mark))
        || lock && OUTSIDE_MARKS.iter().any(|mark| text.contains(mark))
}
