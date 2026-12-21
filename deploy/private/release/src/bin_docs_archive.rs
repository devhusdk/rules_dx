#![deny(clippy::indexing_slicing, clippy::string_slice)]

use dx_error::stdio::counted;
use std::ffi::OsString;
use std::path::PathBuf;

use dx_atomic_fs::path_io::{self, PathIoError};
use dx_deploy_tools::Env;
use dx_release_tools::ReleaseError;

const TOOL: &str = "docs_archive";

struct DocsArchiveInputs<'a> {
    commit: &'a str,
    out_dir: PathBuf,
    tag: &'a str,
}

fn parse_docs_archive_args(argv: &[String]) -> Option<DocsArchiveInputs<'_>> {
    let [_, tag, commit, out_dir] = argv else {
        return None;
    };
    Some(DocsArchiveInputs {
        tag,
        commit,
        out_dir: PathBuf::from(out_dir),
    })
}

fn doc_files_of(value: Option<OsString>) -> Vec<PathBuf> {
    value
        .map(|list| {
            list.to_string_lossy()
                .split_whitespace()
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

const fn io_error(source: PathIoError) -> ReleaseError {
    ReleaseError::Io { tool: TOOL, source }
}

fn write_with(inputs: &DocsArchiveInputs<'_>, docs: &[PathBuf]) -> Result<String, ReleaseError> {
    let candidate = dx_release_tools::release_candidate(inputs.tag, Some(inputs.commit))?;
    let name = format!(
        "{}-{}.docs.tar.gz",
        dx_release_tools::BCR_WANT_MODULE,
        candidate.version()
    );
    let mut contents = Vec::new();
    for path in docs {
        let member = path
            .file_name()
            .and_then(|file| file.to_str())
            .ok_or_else(|| {
                io_error(PathIoError::Read {
                    path: path.clone(),
                    source: std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "not a file path",
                    ),
                })
            })?;
        let data = path_io::read(path).map_err(io_error)?;
        contents.push((member.to_owned(), data));
    }
    let members: Vec<(&str, &[u8], u32)> = contents
        .iter()
        .map(|(member, data)| (member.as_str(), data.as_slice(), 0o644))
        .collect();
    path_io::create_dir_all(&inputs.out_dir).map_err(io_error)?;
    let dst = inputs.out_dir.join(&name);
    dx_deploy_tools::archive_tree(&members, &dst).map_err(|source| {
        io_error(PathIoError::Write {
            path: dst.clone(),
            source,
        })
    })?;
    Ok(format!(
        "docs_archive: wrote {name} with {} to {}\n",
        counted(members.len(), "file", "files"),
        inputs.out_dir.display()
    ))
}

fn run(argv: &[String], env: &Env) -> i32 {
    let Some(inputs) = parse_docs_archive_args(argv) else {
        return dx_release_tools::bin_usage(TOOL, "<tag> <commit> <out-dir>");
    };
    let docs = doc_files_of(env.var_os("DX_STARLARK_DOCS").map(OsString::from));
    match write_with(&inputs, &docs) {
        Ok(text) => {
            print!("{text}");
            0
        }
        Err(diagnostic) => dx_release_tools::bin_error(diagnostic),
    }
}

fn main() {
    std::process::exit(run(&std::env::args().collect::<Vec<_>>(), &Env::process()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn argv_of(parts: &[&str]) -> Vec<String> {
        parts.iter().map(ToString::to_string).collect()
    }

    fn doc(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.join("tools/api").join(name);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(&path, bytes).expect("write");
        path
    }

    #[test]
    fn parse_needs_tag_commit_and_out_dir() {
        assert!(parse_docs_archive_args(&argv_of(&["docs_archive", "v1", "abc"])).is_none());
        assert!(
            parse_docs_archive_args(&argv_of(&["docs_archive", "v1", "abc", "/o", "x"])).is_none()
        );
        let argv = argv_of(&["docs_archive", "v1.0.0", "abc", "/out"]);
        let parsed = parse_docs_archive_args(&argv).expect("parsed");
        assert_eq!(parsed.tag, "v1.0.0");
        assert_eq!(parsed.commit, "abc");
        assert_eq!(parsed.out_dir, PathBuf::from("/out"));
    }

    #[test]
    fn doc_files_split_on_whitespace() {
        assert_eq!(doc_files_of(None), Vec::<PathBuf>::new());
        assert_eq!(
            doc_files_of(Some(OsString::from("a/x.binaryproto b/y.binaryproto"))),
            [
                PathBuf::from("a/x.binaryproto"),
                PathBuf::from("b/y.binaryproto")
            ]
        );
    }

    #[test]
    fn archive_holds_each_doc_under_its_file_name_and_is_reproducible() {
        let dir = dx_test_scratch::tempdir("docs-archive");
        let docs = [
            doc(dir.path(), "doc_b.binaryproto", b"b"),
            doc(dir.path(), "doc_a.binaryproto", b"a"),
        ];
        let commit = "a".repeat(40);
        let out = dir.path().join("out");
        let argv = argv_of(&[
            "docs_archive",
            "v1.2.3",
            &commit,
            out.to_str().expect("utf8"),
        ]);
        let inputs = parse_docs_archive_args(&argv).expect("parsed");
        let text = write_with(&inputs, &docs).expect("written");
        assert!(
            text.starts_with("docs_archive: wrote rules_dx-1.2.3.docs.tar.gz with 2 files"),
            "{text}"
        );
        let archive = out.join("rules_dx-1.2.3.docs.tar.gz");
        let first = std::fs::read(&archive).expect("archive");
        let names: Vec<String> = dx_deploy_tools::archive_listing(&archive)
            .expect("listing")
            .into_iter()
            .map(|entry| entry.0)
            .collect();
        assert_eq!(names, ["doc_a.binaryproto", "doc_b.binaryproto"]);
        assert_eq!(
            dx_deploy_tools::archive_read_member(&archive, "doc_a.binaryproto").expect("member"),
            b"a"
        );
        let _unused = write_with(&inputs, &docs).expect("rewritten");
        assert_eq!(std::fs::read(&archive).expect("archive"), first);
    }

    #[test]
    fn archive_rejects_no_docs_a_missing_doc_and_a_bad_tag() {
        let dir = dx_test_scratch::tempdir("docs-archive");
        let commit = "a".repeat(40);
        let out = dir.path().join("out");
        let out_arg = out.to_str().expect("utf8");
        let argv = argv_of(&["docs_archive", "v1.2.3", &commit, out_arg]);
        let inputs = parse_docs_archive_args(&argv).expect("parsed");
        let error = write_with(&inputs, &[]).expect_err("no docs");
        assert!(
            error.to_string().contains("need at least one member"),
            "{error}"
        );
        let missing_error =
            write_with(&inputs, &[dir.path().join("nope.binaryproto")]).expect_err("gone");
        assert!(
            missing_error.to_string().contains("nope.binaryproto"),
            "{missing_error}"
        );
        let bad_tag_argv = argv_of(&["docs_archive", "1.2.3", &commit, out_arg]);
        let bad_tag_inputs = parse_docs_archive_args(&bad_tag_argv).expect("parsed");
        let bad_tag_error = write_with(&bad_tag_inputs, &[]).expect_err("bad tag");
        assert!(
            bad_tag_error.to_string().contains("must be v<SemVer>"),
            "{bad_tag_error}"
        );
    }

    #[test]
    fn run_archives_the_docs_named_in_the_environment() {
        let dir = dx_test_scratch::tempdir("docs-archive");
        let doc_path = doc(dir.path(), "doc.binaryproto", b"doc");
        let commit = "a".repeat(40);
        let out = dir.path().join("out");
        let argv = argv_of(&[
            "docs_archive",
            "v1.2.3",
            &commit,
            out.to_str().expect("utf8"),
        ]);
        let named = |docs: &Path| Env::from([("DX_STARLARK_DOCS", docs.to_str().expect("utf8"))]);
        assert_eq!(run(&argv, &named(&doc_path)), 0);
        assert!(out.join("rules_dx-1.2.3.docs.tar.gz").is_file());
        assert_eq!(run(&argv, &named(Path::new(".."))), 1);
        assert_eq!(run(&argv_of(&["docs_archive"]), &Env::default()), 1);
    }
}
