use super::git::{CommitIndex, git_pipe, git_read, nul_separated};
use super::{Candidate, CandidateError};
use alloc::collections::BTreeSet;
use dx_atomic_fs::path_io::{self, PathIoError};
use dx_path::state::LOCAL_DIR;
use dx_shipped_configs::SHIPPED_CONFIGS;
use std::fs;
use std::io::BufRead;
use std::path::{Path, PathBuf};

const CONFIGS_DIR: &str = "core/quality/configs/";

const NOT_SHIPPED_DIRS: [&str; 6] = [
    ".bcr/",
    ".dx/",
    ".github/",
    "docs/",
    "examples/",
    "tools/prebuilt/",
];

const TEST_DIRS: [&str; 3] = ["fixtures", "testdata", "tests"];

const TEST_DIR_SUFFIXES: [&str; 2] = ["_test", "fixture"];

const WORKSPACE_MANIFEST: &str = "Cargo.toml";

const PACKAGE_FILES: [&str; 2] = ["BUILD", "BUILD.bazel"];

pub(super) const E2E_DIR: &str = "e2e/";

const E2E_GENERATED: [&str; 2] = [".dx/", "third_party/rules_dx/"];

const FILTER_ATTRS: [&str; 4] = ["eol", "filter", "ident", "working-tree-encoding"];

pub(super) struct TreeFile {
    pub(super) data: Vec<u8>,
    pub(super) mode: u32,
    pub(super) path: String,
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        dx_atomic_fs::discard_dir(&self.0);
    }
}

fn e2e_generated(path: &str) -> bool {
    path.strip_prefix(E2E_DIR)
        .is_some_and(|rel| E2E_GENERATED.iter().any(|dir| rel.starts_with(dir)))
}

fn package_dirs(tracked: &[(String, u32)]) -> BTreeSet<&Path> {
    tracked
        .iter()
        .map(|(path, _)| Path::new(path))
        .filter(|path| PACKAGE_FILES.iter().any(|name| path.ends_with(name)))
        .filter_map(Path::parent)
        .collect()
}

fn is_test_dir(name: &str) -> bool {
    TEST_DIRS.contains(&name)
        || TEST_DIR_SUFFIXES
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

#[must_use]
#[inline]
pub fn ships(package: &Path, path: &str) -> bool {
    path != "MODULE.bazel.lock"
        && !NOT_SHIPPED_DIRS
            .iter()
            .any(|prefix| path.starts_with(prefix))
        && (Path::new(path).ends_with(WORKSPACE_MANIFEST)
            || !package
                .iter()
                .any(|part| part.to_str().is_some_and(is_test_dir)))
}

#[must_use]
fn is_shipped(path: &str, packages: &BTreeSet<&Path>) -> bool {
    let package = Path::new(path)
        .ancestors()
        .skip(1)
        .find(|dir| packages.contains(dir))
        .unwrap_or_else(|| Path::new(""));
    ships(package, path)
}

pub(super) fn commit_tree(
    repo: &Path,
    candidate: &Candidate,
) -> Result<Vec<TreeFile>, CandidateError> {
    let commit = candidate.commit();
    let resolved = git_read(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{commit}^{{commit}}"),
        ],
    )
    .map_err(|source| CandidateError::CommitMissing {
        commit: commit.to_owned(),
        repo: repo.to_path_buf(),
        source: Box::new(source),
    })?;
    if resolved.trim() != commit {
        return Err(CandidateError::CommitResolves {
            commit: commit.to_owned(),
            resolved: resolved.trim().to_owned(),
            repo: repo.to_path_buf(),
        });
    }
    let listing = git_read(repo, &["ls-tree", "-r", "-z", "--full-tree", commit])
        .map_err(CandidateError::Git)?;
    let malformed = |record: &str| CandidateError::MalformedTreeRecord {
        record: record.to_owned(),
    };
    let mut tracked: Vec<(String, u32)> = Vec::new();
    for record in listing.split('\0').filter(|record| !record.is_empty()) {
        let (meta, path) = record.split_once('\t').ok_or_else(|| malformed(record))?;
        let mode = match *meta.split(' ').collect::<Vec<_>>().as_slice() {
            ["100644", "blob", _] => 0o644,
            ["100755", "blob", _] => 0o755,
            [mode, kind, _] => {
                return Err(CandidateError::NotRegularFile {
                    path: path.to_owned(),
                    kind: kind.to_owned(),
                    mode: mode.to_owned(),
                });
            }
            _ => return Err(malformed(record)),
        };
        if path.contains('\n') {
            return Err(CandidateError::NewlineInPath {
                path: path.to_owned(),
            });
        }
        if e2e_generated(path) {
            return Err(CandidateError::CommittedGenerated {
                path: path.to_owned(),
            });
        }
        tracked.push((path.to_owned(), mode));
    }
    let packages = package_dirs(&tracked);
    let entries: Vec<(String, u32)> = tracked
        .iter()
        .filter(|(path, _)| is_shipped(path, &packages))
        .cloned()
        .collect();
    if entries.is_empty() {
        return Err(CandidateError::EmptyTree {
            commit: commit.to_owned(),
        });
    }
    let blobs = cat_blobs(repo, commit, &entries)?;
    let mut files: Vec<TreeFile> = entries
        .into_iter()
        .zip(blobs)
        .map(|((path, mode), data)| TreeFile { data, mode, path })
        .collect();
    let generated = consumer_files(&files)?;
    files.extend(generated);
    Ok(files)
}

