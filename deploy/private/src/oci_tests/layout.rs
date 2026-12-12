use super::fixtures::{oci_config, oci_digest, oci_index_dir, oci_index_tar, oci_save, oci_tar};
use crate::oci::oci_build_layout;
use crate::oci::oci_declared_image_id;
use crate::test_support::oci_test_layer;
use crate::test_support::scratch_dir;
use core::slice;
use std::fs;
use std::io;
use std::path::Path;
use std::path::PathBuf;

#[test]
fn oci_layout_rebuild_replaces_and_recovers_an_interrupted_swap() {
    let scratch = scratch_dir();
    let (image, _) = oci_save(
        scratch.path(),
        "oci_demo.tar",
        &[oci_test_layer(false)],
        "linux/amd64",
    );
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    let build = || {
        oci_build_layout(
            &image,
            &outdir,
            "registry.example.invalid",
            "demo/app",
            "1.2.3",
            "linux/amd64",
        )
        .expect("layout")
    };
    let layout = build();
    fs::write(layout.join("stale"), "old").expect("stale marker");
    let prev = outdir.join("app-oci-layout.prev");
    fs::rename(&layout, &prev).expect("simulate crash between renames");
    assert_eq!(build(), layout);
    assert!(layout.join("index.json").is_file());
    assert!(!layout.join("stale").exists());
    assert!(!prev.exists());
    assert!(!outdir.join("app-oci-layout.tmp").exists());
}

#[test]
fn oci_layout_builds_index() {
    let scratch = scratch_dir();
    let (image, _) = oci_save(
        scratch.path(),
        "oci_demo.tar",
        &[oci_test_layer(false)],
        "linux/amd64",
    );
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    let layout = oci_build_layout(
        &image,
        &outdir,
        "registry.example.invalid",
        "demo/app",
        "1.2.3",
        "linux/amd64",
    )
    .expect("layout");
    assert!(layout.join("oci-layout").is_file());
    assert!(layout.join("blobs").join("sha256").is_dir());
    assert!(!outdir.join("app-oci-layout.tmp").exists());
    assert!(!outdir.join("app-oci-layout.prev").exists());
    for blob in fs::read_dir(layout.join("blobs").join("sha256")).expect("blobs") {
        let raw_name = blob.expect("blob").file_name();
        let name = raw_name.to_string_lossy();
        assert!(
            dx_digest::is_hex_any_case(&name, dx_digest::DIGEST_LEN),
            "{name}"
        );
    }
    let index = fs::read_to_string(layout.join("index.json")).expect("index");
    assert!(!index.contains('\n'), "index is compact");
    let parsed: serde_json::Value = serde_json::from_str(&index).expect("index parses");
    assert_eq!(parsed["schemaVersion"], 2i32);
    assert_eq!(
        parsed["mediaType"],
        "application/vnd.oci.image.index.v1+json"
    );
    assert_eq!(
        parsed["manifests"][0]["annotations"]["org.opencontainers.image.ref.name"],
        "registry.example.invalid/demo/app:1.2.3"
    );
    let digest = parsed["manifests"][0]["digest"].as_str().expect("digest");
    let manifest = layout
        .join("blobs")
        .join("sha256")
        .join(digest.get(7..).expect("string slice within bounds"));
    let manifest_bytes = fs::read(&manifest).expect("manifest");
    assert!(!manifest_bytes.contains(&b'\n'), "manifest is compact");
    assert_eq!(parsed["manifests"][0]["size"], manifest_bytes.len());
    assert_eq!(
        digest,
        format!("sha256:{}", dx_digest::sha256_hex(&manifest_bytes))
    );
    assert_eq!(
        digest,
        format!(
            "sha256:{}",
            dx_digest::sha256_file_hex(&manifest).expect("hex")
        )
    );
    let again = oci_build_layout(
        &image,
        &outdir,
        "registry.example.invalid",
        "demo/app",
        "1.2.3",
        "linux/amd64",
    )
    .expect("rebuild layout");
    assert_eq!(again, layout);
    assert_eq!(
        fs::read_to_string(layout.join("index.json")).expect("index"),
        index
    );
}

