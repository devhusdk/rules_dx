use super::{Candidate, CandidateError, GitError};
use crate::GitState;
use dx_atomic_fs::path_io;
use dx_process_core::capture::{
    self, Captured, DEFAULT_TIMEOUT, RunError, run_captured, run_captured_with_input,
};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

const READ_CONFIG: [&str; 4] = ["-c", "core.autocrlf=false", "-c", "core.eol=lf"];

const LOCAL_TAG_FORMAT: &str = "--format=%(refname) %(objectname) %(*objectname)";

pub(super) struct CommitIndex {
    dir: PathBuf,
    index: PathBuf,
    pub(super) out: PathBuf,
    tree: PathBuf,
}

impl CommitIndex {
    pub(super) fn new(repo: &Path, commit: &str) -> Result<Self, CandidateError> {
        let dir = dx_deploy_tools::tempfile_stage_dir(&format!("dx-candidate-{commit}-"))
            .map_err(CandidateError::ScratchDir)?;
        let scratch = Self {
            index: dir.join("index"),
            tree: dir.join("tree"),
            out: dir.join("out"),
            dir,
        };
        for path in [&scratch.tree, &scratch.out] {
            path_io::create_dir_all(path)?;
        }
        scratch.pipe(repo, &["read-tree", commit], &[], |_| Ok(()))?;
        Ok(scratch)
    }

    pub(super) fn pipe<T>(
        &self,
        repo: &Path,
        args: &[&str],
        input: &[u8],
        read: impl FnOnce(&[u8]) -> Result<T, CandidateError>,
    ) -> Result<T, CandidateError> {
        let work_tree = format!("--work-tree={}", self.tree.display());
        let mut full = vec![work_tree.as_str()];
        full.extend_from_slice(&READ_CONFIG);
        full.extend_from_slice(args);
        git_run(
            capture::git(repo)
                .env("GIT_INDEX_FILE", &self.index)
                .args(&full),
            &full,
            input,
            read,
        )
    }
}

impl Drop for CommitIndex {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.dir) {
            drop(writeln!(
                io::stderr(),
                "candidate: remove {}: {error}",
                self.dir.display()
            ));
        }
    }
}

pub(super) fn git_output_of(
    args: &[&str],
    output: Result<Captured, RunError>,
) -> Result<String, GitError> {
    let command = format!("git {}", args.join(" "));
    match output {
        Ok(out) if out.success() => {
            String::from_utf8(out.stdout).map_err(|source| GitError::NotUtf8 { command, source })
        }
        Ok(out) => {
            let stderr = out.stderr_text();
            let detail = if stderr.is_empty() {
                out.code.map_or_else(
                    || "terminated by signal".to_owned(),
                    |code| format!("exit status: {code}"),
                )
            } else {
                stderr
            };
            Err(GitError::Exit { command, detail })
        }
        Err(source) => Err(GitError::Run { command, source }),
    }
}

fn git_in(dir: Option<&Path>, args: &[&str]) -> Result<String, GitError> {
    let repo = dir.unwrap_or_else(|| Path::new("."));
    git_output_of(
        args,
        run_captured(capture::git(repo).args(args), DEFAULT_TIMEOUT),
    )
}

#[inline]
pub fn ls_remote_output(
    dir: Option<&Path>,
    remote: &str,
    candidate: &Candidate,
) -> Result<String, GitError> {
    let [reference, peeled] = candidate.ls_remote_patterns();
    git_in(dir, &["ls-remote", "--tags", remote, &reference, &peeled])
}

pub(super) fn git_read(repo: &Path, args: &[&str]) -> Result<String, GitError> {
    let mut full: Vec<&str> = READ_CONFIG.to_vec();
    full.extend_from_slice(args);
    git_in(Some(repo), &full)
}

pub(super) fn git_run<T>(
    cmd: &mut Command,
    args: &[&str],
    input: &[u8],
    read: impl FnOnce(&[u8]) -> Result<T, CandidateError>,
) -> Result<T, CandidateError> {
    let command = format!("git {}", args.join(" "));
    let output = match run_captured_with_input(cmd, Some(input), DEFAULT_TIMEOUT) {
        Ok(output) => output,
        Err(source) => return Err(CandidateError::Git(GitError::Run { command, source })),
    };
    if !output.success() {
        return Err(CandidateError::Git(GitError::Exit {
            command,
            detail: output.stderr_text().trim().to_owned(),
        }));
    }
    read(&output.stdout)
}

