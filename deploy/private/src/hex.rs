use crate::config::{stderr_line, stdout_line};
use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, deploy_build_mode, env_or_empty, exit_text,
    pages_redact, placeholder_refusal, resolve_version, run_publish, scrubbed_command, tail_lines,
};
use crate::stage::{
    StageError, package_relative_paths, stage_mapped, tempfile_stage_dir, which_on_path,
};
use core::error::Error;
use core::fmt;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_ecosystems::Ecosystem;
use dx_process_core::capture::Captured;
use dx_process_core::capture::RunError;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const HEX_GATE: OwnerGate = OwnerGate {
    tool: "hex_deploy",
    action: "publish",
    credentials: &["HEX_API_TOKEN"],
    approved: "HEX_PUBLISH_APPROVED",
};

const HEX_CHILD_ENV_EXTRA: &[&str] = &["ERL_LIBS", "ERL_ROOTDIR", "HEX_HOME", "MIX_HOME"];

const HEX_FAILURE_LINES: usize = 40;

#[derive(Debug)]
pub(crate) enum HexError {
    Io(PathIoError),
    NoAppSrc,
    Paths(io::Error),
    Refused(String),
    Run(RunError),
    Stage(StageError),
    TempDir(io::Error),
    ToolFailed {
        command: String,
        status: String,
        lines: Vec<String>,
    },
    UnknownTool {
        tool: String,
    },
}

impl fmt::Display for HexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::UnknownTool { ref tool } => {
                write!(f, "hex_deploy: unknown tool \"{tool}\": want mix or rebar3")
            }
            Self::Paths(ref source) | Self::TempDir(ref source) => {
                write!(f, "hex_deploy: {source}")
            }
            Self::Stage(ref source) => write!(f, "hex_deploy: {source}"),
            Self::NoAppSrc => f.write_str("hex_deploy: package has no .app.src file; refusing"),
            Self::Refused(ref message) => f.write_str(message),
            Self::Io(ref source) => write!(f, "hex_deploy: {source}"),
            Self::Run(ref source) => write!(f, "hex_deploy: {source}"),
            Self::ToolFailed {
                ref command,
                ref status,
                ref lines,
            } => {
                write!(f, "hex_deploy: {command} failed with {status}")?;
                for line in lines {
                    write!(f, "\nhex: {line}")?;
                }
                Ok(())
            }
        }
    }
}

impl Error for HexError {
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Paths(ref source) | Self::TempDir(ref source) => Some(source),
            Self::Stage(ref source) => Some(source),
            Self::Io(ref source) => Some(source),
            Self::Run(ref source) => Some(source),
            Self::UnknownTool { tool: ref _tool } => None,
            Self::NoAppSrc | Self::Refused(_) => None,
            Self::ToolFailed {
                command: ref _command,
                status: ref _status,
                lines: ref _lines,
            } => None,
        }
    }
}

fn hex_manifest(tool: &str) -> Result<&'static str, HexError> {
    match tool {
        "mix" => Ok(Ecosystem::Hex.manifest_name()),
        "rebar3" => Ok("rebar.config"),
        _ => Err(HexError::UnknownTool {
            tool: tool.to_owned(),
        }),
    }
}

pub(crate) fn hex_package_paths(
    package_files: &[PathBuf],
    tool: &str,
) -> io::Result<Vec<(PathBuf, String)>> {
    let manifest = hex_manifest(tool)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error.to_string()))?;
    package_relative_paths(package_files, manifest, "hex_deploy")
}

fn first_quoted(text: &str) -> Option<&str> {
    let (_, rest) = text.split_once('"')?;
    Some(rest.split_once('"')?.0)
}

pub(crate) fn mix_version(text: &str) -> Option<String> {
    let line_with = |prefix: &str| {
        text.lines()
            .filter_map(|line| line.trim().strip_prefix(prefix))
            .find_map(|rest| first_quoted(rest.split('#').next().unwrap_or("")))
    };
    line_with("@version")
        .or_else(|| line_with("version:"))
        .map(str::to_owned)
}

