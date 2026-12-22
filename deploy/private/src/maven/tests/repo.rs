use super::{PASSPHRASE, central_pom, maven_verify_detached, test_key};
use crate::maven::repo::{MavenFiles, maven_build_file_repo, maven_bundle_zip, maven_checksums};
use crate::maven::signing::MavenSigner;
use crate::test_support::scratch_dir;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

#[test]
fn maven_checksums_match_known_vectors() {
    let sums = maven_checksums(b"abc");
    assert_eq!(
        sums,
        [
            ("md5", "900150983cd24fb0d6963f7d28e17f72".to_owned()),
            ("sha1", "a9993e364706816aba3e25717850c26c9cd0d89d".to_owned()),
            (
                "sha256",
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".to_owned()
            ),
            (
                "sha512",
                "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f".to_owned()
            ),
        ]
    );
}

#[test]
fn maven_bundle_writes_checksums_and_signatures() {
    let scratch = scratch_dir();
    let jar = dx_testing::env_file("MAVEN_DEMO_JAR");
    let pom = dx_testing::env_file("MAVEN_DEMO_POM");
    let jar_bytes = fs::read(&jar).expect("read jar");
    assert!(jar_bytes.starts_with(b"PK\x03\x04"), "jar is not a zip");
    let (secret, public) = test_key(true);
    let signer = MavenSigner::from_armored(&secret, PASSPHRASE).expect("signer");
    let house = maven_build_file_repo(
        &MavenFiles {
            jar: &jar,
            pom: &pom,
            classified: &[],
        },
        scratch.path(),
        "com.example",
        "maven_demo",
        "0.0.0",
        Some(&signer),
    )
    .expect("repo");
    let dir = house.join("com/example/maven_demo/0.0.0");
    for (base, src) in [
        ("maven_demo-0.0.0.jar", &jar),
        ("maven_demo-0.0.0.pom", &pom),
    ] {
        let staged = fs::read(dir.join(base)).expect("staged");
        assert_eq!(staged, fs::read(src).expect("source"), "{base}");
        for (suffix, digest) in maven_checksums(&staged) {
            let written = fs::read_to_string(dir.join(format!("{base}.{suffix}"))).expect("sum");
            assert_eq!(written, digest, "{base}.{suffix}");
            assert!(
                written
                    .chars()
                    .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())
            );
        }
        let asc = fs::read_to_string(dir.join(format!("{base}.asc"))).expect("asc");
        assert!(asc.starts_with("-----BEGIN PGP SIGNATURE-----"), "{asc}");
        maven_verify_detached(&public, &staged, &asc).expect("signature verifies");
        let mut tampered = staged.clone();
        tampered[0] ^= 1;
        assert!(maven_verify_detached(&public, &tampered, &asc).is_err());
    }
    let unsigned = maven_build_file_repo(
        &MavenFiles {
            jar: &jar,
            pom: &pom,
            classified: &[],
        },
        scratch.path(),
        "com.example",
        "maven_demo",
        "0.0.0",
        None,
    )
    .expect("unsigned repo");
    assert!(
        !unsigned
            .join("com/example/maven_demo/0.0.0/maven_demo-0.0.0.jar.asc")
            .exists()
    );
}

fn staged_house(scratch: &Path) -> PathBuf {
    let jar = scratch.join("maven_demo-1.0.0.jar");
    fs::write(&jar, b"maven-demo-jar-bytes").expect("write jar");
    let pom = scratch.join("maven_demo-1.0.0.pom");
    fs::write(&pom, central_pom("com.example", "maven_demo", "1.0.0")).expect("pom");
    let outdir = scratch.join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    maven_build_file_repo(
        &MavenFiles {
            jar: &jar,
            pom: &pom,
            classified: &[],
        },
        &outdir,
        "com.example",
        "maven_demo",
        "1.0.0",
        None,
    )
    .expect("repo")
}

#[test]
fn maven_bundle_zip_is_deterministic_and_skips_metadata() {
    let scratch = scratch_dir();
    let house = staged_house(scratch.path());
    let first = maven_bundle_zip(&house).expect("zip");
    let second = maven_bundle_zip(&house).expect("zip again");
    assert_eq!(first, second);
    let names = dx_archive::zip_names(Cursor::new(first)).expect("names");
    let dir = "com/example/maven_demo/1.0.0/";
    let mut want = Vec::new();
    for base in ["maven_demo-1.0.0.jar", "maven_demo-1.0.0.pom"] {
        want.push(format!("{dir}{base}"));
        for suffix in ["md5", "sha1", "sha256", "sha512"] {
            want.push(format!("{dir}{base}.{suffix}"));
        }
    }
    want.sort();
    assert_eq!(names, want);
}

#[test]
fn maven_repo_builds_layout() {
    let scratch = scratch_dir();
    let jar = scratch.path().join("maven_demo-0.0.0.jar");
    fs::write(&jar, b"maven-demo-jar-bytes-v1").expect("write jar");
    let pom = scratch.path().join("maven_demo-0.0.0.pom");
    fs::write(&pom, central_pom("com.example", "maven_demo", "0.0.0")).expect("write pom");
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    let house = maven_build_file_repo(
        &MavenFiles {
            jar: &jar,
            pom: &pom,
            classified: &[],
        },
        &outdir,
        "com.example",
        "maven_demo",
        "0.0.0",
        None,
    )
    .expect("repo");
    assert!(
        house
            .join("com/example/maven_demo/0.0.0/maven_demo-0.0.0.jar")
            .is_file()
    );
    assert!(
        house
            .join("com/example/maven_demo/maven-metadata.xml")
            .is_file()
    );
}

#[test]
fn maven_file_repo_keeps_qualified_versions() {
    let scratch = scratch_dir();
    let jar = scratch.path().join("demo.jar");
    fs::write(&jar, b"jar").expect("write jar");
    let pom = scratch.path().join("demo.pom");
    fs::write(&pom, central_pom("com.example", "demo", "1.0-SNAPSHOT+b5")).expect("write pom");
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    let house = maven_build_file_repo(
        &MavenFiles {
            jar: &jar,
            pom: &pom,
            classified: &[],
        },
        &outdir,
        "com.example",
        "demo",
        "1.0-SNAPSHOT+b5",
        None,
    )
    .expect("repo");
    let dir = house.join("com/example/demo/1.0-SNAPSHOT+b5");
    assert!(dir.join("demo-1.0-SNAPSHOT+b5.jar").is_file());
    assert!(dir.join("demo-1.0-SNAPSHOT+b5.pom.sha256").is_file());
    assert!(house.join("com/example/demo/maven-metadata.xml").is_file());
}

#[test]
fn a_pom_of_another_version_is_refused_before_anything_is_staged() {
    let scratch = scratch_dir();
    let jar = scratch.path().join("demo.jar");
    fs::write(&jar, b"jar").expect("write jar");
    let pom = scratch.path().join("demo.pom");
    fs::write(&pom, central_pom("com.example", "demo", "1.0.0")).expect("write pom");
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    let error = maven_build_file_repo(
        &MavenFiles {
            jar: &jar,
            pom: &pom,
            classified: &[],
        },
        &outdir,
        "com.example",
        "demo",
        "1.1.0",
        None,
    )
    .expect_err("refused")
    .to_string();
    assert!(error.contains("demo:1.1.0"), "{error}");
    assert_eq!(fs::read_dir(&outdir).expect("outdir").count(), 0);
}
