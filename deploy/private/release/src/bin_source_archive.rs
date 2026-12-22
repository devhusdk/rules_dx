#![deny(clippy::indexing_slicing, clippy::string_slice)]

use std::ffi::OsString;
use std::path::PathBuf;

use dx_atomic_fs::path_io;
use dx_deploy_tools::Env;
use dx_release_tools::ReleaseError;
use dx_release_tools::candidate::PINS_PATH;

const TOOL: &str = "source_archive";

const FLAGS: [(&str, &str); 1] = [("--pins", PINS_PATH)];

struct SourceArchiveInputs<'a> {
    commit: &'a str,
    out_dir: PathBuf,
    overrides: Vec<(&'static str, PathBuf)>,
    tag: &'a str,
}

fn parse_source_archive_args(argv: &[String]) -> Option<SourceArchiveInputs<'_>> {
    let [_, tag, commit, out_dir, flags @ ..] = argv else {
        return None;
    };
    let mut overrides = Vec::new();
    for pair in flags.chunks(2) {
        let [flag, file] = pair else {
            return None;
        };
        let (_, path) = FLAGS.iter().find(|(name, _)| name == flag)?;
        if overrides.iter().any(|(seen, _)| seen == path) {
            return None;
        }
        overrides.push((*path, PathBuf::from(file)));
    }
    Some(SourceArchiveInputs {
        tag,
        commit,
        out_dir: PathBuf::from(out_dir),
        overrides,
    })
}

fn workspace_dir_of(value: Option<OsString>) -> Option<PathBuf> {
    value
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty() && path.is_absolute())
}