pub(super) fn consumer_files(files: &[TreeFile]) -> Result<Vec<TreeFile>, CandidateError> {
    let consumer: Vec<(&str, &TreeFile)> = files
        .iter()
        .filter_map(|file| Some((file.path.strip_prefix(E2E_DIR)?, file)))
        .collect();
    if consumer.is_empty() {
        return Ok(Vec::new());
    }
    let scratch = Scratch(
        dx_deploy_tools::tempfile_stage_dir("dx-candidate-consumer-")
            .map_err(CandidateError::ScratchDir)?,
    );
    for &(rel, file) in &consumer {
        let path = scratch.0.join(rel);
        if let Some(parent) = path.parent() {
            path_io::create_dir_all(parent)?;
        }
        fs::write(&path, &file.data).map_err(|source| PathIoError::Write { path, source })?;
    }
    let configs: Vec<(&str, &str)> = files
        .iter()
        .filter_map(|file| {
            let path = file.path.strip_prefix(CONFIGS_DIR)?;
            Some((path, core::str::from_utf8(&file.data).ok()?))
        })
        .chain(SHIPPED_CONFIGS.iter().copied())
        .collect();
    let not_wired = |detail: String| CandidateError::ConsumerNotWired { detail };
    let planned = dx_generate::plan(&scratch.0, &configs, &mut || {
        dx_adopt::detected(&dx_adopt::SourceTree::changing(&scratch.0))
    })
    .map_err(|error| not_wired(error.to_string()))?;
    let patches =
        dx_adopt::plan_user_patches(&scratch.0).map_err(|error| not_wired(error.to_string()))?;
    let mut out: Vec<TreeFile> = planned
        .into_iter()
        .filter(|(rel, _)| {
            E2E_GENERATED
                .first()
                .is_some_and(|dir| rel.starts_with(dir))
                && !Path::new(rel).starts_with(LOCAL_DIR)
        })
        .chain(
            patches
                .edits
                .into_iter()
                .map(|edit| (edit.path, edit.new.into_bytes())),
        )
        .map(|(rel, data)| TreeFile {
            path: format!("{E2E_DIR}{rel}"),
            mode: 0o644,
            data,
        })
        .collect();
    if let Some(file) = out.iter().find(|file| !e2e_generated(&file.path)) {
        return Err(not_wired(format!(
            "{} needs an edit; run dx generate --apply in {E2E_DIR}",
            file.path
        )));
    }
    out.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(out)
}

