use crate::Env;
use crate::archive;
use crate::run;
use crate::run::{
    DeployRun, OwnerGate, PUBLISH_CHILD_ENV_KEEP, Refusal, deploy_build_mode, exit_text,
    placeholder_refusal, resolve_version, run_publish, scrubbed_command,
};
use crate::stage::{
    StageError, copy_verified, package_relative_paths, stage_mapped, tempfile_stage_dir,
};
use alloc::collections::BTreeSet;
use alloc::fmt;
use core::error;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_path::host::Os;
use dx_path_resolve::lookup;
use dx_process_core::capture;
use dx_process_core::capture::RunError;
use flate2::read::GzDecoder;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

pub(crate) const RUBYGEMS_GATE: OwnerGate = OwnerGate {
    tool: "rubygems_deploy",
    action: "push",
    credentials: &["RUBYGEMS_API_TOKEN"],
    approved: "RUBYGEMS_PUBLISH_APPROVED",
};

const GEM_CHILD_ENV_EXTRA: &[&str] = &["GEM_HOME", "GEM_PATH"];

const GEM_FAILURE_LINES: usize = 40;

#[derive(Debug)]
pub(crate) enum RubygemsError {
    Copy(io::Error),
    FileListMismatch {
        missing: Vec<String>,
        extra: Vec<String>,
    },
    GemFailed {
        step: &'static str,
        status: String,
        lines: Vec<String>,
    },
    Io(PathIoError),
    NameMismatch {
        found: Option<String>,
        target: String,
    },
    NoDataArchive {
        gem: PathBuf,
    },
    Paths(io::Error),
    Refused(Refusal),
    Run(RunError),
    Stage(StageError),
    TempDir(io::Error),
}

impl fmt::Display for RubygemsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Paths(ref source) | Self::TempDir(ref source) | Self::Copy(ref source) => {
                write!(f, "rubygems_deploy: {source}")
            }
            Self::Stage(ref source) => write!(f, "rubygems_deploy: {source}"),
            Self::Io(ref source) => write!(f, "rubygems_deploy: {source}"),
            Self::Run(ref source) => write!(f, "rubygems_deploy: {source}"),
            Self::NameMismatch {
                ref found,
                ref target,
            } => write!(
                f,
                "rubygems_deploy: gemspec is {}, target is {target}; refusing",
                found.as_deref().unwrap_or("(not a plain value)")
            ),
            Self::Refused(ref source) => write!(f, "{source}"),
            Self::NoDataArchive { ref gem } => {
                write!(f, "rubygems_deploy: {} has no data.tar.gz", gem.display())
            }
            Self::FileListMismatch {
                ref missing,
                ref extra,
            } => write!(
                f,
                "rubygems_deploy: gem file list differs from the sources; missing {missing:?}, unexpected {extra:?}; refusing"
            ),
            Self::GemFailed {
                step,
                ref status,
                ref lines,
            } => {
                write!(f, "rubygems_deploy: {step} failed with {status}")?;
                for line in lines {
                    write!(f, "\ngem: {line}")?;
                }
                Ok(())
            }
        }
    }
}

impl error::Error for RubygemsError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::Paths(ref source) | Self::TempDir(ref source) | Self::Copy(ref source) => {
                Some(source)
            }
            Self::Stage(ref source) => Some(source),
            Self::Io(ref source) => Some(source),
            Self::Refused(ref source) => Some(source),
            Self::Run(ref source) => Some(source),
            Self::NameMismatch { .. }
            | Self::NoDataArchive { .. }
            | Self::FileListMismatch { .. }
            | Self::GemFailed { .. } => None,
        }
    }
}

fn gemspec_value(text: &str, field: &str) -> Option<String> {
    for line in text.lines() {
        let line_trimmed = line.trim();
        let Some((left, right)) = line_trimmed.split_once('=') else {
            continue;
        };
        if left.trim_end().rsplit_once('.').map(|(_, last)| last) != Some(field) {
            continue;
        }
        let right_trimmed = right.trim();
        let mut chars = right_trimmed.chars();
        let quote = chars.next().filter(|ch| matches!(ch, '"' | '\''))?;
        return chars
            .as_str()
            .split_once(quote)
            .map(|(value, _)| value.to_owned());
    }
    None
}