fn write_with(
    inputs: &SourceArchiveInputs<'_>,
    repo: Option<PathBuf>,
) -> Result<String, ReleaseError> {
    let repo = repo.ok_or(ReleaseError::NoWorkspace { tool: TOOL })?;
    let candidate = dx_release_tools::release_candidate(inputs.tag, Some(inputs.commit))?;
    let contents = inputs
        .overrides
        .iter()
        .map(|(path, file)| {
            path_io::read(file)
                .map(|data| (*path, data))
                .map_err(|source| ReleaseError::Io { tool: TOOL, source })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let overrides: Vec<(&str, &[u8])> = contents
        .iter()
        .map(|(path, data)| (*path, data.as_slice()))
        .collect();
    let built = dx_release_tools::candidate::write_release_source(
        &repo,
        &candidate,
        &inputs.out_dir,
        &overrides,
    )?;
    Ok(format!(
        "source_archive: wrote {} sha256 {} to {}\n",
        dx_release_tools::candidate::release_source_name(&candidate),
        built.digest,
        inputs.out_dir.display()
    ))
}

fn run(argv: &[String], env: &Env) -> i32 {
    let Some(inputs) = parse_source_archive_args(argv) else {
        return dx_release_tools::bin_usage(
            "source_archive",
            "<tag> <commit> <out-dir> [--pins FILE]",
        );
    };
    let repo = workspace_dir_of(env.var_os("BUILD_WORKSPACE_DIRECTORY").map(OsString::from));
    match write_with(&inputs, repo) {
        Ok(text) => {
            print!("{text}");
            0
        }
        Err(diagnostic) => dx_release_tools::bin_error(diagnostic),
    }
}

fn main() {
    use std::env;
    use std::process;
    process::exit(run(&env::args().collect::<Vec<_>>(), &Env::process()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv_of(parts: &[&str]) -> Vec<String> {
        parts.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn parse_rejects_wrong_arity() {
        assert!(parse_source_archive_args(&argv_of(&["source_archive"])).is_none());
        assert!(
            parse_source_archive_args(&argv_of(&["source_archive", "v1.0.0", "abc"])).is_none()
        );
        assert!(parse_source_archive_args(&argv_of(&["s", "v1", "abc", "/o", "x"])).is_none());
        assert!(parse_source_archive_args(&argv_of(&["s", "v1", "abc", "/o", "--pins"])).is_none());
        assert!(
            parse_source_archive_args(&argv_of(&["s", "v1", "abc", "/o", "--x", "f"])).is_none()
        );
        assert!(
            parse_source_archive_args(&argv_of(&["s", "v1", "abc", "/o", "--pins", "f", "g"]))
                .is_none()
        );
        assert!(
            parse_source_archive_args(&argv_of(&[
                "s", "v1", "abc", "/o", "--pins", "f", "--pins", "g"
            ]))
            .is_none()
        );
    }

    #[test]
    fn parse_reads_tag_commit_and_out_dir() {
        let argv = argv_of(&["source_archive", "v1.0.0", "abc", "/out"]);
        let parsed = parse_source_archive_args(&argv).expect("parsed");
        assert_eq!(parsed.tag, "v1.0.0");
        assert_eq!(parsed.commit, "abc");
        assert_eq!(parsed.out_dir, PathBuf::from("/out"));
        assert_eq!(parsed.overrides, []);
    }

    #[test]
    fn parse_maps_each_flag_to_the_file_it_replaces() {
        let argv = argv_of(&[
            "source_archive",
            "v1.0.0",
            "abc",
            "/out",
            "--pins",
            "/p.bzl",
        ]);
        let parsed = parse_source_archive_args(&argv).expect("parsed");
        assert_eq!(parsed.overrides, [(PINS_PATH, PathBuf::from("/p.bzl"))]);
    }

    #[test]
    fn write_reports_an_unreadable_pins_file() {
        let commit = "a".repeat(40);
        let argv = argv_of(&["s", "v1.0.0", &commit, "/out", "--pins", "/nope/p.bzl"]);
        let parsed = parse_source_archive_args(&argv).expect("parsed");
        let error = write_with(&parsed, Some(PathBuf::from("/ws"))).expect_err("no file");
        assert!(matches!(error, ReleaseError::Io { .. }));
        assert!(
            error
                .to_string()
                .starts_with("source_archive: cannot read /nope/p.bzl: "),
            "{error}"
        );
    }

    #[test]
    fn workspace_dir_must_be_absolute_and_non_empty() {
        assert_eq!(workspace_dir_of(None), None);
        assert_eq!(workspace_dir_of(Some(OsString::new())), None);
        assert_eq!(workspace_dir_of(Some(OsString::from("rel"))), None);
        let scratch = dx_test_scratch::tempdir("dx-release-");
        let absolute = scratch.path().to_path_buf();
        assert_eq!(
            workspace_dir_of(Some(absolute.clone().into_os_string())),
            Some(absolute)
        );
    }

    #[test]
    fn write_needs_workspace_and_valid_candidate() {
        let argv = argv_of(&["source_archive", "v1.0.0", "abc", "/out"]);
        let parsed = parse_source_archive_args(&argv).expect("parsed");
        let error = write_with(&parsed, None).expect_err("no workspace");
        assert!(matches!(error, ReleaseError::NoWorkspace { .. }));
        assert_eq!(
            error.to_string(),
            "source_archive: BUILD_WORKSPACE_DIRECTORY must be an absolute path (run with bazel run)"
        );
        let commit_error = write_with(&parsed, Some(PathBuf::from("/ws"))).expect_err("bad commit");
        assert!(matches!(
            commit_error,
            ReleaseError::Tag(dx_release_tools::TagError::Candidate(_))
        ));
        assert!(
            commit_error.to_string().contains("invalid commit"),
            "{commit_error}"
        );
        let tag_argv = argv_of(&["source_archive", "1.0.0", &"a".repeat(40), "/out"]);
        let tag_parsed = parse_source_archive_args(&tag_argv).expect("parsed");
        let tag_error = write_with(&tag_parsed, Some(PathBuf::from("/ws"))).expect_err("bad tag");
        assert!(matches!(
            tag_error,
            ReleaseError::Tag(dx_release_tools::TagError::NotVPrefixed { .. })
        ));
        assert!(
            tag_error.to_string().contains("must be v<SemVer>"),
            "{tag_error}"
        );
    }

    #[test]
    fn run_archives_the_tagged_commit_of_the_workspace() {
        let scratch = dx_test_scratch::tempdir("dx-release-");
        let repo = scratch.path().join("repo");
        std::fs::create_dir_all(&repo).expect("repo");
        dx_test_git::init_main(&repo, &repo);
        dx_testing::write(
            &repo.join("MODULE.bazel"),
            "module(\n    name = \"rules_dx\",\n    version = \"1.0.0\",\n    compatibility_level = 1,\n)\n",
        );
        dx_testing::write(&repo.join(PINS_PATH), "SHA256 = {}\n");
        drop(dx_test_git::git_ok(&repo, &repo, &["add", "-A"]));
        drop(dx_test_git::git_ok(
            &repo,
            &repo,
            &["commit", "-q", "-m", "release"],
        ));
        let commit = dx_test_git::git_ok(&repo, &repo, &["rev-parse", "HEAD"]);
        let pins = scratch.path().join("pins.bzl");
        dx_testing::write(&pins, "SHA256 = {\"dx\": \"abc\"}\n");
        let out = scratch.path().join("out");
        let argv = argv_of(&[
            "source_archive",
            "v1.0.0",
            commit.trim(),
            out.to_str().expect("utf8"),
            "--pins",
            pins.to_str().expect("utf8"),
        ]);
        let workspace = Env::from([("BUILD_WORKSPACE_DIRECTORY", repo.to_str().expect("utf8"))]);
        assert_eq!(run(&argv, &workspace), 0);
        let shipped = |member: &str| {
            let archive = out.join("rules_dx-1.0.0.tar.gz");
            let member = format!("rules_dx-1.0.0/{member}");
            dx_deploy_tools::archive_read_member(&archive, &member).expect("member")
        };
        assert_eq!(shipped(PINS_PATH), std::fs::read(&pins).expect("pins"));
        assert_eq!(run(&argv, &Env::default()), 1);
        assert_eq!(run(&argv_of(&["source_archive"]), &workspace), 1);
        let unknown = "b".repeat(40);
        let unknown_argv = argv_of(&[
            "source_archive",
            "v1.0.0",
            &unknown,
            out.to_str().expect("utf8"),
        ]);
        assert_eq!(run(&unknown_argv, &workspace), 1);
    }
}
