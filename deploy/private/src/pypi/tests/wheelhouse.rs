use super::wheel_bytes;
use crate::archive::basename;
use crate::pypi::wheel::{pypi_artifact_identity, pypi_build_wheelhouse};
use crate::test_support::scratch_dir;
use std::fs;

#[test]
fn pypi_wheelhouse_builds_index() {
    let scratch = scratch_dir();
    let wheel = scratch.path().join("pypi_demo-0.0.0-py3-none-any.whl");
    fs::write(&wheel, wheel_bytes(&[])).expect("write wheel");
    let sdist = scratch.path().join("pypi_demo-0.0.0.tar.gz");
    fs::write(&sdist, b"pypi-demo-sdist-bytes-v1").expect("write sdist");
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    let house = pypi_build_wheelhouse(&wheel, Some(&sdist), &outdir, "pypi_demo").expect("house");
    assert_eq!(house, outdir.join("pypi_demo-wheelhouse"));
    for src in [&wheel, &sdist] {
        let base = basename(src).expect("base");
        let dest = house.join(&base);
        assert!(dest.is_file());
        assert_eq!(
            dx_digest::sha256_file_hex(&dest).expect("hex"),
            dx_digest::sha256_file_hex(src).expect("hex")
        );
    }
    let index = house
        .join("simple-index")
        .join("pypi-demo")
        .join("index.html");
    let body = fs::read_to_string(&index).expect("index");
    assert!(body.contains("pypi_demo-0.0.0-py3-none-any.whl"));
    assert!(body.contains("pypi_demo-0.0.0.tar.gz"));
    assert!(body.contains("#sha256="));
    let house_only = pypi_build_wheelhouse(&wheel, None, &outdir, "pypi_demo").expect("wheel only");
    assert!(house_only.join(wheel.file_name().expect("base")).is_file());
}

#[test]
fn pypi_index_uses_normalized_distribution_identity() {
    assert_eq!(
        pypi_artifact_identity("My_Pkg.Name-1.0-py3-none-any.whl").expect("wheel"),
        ("my-pkg-name".to_owned(), "1.0".to_owned())
    );
    assert_eq!(
        pypi_artifact_identity("My_Pkg.Name-1.0.tar.gz").expect("sdist"),
        ("my-pkg-name".to_owned(), "1.0".to_owned())
    );
    let _failure = pypi_artifact_identity("broken.whl").expect_err("expected an error");
    let _failure_1413 = pypi_artifact_identity("pkg.zip").expect_err("expected an error");
    let scratch = scratch_dir();
    let wheel = scratch.path().join("My_Pkg.Name-1.0-py3-none-any.whl");
    fs::write(&wheel, wheel_bytes(&[])).expect("wheel");
    let sdist = scratch.path().join("my-pkg-name-1.0.tar.gz");
    fs::write(&sdist, b"s").expect("sdist");
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    let house = pypi_build_wheelhouse(&wheel, Some(&sdist), &outdir, "publish").expect("house");
    assert_eq!(house, outdir.join("publish-wheelhouse"));
    assert!(
        house
            .join("simple-index")
            .join("my-pkg-name")
            .join("index.html")
            .is_file()
    );
    assert!(!house.join("simple-index").join("publish").exists());
    let other = scratch.path().join("other-1.0.tar.gz");
    fs::write(&other, b"o").expect("other");
    let error =
        pypi_build_wheelhouse(&wheel, Some(&other), &outdir, "publish").expect_err("conflict");
    assert!(error.to_string().contains("my-pkg-name 1.0"), "{error}");
    let newer = scratch.path().join("my_pkg_name-2.0.tar.gz");
    fs::write(&newer, b"n").expect("newer");
    let _failure_1438 = pypi_build_wheelhouse(&wheel, Some(&newer), &outdir, "publish")
        .expect_err("expected an error");
}