pub(crate) fn app_src_version(text: &str) -> Option<String> {
    let (_, rest) = text.split_once("{vsn")?;
    let (inner, _) = rest.split_once('}')?;
    let tail = inner.trim_start().strip_prefix(',')?;
    first_quoted(tail).map(str::to_owned)
}

fn hex_version_refusal(
    staging: &Path,
    mapped: &[(PathBuf, String)],
    tool: &str,
    version: &str,
) -> Result<String, HexError> {
    let (file, found) = if tool == "mix" {
        let file = Ecosystem::Hex.manifest_name();
        let text = path_io::read_to_string(&staging.join(file)).map_err(HexError::Io)?;
        (file.to_owned(), mix_version(&text))
    } else {
        let Some(entry) = mapped.iter().find(|pair| pair.1.ends_with(".app.src")) else {
            return Err(HexError::NoAppSrc);
        };
        let rel = &entry.1;
        let text = path_io::read_to_string(&staging.join(rel)).map_err(HexError::Io)?;
        (rel.clone(), app_src_version(&text))
    };
    resolve_version("hex_deploy", &file, found.as_deref(), version).map_err(HexError::Refused)
}

fn hex_failure_lines(out: &Captured, key: &str) -> Vec<String> {
    let text = pages_redact(
        &format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
        key,
    );
    tail_lines(
        text.lines().filter(|line| !line.is_empty()),
        HEX_FAILURE_LINES,
    )
}

fn hex_run(program: &Path, args: &[&str], dir: &Path, key: &str) -> Result<(), HexError> {
    let home = tempfile_stage_dir("hex-home-").map_err(HexError::TempDir)?;
    let home_text = home.to_string_lossy().into_owned();
    let mut cmd = scrubbed_command(
        program,
        &[PUBLISH_CHILD_ENV_KEEP, HEX_CHILD_ENV_EXTRA],
        &[
            ("HOME", home_text.as_str()),
            ("USERPROFILE", home_text.as_str()),
            ("HEX_API_KEY", key),
        ],
    );
    let _: &mut Command = cmd.args(args).current_dir(dir);
    let ran = run_publish(&mut cmd);
    dx_atomic_fs::discard_dir(&home);
    let output = ran.map_err(HexError::Run)?;
    if output.success() {
        return Ok(());
    }
    Err(HexError::ToolFailed {
        command: format!("{} {}", program.display(), args.join(" ")),
        status: exit_text(&output),
        lines: hex_failure_lines(&output, key),
    })
}

fn hex_build_args<'input>(tool: &str, tarball: &'input str) -> Vec<&'input str> {
    if tool == "mix" {
        vec!["hex.build", "-o", tarball]
    } else {
        vec!["hex", "build"]
    }
}

fn hex_publish_args(tool: &str) -> Vec<&'static str> {
    if tool == "mix" {
        vec!["hex.publish", "--yes"]
    } else {
        vec!["hex", "publish", "--yes"]
    }
}

fn hex_stage_checked(
    files: &[PathBuf],
    dir: &Path,
    tool: &str,
    version: &str,
) -> Result<String, HexError> {
    let mapped = hex_package_paths(files, tool).map_err(HexError::Paths)?;
    stage_mapped(&mapped, dir).map_err(HexError::Stage)?;
    hex_version_refusal(dir, &mapped, tool, version)
}

