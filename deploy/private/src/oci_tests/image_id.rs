use super::fixtures::{
    LayoutFiles, oci_blob, oci_config, oci_descriptor, oci_digest, oci_index_body, oci_index_dir,
    oci_index_fixture, oci_index_tar, oci_layer_descriptor, oci_manifest_body, oci_raw_tar,
    oci_save, oci_tar, oci_write_dir,
};
use crate::oci::OCI_INDEX_DEPTH;
use crate::oci::oci_declared_image_id;
use crate::oci::oci_read_archive;
use crate::test_support::oci_test_layer;
use crate::test_support::scratch_dir;
use alloc::collections::BTreeMap;
use dx_archive::TarWriter;
use std::fs;
use std::path::Path;

#[test]
fn oci_declared_image_id_binds_the_single_config_digest() {
    let scratch = scratch_dir();
    let archive = scratch.path().join("image.tar");
    let layer = oci_test_layer(false);
    let config = oci_config("amd64", &[&layer]);
    oci_tar(
        &archive,
        &[
            (
                "manifest.json",
                b"[{\"Config\":\"abc.json\",\"RepoTags\":[\"other:tag\"],\"Layers\":[\"abc/layer.tar\"]}]",
            ),
            ("abc.json", &config),
            ("abc/layer.tar", &layer),
        ],
        &[],
    );
    assert_eq!(
        oci_declared_image_id(&archive, "linux/amd64").expect("id"),
        format!("sha256:{}", dx_digest::sha256_hex(&config))
    );
    let (saved, id) = oci_save(
        scratch.path(),
        "saved.tar",
        &[oci_test_layer(false), oci_test_layer(true)],
        "linux/amd64",
    );
    assert_eq!(
        oci_declared_image_id(&saved, "linux/amd64").expect("saved id"),
        id
    );
}

#[test]
fn oci_declared_image_id_rejects_unsupported_archives() {
    let scratch = scratch_dir();
    let archive = scratch.path().join("image.tar");
    let layer = oci_test_layer(false);
    let config = oci_config("amd64", &[&layer]);
    oci_tar(&archive, &[("manifest.json", b"[]")], &[]);
    assert!(
        oci_declared_image_id(&archive, "linux/amd64")
            .expect_err("empty")
            .to_string()
            .contains("exactly one")
    );
    oci_tar(
        &archive,
        &[
            (
                "manifest.json",
                b"[{\"Config\":\"a.json\",\"Layers\":[\"l.tar\"]},{\"Config\":\"a.json\",\"Layers\":[\"l.tar\"]}]",
            ),
            ("a.json", &config),
            ("l.tar", &layer),
        ],
        &[],
    );
    assert!(
        oci_declared_image_id(&archive, "linux/amd64")
            .expect_err("many")
            .to_string()
            .contains("2 images")
    );
    oci_tar(
        &archive,
        &[
            (
                "manifest.json",
                b"[{\"Config\":\"gone.json\",\"Layers\":[\"l.tar\"]}]",
            ),
            ("a.json", &config),
            ("l.tar", &layer),
        ],
        &[],
    );
    assert!(
        oci_declared_image_id(&archive, "linux/amd64")
            .expect_err("missing config")
            .to_string()
            .contains("missing its config")
    );
    oci_tar(
        &archive,
        &[
            ("manifest.json", b"[{\"Config\":\"a.json\"}]"),
            ("a.json", &config),
        ],
        &[],
    );
    assert!(
        oci_declared_image_id(&archive, "linux/amd64")
            .expect_err("no layers")
            .to_string()
            .contains("missing Layers")
    );
    oci_tar(&archive, &[("manifest.json", b"{not json")], &[]);
    assert!(
        oci_declared_image_id(&archive, "linux/amd64")
            .expect_err("malformed")
            .to_string()
            .contains("malformed manifest.json")
    );
    fs::write(&archive, b"image").expect("rootfs");
    drop(oci_declared_image_id(&archive, "linux/amd64").expect_err("rootfs image"));
    let rootfs_layer = {
        let mut tar = TarWriter::new();
        tar.add_file("etc/os-release", b"x\n", 0o644)
            .expect("append");
        tar.finish_tar().expect("tar")
    };
    fs::write(&archive, rootfs_layer).expect("layer");
    assert!(
        oci_declared_image_id(&archive, "linux/amd64")
            .expect_err("rootfs layer")
            .to_string()
            .contains("no manifest.json or index.json")
    );
}

