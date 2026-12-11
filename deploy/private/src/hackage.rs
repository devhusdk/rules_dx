use crate::archive::{LISTING_LIMITS, basename};
use crate::config::{stderr_line, stdout_line};
use crate::run::{
    DeployRun, IdentityMismatch, OwnerGate, PUBLISH_CHILD_ENV_KEEP, check_package_version,
    deploy_build_mode, env_or_empty, exit_text, pages_redact, placeholder_refusal, print_redacted,
    run_publish, scrubbed_command,
};
use crate::stage::{PrivateConfigDir, copy_verified, plain_token_refusal, which_on_path};
use core::error::Error;
use core::fmt;
use std::fs;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) const HACKAGE_GATE: OwnerGate = OwnerGate {
    tool: "hackage_deploy",
    action: "upload",
    credentials: &["HACKAGE_API_TOKEN"],
    approved: "HACKAGE_PUBLISH_APPROVED",
};

const CABAL_CHILD_ENV_EXTRA: &[&str] = &["CABAL_DIR", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"];

#[derive(Debug)]
pub(crate) enum HackageError {
    BadFileName {
        file_name: String,
    },
    CabalMismatch {
        member: String,
        name: String,
        declared: String,
        package: String,
        version: String,
    },
    InvalidSdist {
        file_name: String,
        source: io::Error,
    },
    NoCabal {
        file_name: String,
        member: String,
    },
    NotTarGz {
        file_name: String,
    },
    Open {
        path: PathBuf,
        source: io::Error,
    },
    PackageMismatch {
        actual: String,
        expected: String,
    },
    ReadCabal {
        member: String,
        source: io::Error,
    },
    VersionMismatch {
        actual: String,
        expected: String,
    },
}

impl fmt::Display for HackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::NotTarGz { ref file_name } => write!(f, "{file_name} is not a .tar.gz sdist"),
            Self::BadFileName { ref file_name } => {
                write!(f, "{file_name} is not named <package>-<version>.tar.gz")
            }
            Self::Open {
                ref path,
                ref source,
            } => write!(f, "cannot open {}: {source}", path.display()),
            Self::ReadCabal {
                ref member,
                ref source,
            } => write!(f, "cannot read {member}: {source}"),
            Self::InvalidSdist {
                ref file_name,
                ref source,
            } => {
                write!(f, "{file_name} is not a valid sdist: {source}")
            }
            Self::CabalMismatch {
                ref member,
                ref name,
                ref declared,
                ref package,
                ref version,
            } => write!(
                f,
                "{member} declares {name} {declared}, but the sdist is named {package} {version}"
            ),
            Self::NoCabal {
                ref file_name,
                ref member,
            } => write!(f, "{file_name} has no {member}"),
            Self::PackageMismatch {
                ref actual,
                ref expected,
            } => write!(
                f,
                "package mismatch: sdist declares {actual}, BUILD declares {expected}"
            ),
            Self::VersionMismatch {
                ref actual,
                ref expected,
            } => write!(
                f,
                "version mismatch: .cabal declares {actual}, BUILD declares {expected}"
            ),
        }
    }
}

impl Error for HackageError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Open {
                ref source,
                path: ref _path,
            } => Some(source),
            Self::ReadCabal {
                ref source,
                member: ref _member,
            } => Some(source),
            Self::InvalidSdist {
                ref source,
                file_name: ref _file_name,
            } => Some(source),
            Self::NotTarGz {
                file_name: ref _file_name,
            }
            | Self::BadFileName {
                file_name: ref _file_name,
            } => None,
            Self::CabalMismatch {
                member: ref _member,
                name: ref _name,
                declared: ref _declared,
                package: ref _package,
                version: ref _version,
            } => None,
            Self::NoCabal {
                file_name: ref _file_name,
                member: ref _member,
            } => None,
            Self::PackageMismatch {
                actual: ref _actual,
                expected: ref _expected,
            }
            | Self::VersionMismatch {
                actual: ref _actual,
                expected: ref _expected,
            } => None,
        }
    }
}

impl From<IdentityMismatch> for HackageError {
    fn from(mismatch: IdentityMismatch) -> Self {
        match mismatch {
            IdentityMismatch::Package { actual, expected } => {
                Self::PackageMismatch { actual, expected }
            }
            IdentityMismatch::Version { actual, expected } => {
                Self::VersionMismatch { actual, expected }
            }
        }
    }
}

fn cabal_field<'input>(text: &'input str, key: &str) -> Option<&'input str> {
    text.lines()
        .filter(|line| !line.starts_with(char::is_whitespace))
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim().eq_ignore_ascii_case(key).then(|| value.trim())
        })
}

