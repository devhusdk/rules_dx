use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use dx_process::BazelHead;
use dx_process::rc::{RemoteSetup, configure_real_in, current};
use dx_process::slot_pool::worktree_lane;
use dx_worktree::pool::lease_for_dir;
use serde::{Deserialize, Serialize};

use dx_error::code::ErrorCode;

use crate::protocol::LaunchError;

pub const SPEC_FILE: &str = "dx/launch/shim.json";
pub const VERB: &str = "build";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct Spec {
    pub binary: String,
    pub flags: String,
    #[serde(default)]
    pub options: Vec<String>,
    pub target: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Flags {
    pub options: Vec<String>,
    pub startup: Vec<String>,
}

impl Flags {
    #[inline]
    #[must_use]
    pub const fn new(startup: Vec<String>, options: Vec<String>) -> Self {
        Self { options, startup }
    }

    #[inline]
    #[must_use]
    pub fn of_build(argv: &[String]) -> Self {
        let mut parts = argv
            .get(1..)
            .unwrap_or_default()
            .splitn(2, |arg| arg == VERB);
        let mut part = || parts.next().unwrap_or_default().to_vec();
        Self {
            startup: part(),
            options: part(),
        }
    }
}

impl Spec {
    #[inline]
    pub fn read(root: &Path) -> Result<Self, LaunchError> {
        let path = root.join(SPEC_FILE);
        let text = fs::read_to_string(&path).map_err(|error| {
            LaunchError::failure(format!("cannot read {}: {error}", path.display()))
        })?;
        serde_json::from_str(&text).map_err(|error| {
            LaunchError::of(
                ErrorCode::InvalidConfig,
                format!("cannot parse {}: {error}", path.display()),
            )
        })
    }

    #[inline]
    #[must_use]
    pub fn binary(&self, root: &Path) -> PathBuf {
        let path = root.join(&self.binary);
        let name = path
            .file_name()
            .map(|name| dx_path::host::host_filename(&name.to_string_lossy()));
        match name {
            Some(name) => path.with_file_name(name),
            None => path,
        }
    }

    #[inline]
    #[must_use]
    pub fn flags(&self, root: &Path) -> Option<Flags> {
        let text = fs::read_to_string(root.join(&self.flags)).ok()?;
        serde_json::from_str(&text).ok()
    }

    #[inline]
    #[must_use]
    pub fn first_flags(&self, root: &Path, startup: &[String]) -> Flags {
        self.configure(root);
        let head = BazelHead::new(self.options.clone(), Vec::new(), startup.to_vec());
        Flags::of_build(&head.argv(VERB))
    }

    #[inline]
    #[must_use]
    pub fn without_unusable_cache(&self, root: &Path, flags: &Flags) -> Flags {
        self.configure(root);
        let mut usable = flags.clone();
        usable
            .options
            .extend(current().remote_cache_off(VERB, &flags.options));
        usable
    }

    fn configure(&self, root: &Path) {
        let env_get = |name: &str| env::var(name).ok();
        let lane = lease_for_dir(root).map(|_| worktree_lane(&env_get));
        let key_header = || dx_settings::load(root).map(|settings| settings.cache_key_header);
        let remote = RemoteSetup::new(&self.options, &|_, _| false, &key_header);
        configure_real_in(root, lane, Some(&remote));
    }

    #[inline]
    pub fn write_flags(&self, root: &Path, flags: &Flags) -> Result<(), String> {
        let path = root.join(&self.flags);
        let mut body = serde_json::to_string_pretty(flags).map_err(|error| error.to_string())?;
        body.push('\n');
        if fs::read_to_string(&path).is_ok_and(|current| current == body) {
            return Ok(());
        }
        match dx_atomic_fs::write_scratch(&path, body.as_bytes()) {
            Err(error) if !dx_atomic_fs::holds(&path, body.as_bytes()) => {
                Err(format!("cannot write {}: {error}", path.display()))
            }
            Ok(()) | Err(_) => Ok(()),
        }
    }

    #[inline]
    #[must_use]
    pub fn build_args(&self, flags: &Flags) -> Vec<String> {
        let mut args = flags.startup.clone();
        args.push(VERB.to_owned());
        args.extend(flags.options.iter().cloned());
        args.push(self.target.clone());
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkout(spec: &str) -> dx_test_scratch::TempDir {
        let root = dx_test_scratch::tempdir("dx-shim-spec-");
        let file = root.path().join(SPEC_FILE);
        fs::create_dir_all(file.parent().expect("spec dir")).expect("spec dir");
        fs::write(&file, spec).expect("spec");
        root
    }

    #[test]
    fn builds_that_record_the_same_flags_at_once_all_succeed() {
        let root = checkout(
            r#"{"binary": "out/tool", "flags": "state/flags.json", "target": "//app:tool"}"#,
        );
        let spec = Spec::read(root.path()).expect("spec");
        let flags = Flags::new(Vec::new(), vec!["--config=dev".into()]);
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for _ in 0u8..8 {
                let _writer = scope.spawn(|| {
                    let _leader = start.wait();
                    assert_eq!(spec.write_flags(root.path(), &flags), Ok(()));
                });
            }
        });
        assert_eq!(spec.flags(root.path()), Some(flags));
    }

    #[test]
    fn the_build_runs_the_recorded_flags_around_the_spec_target() {
        let root = checkout(
            r#"{"binary": "out/tool", "flags": "state/flags.json", "target": "//app:tool", "later": 1}"#,
        );
        let spec = Spec::read(root.path()).expect("spec");
        assert_eq!(spec.build_args(&Flags::default()), ["build", "//app:tool"]);
        let flags = Flags::new(vec!["--nohome_rc".into()], vec!["--config=dev".into()]);
        spec.write_flags(root.path(), &flags).expect("write");
        assert_eq!(spec.flags(root.path()), Some(flags.clone()));
        assert_eq!(
            spec.build_args(&flags),
            ["--nohome_rc", "build", "--config=dev", "//app:tool"]
        );
        assert_eq!(
            spec.binary(root.path()),
            root.path()
                .join("out")
                .join(dx_path::host::host_filename("tool"))
        );
    }

    #[test]
    fn missing_and_unreadable_flags_count_as_not_recorded() {
        let root = checkout(r#"{"binary": "b", "flags": "flags.json", "target": "//:t"}"#);
        let spec = Spec::read(root.path()).expect("spec");
        assert_eq!(spec.flags(root.path()), None);
        fs::write(root.path().join("flags.json"), "{").expect("flags");
        assert_eq!(spec.flags(root.path()), None);
    }

    #[test]
    fn a_build_command_splits_into_startup_flags_and_options() {
        let argv = ["bazel", "--nohome_rc", "build", "--config=dev", "build"].map(str::to_owned);
        assert_eq!(
            Flags::of_build(&argv),
            Flags::new(
                vec!["--nohome_rc".into()],
                vec!["--config=dev".into(), "build".into()]
            )
        );
        assert_eq!(Flags::of_build(&[]), Flags::default());
    }

    #[test]
    fn a_missing_or_broken_spec_names_the_file() {
        let empty = dx_test_scratch::tempdir("dx-shim-spec-");
        let missing = Spec::read(empty.path()).expect_err("missing");
        assert!(
            missing.message.starts_with(&format!(
                "cannot read {}",
                empty.path().join(SPEC_FILE).display()
            )),
            "{missing}"
        );
        let broken = checkout("{}");
        let error = Spec::read(broken.path()).expect_err("broken");
        assert!(
            error.message.starts_with(&format!(
                "cannot parse {}",
                broken.path().join(SPEC_FILE).display()
            )),
            "{error}"
        );
    }
}