#[test]
fn oci_layout_reads_oci_layout_directories() {
    let scratch = scratch_dir();
    let layers = [oci_test_layer(false), oci_test_layer(true)];
    let tar = scratch.path().join("index.tar");
    drop(oci_index_tar(&tar, &layers, "amd64", true, &[], &[]));
    let dir = scratch.path().join("index");
    drop(oci_index_dir(&dir, &layers, "amd64", true, &[], &[]));
    let mut built = Vec::new();
    for (name, image) in [("tar", &tar), ("dir", &dir)] {
        let outdir = scratch.path().join(format!("out-{name}"));
        fs::create_dir_all(&outdir).expect("outdir");
        let layout = oci_build_layout(
            image,
            &outdir,
            "registry.invalid",
            "demo/app",
            "1.0.0",
            "linux/amd64",
        )
        .expect(name);
        built.push(oci_layout_json(&layout));
    }
    assert_eq!(built[0], built[1]);
    let arm = scratch.path().join("arm");
    drop(oci_index_dir(&arm, &layers, "arm64", false, &[], &[]));
    let outdir = scratch.path().join("out-arm");
    fs::create_dir_all(&outdir).expect("outdir");
    let error = oci_build_layout(
        &arm,
        &outdir,
        "registry.invalid",
        "demo/app",
        "1.0.0",
        "linux/amd64",
    )
    .expect_err("arm64 config");
    assert!(
        error.to_string().contains("image config is 'linux/arm64'"),
        "{error}"
    );
}

#[test]
fn oci_layout_reads_oci_layout_archives() {
    let scratch = scratch_dir();
    let layers = [oci_test_layer(false), oci_test_layer(true)];
    let index_tar = scratch.path().join("index.tar");
    let fixture = oci_index_tar(&index_tar, &layers, "amd64", true, &[], &[]);
    let docker_manifest = serde_json::to_vec(&serde_json::json!([{
        "Config": "config.json",
        "Layers": ["0/layer.tar", "1/layer.tar"],
    }]))
    .expect("docker manifest");
    let docker_tar = scratch.path().join("docker.tar");
    oci_tar(
        &docker_tar,
        &[
            ("manifest.json", &docker_manifest),
            ("config.json", &fixture.config),
            ("0/layer.tar", &layers[0]),
            ("1/layer.tar", &layers[1]),
        ],
        &[],
    );
    let mut built = Vec::new();
    for (name, image) in [("index", &index_tar), ("docker", &docker_tar)] {
        let outdir = scratch.path().join(name);
        fs::create_dir_all(&outdir).expect("outdir");
        let layout = oci_build_layout(
            image,
            &outdir,
            "registry.invalid",
            "demo/app",
            "1.0.0",
            "linux/amd64",
        )
        .expect(name);
        built.push(oci_layout_json(&layout));
        for layer in &layers {
            let stored = layout
                .join("blobs")
                .join("sha256")
                .join(dx_digest::sha256_hex(layer));
            assert_eq!(fs::read(stored).expect("blob"), *layer, "{name}");
        }
    }
    let first = &built[0];
    let (manifest, config) = (&first.0, &first.1);
    assert_eq!(built[0], built[1]);
    assert_eq!(
        manifest["config"]["digest"],
        oci_digest(&fixture.config).as_str()
    );
    let digests: Vec<String> = layers.iter().map(|layer| oci_digest(layer)).collect();
    assert_eq!(manifest["layers"][0]["digest"], digests[0].as_str());
    assert_eq!(manifest["layers"][1]["digest"], digests[1].as_str());
    assert_eq!(
        manifest["layers"][0]["mediaType"],
        "application/vnd.oci.image.layer.v1.tar"
    );
    assert_eq!(
        manifest["layers"][1]["mediaType"],
        "application/vnd.oci.image.layer.v1.tar+gzip"
    );
    assert_eq!(config["architecture"], "amd64");
    let arm = scratch.path().join("arm.tar");
    drop(oci_index_tar(&arm, &layers, "arm64", false, &[], &[]));
    let outdir = scratch.path().join("arm");
    fs::create_dir_all(&outdir).expect("outdir");
    let error = oci_build_layout(
        &arm,
        &outdir,
        "registry.invalid",
        "demo/app",
        "1.0.0",
        "linux/amd64",
    )
    .expect_err("arm64 config");
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert!(
        error.to_string().contains("image config is 'linux/arm64'"),
        "{error}"
    );
    assert!(fs::read_dir(&outdir).expect("outdir").next().is_none());
}

#[test]
fn oci_layout_rejects_unusable_registry_repository_and_tag() {
    let scratch = scratch_dir();
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    let (image, _) = oci_save(
        scratch.path(),
        "oci_demo.tar",
        &[oci_test_layer(false)],
        "linux/amd64",
    );
    for registry in ["", "https://registry.invalid"] {
        let error = oci_build_layout(
            &image,
            &outdir,
            registry,
            "demo/app",
            "1.0.0",
            "linux/amd64",
        )
        .expect_err("registry host");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{registry}");
    }
    for repository in ["", "/demo/app", "demo/app/"] {
        let error = oci_build_layout(
            &image,
            &outdir,
            "registry.invalid",
            repository,
            "1.0.0",
            "linux/amd64",
        )
        .expect_err("repository path");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{repository}");
    }
    let error = oci_build_layout(
        &image,
        &outdir,
        "registry.invalid",
        "demo/app",
        "",
        "linux/amd64",
    )
    .expect_err("empty tag");
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert!(fs::read_dir(&outdir).expect("outdir").next().is_none());
}