#[test]
fn oci_archive_image_id_reads_oci_layout_directories() {
    let scratch = scratch_dir();
    let layers = [oci_test_layer(false), oci_test_layer(true)];
    for (name, nest) in [("flat", false), ("nested", true)] {
        let dir = scratch.path().join(name);
        let fixture = oci_index_dir(&dir, &layers, "amd64", nest, &[], &[]);
        let tar = scratch.path().join(format!("{name}.tar"));
        drop(oci_index_tar(&tar, &layers, "amd64", nest, &[], &[]));
        assert_eq!(
            oci_declared_image_id(&dir, "linux/amd64").expect(name),
            oci_digest(&fixture.config),
            "{name}"
        );
        assert_eq!(
            oci_read_archive(&dir, None, None).expect(name),
            oci_read_archive(&tar, None, None).expect(name),
            "{name}"
        );
    }
    let dir = scratch.path().join("linked");
    let fixture = oci_index_fixture(&layers, "amd64", true);
    let manifest_blob = oci_blob(&fixture.manifest);
    let config_blob = oci_blob(&fixture.config);
    let layer_blob = oci_blob(&layers[1]);
    drop(oci_index_dir(
        &dir,
        &layers,
        "amd64",
        true,
        &[
            ("store/manifest.json", &fixture.manifest),
            ("store/config.json", &fixture.config),
            ("store/layer.tar.gz", &layers[1]),
        ],
        &[
            (&manifest_blob, "../../store/manifest.json"),
            (&config_blob, "../../store/config.json"),
            (&layer_blob, "../../store/layer.tar.gz"),
        ],
    ));
    assert_eq!(
        oci_declared_image_id(&dir, "linux/amd64").expect("linked"),
        oci_digest(&fixture.config)
    );
    let docker_manifest = serde_json::to_vec(&serde_json::json!([{
        "Config": oci_blob(&fixture.config),
        "Layers": layers.iter().map(|layer| oci_blob(layer)).collect::<Vec<_>>(),
    }]))
    .expect("docker manifest");
    let docker_dir = scratch.path().join("docker25");
    drop(oci_index_dir(
        &docker_dir,
        &layers,
        "amd64",
        true,
        &[
            ("manifest.json", &docker_manifest),
            ("index.json", b"{not json"),
        ],
        &[],
    ));
    assert_eq!(
        oci_declared_image_id(&docker_dir, "linux/amd64").expect("docker25"),
        oci_digest(&fixture.config)
    );
}

#[test]
fn oci_archive_image_id_picks_the_deploy_platform_from_an_index() {
    let scratch = scratch_dir();
    let amd = oci_index_fixture(
        &[oci_test_layer(false), oci_test_layer(true)],
        "amd64",
        false,
    );
    let arm = oci_index_fixture(&[oci_test_layer(false)], "arm64", false);
    let mut by_name = BTreeMap::new();
    for pair in amd.members.iter().chain(arm.members.iter()) {
        if pair.0 != "index.json" {
            drop(by_name.insert(pair.0.clone(), pair.1.clone()));
        }
    }
    let image = |manifest: &[u8], architecture: &str| {
        let mut descriptor = oci_descriptor("application/vnd.oci.image.manifest.v1+json", manifest);
        descriptor["platform"] = serde_json::json!({"architecture": architecture, "os": "linux"});
        descriptor
    };
    let index = oci_index_body(&[
        image(amd.manifest.as_slice(), "amd64"),
        image(arm.manifest.as_slice(), "arm64"),
    ]);
    drop(by_name.insert("index.json".to_owned(), index));
    let members: Vec<(String, Vec<u8>)> = by_name.into_iter().collect();
    let dir = scratch.path().join("multi");
    oci_write_dir(&dir, &members, &[]);
    let tar = scratch.path().join("multi.tar");
    let files: Vec<(&str, &[u8])> = members
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_slice()))
        .collect();
    oci_tar(&tar, &files, &[]);
    for path in [&dir, &tar] {
        assert_eq!(
            oci_declared_image_id(path, "linux/amd64").expect("amd64"),
            oci_digest(&amd.config),
            "{}",
            path.display()
        );
        assert_eq!(
            oci_declared_image_id(path, "linux/arm64").expect("arm64"),
            oci_digest(&arm.config),
            "{}",
            path.display()
        );
    }
    drop(oci_read_archive(&dir, None, None).expect_err("directory with several platforms"));
    drop(oci_read_archive(&tar, None, None).expect_err("archive with several platforms"));
}