pub(crate) fn hackage_read_identity(sdist: &Path) -> Result<(String, String), HackageError> {
    let file_name = sdist
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let stem = file_name
        .strip_suffix(".tar.gz")
        .ok_or_else(|| HackageError::NotTarGz {
            file_name: file_name.to_owned(),
        })?;
    let (package, version) = stem
        .rsplit_once('-')
        .filter(|pair| !pair.0.is_empty() && !pair.1.is_empty())
        .ok_or_else(|| HackageError::BadFileName {
            file_name: file_name.to_owned(),
        })?;
    let member = format!("{stem}/{package}.cabal");
    let open = File::open(sdist).map_err(|source| HackageError::Open {
        path: sdist.to_path_buf(),
        source,
    })?;
    let mut text: Option<io::Result<String>> = None;
    dx_archive::visit(
        open,
        dx_archive::Format::TarGz,
        LISTING_LIMITS,
        |path, _, body| {
            if text.is_some() || path != member {
                return Ok(());
            }
            let mut read = String::new();
            text = Some(body.take(1 << 20).read_to_string(&mut read).map(|_| read));
            Ok(())
        },
    )
    .map_err(|source| HackageError::InvalidSdist {
        file_name: file_name.to_owned(),
        source,
    })?;
    let Some(read_result) = text else {
        return Err(HackageError::NoCabal {
            file_name: file_name.to_owned(),
            member,
        });
    };
    let cabal_text = read_result.map_err(|source| HackageError::ReadCabal {
        member: member.clone(),
        source,
    })?;
    let name = cabal_field(&cabal_text, "name").unwrap_or_default();
    let declared = cabal_field(&cabal_text, "version").unwrap_or_default();
    if name != package || declared != version {
        return Err(HackageError::CabalMismatch {
            member,
            name: name.to_owned(),
            declared: declared.to_owned(),
            package: package.to_owned(),
            version: version.to_owned(),
        });
    }
    Ok((name.to_owned(), declared.to_owned()))
}

pub(crate) fn hackage_check_identity(
    actual: &(String, String),
    expected_package: &str,
    expected_version: &str,
) -> Result<(), HackageError> {
    check_package_version(actual, expected_package, expected_version, |left, right| {
        left == right
    })
    .map_err(Into::into)
}

fn hackage_upload_command(cabal: &Path, sdist: &Path, config: &Path) -> Command {
    let config_text = config.to_string_lossy();
    let mut cmd = scrubbed_command(
        cabal,
        &[PUBLISH_CHILD_ENV_KEEP, CABAL_CHILD_ENV_EXTRA],
        &[("CABAL_CONFIG", config_text.as_ref())],
    );
    let _: &mut Command = cmd.arg("upload").arg("--publish").arg(sdist);
    cmd
}

fn write_cabal_config(dir: &PrivateConfigDir, token: &str) -> io::Result<PathBuf> {
    dir.write(
        "config",
        &format!(
            "hackage-token: {token}\nrepository hackage.haskell.org\n  url: https://hackage.haskell.org/\n"
        ),
    )
}

fn hackage_live_upload(
    cabal: &Path,
    sdist: &Path,
    token: &str,
    package: &str,
    version: &str,
) -> i32 {
    if let Some(refusal) = plain_token_refusal("hackage_deploy", token, &[]) {
        stderr_line(format_args!("{refusal}"));
        return 1;
    }
    let dir = match PrivateConfigDir::create("dx-hackage-") {
        Ok(dir) => dir,
        Err(error) => {
            stderr_line(format_args!(
                "hackage_deploy: cannot create the private config dir: {error}"
            ));
            return 1;
        }
    };
    let config = match write_cabal_config(&dir, token) {
        Ok(config) => config,
        Err(error) => {
            stderr_line(format_args!(
                "hackage_deploy: cannot write the private config: {error}"
            ));
            return 1;
        }
    };
    let mut cmd = hackage_upload_command(cabal, sdist, &config);
    match run_publish(&mut cmd) {
        Ok(out) if out.success() => {
            print_redacted(&out, token);
            stdout_line(format_args!("hackage_deploy: uploaded {package} {version}"));
            0
        }
        Ok(out) => {
            print_redacted(&out, token);
            stderr_line(format_args!(
                "hackage_deploy: cabal failed with {}",
                exit_text(&out)
            ));
            1
        }
        Err(error) => {
            stderr_line(format_args!(
                "hackage_deploy: {}",
                pages_redact(&error.to_string(), token)
            ));
            1
        }
    }
}

