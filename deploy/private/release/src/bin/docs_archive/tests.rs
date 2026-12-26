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
    assert!(parse_docs_archive_args(&argv_of(&["docs_archive", "v1", "abc", "/o", "x"])).is_none());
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
