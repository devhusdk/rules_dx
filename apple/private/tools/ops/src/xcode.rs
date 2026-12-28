use std::fs;
use std::path::{Path, PathBuf};

use dx_error::exit_byte;
use dx_error::tool::{Failure, Outcome, missing, usage};

use crate::signing::app_bundles;
use crate::util::{Cmd, Env, Exit, Output, Runner};

pub const XCRUN: &str = "/usr/bin/xcrun";
pub const XCODE_SELECT: &str = "/usr/bin/xcode-select";
pub const CODESIGN: &str = "/usr/bin/codesign";
pub const SECURITY: &str = "/usr/bin/security";
pub const PLUTIL: &str = "/usr/bin/plutil";
pub const DITTO: &str = "/usr/bin/ditto";

pub const GETCONF: &str = "/usr/bin/getconf";
pub const OPENSSL: &str = "/usr/bin/openssl";
pub const SPCTL: &str = "/usr/sbin/spctl";

pub const APPLICATIONS: &str = "/Applications";

pub struct Tools<'a> {
    pub developer_dir: Option<PathBuf>,
    pub runner: &'a dyn Runner,
}

impl core::fmt::Debug for Tools<'_> {
    #[inline]
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Tools")
            .field("developer_dir", &self.developer_dir)
            .finish_non_exhaustive()
    }
}

impl Tools<'_> {
    fn cmd(&self, program: &str, args: &[&str]) -> Cmd {
        Cmd {
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            env: self
                .developer_dir
                .iter()
                .map(|dir| {
                    (
                        "DEVELOPER_DIR".to_owned(),
                        dir.to_string_lossy().into_owned(),
                    )
                })
                .collect(),
            program: program.to_owned(),
        }
    }

    fn inherit(&self, cmd: &Cmd) -> Outcome {
        let program = &cmd.program;
        match self.runner.inherit(cmd) {
            Ok(Exit::Signal(signal)) => Err(Failure {
                code: signal_code(signal),
                message: format!("{program} was ended by signal {signal}"),
            }),
            Ok(exit) => Ok(exit.byte()),
            Err(error) => Err(missing(format!("cannot start {program}: {error}"))),
        }
    }

    #[inline]
    pub fn check_stop(&self) -> Result<(), Failure> {
        match self.runner.stop_signal() {
            Some(signal) => Err(Failure {
                code: signal_code(signal),
                message: format!("stopped by signal {signal}"),
            }),
            None => Ok(()),
        }
    }

    #[inline]
    pub fn run_program(&self, program: &str, args: &[&str]) -> Outcome {
        self.inherit(&self.cmd(program, args))
    }

    #[must_use]
    #[inline]
    pub fn tool(&self, program: &str, args: &[&str]) -> Output {
        self.runner.capture(&self.cmd(program, args))
    }

    #[must_use]
    #[inline]
    pub fn xcrun(&self, args: &[&str]) -> Output {
        self.runner.capture(&self.cmd(XCRUN, args))
    }

    #[inline]
    pub fn xcrun_inherit(&self, args: &[&str]) -> Outcome {
        self.xcrun_inherit_with(args, Vec::new())
    }

    #[inline]
    pub fn xcrun_inherit_with(&self, args: &[&str], env: Vec<(String, String)>) -> Outcome {
        let mut cmd = self.cmd(XCRUN, args);
        cmd.env.extend(env);
        self.inherit(&cmd)
    }
}

fn signal_code(signal: i32) -> u8 {
    exit_byte(Some(128i32.saturating_add(signal)))
}

#[must_use]
#[inline]
pub fn short_version(plist: &str) -> Option<&str> {
    let after = plist.split_once("<key>CFBundleShortVersionString</key>")?.1;
    let value = after.split_once("<string>")?.1;
    Some(value.split_once("</string>")?.0.trim())
}

pub(crate) fn components(version: &str) -> [u64; 3] {
    let mut found = [0; 3];
    for (slot, part) in found.iter_mut().zip(version.split('.')) {
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        match digits.parse() {
            Ok(number) if !digits.is_empty() => *slot = number,
            _ => break,
        }
    }
    found
}

pub(crate) fn newest(versions: &[String]) -> &str {
    versions.iter().fold("", |best, version| {
        if best.is_empty() || components(version) > components(best) {
            version
        } else {
            best
        }
    })
}

#[must_use]
#[inline]
pub fn version_matches(want: &str, have: &str) -> bool {
    !want.is_empty() && components(want) == components(have)
}

fn installed(developer_dir: &Path, want: &str) -> bool {
    let plist = developer_dir
        .parent()
        .map(|contents| contents.join("version.plist"))
        .and_then(|path| fs::read_to_string(path).ok());
    plist
        .as_deref()
        .and_then(short_version)
        .is_some_and(|have| version_matches(want, have))
}

#[inline]
pub fn developer_dir(
    version: &str,
    preset: Option<&str>,
    applications: &Path,
) -> Result<PathBuf, Failure> {
    if version.is_empty() {
        return Err(usage("no Xcode version is configured for this program"));
    }
    if let Some(preset) = preset
        .map(PathBuf::from)
        .filter(|dir| installed(dir, version))
    {
        return Ok(preset);
    }
    app_bundles(applications)?
        .into_iter()
        .map(|app| app.join("Contents/Developer"))
        .find(|dir| installed(dir, version))
        .ok_or_else(|| {
            missing(format!(
                "Xcode {version} is not installed under {}; install it or select another one with apple.xcode",
                applications.display()
            ))
        })
}

#[inline]
pub fn for_launcher(env: Env<'_>) -> Result<PathBuf, Failure> {
    let version = env("DX_XCODE_VERSION").unwrap_or_default();
    developer_dir(
        &version,
        env("DEVELOPER_DIR").as_deref(),
        Path::new(APPLICATIONS),
    )
}

#[inline]
pub fn for_test_runner(env: Env<'_>) -> Result<PathBuf, Failure> {
    if let Some(version) = env("XCODE_VERSION_OVERRIDE") {
        return developer_dir(
            &version,
            env("DEVELOPER_DIR").as_deref(),
            Path::new(APPLICATIONS),
        );
    }
    env("DEVELOPER_DIR").map(PathBuf::from).ok_or_else(|| {
        usage("neither XCODE_VERSION_OVERRIDE nor DEVELOPER_DIR is set; the test runner selects no Xcode")
    })
}