pub(crate) fn hackage_main(
    sdist_rloc: &str,
    target_name: &str,
    expected_package: &str,
    expected_version: &str,
    argv: &[String],
) -> i32 {
    let Some(run) = DeployRun::start(
        "hackage_deploy",
        "the upload is exactly the sdist pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let Some(sdist) = run.resolve(sdist_rloc) else {
        return 1;
    };
    let identity = match hackage_read_identity(&sdist).and_then(|identity| {
        hackage_check_identity(&identity, expected_package, expected_version).map(|()| identity)
    }) {
        Ok(identity) => identity,
        Err(error) => {
            stderr_line(format_args!("hackage_deploy: {target_name}: {error}"));
            return 1;
        }
    };
    let (package, version) = (identity.0.as_str(), identity.1.as_str());
    if OwnerGate::requested(env_or_empty) {
        if let Some(refusal) = placeholder_refusal("hackage_deploy", version) {
            stderr_line(format_args!("{refusal}"));
            return 1;
        }
        let secrets = match HACKAGE_GATE.authorize(env_or_empty) {
            Ok(secrets) => secrets,
            Err(error) => {
                stderr_line(format_args!("{error}"));
                return 1;
            }
        };
        let Some(cabal) = which_on_path("cabal") else {
            stderr_line(format_args!(
                "hackage_deploy: 'cabal' CLI not found on PATH"
            ));
            return 1;
        };
        return hackage_live_upload(
            &cabal,
            &sdist,
            secrets.get("HACKAGE_API_TOKEN"),
            package,
            version,
        );
    }
    let staged = basename(&sdist).and_then(|base| {
        let dir = run.outdir().join(format!("{target_name}-sdist"));
        fs::create_dir_all(&dir)?;
        let dest = dir.join(base);
        drop(copy_verified(&sdist, &dest)?);
        Ok(dest)
    });
    report_staged(staged, package, version)
}

