use super::git::{git_output_of, git_state_of, local_tag_commit};
use super::tree::read_batch;
use super::{
    Candidate, CandidateError, GitError, candidate_module_file, remote_tag_commit,
    stage_local_registry,
};
use crate::{BcrError, write_bcr_source_for_archive};
use alloc::string::FromUtf8Error;
use core::error::Error;
use core::num::ParseIntError;
use dx_process_core::capture::{Captured, RunError};
use std::io;

const SHA: &str = "a948904f2f0f479b8f8197694b30184b0d2ed1c1";
const PEELED: &str = "b948904f2f0f479b8f8197694b30184b0d2ed1c1";
const MODULE: &str = "module(\n    name = \"rules_dx\",\n    version = \"0.0.0\",\n    compatibility_level = 1,\n)\n\nbazel_dep(name = \"rules_cc\", version = \"0.1.1\")\nsingle_version_override(\n    module_name = \"rules_cc\",\n    patches = [\"//patches:x.patch\"],\n    patch_strip = 1,\n)\next = use_extension(\"//lib:ext.bzl\", \"ext\")\nuse_repo(ext, \"thing\")\n";

#[test]
fn candidate_identity_is_one_version_and_commit() {
    let candidate = Candidate::new("1.2.3-rc1", SHA).expect("candidate");
    assert_eq!(candidate.version(), "1.2.3-rc1");
    assert_eq!(candidate.commit(), SHA);
    assert_eq!(candidate.tag(), "v1.2.3-rc1");
    assert_eq!(candidate.reference(), "refs/tags/v1.2.3-rc1");
    assert_eq!(
        candidate.ls_remote_patterns(),
        [
            "refs/tags/v1.2.3-rc1".to_owned(),
            "refs/tags/v1.2.3-rc1^{}".to_owned()
        ]
    );
    assert_eq!(candidate.strip_prefix(), "rules_dx-1.2.3-rc1");
    assert_eq!(
        candidate.url(),
        "https://github.com/devhusdk/rules_dx/releases/download/v1.2.3-rc1/rules_dx-1.2.3-rc1.tar.gz"
    );
    assert_eq!(
        candidate.remote(),
        "https://github.com/devhusdk/rules_dx.git"
    );
}

#[test]
fn candidate_rejects_bad_versions_and_commits() {
    let error = Candidate::new("0.0.0", SHA).expect_err("shape version");
    assert!(matches!(
        error,
        CandidateError::Bcr(BcrError::UnpublishableVersion)
    ));
    assert!(error.to_string().contains("unpublishable"));
    for bad in ["", "1.2", "v1.2.3", "1.2.3.4", "1..3"] {
        assert!(
            Candidate::new(bad, SHA).is_err(),
            "version {bad:?} must fail"
        );
    }
    for bad in ["a948904", "", &SHA.to_uppercase(), &format!("{SHA}00")] {
        let error_2 = Candidate::new("1.2.3", bad).expect_err("bad commit");
        assert!(matches!(error_2, CandidateError::InvalidCommit { .. }));
        let error_3 = error_2.to_string();
        assert!(error_3.contains("invalid commit"), "{bad:?}: {error_3}");
    }
}

#[test]
fn candidate_module_file_keeps_deps_patches_and_extensions() {
    let text = candidate_module_file(MODULE, "1.2.3-rc1").expect("module");
    assert_eq!(
        text,
        MODULE.replacen("version = \"0.0.0\"", "version = \"1.2.3-rc1\"", 1)
    );
    assert!(text.contains("bazel_dep(name = \"rules_cc\", version = \"0.1.1\")"));
    let single = candidate_module_file(
        "module(name = \"rules_dx\", version = \"0.0.0\")\nbazel_dep(name = \"x\", version = \"1\")\n",
        "2.0.0",
    )
    .expect("single line");
    assert_eq!(
        single,
        "module(name = \"rules_dx\", version = \"2.0.0\")\nbazel_dep(name = \"x\", version = \"1\")\n"
    );
}