pub(super) fn oci_layout_json(layout: &Path) -> (serde_json::Value, serde_json::Value) {
    let blobs = layout.join("blobs").join("sha256");
    let read = |digest: &str| {
        let body =
            fs::read_to_string(blobs.join(digest.get(7..).expect("string slice within bounds")))
                .expect("blob");
        serde_json::from_str::<serde_json::Value>(&body).expect("json")
    };
    let index_text = fs::read_to_string(layout.join("index.json")).expect("index");
    let index: serde_json::Value = serde_json::from_str(&index_text).expect("index parses");
    let manifest = read(index["manifests"][0]["digest"].as_str().expect("digest"));
    let config = read(manifest["config"]["digest"].as_str().expect("config"));
    (manifest, config)
}

#[test]
fn oci_layout_diff_id_is_the_uncompressed_digest() {
    let scratch = scratch_dir();
    let tar = oci_test_layer(false);
    let gz = oci_test_layer(true);
    let tar_digest = format!("sha256:{}", dx_digest::sha256_hex(&tar));
    let gz_digest = format!("sha256:{}", dx_digest::sha256_hex(&gz));
    assert_ne!(tar_digest, gz_digest);
    for (name, bytes, blob_digest) in [
        ("plain.tar", &tar, &tar_digest),
        ("gzip.tar", &gz, &gz_digest),
    ] {
        let (image, _) = oci_save(scratch.path(), name, slice::from_ref(bytes), "linux/amd64");
        let outdir = scratch.path().join(name.replace('.', "_"));
        fs::create_dir_all(&outdir).expect("outdir");
        let layout = oci_build_layout(
            &image,
            &outdir,
            "registry.invalid",
            "demo/app",
            "1.0.0",
            "linux/amd64",
        )
        .expect("layout");
        let (manifest, config) = oci_layout_json(&layout);
        assert_eq!(
            manifest["layers"][0]["digest"],
            blob_digest.as_str(),
            "{name}"
        );
        assert_eq!(manifest["layers"][0]["size"], bytes.len(), "{name}");
        assert_eq!(
            config["rootfs"]["diff_ids"][0],
            tar_digest.as_str(),
            "{name}"
        );
        let stored = layout
            .join("blobs")
            .join("sha256")
            .join(blob_digest.get(7..).expect("string slice within bounds"));
        assert_eq!(fs::read(stored).expect("blob"), *bytes, "{name}");
    }
}

#[test]
fn oci_layout_rejects_malformed_gzip_layers() {
    let scratch = scratch_dir();
    let gz = oci_test_layer(true);
    let truncated = gz[..gz.len() - 12].to_vec();
    let mut corrupt = gz;
    let mid = corrupt.len().div_euclid(2);
    corrupt[mid] ^= 0xff;
    let tar = oci_test_layer(false);
    let config = oci_config("amd64", &[&tar]);
    let mut cases: Vec<(String, PathBuf)> = Vec::new();
    for (name, bytes) in [
        ("not_gzip", b"not gzip at all".to_vec()),
        ("truncated", truncated),
        ("corrupt", corrupt),
    ] {
        let image = scratch.path().join(format!("{name}.tar"));
        oci_tar(
            &image,
            &[
                (
                    "manifest.json",
                    b"[{\"Config\":\"c.json\",\"Layers\":[\"l/layer.tar\"]}]",
                ),
                ("c.json", &config),
                ("l/layer.tar", &bytes),
            ],
            &[],
        );
        cases.push((name.to_owned(), image));
    }
    let (valid, _) = oci_save(
        scratch.path(),
        "valid.tar",
        slice::from_ref(&tar),
        "linux/amd64",
    );
    let outer = dx_archive::gzip(&fs::read(&valid).expect("read valid")).expect("gzip");
    let mut flipped = outer.clone();
    let mid_next = flipped.len().div_euclid(2);
    flipped[mid_next] ^= 0xff;
    for (name, bytes) in [
        (
            "outer_truncated",
            outer[..outer.len().div_euclid(2)].to_vec(),
        ),
        ("outer_corrupt", flipped),
    ] {
        let image = scratch.path().join(format!("{name}.tar.gz"));
        fs::write(&image, bytes).expect("write image");
        cases.push((name.to_owned(), image));
    }
    for (name, image) in cases {
        let outdir = scratch.path().join(&name);
        fs::create_dir_all(&outdir).expect("outdir");
        let error = oci_build_layout(
            &image,
            &outdir,
            "registry.invalid",
            "demo/app",
            "1.0.0",
            "linux/amd64",
        )
        .expect_err(&name);
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{name}");
        drop(oci_declared_image_id(&image, "linux/amd64").expect_err(&name));
        assert!(
            fs::read_dir(&outdir).expect("outdir").next().is_none(),
            "{name}"
        );
    }
}