fn report_staged(staged: io::Result<PathBuf>, package: &str, version: &str) -> i32 {
    match staged {
        Ok(dest) => {
            stdout_line(format_args!(
                "hackage_deploy: staged {package} {version} (build_mode: {})",
                deploy_build_mode()
            ));
            stdout_line(format_args!("  sdist: {}", dest.display()));
            0
        }
        Err(error) => {
            stderr_line(format_args!("hackage_deploy: {error}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;

    const CABAL: &str =
        "cabal-version: 2.4\nName: demo\nversion:  1.2.0\n\nlibrary\n  version: 9\n";

    #[test]
    fn upload_keeps_the_token_off_argv_and_errors() {
        let token = "fake-hackage-token-7731";
        let dir = dx_test_scratch::scratch("dx-deploy-").unwrap();
        let private = PrivateConfigDir::create("dx-hackage-test-").unwrap();
        let config = write_cabal_config(&private, token).unwrap();
        let mut cmd = hackage_upload_command(
            &dir.path().join("no-such-cabal"),
            Path::new("p.tar.gz"),
            &config,
        );
        assert!(
            cmd.get_args()
                .all(|arg| !arg.to_string_lossy().contains(token))
        );
        let env = cmd
            .get_envs()
            .find(|pair| pair.0 == "CABAL_CONFIG")
            .and_then(|pair| pair.1)
            .unwrap();
        assert_eq!(Path::new(env), config);
        let text = fs::read_to_string(&config).unwrap();
        assert!(text.contains(token));
        assert!(text.contains("url: https://hackage.haskell.org/\n"));
        assert!(!text.contains("http://"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&config).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let error = run_publish(&mut cmd).unwrap_err();
        assert!(!error.to_string().contains(token));
    }

    #[test]
    fn upload_refuses_whitespace_tokens() {
        assert!(plain_token_refusal("hackage_deploy", "a b", &[]).is_some());
        assert!(plain_token_refusal("hackage_deploy", "a\nb", &[]).is_some());
        assert!(plain_token_refusal("hackage_deploy", "abc", &[]).is_none());
    }

    #[test]
    fn stub_cabal_output_never_holds_the_token() {
        let token = "fake-hackage-token-4402";
        let dir = dx_test_scratch::scratch("dx-deploy-").unwrap();
        let stub = dir
            .path()
            .join(format!("echo-args{}", std::env::consts::EXE_SUFFIX));
        dx_testing::copy_executable(&dx_testing::env_file("DX_STUB_TOOL"), &stub);
        let private = PrivateConfigDir::create("dx-hackage-test-").unwrap();
        let config = write_cabal_config(&private, token).unwrap();
        let mut cmd = hackage_upload_command(&stub, Path::new("p.tar.gz"), &config);
        let out = run_publish(&mut cmd).unwrap();
        assert!(out.success());
        let shown = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(shown.contains("upload"));
        assert!(!shown.contains(token));
    }

    fn write_sdist(dir: &Path, file_name: &str, entry: &str, cabal: &str) -> PathBuf {
        let mut tar = dx_archive::TarWriter::new();
        tar.add_file(entry, cabal.as_bytes(), 0o644)
            .expect("append");
        let path = dir.join(file_name);
        fs::write(&path, tar.finish().expect("finish tar.gz")).expect("write sdist");
        path
    }

    #[test]
    fn refuses_an_sdist_with_a_dot_dot_member() {
        let dir = scratch_dir();
        let sdist = dir.path().join("demo-1.2.0.tar.gz");
        fs::write(&sdist, raw_tar_gz("../demo.cabal", CABAL.as_bytes())).expect("write");
        let error = hackage_read_identity(&sdist)
            .expect_err("dot dot")
            .to_string();
        assert!(error.contains("is not a valid sdist"), "{error}");
        assert!(error.contains("'..'"), "{error}");
    }

    #[test]
    fn reads_identity_from_the_cabal_file() {
        let dir = scratch_dir();
        let sdist = write_sdist(
            dir.path(),
            "demo-1.2.0.tar.gz",
            "demo-1.2.0/demo.cabal",
            CABAL,
        );
        let identity = hackage_read_identity(&sdist).expect("identity");
        assert_eq!(identity, ("demo".to_owned(), "1.2.0".to_owned()));
        hackage_check_identity(&identity, "demo", "1.2.0").expect("declared identity");
        hackage_check_identity(&identity, "", "").expect("no declared identity");
        assert!(
            hackage_check_identity(&identity, "", "1.2.1")
                .expect_err("version")
                .to_string()
                .contains("BUILD declares 1.2.1")
        );
        assert!(
            hackage_check_identity(&identity, "other", "")
                .expect_err("package")
                .to_string()
                .contains("BUILD declares other")
        );
    }

    #[test]
    fn rejects_a_cabal_version_that_differs_from_the_file_name() {
        let dir = scratch_dir();
        let sdist = write_sdist(
            dir.path(),
            "demo-1.3.0.tar.gz",
            "demo-1.3.0/demo.cabal",
            CABAL,
        );
        let error = hackage_read_identity(&sdist)
            .expect_err("mismatch")
            .to_string();
        assert!(error.contains("declares demo 1.2.0, but the sdist is named demo 1.3.0"));
    }

    #[test]
    fn rejects_bad_names_and_missing_cabal_files() {
        let dir = scratch_dir();
        let plain = dir.path().join("demo.zip");
        fs::write(&plain, b"x").expect("write");
        assert!(
            hackage_read_identity(&plain)
                .expect_err("suffix")
                .to_string()
                .contains("not a .tar.gz")
        );
        let unversioned = write_sdist(dir.path(), "demo.tar.gz", "demo/demo.cabal", CABAL);
        assert!(
            hackage_read_identity(&unversioned)
                .expect_err("name")
                .to_string()
                .contains("<package>-<version>")
        );
        let missing = write_sdist(
            dir.path(),
            "demo-1.2.0.tar.gz",
            "demo-1.2.0/other.cabal",
            CABAL,
        );
        assert!(
            hackage_read_identity(&missing)
                .expect_err("missing")
                .to_string()
                .contains("has no demo-1.2.0/demo.cabal")
        );
    }

    #[test]
    fn default_run_stages_the_sdist_and_live_run_needs_approval() {
        if env_test_in_child(
            "hackage::tests::default_run_stages_the_sdist_and_live_run_needs_approval",
        ) {
            return;
        }
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        drop(write_sdist(
            &runfiles,
            "demo-1.2.0.tar.gz",
            "demo-1.2.0/demo.cabal",
            CABAL,
        ));
        let outdir = scratch.path().join("out");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let runfiles_dir = runfiles.to_string_lossy().into_owned();
        let launch = |live: Option<&str>| {
            with_env(
                &[
                    ("RUNFILES_DIR", Some(runfiles_dir.as_str())),
                    ("RUNFILES_MANIFEST_FILE", None),
                    ("DX_DEPLOY_LIVE", live),
                    ("HACKAGE_PUBLISH_APPROVED", None),
                    ("HACKAGE_API_TOKEN", None),
                ],
                || hackage_main("demo-1.2.0.tar.gz", "demo", "demo", "1.2.0", &argv),
            )
        };
        assert_eq!(launch(None), 0i32);
        assert!(outdir.join("demo-sdist/demo-1.2.0.tar.gz").is_file());
        assert_eq!(launch(Some("1")), 1i32);
    }
}