fn changes_on_checkout(attr: &[u8], value: &[u8]) -> bool {
    match attr {
        b"eol" => value == b"crlf",
        b"ident" => value == b"set",
        _ => value != b"unspecified" && value != b"unset",
    }
}

fn filtered_paths(
    repo: &Path,
    index: &CommitIndex,
    entries: &[(String, u32)],
) -> Result<Vec<bool>, CandidateError> {
    let input = nul_separated(entries.iter().map(|(path, _)| path));
    let mut args = vec!["check-attr", "--cached", "-z", "--stdin"];
    args.extend_from_slice(&FILTER_ATTRS);
    let raw = index.pipe(repo, &args, &input, |stdout| Ok(stdout.to_vec()))?;
    let fields: Vec<&[u8]> = raw.split(|byte| *byte == 0).collect();
    let flagged: BTreeSet<&[u8]> = fields
        .chunks(3)
        .filter_map(|record| match *record {
            [path, attr, value] if changes_on_checkout(attr, value) => Some(path),
            _ => None,
        })
        .collect();
    Ok(entries
        .iter()
        .map(|(path, _)| flagged.contains(path.as_bytes()))
        .collect())
}

fn cat_blobs(
    repo: &Path,
    commit: &str,
    entries: &[(String, u32)],
) -> Result<Vec<Vec<u8>>, CandidateError> {
    let mut input = String::new();
    for (path, _) in entries {
        input.extend([commit, ":", path.as_str(), "\n"]);
    }
    let mut blobs = git_pipe(repo, &["cat-file", "--batch"], input.as_bytes(), |stdout| {
        read_batch(stdout, commit, entries)
    })?;
    let index = CommitIndex::new(repo, commit)?;
    let flagged = filtered_paths(repo, &index, entries)?;
    let checkout: Vec<&str> = entries
        .iter()
        .zip(&flagged)
        .filter(|&(_, &filter)| filter)
        .map(|((path, _), _)| path.as_str())
        .collect();
    if checkout.is_empty() {
        return Ok(blobs);
    }
    let prefix = format!("--prefix={}/", index.out.display());
    index.pipe(
        repo,
        &["checkout-index", &prefix, "-z", "--stdin"],
        &nul_separated(&checkout),
        |_| Ok(()),
    )?;
    for ((blob, (path, _)), filter) in blobs.iter_mut().zip(entries).zip(flagged) {
        if filter {
            *blob = path_io::read(&index.out.join(path))?;
        }
    }
    Ok(blobs)
}

pub(super) fn read_batch(
    mut reader: impl BufRead,
    commit: &str,
    entries: &[(String, u32)],
) -> Result<Vec<Vec<u8>>, CandidateError> {
    let mut blobs = Vec::with_capacity(entries.len());
    for (path, _) in entries {
        let mut header = String::new();
        let _read: usize = reader
            .read_line(&mut header)
            .map_err(CandidateError::BatchRead)?;
        let line = header.trim_end_matches('\n');
        if line.ends_with(" missing") || line.ends_with(" ambiguous") {
            return Err(CandidateError::BlobMissing {
                commit: commit.to_owned(),
                path: path.clone(),
            });
        }
        let fields: Vec<&str> = line.split(' ').collect();
        let size = match fields.as_slice() {
            &[_, "blob", size] => {
                size.parse::<usize>()
                    .map_err(|source| CandidateError::BadSize {
                        header: line.to_owned(),
                        source,
                    })?
            }
            _ => {
                return Err(CandidateError::BadHeader {
                    header: line.to_owned(),
                    path: path.clone(),
                });
            }
        };
        let mut data = vec![0; size.saturating_add(1)];
        reader
            .read_exact(&mut data)
            .map_err(|source| CandidateError::ShortRead {
                path: path.clone(),
                source,
            })?;
        if data.pop() != Some(b'\n') {
            return Err(CandidateError::SizeMismatch { path: path.clone() });
        }
        blobs.push(data);
    }
    Ok(blobs)
}