pub(super) fn git_pipe<T>(
    repo: &Path,
    args: &[&str],
    input: &[u8],
    read: impl FnOnce(&[u8]) -> Result<T, CandidateError>,
) -> Result<T, CandidateError> {
    git_run(capture::git(repo).args(args), args, input, read)
}

pub(super) fn nul_separated(paths: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<u8> {
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path.as_ref().as_bytes());
        input.push(0);
    }
    input
}

#[inline]
pub fn remote_tag_commit(output: &str, tag: &str) -> Result<String, CandidateError> {
    let want = format!("refs/tags/{tag}");
    let peeled = format!("{want}^{{}}");
    let mut direct: Option<&str> = None;
    let mut peel: Option<&str> = None;
    for line in output.lines().filter(|line| !line.is_empty()) {
        let (sha, reference) = line
            .split_once('\t')
            .filter(|&(sha, reference)| {
                dx_digest::is_lower_hex(sha, 20)
                    && !reference.is_empty()
                    && !reference.contains(char::is_whitespace)
            })
            .ok_or_else(|| CandidateError::MalformedLsRemote {
                line: line.to_owned(),
            })?;
        let slot = if reference == peeled {
            &mut peel
        } else if reference == want {
            &mut direct
        } else {
            continue;
        };
        if slot.replace(sha).is_some() {
            return Err(CandidateError::AmbiguousLsRemote {
                reference: reference.to_owned(),
            });
        }
    }
    peel.or(direct)
        .map(str::to_owned)
        .ok_or_else(|| CandidateError::NoRemoteTag {
            tag: tag.to_owned(),
        })
}

pub(super) fn local_tag_commit(output: &str, tag: &str) -> Result<Option<String>, CandidateError> {
    let want = format!("refs/tags/{tag}");
    let mut found: Option<String> = None;
    for line in output.lines().filter(|line| !line.is_empty()) {
        let malformed = || CandidateError::MalformedForEachRef {
            line: line.to_owned(),
        };
        let fields: Vec<&str> = line.split(' ').collect();
        let &[reference, object, peeled] = fields.as_slice() else {
            return Err(malformed());
        };
        if !dx_digest::is_lower_hex(object, 20)
            || !(peeled.is_empty() || dx_digest::is_lower_hex(peeled, 20))
        {
            return Err(malformed());
        }
        if reference != want {
            continue;
        }
        let commit = if peeled.is_empty() { object } else { peeled };
        if found.replace(commit.to_owned()).is_some() {
            return Err(CandidateError::AmbiguousForEachRef { reference: want });
        }
    }
    Ok(found)
}

pub(super) fn git_state_of(
    status: Result<String, GitError>,
    head: Result<String, GitError>,
    tags: Result<String, GitError>,
    tag: &str,
) -> Result<GitState, CandidateError> {
    let status_text = status.map_err(CandidateError::GitState)?;
    let head_text = head.map_err(CandidateError::GitState)?;
    let tags_text = tags.map_err(CandidateError::GitState)?;
    let head_sha = head_text.trim();
    if !dx_digest::is_lower_hex(head_sha, 20) {
        return Err(CandidateError::BadHead {
            head: head_sha.to_owned(),
        });
    }
    Ok(GitState {
        tree_dirty: !status_text.trim().is_empty(),
        head: head_sha.to_owned(),
        tag_commit: local_tag_commit(&tags_text, tag)?,
    })
}

#[inline]
pub fn read_git_state(repo: Option<&Path>, tag: &str) -> Result<GitState, CandidateError> {
    let read = |args: &[&str]| git_in(repo, args);
    let reference = format!("refs/tags/{tag}");
    git_state_of(
        read(&["status", "--porcelain"]),
        read(&["rev-parse", "--verify", "HEAD"]),
        read(&["for-each-ref", LOCAL_TAG_FORMAT, &reference]),
        tag,
    )
}
