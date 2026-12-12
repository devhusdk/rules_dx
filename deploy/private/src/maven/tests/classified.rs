use super::{PASSPHRASE, central_pom, maven_verify_detached, test_key};
use crate::maven::MAVEN_CHECKSUMS;
use crate::maven::repo::{MavenFiles, maven_build_file_repo, maven_bundle_zip};
use crate::maven::signing::MavenSigner;
use crate::test_support::scratch_dir;
use std::fs;
use std::io::Cursor;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

fn classified_inputs(scratch: &Path) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let jar = scratch.join("in.jar");
    fs::write(&jar, b"jar").expect("jar");
    let pom = scratch.join("in.pom");
    fs::write(&pom, central_pom("com.example", "demo", "1")).expect("pom");
    let src = scratch.join("s.jar");
    fs::write(&src, b"sources").expect("src");
    let doc = scratch.join("d.jar");
    fs::write(&doc, b"javadoc").expect("doc");
    (jar, pom, src, doc)
}

#[test]
fn maven_classified_jars_are_staged_checksummed_and_bundled() {
    let scratch = scratch_dir();
    let (jar, pom, src, doc) = classified_inputs(scratch.path());
    let out = scratch.path().join("out");
    fs::create_dir_all(&out).expect("out");
    let (secret, public) = test_key(true);
    let signer = MavenSigner::from_armored(&secret, PASSPHRASE).expect("signer");
    let classified = [("sources", src.as_path()), ("javadoc", doc.as_path())];
    let files = MavenFiles {
        jar: &jar,
        pom: &pom,
        classified: &classified,
    };
    let house = maven_build_file_repo(&files, &out, "com.example", "demo", "1", Some(&signer))
        .expect("repo");
    let dir = house.join("com/example/demo/1");
    for base in ["demo-1-sources.jar", "demo-1-javadoc.jar"] {
        for suffix in MAVEN_CHECKSUMS {
            assert!(
                dir.join(format!("{base}.{suffix}")).is_file(),
                "{base}.{suffix}"
            );
        }
        let bytes = fs::read(dir.join(base)).expect("bytes");
        let asc = fs::read_to_string(dir.join(format!("{base}.asc"))).expect("asc");
        maven_verify_detached(&public, &bytes, &asc).expect("verifies");
    }
    let first = maven_bundle_zip(&house).expect("zip");
    assert_eq!(first, maven_bundle_zip(&house).expect("zip again"));
    let names = dx_archive::zip_names(Cursor::new(first)).expect("names");
    for want in [
        "demo-1-sources.jar",
        "demo-1-javadoc.jar.asc",
        "demo-1-sources.jar.sha512",
    ] {
        assert!(
            names.iter().any(|n| n.ends_with(want)),
            "{want} in {names:?}"
        );
    }
    let classified_ref = [("javadoc", doc.as_path())];
    let files_inner = MavenFiles {
        jar: &jar,
        pom: &pom,
        classified: &classified_ref,
    };
    drop(
        maven_build_file_repo(&files_inner, &out, "com.example", "demo", "1", None)
            .expect("restage"),
    );
    assert!(!dir.join("demo-1-sources.jar").exists());
    assert!(!dir.join("demo-1-sources.jar.sha1").exists());
    assert!(!dir.join("demo-1-sources.jar.asc").exists());
    assert!(!dir.join("demo-1-javadoc.jar.asc").exists());
    assert!(dir.join("demo-1-javadoc.jar").is_file());
}

#[test]
fn maven_bad_classifiers_are_rejected() {
    let scratch = scratch_dir();
    let (jar, pom, src, _) = classified_inputs(scratch.path());
    let out = scratch.path().join("out");
    fs::create_dir_all(&out).expect("out");
    for classified in [
        vec![("", src.as_path())],
        vec![("..", src.as_path())],
        vec![("a/b", src.as_path())],
        vec![("sources", src.as_path()), ("sources", src.as_path())],
    ] {
        let files = MavenFiles {
            jar: &jar,
            pom: &pom,
            classified: &classified,
        };
        let error = maven_build_file_repo(&files, &out, "com.example", "demo", "1", None)
            .expect_err("rejected");
        assert!(error.to_string().contains("classifier"), "{error}");
    }
}

#[cfg(unix)]
#[test]
fn maven_symlinked_classified_jar_is_refused() {
    let scratch = scratch_dir();
    let (jar, pom, src, _) = classified_inputs(scratch.path());
    let out = scratch.path().join("out");
    let dir = out.join("demo-repo/com/example/demo/1");
    fs::create_dir_all(&dir).expect("dir");
    let victim = scratch.path().join("victim");
    fs::write(&victim, b"keep").expect("victim");
    symlink(&victim, dir.join("demo-1-sources.jar")).expect("link");
    let classified = [("sources", src.as_path())];
    let files = MavenFiles {
        jar: &jar,
        pom: &pom,
        classified: &classified,
    };
    let error =
        maven_build_file_repo(&files, &out, "com.example", "demo", "1", None).expect_err("symlink");
    assert!(error.to_string().contains("refusing symlink"), "{error}");
    assert_eq!(fs::read(&victim).expect("read"), b"keep");
    let files_next = MavenFiles {
        jar: &jar,
        pom: &pom,
        classified: &[],
    };
    let _failure = maven_build_file_repo(&files_next, &out, "com.example", "demo", "1", None)
        .expect_err("expected an error");
}
