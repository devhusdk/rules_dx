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
mod bin_docs_archive_tests;