#[test]
fn candidate_module_file_rejects_foreign_and_ambiguous_modules() {
    let foreign = MODULE.replacen("\"rules_dx\"", "\"other\"", 1);
    let error = candidate_module_file(&foreign, "1.2.3").expect_err("foreign");
    assert!(matches!(error, CandidateError::ModuleName { .. }));
    assert_eq!(
        error.to_string(),
        "candidate: MODULE.bazel module() name is [\"other\"], want [\"rules_dx\"]"
    );
    let twice = format!("{MODULE}module(name = \"rules_dx\", version = \"1\")\n");
    let error_2 = candidate_module_file(&twice, "1.2.3").expect_err("two calls");
    assert!(matches!(error_2, CandidateError::ModuleCalls { count: 2 }));
    assert!(error_2.to_string().contains("2 module() calls"));
    let unversioned = "module(name = \"rules_dx\")\n";
    let error_3 = candidate_module_file(unversioned, "1.2.3").expect_err("no version");
    assert!(matches!(
        error_3,
        CandidateError::VersionFields { count: 0 }
    ));
    assert!(error_3.to_string().contains("0 version fields"));
    let error_4 = candidate_module_file("bazel_dep(name = \"x\")\n", "1.2.3").expect_err("none");
    assert!(matches!(error_4, CandidateError::ModuleCalls { count: 0 }));
    assert!(error_4.to_string().contains("0 module() calls"));
    let error_5 = candidate_module_file("module(name = \"rules_dx\"\n", "1.2.3").expect_err("open");
    assert!(matches!(error_5, CandidateError::ModuleNotClosed));
    assert!(error_5.to_string().contains("not closed"));
    assert!(matches!(
        candidate_module_file(MODULE, "0.0.0"),
        Err(CandidateError::Bcr(BcrError::UnpublishableVersion))
    ));
}

#[test]
fn remote_tag_commit_prefers_the_peeled_annotated_commit() {
    let output = format!("{SHA}\trefs/tags/v1.2.3\n{PEELED}\trefs/tags/v1.2.3^{{}}\n");
    assert_eq!(remote_tag_commit(&output, "v1.2.3").expect("tag"), PEELED);
}

#[test]
fn remote_tag_commit_reads_a_lightweight_tag_exactly() {
    let output = format!(
        "{PEELED}\trefs/tags/v1.2.30\n{SHA}\trefs/tags/v1.2.3\n{PEELED}\trefs/heads/v1.2.3\n"
    );
    assert_eq!(remote_tag_commit(&output, "v1.2.3").expect("tag"), SHA);
}

#[test]
fn remote_tag_commit_rejects_malformed_lines() {
    for bad in [
        "garbage without a tab\n".to_owned(),
        "not-a-sha\trefs/tags/v1.2.3\n".to_owned(),
        format!("{}\trefs/tags/v1.2.3\n", SHA.to_uppercase()),
        format!("{SHA}\t\n"),
        format!("{SHA}\trefs/tags/v1.2.3 extra\n"),
    ] {
        let error = remote_tag_commit(&bad, "v1.2.3").expect_err("malformed");
        assert!(matches!(error, CandidateError::MalformedLsRemote { .. }));
        let error_2 = error.to_string();
        assert!(
            error_2.contains("malformed git ls-remote line"),
            "{bad:?}: {error_2}"
        );
    }
}

#[test]
fn remote_tag_commit_rejects_duplicate_and_conflicting_lines() {
    let duplicate = format!("{SHA}\trefs/tags/v1.2.3\n{SHA}\trefs/tags/v1.2.3\n");
    let error = remote_tag_commit(&duplicate, "v1.2.3").expect_err("duplicate");
    assert!(matches!(error, CandidateError::AmbiguousLsRemote { .. }));
    assert!(error.to_string().contains("ambiguous"));
    let conflicting = format!("{SHA}\trefs/tags/v1.2.3^{{}}\n{PEELED}\trefs/tags/v1.2.3^{{}}\n");
    assert!(
        remote_tag_commit(&conflicting, "v1.2.3")
            .expect_err("conflicting")
            .to_string()
            .contains("ambiguous")
    );
}

#[test]
fn remote_tag_commit_rejects_empty_output() {
    let error = remote_tag_commit("", "v1.2.3").expect_err("no tag");
    assert!(matches!(error, CandidateError::NoRemoteTag { .. }));
    assert_eq!(error.to_string(), "release: remote has no tag v1.2.3");
}