#[test]
fn oci_archive_image_id_rejects_unsupported_oci_layout_directories() {
    let scratch = scratch_dir();
    let dir = scratch.path().join("layout");
    let layers = [oci_test_layer(false)];
    let fixture = oci_index_fixture(&layers, "amd64", false);
    let image = oci_descriptor(
        "application/vnd.oci.image.manifest.v1+json",
        &fixture.manifest,
    );
    let other = oci_descriptor("application/vnd.oci.image.manifest.v1+json", b"other");
    let two = oci_index_body(&[image.clone(), other]);
    let gone = oci_index_body(&[oci_descriptor(
        "application/vnd.oci.image.manifest.v1+json",
        b"gone",
    )]);
    let mut deep_members: Vec<(String, Vec<u8>)> = Vec::new();
    let mut top = image;
    for _ in 0..=OCI_INDEX_DEPTH {
        let body = oci_index_body(&[top]);
        top = oci_descriptor("application/vnd.oci.image.index.v1+json", &body);
        deep_members.push((oci_blob(&body), body));
    }
    deep_members.push(("index.json".to_owned(), oci_index_body(&[top])));
    let deep: Vec<(&str, &[u8])> = deep_members
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_slice()))
        .collect();
    let manifest_blob = oci_blob(&fixture.manifest);
    let layer_blob = oci_blob(&layers[0]);
    let docker = |config: &str| {
        serde_json::to_vec(&serde_json::json!([{
            "Config": config,
            "Layers": [layer_blob.clone()],
        }]))
        .expect("docker manifest")
    };
    let (dotdot, drive, backslash) = (docker("../x"), docker("C:/x"), docker("a\\b"));
    let cases: Vec<(&str, LayoutFiles<'_>, &str)> = vec![
        (
            "two images",
            vec![("index.json", two.as_slice())],
            "2 images",
        ),
        (
            "missing manifest",
            vec![("index.json", gone.as_slice())],
            "is missing its blob 'sha256:",
        ),
        (
            "manifest mismatch",
            vec![(manifest_blob.as_str(), &b"{}"[..])],
            "does not match its digest",
        ),
        ("too deep", deep, "deeper than 8 levels"),
        (
            "dotdot",
            vec![("manifest.json", dotdot.as_slice())],
            "path '../x' escapes the archive",
        ),
        (
            "drive",
            vec![("manifest.json", drive.as_slice())],
            "missing its config blob 'C:/x'",
        ),
        (
            "backslash",
            vec![("manifest.json", backslash.as_slice())],
            "missing its config blob 'a\\b'",
        ),
    ];
    for (case, extra, want) in cases {
        drop(oci_index_dir(&dir, &layers, "amd64", false, &extra, &[]));
        let error = oci_declared_image_id(&dir, "linux/amd64")
            .expect_err(case)
            .to_string();
        assert!(error.contains(want), "{case}: {error}");
    }
    fs::remove_dir_all(&dir).expect("clear");
    fs::create_dir_all(&dir).expect("empty dir");
    assert!(
        oci_declared_image_id(&dir, "linux/amd64")
            .expect_err("empty")
            .to_string()
            .contains("no index.json or manifest.json")
    );
    let bare = scratch.path().join("layout.bin");
    fs::write(&bare, b"image").expect("bare");
    assert_eq!(
        oci_declared_image_id(&bare, "linux/amd64")
            .expect_err("suffix")
            .to_string(),
        format!(
            "oci image: want a .tar or .tar.gz archive or an OCI layout directory, got '{}'",
            bare.display()
        )
    );
}