pub(crate) fn hex_main(
    package_rlocs: &[String],
    package_name: &str,
    version: &str,
    tool: &str,
    argv: &[String],
) -> i32 {
    let Some(run) = DeployRun::start(
        "hex_deploy",
        "the package is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    if let Err(error) = hex_manifest(tool) {
        stderr_line(format_args!("{error}"));
        return 1;
    }
    let mut files = Vec::new();
    for rloc in package_rlocs.iter().filter(|text| !text.is_empty()) {
        let Some(path) = run.resolve(rloc) else {
            return 1;
        };
        files.push(path);
    }
    if OwnerGate::requested(env_or_empty) {
        return hex_publish(&files, package_name, version, tool);
    }
    let house = run.outdir().join(format!("{package_name}-hex"));
    let package_dir = house.join("package");
    dx_atomic_fs::discard_dir(&house);
    let staged = path_io::create_dir_all(&package_dir)
        .map_err(HexError::Io)
        .and_then(|()| hex_stage_checked(&files, &package_dir, tool, version));
    let staged_version = match staged {
        Ok(found) => found,
        Err(error) => {
            stderr_line(format_args!("{error}"));
            return 1;
        }
    };
    let tarball = house.join(format!("{package_name}-{staged_version}.tar"));
    match which_on_path(tool) {
        Some(program) => {
            let tarball_text = tarball.to_string_lossy().into_owned();
            let build_args = hex_build_args(tool, &tarball_text);
            if let Err(error) = hex_run(&program, &build_args, &package_dir, "") {
                stderr_line(format_args!("{error}"));
                return 1;
            }
        }
        None => stdout_line(format_args!(
            "hex_deploy: {tool} not found on PATH; skipped the hex build"
        )),
    }
    stdout_line(format_args!(
        "hex_deploy: staged {package_name} {staged_version} (build_mode: {})",
        deploy_build_mode()
    ));
    stdout_line(format_args!("  package: {}", package_dir.display()));
    if tarball.is_file() {
        stdout_line(format_args!("  tarball: {}", tarball.display()));
    }
    0
}