fn gemspec_version(text: &str, gem_name: &str, version: &str) -> Result<String, RubygemsError> {
    let name = gemspec_value(text, "name");
    if name.as_deref() != Some(gem_name) {
        return Err(RubygemsError::NameMismatch {
            found: name,
            target: gem_name.to_owned(),
        });
    }
    resolve_version(
        "rubygems_deploy",
        &format!("{gem_name}.gemspec"),
        gemspec_value(text, "version").as_deref(),
        version,
    )
    .map_err(RubygemsError::Refused)
}

pub(crate) fn rubygems_package_paths(
    files: &[PathBuf],
    gem_name: &str,
) -> io::Result<Vec<(PathBuf, String)>> {
    package_relative_paths(files, &format!("{gem_name}.gemspec"), "rubygems_deploy")
}

fn gem_file_list(gem: &Path) -> Result<BTreeSet<String>, RubygemsError> {
    let fail = |source: io::Error| {
        RubygemsError::Io(PathIoError::Read {
            path: gem.to_path_buf(),
            source,
        })
    };
    let file = File::open(gem).map_err(fail)?;
    let mut paths = None;
    dx_archive::visit(
        file,
        dx_archive::Format::Tar,
        archive::LISTING_LIMITS,
        |name, _, body| {
            if paths.is_none() && name == "data.tar.gz" {
                let mut found = BTreeSet::new();
                dx_archive::visit_tar(
                    GzDecoder::new(body),
                    archive::LISTING_LIMITS,
                    |inner, kind, _| {
                        if kind == dx_archive::EntryKind::File {
                            let _unused = found.insert(inner.to_owned());
                        }
                        Ok(())
                    },
                )?;
                paths = Some(found);
            }
            Ok(())
        },
    )
    .map_err(fail)?;
    paths.ok_or_else(|| RubygemsError::NoDataArchive {
        gem: gem.to_path_buf(),
    })
}

fn file_list_refusal(
    packed: &BTreeSet<String>,
    mapped: &[(PathBuf, String)],
    gemspec: &str,
) -> Option<RubygemsError> {
    let want: BTreeSet<String> = mapped
        .iter()
        .map(|rel_row| {
            let (_, ref rel) = *rel_row;
            rel.clone()
        })
        .filter(|rel| rel != gemspec)
        .collect();
    if *packed == want {
        return None;
    }
    Some(RubygemsError::FileListMismatch {
        missing: want.difference(packed).cloned().collect(),
        extra: packed.difference(&want).cloned().collect(),
    })
}

fn gem_failure_lines(output: &capture::Captured, token: &str) -> Vec<String> {
    gem_stream_lines(&output.stdout, &output.stderr, token)
}

fn gem_stream_lines(stdout: &[u8], stderr: &[u8], token: &str) -> Vec<String> {
    let mut text = String::from_utf8_lossy(stdout).into_owned();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&String::from_utf8_lossy(stderr));
    if !token.is_empty() {
        text = text.replace(token, "[redacted]");
    }
    run::tail_lines(text.lines(), GEM_FAILURE_LINES)
}

fn gem_path(env: &Env, program: &Path) -> String {
    lookup::join_around(
        program.parent().map(Path::to_path_buf),
        env.var_os("PATH").unwrap_or_default(),
        [],
    )
    .map(|path| path.to_string_lossy().into_owned())
    .unwrap_or_default()
}