#[test]
fn oci_archive_image_id_reads_oci_layout_archives() {
    let scratch = scratch_dir();
    let layers = [oci_test_layer(false), oci_test_layer(true)];
    for (name, nest) in [
        ("flat.tar", false),
        ("nested.tar", true),
        ("flat.tar.gz", false),
        ("nested.tar.gz", true),
    ] {
        let archive = scratch.path().join(name);
        let fixture = oci_index_tar(&archive, &layers, "amd64", nest, &[], &[]);
        assert_eq!(
            oci_declared_image_id(&archive, "linux/amd64").expect(name),
            oci_digest(&fixture.config),
            "{name}"
        );
    }
    let archive = scratch.path().join("linked.tar");
    let fixture = oci_index_fixture(&layers, "amd64", true);
    let manifest_blob = oci_blob(&fixture.manifest);
    let config_blob = oci_blob(&fixture.config);
    let layer_blob = oci_blob(&layers[1]);
    drop(oci_index_tar(
        &archive,
        &layers,
        "amd64",
        true,
        &[
            ("store/manifest.json", &fixture.manifest),
            ("store/config.json", &fixture.config),
            ("store/layer.tar.gz", &layers[1]),
        ],
        &[
            (&manifest_blob, "../../store/manifest.json"),
            (&config_blob, "../../store/config.json"),
            (&layer_blob, "../../store/layer.tar.gz"),
        ],
    ));
    assert_eq!(
        oci_declared_image_id(&archive, "linux/amd64").expect("linked"),
        oci_digest(&fixture.config)
    );
    let docker_fixture = oci_index_fixture(&layers, "amd64", true);
    let docker_manifest = serde_json::to_vec(&serde_json::json!([{
        "Config": oci_blob(&docker_fixture.config),
        "Layers": layers.iter().map(|layer| oci_blob(layer)).collect::<Vec<_>>(),
        "RepoTags": ["demo/app:1.0.0"],
    }]))
    .expect("docker manifest");
    for (name, stray_index) in [
        ("docker25.tar", None),
        ("docker25_index_ignored.tar", Some(b"{not json".as_slice())),
    ] {
        let docker_archive = scratch.path().join(name);
        let mut extra: Vec<(&str, &[u8])> = vec![("manifest.json", docker_manifest.as_slice())];
        if let Some(stray) = stray_index {
            extra.push(("index.json", stray));
        }
        drop(oci_index_tar(
            &docker_archive,
            &layers,
            "amd64",
            true,
            &extra,
            &[],
        ));
        assert_eq!(
            oci_declared_image_id(&docker_archive, "linux/amd64").expect(name),
            oci_digest(&docker_fixture.config),
            "{name}"
        );
    }
}

#[test]
fn oci_archive_image_id_reads_dot_slash_layout_archives() {
    let scratch = scratch_dir();
    let layers = [oci_test_layer(false), oci_test_layer(true)];
    let fixture = oci_index_fixture(&layers, "amd64", true);
    let files: Vec<(String, Vec<u8>)> = fixture
        .members
        .iter()
        .map(|pair| (format!("./{}", pair.0), pair.1.clone()))
        .collect();
    let archive = scratch.path().join("dot.tar");
    oci_raw_tar(&archive, &["./", "./blobs/", "./blobs/sha256/"], &files);
    assert_eq!(
        oci_declared_image_id(&archive, "linux/amd64").expect("dot"),
        oci_digest(&fixture.config)
    );
}

#[test]
fn oci_archive_image_id_refuses_escaping_members() {
    let scratch = scratch_dir();
    let layers = [oci_test_layer(false)];
    let fixture = oci_index_fixture(&layers, "amd64", false);
    for name in ["../evil", "./../evil", "blobs/../../evil"] {
        let mut files = fixture.members.clone();
        files.push((name.to_owned(), b"x".to_vec()));
        let archive = scratch.path().join("escape.tar");
        oci_raw_tar(&archive, &[], &files);
        let message = oci_declared_image_id(&archive, "linux/amd64")
            .expect_err(name)
            .to_string();
        assert!(
            message.contains("malformed image archive: ") && message.contains("'..'"),
            "{name}: {message}"
        );
    }
}