fn hex_publish(files: &[PathBuf], package_name: &str, version: &str, tool: &str) -> i32 {
    let secrets = match HEX_GATE.authorize(env_or_empty) {
        Ok(secrets) => secrets,
        Err(error) => {
            stderr_line(format_args!("{error}"));
            return 1;
        }
    };
    let Some(program) = which_on_path(tool) else {
        stderr_line(format_args!(
            "hex_deploy: {tool} not found on PATH; refusing"
        ));
        return 1;
    };
    let staging = match tempfile_stage_dir("hex-publish-") {
        Ok(dir) => dir,
        Err(error) => {
            stderr_line(format_args!("hex_deploy: {error}"));
            return 1;
        }
    };
    let published = hex_stage_checked(files, &staging, tool, version).and_then(|resolved| {
        if let Some(error) = placeholder_refusal("hex_deploy", &resolved) {
            return Err(HexError::Refused(error));
        }
        hex_run(
            &program,
            &hex_publish_args(tool),
            &staging,
            secrets.get("HEX_API_TOKEN"),
        )
        .map(|()| resolved)
    });
    dx_atomic_fs::discard_dir(&staging);
    match published {
        Ok(done) => {
            stdout_line(format_args!("hex_deploy: published {package_name} {done}"));
            0
        }
        Err(error) => {
            stderr_line(format_args!("{error}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use std::fs;

    fn write(root: &Path, rel: &str, text: &str) -> PathBuf {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(&path, text).expect("write");
        path
    }

    #[test]
    fn mix_version_reads_attribute_or_project_field() {
        assert_eq!(
            mix_version("  @version \"1.2.3\"\n  version: @version,\n"),
            Some("1.2.3".to_owned())
        );
        assert_eq!(
            mix_version("[app: :demo, version: \"0.4.0\", deps: []]\n  version: \"0.4.0\",\n"),
            Some("0.4.0".to_owned())
        );
        assert_eq!(mix_version("version: @other,\n"), None);
        assert_eq!(mix_version(""), None);
    }

    #[test]
    fn app_src_version_reads_vsn() {
        let text = "{application, demo,\n [{vsn, \"1.0.1\"},\n  {modules, []}]}.\n";
        assert_eq!(app_src_version(text), Some("1.0.1".to_owned()));
        assert_eq!(app_src_version("{vsn, git}"), None);
        assert_eq!(app_src_version("{application, demo, []}."), None);
    }

    #[test]
    fn version_must_match_target() {
        let scratch = scratch_dir();
        let root = scratch.path().join("in");
        let files = vec![
            write(
                &root,
                Ecosystem::Hex.manifest_name(),
                "version: \"1.0.0\",\n",
            ),
            write(&root, "lib/demo.ex", ""),
        ];
        let staging = scratch.path().join("staging");
        assert_eq!(
            hex_stage_checked(&files, &staging, "mix", "1.0.0").expect("matching version"),
            "1.0.0"
        );
        assert_eq!(
            hex_stage_checked(&files, &staging, "mix", "").expect("declared version"),
            "1.0.0"
        );
        let error = hex_stage_checked(&files, &staging, "mix", "2.0.0").expect_err("mismatch");
        assert!(matches!(error, HexError::Refused(_)), "{error:?}");
        assert!(
            error.to_string().contains(&format!(
                "{} declares version 1.0.0, BUILD declares 2.0.0",
                Ecosystem::Hex.manifest_name()
            )),
            "{error}"
        );

        let erl = scratch.path().join("erl");
        let erl_files = vec![
            write(&erl, "rebar.config", "{erl_opts, []}.\n"),
            write(
                &erl,
                "src/demo.app.src",
                "{application, demo, [{vsn, \"0.2.0\"}]}.\n",
            ),
        ];
        let erl_staging = scratch.path().join("erl_staging");
        assert_eq!(
            hex_stage_checked(&erl_files, &erl_staging, "rebar3", "0.2.0")
                .expect("matching version"),
            "0.2.0"
        );
        assert_eq!(
            hex_stage_checked(&erl_files, &erl_staging, "rebar3", "").expect("declared version"),
            "0.2.0"
        );
        let erl_error =
            hex_stage_checked(&erl_files, &erl_staging, "rebar3", "0.3.0").expect_err("mismatch");
        assert!(matches!(erl_error, HexError::Refused(_)), "{erl_error:?}");
        let unknown = hex_stage_checked(&erl_files, &erl_staging, "gleam", "0.2.0")
            .expect_err("unknown tool");
        assert!(matches!(unknown, HexError::Paths(_)), "{unknown:?}");
        assert!(unknown.to_string().contains("unknown tool"), "{unknown}");

        let latin = scratch.path().join("latin");
        let app_src = write(&latin, "src/demo.app.src", "");
        fs::write(&app_src, b"\xff").expect("write");
        let latin_files = vec![write(&latin, "rebar.config", "{erl_opts, []}.\n"), app_src];
        let latin_staging = scratch.path().join("latin_staging");
        let unreadable = hex_stage_checked(&latin_files, &latin_staging, "rebar3", "")
            .expect_err("not utf-8");
        assert!(matches!(unreadable, HexError::Io(_)), "{unreadable:?}");
    }

    #[test]
    fn package_root_needs_the_tool_manifest() {
        let scratch = scratch_dir();
        let files = vec![write(scratch.path(), "src/demo.app.src", "")];
        let error = hex_package_paths(&files, "rebar3").expect_err("no rebar.config");
        assert!(error.to_string().contains("no rebar.config"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn hex_run_hides_key_and_uses_empty_home() {
        let scratch = scratch_dir();
        let fake = scratch.path().join("mix");
        dx_testing::executable_script(
            &fake,
            "#!/bin/sh\necho \"key $HEX_API_KEY\" >&2\n[ -z \"$(ls -A \"$HOME\")\" ] && echo \"home empty\" >&2\nexit 1\n",
        );
        let error = hex_run(&fake, &["hex.publish", "--yes"], scratch.path(), "s3cret")
            .expect_err("publish fails");
        assert!(
            matches!(error, HexError::ToolFailed { command: ref _command, status: ref _status, lines: ref _lines }),
            "{error:?}"
        );
        let message = error.to_string();
        assert!(
            message.contains("hex.publish --yes failed with"),
            "{message}"
        );
        assert!(message.contains("\nhex: key [redacted]"), "{message}");
        assert!(message.contains("\nhex: home empty"), "{message}");
        assert!(!message.contains("s3cret"), "{message}");
        fs::write(&fake, "#!/bin/sh\nexit 0\n").expect("rewrite");
        hex_run(&fake, &[], scratch.path(), "").expect("tool succeeds");
    }
}