#[test]
fn local_tag_commit_peels_and_matches_exact_refs() {
    assert_eq!(local_tag_commit("", "v1.2.3").expect("empty"), None);
    assert_eq!(
        local_tag_commit(&format!("refs/tags/v1.2.3 {SHA} \n"), "v1.2.3").expect("direct"),
        Some(SHA.to_owned())
    );
    assert_eq!(
        local_tag_commit(&format!("refs/tags/v1.2.3 {SHA} {PEELED}\n"), "v1.2.3").expect("peeled"),
        Some(PEELED.to_owned())
    );
    assert_eq!(
        local_tag_commit(&format!("refs/tags/v1.2.3/x {SHA} \n"), "v1.2.3").expect("other"),
        None
    );
    let twice = format!("refs/tags/v1.2.3 {SHA} \nrefs/tags/v1.2.3 {PEELED} \n");
    let error = local_tag_commit(&twice, "v1.2.3").expect_err("twice");
    assert!(matches!(error, CandidateError::AmbiguousForEachRef { .. }));
    assert!(error.to_string().contains("ambiguous"));
    for bad in ["v1.2.3\n".to_owned(), "refs/tags/v1.2.3 xyz \n".to_owned()] {
        let error_2 = local_tag_commit(&bad, "v1.2.3").expect_err("malformed");
        assert!(matches!(
            error_2,
            CandidateError::MalformedForEachRef { .. }
        ));
        assert!(error_2.to_string().contains("malformed"));
    }
}

#[test]
fn git_state_of_propagates_first_error_and_parses_ok() {
    let failed = |detail: &str| GitError::Exit {
        command: "git status".to_owned(),
        detail: detail.to_owned(),
    };
    let state = git_state_of(
        Ok(" M a\n".to_owned()),
        Ok(format!("{SHA}\n")),
        Ok(format!("refs/tags/v1.2.3 {SHA} \n")),
        "v1.2.3",
    )
    .expect("state");
    assert!(state.tree_dirty);
    assert_eq!(state.head, SHA);
    assert_eq!(state.tag_commit.as_deref(), Some(SHA));
    let clean = git_state_of(
        Ok("  \n".to_owned()),
        Ok(SHA.to_owned()),
        Ok(String::new()),
        "v1.2.3",
    )
    .expect("state");
    assert!(!clean.tree_dirty);
    assert_eq!(clean.tag_commit, None);
    let error = git_state_of(
        Err(failed("first")),
        Err(failed("second")),
        Ok(String::new()),
        "v1.2.3",
    )
    .expect_err("first");
    assert!(matches!(
        error,
        CandidateError::GitState(GitError::Exit { .. })
    ));
    assert_eq!(
        error.to_string(),
        "release: cannot read git state: git status failed: first"
    );
    assert_eq!(
        git_state_of(
            Ok(String::new()),
            Ok(SHA.to_owned()),
            Err(failed("third")),
            "v1.2.3"
        )
        .expect_err("third")
        .to_string(),
        "release: cannot read git state: git status failed: third"
    );
    let error_2 = git_state_of(
        Ok(String::new()),
        Ok("HEAD".to_owned()),
        Ok(String::new()),
        "v1.2.3",
    )
    .expect_err("bad head");
    assert!(matches!(error_2, CandidateError::BadHead { .. }));
    assert!(error_2.to_string().contains("HEAD is"));
}