fn oci_assert_layouts_rejected(
    archive: &Path,
    layers: &[Vec<u8>],
    cases: Vec<(&str, LayoutFiles<'_>, &str)>,
) {
    for (case, extra, want) in cases {
        drop(oci_index_tar(archive, layers, "amd64", false, &extra, &[]));
        let error = oci_declared_image_id(archive, "linux/amd64")
            .expect_err(case)
            .to_string();
        assert!(error.contains(want), "{case}: {error}");
    }
}

#[test]
fn oci_archive_image_id_rejects_unsupported_oci_layout_archives() {
    let scratch = scratch_dir();
    let archive = scratch.path().join("image.tar");
    let layers = [oci_test_layer(false)];
    let fixture = oci_index_fixture(&layers, "amd64", false);
    let image = oci_descriptor(
        "application/vnd.oci.image.manifest.v1+json",
        &fixture.manifest,
    );
    let config_blob = oci_blob(&fixture.config);
    let layer_blob = oci_blob(&layers[0]);
    let manifest_blob = oci_blob(&fixture.manifest);
    let other_config = oci_config("amd64", &[&oci_test_layer(true)]);
    let other_layer = oci_test_layer(true);
    let missing = oci_descriptor("application/vnd.oci.image.manifest.v1+json", b"gone");
    let with_digest = |digest: &str| {
        let mut descriptor = image.clone();
        descriptor["digest"] = serde_json::json!(digest);
        oci_index_body(&[descriptor])
    };
    let gone = oci_index_body(&[missing]);
    let md5 = with_digest("md5:0123456789abcdef0123456789abcdef");
    let escape = with_digest("sha256:../x");
    let upper = with_digest(
        &oci_digest(&fixture.manifest)
            .to_uppercase()
            .replace("SHA256", "sha256"),
    );
    let cases: Vec<(&str, LayoutFiles<'_>, &str)> = vec![
        (
            "missing manifest",
            vec![("index.json", gone.as_slice())],
            "is missing its blob 'sha256:",
        ),
        (
            "manifest mismatch",
            vec![(manifest_blob.as_str(), &b"{}"[..])],
            "does not match its digest",
        ),
        (
            "config mismatch",
            vec![(config_blob.as_str(), other_config.as_slice())],
            "does not match its digest",
        ),
        (
            "layer mismatch",
            vec![(layer_blob.as_str(), other_layer.as_slice())],
            "does not match its digest",
        ),
        (
            "md5",
            vec![("index.json", md5.as_slice())],
            "not a sha256 digest",
        ),
        (
            "escape",
            vec![("index.json", escape.as_slice())],
            "not a sha256 digest",
        ),
        (
            "uppercase",
            vec![("index.json", upper.as_slice())],
            "not a sha256 digest",
        ),
    ];
    oci_assert_layouts_rejected(&archive, &layers, cases);
}

#[test]
fn oci_archive_image_id_rejects_unsupported_index_shapes() {
    let scratch = scratch_dir();
    let archive = scratch.path().join("image.tar");
    let layers = [oci_test_layer(false)];
    let fixture = oci_index_fixture(&layers, "amd64", false);
    let image = oci_descriptor(
        "application/vnd.oci.image.manifest.v1+json",
        &fixture.manifest,
    );
    let other = oci_descriptor("application/vnd.oci.image.manifest.v1+json", b"other");
    let two = oci_index_body(&[image.clone(), other]);
    let mut foreign = image.clone();
    foreign["mediaType"] = serde_json::json!("application/vnd.example.manifest+json");
    let foreign_index = oci_index_body(&[foreign]);
    let manifest_with = |descriptors: &[serde_json::Value]| {
        let manifest = oci_manifest_body(&fixture.config, descriptors);
        let index = oci_index_body(&[oci_descriptor(
            "application/vnd.oci.image.manifest.v1+json",
            &manifest,
        )]);
        (oci_blob(&manifest), manifest, index)
    };
    let mut nondistributable = oci_layer_descriptor(&layers[0]);
    nondistributable["mediaType"] =
        serde_json::json!("application/vnd.oci.image.layer.nondistributable.v1.tar+gzip");
    let nondistributable_manifest = manifest_with(&[nondistributable]);
    let empty = manifest_with(&[]);
    let mut deep_members: Vec<(String, Vec<u8>)> = Vec::new();
    let mut top = image;
    for _ in 0..=OCI_INDEX_DEPTH {
        let body = oci_index_body(&[top]);
        top = oci_descriptor("application/vnd.oci.image.index.v1+json", &body);
        deep_members.push((oci_blob(&body), body));
    }
    deep_members.push(("index.json".to_owned(), oci_index_body(&[top])));
    let deep: Vec<(&str, &[u8])> = deep_members
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_slice()))
        .collect();
    let cases: Vec<(&str, LayoutFiles<'_>, &str)> = vec![
        (
            "two images",
            vec![("index.json", two.as_slice())],
            "2 images",
        ),
        (
            "malformed",
            vec![("index.json", &b"{not json"[..])],
            "malformed index.json",
        ),
        (
            "no manifests",
            vec![("index.json", &b"{}"[..])],
            "malformed index.json",
        ),
        (
            "nondistributable",
            vec![
                ("index.json", nondistributable_manifest.2.as_slice()),
                (
                    nondistributable_manifest.0.as_str(),
                    nondistributable_manifest.1.as_slice(),
                ),
            ],
            "unsupported layer media type",
        ),
        (
            "empty layers",
            vec![
                ("index.json", empty.2.as_slice()),
                (empty.0.as_str(), empty.1.as_slice()),
            ],
            "malformed image manifest: missing layers",
        ),
        ("too deep", deep, "deeper than 8 levels"),
        (
            "foreign manifest",
            vec![("index.json", foreign_index.as_slice())],
            "unsupported manifest media type 'application/vnd.example.manifest+json'",
        ),
    ];
    oci_assert_layouts_rejected(&archive, &layers, cases);
}