fn gem_build(
    env: &Env,
    program: &Path,
    staging: &Path,
    gem_name: &str,
    version: &str,
) -> Result<PathBuf, RubygemsError> {
    let gem = staging.join(format!("{gem_name}-{version}.gem"));
    let path = gem_path(env, program);
    let output = run_publish(
        scrubbed_command(
            env,
            program,
            &[PUBLISH_CHILD_ENV_KEEP, GEM_CHILD_ENV_EXTRA],
            &[("PATH", path.as_str())],
        )
        .current_dir(staging)
        .arg("build")
        .arg(format!("{gem_name}.gemspec"))
        .arg("--output")
        .arg(&gem),
    )
    .map_err(RubygemsError::Run)?;
    if !output.success() {
        return Err(RubygemsError::GemFailed {
            step: "gem build",
            status: exit_text(&output),
            lines: gem_failure_lines(&output, ""),
        });
    }
    Ok(gem)
}

fn gem_push(env: &Env, program: &Path, gem: &Path, token: &str) -> Result<(), RubygemsError> {
    let path = gem_path(env, program);
    let output = run_publish(
        scrubbed_command(
            env,
            program,
            &[PUBLISH_CHILD_ENV_KEEP, GEM_CHILD_ENV_EXTRA],
            &[("GEM_HOST_API_KEY", token), ("PATH", path.as_str())],
        )
        .arg("push")
        .arg(gem),
    )
    .map_err(RubygemsError::Run)?;
    if output.success() {
        return Ok(());
    }
    Err(RubygemsError::GemFailed {
        step: "gem push",
        status: exit_text(&output),
        lines: gem_failure_lines(&output, token),
    })
}

fn rubygems_build_checked(
    env: &Env,
    gem_program: &Path,
    mapped: &[(PathBuf, String)],
    staging: &Path,
    gem_name: &str,
    version: &str,
) -> Result<(PathBuf, String), RubygemsError> {
    stage_mapped(mapped, staging).map_err(RubygemsError::Stage)?;
    let gemspec = format!("{gem_name}.gemspec");
    let text = path_io::read_to_string(&staging.join(&gemspec)).map_err(RubygemsError::Io)?;
    let version_checked = gemspec_version(&text, gem_name, version)?;
    let gem = gem_build(env, gem_program, staging, gem_name, &version_checked)?;
    if let Some(error) = file_list_refusal(&gem_file_list(&gem)?, mapped, &gemspec) {
        return Err(error);
    }
    Ok((gem, version_checked))
}

const fn gem_name(os: Os) -> &'static str {
    match os {
        Os::Windows => "gem.cmd",
        _ => "gem",
    }
}

fn find_gem(run: &DeployRun, ruby_rloc: &str) -> Option<PathBuf> {
    let ruby = run.resolve(ruby_rloc)?;
    let name = gem_name(Os::host());
    let gem = ruby
        .parent()
        .map(|bin| bin.join(name))
        .filter(|gem| gem.is_file());
    if gem.is_none() {
        drop(writeln!(
            io::stderr(),
            "rubygems_deploy: no {name} next to {}",
            ruby.display()
        ));
    }
    gem
}