#[test]
fn git_failure_is_an_error_not_clean() {
    let captured = |code: Option<i32>, stdout: Vec<u8>, stderr: &[u8]| {
        Captured::new(code, "git".to_owned(), stderr.to_vec(), stdout)
    };
    let failed = captured(Some(1i32), Vec::new(), b"fatal: not a git repository\n");
    let error = git_output_of(&["status", "--porcelain"], Ok(failed)).expect_err("failed");
    assert!(matches!(error, GitError::Exit { .. }));
    assert_eq!(
        error.to_string(),
        "git status --porcelain failed: fatal: not a git repository"
    );
    let silent = captured(Some(1i32), Vec::new(), b"");
    let err = git_output_of(&["tag"], Ok(silent))
        .expect_err("silent failure")
        .to_string();
    assert!(err.starts_with("git tag failed: "), "{err}");
    let spawn = RunError::Spawn {
        command: "git tag".to_owned(),
        source: io::Error::new(io::ErrorKind::NotFound, "no git"),
    };
    let error_2 = git_output_of(&["tag"], Err(spawn)).expect_err("spawn failure");
    assert!(matches!(error_2, GitError::Run { .. }));
    assert!(error_2.to_string().starts_with("git tag failed: "));
    let binary = captured(Some(0i32), vec![0xffu8], b"");
    let error_3 = git_output_of(&["status"], Ok(binary)).expect_err("binary");
    assert!(matches!(error_3, GitError::NotUtf8 { .. }));
    assert!(Error::source(&error_3).is_some_and(<dyn Error>::is::<FromUtf8Error>));
    assert_eq!(error_3.to_string(), "git status printed non-UTF-8 output");
}

#[test]
fn read_batch_rejects_missing_and_short_blobs() {
    let entries = vec![("a.txt".to_owned(), 0o644)];
    assert_eq!(
        read_batch(&b"0123 blob 2\nhi\n"[..], SHA, &entries).expect("blob"),
        vec![b"hi".to_vec()]
    );
    let error = read_batch(&b"a.txt missing\n"[..], SHA, &entries).expect_err("missing");
    assert!(matches!(error, CandidateError::BlobMissing { .. }));
    assert!(error.to_string().contains("is missing"));
    let error_2 = read_batch(&b"0123 blob 5\nhi\n"[..], SHA, &entries).expect_err("short");
    assert!(matches!(error_2, CandidateError::ShortRead { .. }));
    assert!(error_2.to_string().contains("short read"));
    let error_3 = read_batch(&b"0123 blob 1\nhi\n"[..], SHA, &entries).expect_err("size");
    assert!(matches!(error_3, CandidateError::SizeMismatch { .. }));
    assert!(error_3.to_string().contains("size mismatch"));
    let error_4 = read_batch(&b"0123 tree 1\nh\n"[..], SHA, &entries).expect_err("tree");
    assert!(matches!(error_4, CandidateError::BadHeader { .. }));
    assert!(error_4.to_string().contains("bad header"));
    let error_5 = read_batch(&b"0123 blob x\nh\n"[..], SHA, &entries).expect_err("size");
    assert!(matches!(error_5, CandidateError::BadSize { .. }));
    assert!(error_5.to_string().contains("bad size"));
}

#[test]
fn errors_keep_their_sources() {
    let entries = vec![("a.txt".to_owned(), 0o644)];
    let error = read_batch(&b"0123 blob x\nh\n"[..], SHA, &entries).expect_err("size");
    assert!(Error::source(&error).is_some_and(<dyn Error>::is::<ParseIntError>));
    let dir = dx_test_scratch::tempdir("dx-release-");
    let candidate = Candidate::new("1.2.3", SHA).expect("candidate");
    let missing = dir.path().join("missing.tar.gz");
    let error_2 = stage_local_registry(&dir.path().join("registry"), &candidate, &missing)
        .expect_err("missing archive");
    assert!(
        matches!(&error_2, CandidateError::Hash { path, source }
            if path == &missing && source.kind() == io::ErrorKind::NotFound),
        "{error_2}"
    );
    assert!(Error::source(&error_2).is_some_and(<dyn Error>::is::<io::Error>));
    assert!(error_2.to_string().starts_with("candidate: cannot hash "));
    let error_3 = write_bcr_source_for_archive(&dir.path().join("out.json"), "1.2.3", &missing)
        .map_err(CandidateError::SourceJsonWrite)
        .expect_err("missing archive");
    assert!(
        matches!(
            &error_3,
            CandidateError::SourceJsonWrite(BcrError::Hash {
                path: _path,
                source: _source
            })
        ),
        "{error_3}"
    );
    assert!(
        error_3
            .to_string()
            .starts_with("candidate: cannot write source.json: cannot hash ")
    );
    assert!(Error::source(&error_3).is_some_and(<dyn Error>::is::<BcrError>));
}