#[test]
fn oci_archive_image_id_accepts_tagged_and_nested_indexes() {
    let scratch = scratch_dir();
    let archive = scratch.path().join("image.tar");
    let layers = [oci_test_layer(false)];
    let fixture = oci_index_fixture(&layers, "amd64", false);
    let image = oci_descriptor(
        "application/vnd.oci.image.manifest.v1+json",
        &fixture.manifest,
    );
    drop(oci_index_tar(&archive, &layers, "amd64", false, &[], &[]));
    assert_eq!(
        oci_declared_image_id(&archive, "linux/amd64").expect("valid"),
        oci_digest(&fixture.config)
    );
    let mut tagged = Vec::new();
    for tag in ["one", "two"] {
        let mut descriptor = image.clone();
        descriptor["annotations"] = serde_json::json!({"org.opencontainers.image.ref.name": tag});
        tagged.push(descriptor);
    }
    let tagged_index = oci_index_body(&tagged);
    let nested_body = oci_index_body(&[image.clone(), image]);
    let nested_blob = oci_blob(&nested_body);
    let nested_index = oci_index_body(&[oci_descriptor(
        "application/vnd.oci.image.index.v1+json",
        &nested_body,
    )]);
    let positives: Vec<(&str, LayoutFiles<'_>)> = vec![
        ("two tags", vec![("index.json", tagged_index.as_slice())]),
        (
            "nested twice",
            vec![
                ("index.json", nested_index.as_slice()),
                (nested_blob.as_str(), nested_body.as_slice()),
            ],
        ),
    ];
    for (case, extra) in positives {
        drop(oci_index_tar(
            &archive,
            &layers,
            "amd64",
            false,
            &extra,
            &[],
        ));
        assert_eq!(
            oci_declared_image_id(&archive, "linux/amd64").expect(case),
            oci_digest(&fixture.config),
            "{case}"
        );
    }
}