pub(crate) fn rubygems_main(
    env: &Env,
    gem_rlocs: &[String],
    gem_name: &str,
    version: &str,
    ruby_rloc: &str,
    argv: &[String],
) -> i32 {
    let Some(run) = DeployRun::start(
        env,
        "rubygems_deploy",
        "the gem is exactly the files pinned at analysis time",
        argv,
    ) else {
        return 1;
    };
    let live = OwnerGate::requested(|key: &str| env.or_empty(key));
    let secrets = if live {
        let Some(secrets) = RUBYGEMS_GATE.live_secrets(|key: &str| env.or_empty(key), None) else {
            return 1;
        };
        Some(secrets)
    } else {
        None
    };
    let mut files = Vec::new();
    for rloc in gem_rlocs.iter().filter(|item| !item.is_empty()) {
        let Some(path) = run.resolve(rloc) else {
            return 1;
        };
        files.push(path);
    }
    let Some(gem_program) = find_gem(&run, ruby_rloc) else {
        return 1;
    };
    let staging = match tempfile_stage_dir("rubygems-") {
        Ok(dir) => dir,
        Err(error) => {
            drop(writeln!(io::stderr(), "{}", RubygemsError::TempDir(error)));
            return 1;
        }
    };
    let built = rubygems_package_paths(&files, gem_name)
        .map_err(RubygemsError::Paths)
        .and_then(|mapped| {
            rubygems_build_checked(env, &gem_program, &mapped, &staging, gem_name, version)
        });
    let result = built.and_then(|(gem, version_next)| {
        if let Some(ref secrets_next) = secrets {
            if let Some(error) = placeholder_refusal("rubygems_deploy", &version_next) {
                return Err(RubygemsError::Refused(error));
            }
            gem_push(env, &gem_program, &gem, secrets_next.get("RUBYGEMS_API_TOKEN"))
                .map(|()| format!("rubygems_deploy: pushed {gem_name} {version_next}"))
        } else {
            let dest = run.outdir().join(format!("{gem_name}-{version_next}.gem"));
            drop(copy_verified(&gem, &dest).map_err(RubygemsError::Copy)?);
            let build_mode = deploy_build_mode(env);
            Ok(format!(
                "rubygems_deploy: staged {gem_name} {version_next} (build_mode: {build_mode})\n  gem: {}",
                dest.display()
            ))
        }
    });
    dx_atomic_fs::discard_dir(&staging);
    match result {
        Ok(message) => {
            drop(writeln!(io::stdout(), "{message}"));
            0
        }
        Err(message) => {
            drop(writeln!(io::stderr(), "{message}"));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::*;
    use std::fs;

    const GEMSPEC: &str = "Gem::Specification.new do |spec|\n  spec.name = \"demo\"\n  spec.version = '1.2.3'\n  spec.files = [\"lib/demo.rb\"]\nend\n";

    #[test]
    fn the_gem_program_is_a_cmd_shim_only_on_windows() {
        assert_eq!(gem_name(Os::Windows), "gem.cmd");
        assert_eq!(gem_name(Os::Linux), "gem");
        assert_eq!(gem_name(Os::Macos), "gem");
    }

    #[test]
    fn failure_lines_keep_stdout_and_stderr_apart() {
        assert_eq!(
            gem_stream_lines(b"Pushing gem", b"ERROR: denied for s3cr3t\n", "s3cr3t"),
            ["Pushing gem", "ERROR: denied for [redacted]"]
        );
        assert_eq!(
            gem_stream_lines(b"Pushing gem\n", b"ERROR: denied", ""),
            ["Pushing gem", "ERROR: denied"]
        );
        assert_eq!(
            gem_stream_lines(b"", b"ERROR: denied", ""),
            ["ERROR: denied"]
        );
    }

    #[test]
    fn gemspec_must_match_target() {
        assert_eq!(
            gemspec_version(GEMSPEC, "demo", "1.2.3").expect("matching version"),
            "1.2.3"
        );
        assert_eq!(
            gemspec_version(GEMSPEC, "demo", "").expect("declared version"),
            "1.2.3"
        );
        let wrong = gemspec_version(GEMSPEC, "other", "").expect_err("name refused");
        assert!(
            matches!(wrong, RubygemsError::NameMismatch { .. }),
            "{wrong:?}"
        );
        assert!(
            wrong
                .to_string()
                .contains("gemspec is demo, target is other"),
            "{wrong}"
        );
        let mismatch = gemspec_version(GEMSPEC, "demo", "2.0.0").expect_err("version refused");
        assert!(
            matches!(mismatch, RubygemsError::Refused(_)),
            "{mismatch:?}"
        );
        assert!(
            mismatch
                .to_string()
                .contains("declares version 1.2.3, BUILD declares 2.0.0"),
            "{mismatch}"
        );
        let unnamed =
            gemspec_version("spec.version = Demo::VERSION\n", "demo", "").expect_err("no name");
        assert!(
            unnamed
                .to_string()
                .contains("gemspec is (not a plain value), target is demo"),
            "{unnamed}"
        );
    }

    #[test]
    fn file_list_must_match_sources() {
        let mapped = vec![
            (PathBuf::from("a"), "demo.gemspec".to_owned()),
            (PathBuf::from("b"), "lib/demo.rb".to_owned()),
        ];
        let packed: BTreeSet<String> = ["lib/demo.rb".to_owned()].into();
        assert!(file_list_refusal(&packed, &mapped, "demo.gemspec").is_none());
        let extra: BTreeSet<String> = ["lib/demo.rb".to_owned(), "x.rb".to_owned()].into();
        let message = file_list_refusal(&extra, &mapped, "demo.gemspec")
            .expect("refused")
            .to_string();
        assert!(
            message.contains("missing [], unexpected [\"x.rb\"]"),
            "{message}"
        );
        let empty = BTreeSet::new();
        assert!(file_list_refusal(&empty, &mapped, "demo.gemspec").is_some());
    }

    fn write_gem(path: &Path, files: &[&str]) {
        let mut inner = dx_archive::TarWriter::new();
        for name in files {
            inner.add_file(name, b"x\n", 0o644).expect("inner");
        }
        let data = inner.finish().expect("data.tar.gz");
        let mut outer = dx_archive::TarWriter::new();
        outer.add_file("data.tar.gz", &data, 0o644).expect("outer");
        fs::write(path, outer.finish_tar().expect("finish")).expect("gem");
    }

    #[test]
    fn gem_file_list_reads_data_archive() {
        let scratch = scratch_dir();
        let gem = scratch.path().join("demo-1.2.3.gem");
        write_gem(&gem, &["lib/demo.rb", "lib/demo/util.rb"]);
        let want: BTreeSet<String> = ["lib/demo.rb", "lib/demo/util.rb"]
            .map(str::to_owned)
            .into();
        assert_eq!(gem_file_list(&gem).expect("file list"), want);
        fs::write(&gem, b"not a tar").expect("corrupt");
        let error = gem_file_list(&gem).expect_err("corrupt gem");
        assert!(
            error
                .to_string()
                .starts_with(&format!("rubygems_deploy: cannot read {}: ", gem.display())),
            "{error}"
        );
        let mut not_gzip = dx_archive::TarWriter::new();
        not_gzip
            .add_file("data.tar.gz", b"not gzip", 0o644)
            .expect("outer");
        fs::write(&gem, not_gzip.finish_tar().expect("tar")).expect("gem");
        let error_gzip = gem_file_list(&gem).expect_err("data.tar.gz is not gzip");
        assert!(
            error_gzip
                .to_string()
                .starts_with(&format!("rubygems_deploy: cannot read {}: ", gem.display())),
            "{error_gzip}"
        );
        let mut no_data = dx_archive::TarWriter::new();
        no_data
            .add_file("metadata.gz", b"x\n", 0o644)
            .expect("outer");
        fs::write(&gem, no_data.finish_tar().expect("tar")).expect("gem");
        let error_inner = gem_file_list(&gem).expect_err("no data archive");
        assert!(
            matches!(error_inner, RubygemsError::NoDataArchive { .. }),
            "{error_inner:?}"
        );
        assert!(
            error_inner.to_string().contains("has no data.tar.gz"),
            "{error_inner}"
        );
    }

    #[test]
    fn gem_file_list_refuses_a_dot_dot_member() {
        let scratch = scratch_dir();
        let gem = scratch.path().join("demo-1.2.3.gem");
        let data = raw_tar_gz("../lib/demo.rb", b"x\n");
        let mut outer = dx_archive::TarWriter::new();
        outer.add_file("data.tar.gz", &data, 0o644).expect("outer");
        fs::write(&gem, outer.finish_tar().expect("tar")).expect("gem");
        let error = gem_file_list(&gem).expect_err("dot dot");
        assert!(error.to_string().contains("'..'"), "{error}");
    }

    #[test]
    fn package_paths_root_at_the_gemspec() {
        let scratch = scratch_dir();
        let root = scratch.path().join("in/pkg");
        let files = vec![
            dx_testing::write_at(&root, "demo.gemspec", GEMSPEC),
            dx_testing::write_at(&root, "lib/demo.rb", ""),
        ];
        let mapped = rubygems_package_paths(&files, "demo").expect("paths");
        let rels: Vec<&str> = mapped
            .iter()
            .map(|rel_row| {
                let (_, ref rel) = *rel_row;
                rel.as_str()
            })
            .collect();
        assert_eq!(rels, ["demo.gemspec", "lib/demo.rb"]);
        let _failure = rubygems_package_paths(&files, "other").expect_err("expected an error");
    }

    fn gem_building(scratch: &Path, name: &str, prebuilt: &Path) -> PathBuf {
        let bin = scratch.join(name);
        fs::create_dir_all(&bin).expect("bin");
        fs::copy(prebuilt, bin.join("gem-payload"))
            .map(drop)
            .expect("payload");
        stub_tool(&bin, "gem-build")
    }

    #[test]
    fn build_and_push_use_gem_and_hide_the_token() {
        let scratch = scratch_dir();
        let root = scratch.path().join("in/pkg");
        let files = vec![
            dx_testing::write_at(&root, "demo.gemspec", GEMSPEC),
            dx_testing::write_at(&root, "lib/demo.rb", ""),
        ];
        let mapped = rubygems_package_paths(&files, "demo").expect("paths");
        let prebuilt = scratch.path().join("prebuilt.gem");
        write_gem(&prebuilt, &["lib/demo.rb"]);
        let build = gem_building(scratch.path(), "good", &prebuilt);
        let staging = scratch.path().join("staging");
        let (gem, version) =
            rubygems_build_checked(&Env::default(), &build, &mapped, &staging, "demo", "")
                .expect("build");
        assert_eq!(version, "1.2.3");
        assert_eq!(
            gem.file_name().and_then(|n| n.to_str()),
            Some("demo-1.2.3.gem")
        );

        let wrong = scratch.path().join("wrong.gem");
        write_gem(&wrong, &["lib/demo.rb", "secret.rb"]);
        let bad = gem_building(scratch.path(), "bad", &wrong);
        let error = rubygems_build_checked(
            &Env::default(),
            &bad,
            &mapped,
            &scratch.path().join("s2"),
            "demo",
            "1.2.3",
        )
        .expect_err("file list refused");
        assert!(
            matches!(error, RubygemsError::FileListMismatch { .. }),
            "{error:?}"
        );
        assert!(
            error.to_string().contains("unexpected [\"secret.rb\"]"),
            "{error}"
        );

        let push = stub_tool(scratch.path(), "gem-repush");
        let error_next = gem_push(&Env::default(), &push, &gem, "s3cret").expect_err("push fails");
        assert!(
            matches!(error_next, RubygemsError::GemFailed { .. }),
            "{error_next:?}"
        );
        let message = error_next.to_string();
        assert!(
            message.contains("gem push failed with exit status: 1"),
            "{message}"
        );
        assert!(
            message.contains("\ngem: Repushing of gem versions is not allowed [redacted]"),
            "{message}"
        );
        assert!(!message.contains("s3cret"), "{message}");
        let ok_dir = scratch.path().join("ok");
        fs::create_dir_all(&ok_dir).expect("ok dir");
        let ok = stub_tool(&ok_dir, "record-0");
        gem_push(&Env::default(), &ok, &gem, "s3cret").expect("expected success");
        let recorded = fs::read_to_string(ok_dir.join("env.txt")).expect("env");
        assert!(recorded.contains("GEM_HOST_API_KEY=s3cret"), "{recorded}");
        let args = fs::read_to_string(ok_dir.join("args.txt")).expect("args");
        assert_eq!(args, format!("push\n{}\n", gem.display()));
    }

    #[cfg(unix)]
    const APPROVED: &[(&str, &str)] = &[
        ("RUBYGEMS_API_TOKEN", "s3cret"),
        ("RUBYGEMS_PUBLISH_APPROVED", "1"),
    ];

    #[cfg(unix)]
    fn run_main(dir: &Path, version: &str, env: &Env, failing: &str) -> (i32, Vec<String>) {
        let runfiles = dir.join("runfiles");
        drop(dx_testing::write_at(
            &runfiles,
            "demo.gemspec",
            GEMSPEC.replace("1.2.3", version),
        ));
        drop(dx_testing::write_at(&runfiles, "lib/demo.rb", "x\n"));
        drop(dx_testing::write_at(&runfiles, "ruby/ruby", ""));
        let gem = runfiles.join("ruby/gem");
        write_gem(&runfiles.join("ruby/gem.payload"), &["lib/demo.rb"]);
        logging_script(
            &gem,
            &format!(
                "case $1 in\nbuild) cp \"$0.payload\" \"$4\" ;;\n\
                 push) cp \"$2\" \"$0.pushed\" ;;\nesac\n[ \"$1\" != '{failing}' ]"
            ),
        );
        let code = rubygems_main(
            env,
            &["demo.gemspec".to_owned(), "lib/demo.rb".to_owned()],
            "demo",
            "",
            "ruby/ruby",
            &["prog".to_owned(), dx_testing::path_text(&dir.join("out"))],
        );
        let steps = script_calls(&gem)
            .iter()
            .filter_map(|call| call.split(' ').next().map(str::to_owned))
            .collect();
        (code, steps)
    }

    #[cfg(unix)]
    #[test]
    fn live_run_pushes_the_built_gem_only_when_every_gate_passes() {
        for (case, version, vars, failing, want, want_steps) in [
            (
                "approved",
                "1.2.3",
                APPROVED,
                "",
                0i32,
                &["build", "push"][..],
            ),
            (
                "push fails",
                "1.2.3",
                APPROVED,
                "push",
                1,
                &["build", "push"],
            ),
            ("build fails", "1.2.3", APPROVED, "build", 1, &["build"]),
            ("placeholder", "0.0.0", APPROVED, "", 1, &["build"]),
            ("no approval", "1.2.3", &APPROVED[..1], "", 1, &[]),
            ("no token", "1.2.3", &APPROVED[1..], "", 1, &[]),
        ] {
            let scratch = scratch_dir();
            let dir = scratch.path();
            let env = live_env(&dir.join("runfiles"), dir, vars);
            let (code, steps) = run_main(dir, version, &env, failing);
            assert_eq!(
                (code, steps.as_slice()),
                (want, &*own(want_steps)),
                "{case}"
            );
            let ruby = dir.join("runfiles/ruby");
            if want_steps.contains(&"push") {
                assert_eq!(
                    fs::read(ruby.join("gem.pushed")).expect("pushed"),
                    fs::read(ruby.join("gem.payload")).expect("built"),
                    "{case}"
                );
            }
        }
    }

    #[cfg(unix)]
    fn own(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[cfg(unix)]
    #[test]
    fn dry_run_stages_the_built_gem_and_pushes_nothing() {
        let scratch = scratch_dir();
        let dir = scratch.path();
        let runfiles = dir.join("runfiles");
        let env = launch_env(&runfiles, dir, APPROVED);
        let (code, steps) = run_main(dir, "1.2.3", &env, "");
        assert_eq!((code, steps), (0i32, own(&["build"])));
        assert_eq!(
            fs::read(dir.join("out/demo-1.2.3.gem")).expect("staged"),
            fs::read(runfiles.join("ruby/gem.payload")).expect("built")
        );
    }

    #[test]
    fn a_ruby_without_gem_beside_it_fails() {
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        for name in ["ruby/ruby", "demo.gemspec"] {
            drop(dx_testing::write_at(&runfiles, name, GEMSPEC));
        }
        let env = fake_env(&[("RUNFILES_DIR", Some(&dx_testing::path_text(&runfiles)))]);
        let out = dx_testing::path_text(&scratch.path().join("out"));
        let code = rubygems_main(
            &env,
            &["demo.gemspec".to_owned()],
            "demo",
            "",
            "ruby/ruby",
            &["prog".to_owned(), out],
        );
        assert_eq!(code, 1i32);
    }
}
