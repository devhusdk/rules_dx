use super::*;
use crate::archive::{GZIP_MAGIC, ZSTD_MAGIC, archive_image, tar_archive};
use crate::github::github_release_command;
use crate::test_support::*;
use alloc::collections::BTreeMap;
use core::slice;
use crate::http;
use crate::signing;
use dx_archive::Limits;
use dx_archive::TarWriter;
use dx_archive_testing::RawTar;
use flate2::read::MultiGzDecoder;
use ruzstd::encoding;
use ruzstd::encoding::CompressionLevel;
use std::env;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::Path;
use std::path::PathBuf;
use std::process;

const FAKE_SECRET: &str = "s3cret-token-value";

type LayoutFiles<'file> = Vec<(&'file str, &'file [u8])>;

struct OciIndexFixture {
    config: Vec<u8>,
    manifest: Vec<u8>,
    members: Vec<(String, Vec<u8>)>,
}

#[cfg(unix)]
struct SignedPush {
    code: i32,
    digest: String,
    docker_config: String,
    log: String,
    outdir: PathBuf,
    sbom: PathBuf,
}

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
    assert_eq!(parsed["schemaVersion"], 2_i32);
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

fn oci_tar(path: &Path, files: &[(&str, &[u8])], links: &[(&str, &str)]) {
    let mut tar = RawTar::new();
    for &(name, body) in files {
        tar.add_file(name, body).expect("append");
    }
    for &(name, target) in links {
        tar.add_symlink(name, target).expect("append link");
    }
    fs::write(path, tar.finish().expect("tar")).expect("write archive");
}

fn oci_save(
    dir: &Path,
    name: &str,
    layers: &[Vec<u8>],
    platform: &str,
) -> (PathBuf, String) {
    let mut paths = Vec::new();
    for (index, bytes) in layers.iter().enumerate() {
        let path = dir.join(format!("{name}-layer-{index}"));
        fs::write(&path, bytes).expect("write layer");
        paths.push(path);
    }
    let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    let archive = dir.join(name);
    let id = archive_image(&refs, platform, &["/app/hello"], &archive).expect("archive image");
    if Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gz"))
    {
        let tar = fs::read(&archive).expect("read archive");
        fs::write(&archive, dx_archive::gzip(&tar).expect("gzip")).expect("write gz");
    }
    (archive, id)
}

fn oci_config(architecture: &str, diff_ids: &[&[u8]]) -> Vec<u8> {
    let ids: Vec<String> = diff_ids
        .iter()
        .map(|tar| format!("sha256:{}", dx_digest::sha256_hex(tar)))
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "architecture": architecture,
        "config": {"Entrypoint": ["/app/hello"], "Env": ["PATH=/usr/bin", "DEMO=1"]},
        "os": "linux",
        "rootfs": {"diff_ids": ids, "type": "layers"},
    }))
    .expect("config")
}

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

fn oci_digest(bytes: &[u8]) -> String {
    format!("sha256:{}", dx_digest::sha256_hex(bytes))
}

fn oci_blob(bytes: &[u8]) -> String {
    format!("blobs/sha256/{}", dx_digest::sha256_hex(bytes))
}

fn oci_descriptor(media_type: &str, body: &[u8]) -> serde_json::Value {
    serde_json::json!({
        "digest": oci_digest(body),
        "mediaType": media_type,
        "size": body.len(),
    })
}

fn oci_index_body(manifests: &[serde_json::Value]) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "manifests": manifests,
        "mediaType": "application/vnd.oci.image.index.v1+json",
        "schemaVersion": 2,
    }))
    .expect("index")
}

fn oci_manifest_body(config: &[u8], layers: &[serde_json::Value]) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "config": oci_descriptor("application/vnd.oci.image.config.v1+json", config),
        "layers": layers,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "schemaVersion": 2,
    }))
    .expect("manifest")
}

fn oci_layer_descriptor(layer: &[u8]) -> serde_json::Value {
    let media_type = if layer.starts_with(&GZIP_MAGIC) {
        "application/vnd.oci.image.layer.v1.tar+gzip"
    } else {
        "application/vnd.oci.image.layer.v1.tar"
    };
    oci_descriptor(media_type, layer)
}

fn oci_index_fixture(layers: &[Vec<u8>], architecture: &str, nest: bool) -> OciIndexFixture {
    let uncompressed: Vec<Vec<u8>> = layers
        .iter()
        .map(|layer| {
            if layer.starts_with(&GZIP_MAGIC) {
                let mut tar = Vec::new();
                let _read = MultiGzDecoder::new(layer.as_slice())
                    .read_to_end(&mut tar)
                    .expect("gunzip");
                tar
            } else {
                layer.clone()
            }
        })
        .collect();
    let diff_ids: Vec<&[u8]> = uncompressed.iter().map(Vec::as_slice).collect();
    let config = oci_config(architecture, &diff_ids);
    let descriptors: Vec<serde_json::Value> = layers
        .iter()
        .map(|layer| oci_layer_descriptor(layer))
        .collect();
    let manifest = oci_manifest_body(&config, &descriptors);
    let mut image = oci_descriptor("application/vnd.oci.image.manifest.v1+json", &manifest);
    image["platform"] = serde_json::json!({"architecture": architecture, "os": "linux"});
    let mut members = vec![
        (
            "oci-layout".to_owned(),
            b"{\"imageLayoutVersion\":\"1.0.0\"}".to_vec(),
        ),
        (oci_blob(&manifest), manifest.clone()),
        (oci_blob(&config), config.clone()),
    ];
    for layer in layers {
        members.push((oci_blob(layer), layer.clone()));
    }
    let top = if nest {
        let statement = b"{\"_type\":\"https://in-toto.io/Statement/v0.1\"}".to_vec();
        let attestation = oci_manifest_body(
            b"{}",
            &[oci_descriptor("application/vnd.in-toto+json", &statement)],
        );
        let mut skipped =
            oci_descriptor("application/vnd.oci.image.manifest.v1+json", &attestation);
        skipped["annotations"] = serde_json::json!({
            "vnd.docker.reference.digest": oci_digest(&manifest),
            "vnd.docker.reference.type": "attestation-manifest",
        });
        let inner = oci_index_body(&[image, skipped]);
        members.push((oci_blob(&attestation), attestation));
        members.push((oci_blob(&statement), statement));
        members.push((oci_blob(&inner), inner.clone()));
        oci_descriptor("application/vnd.oci.image.index.v1+json", &inner)
    } else {
        image
    };
    members.push(("index.json".to_owned(), oci_index_body(&[top])));
    OciIndexFixture {
        config,
        manifest,
        members,
    }
}

fn oci_index_members(
    fixture: &OciIndexFixture,
    extra: &[(&str, &[u8])],
    links: &[(&str, &str)],
) -> Vec<(String, Vec<u8>)> {
    let mut members: Vec<(String, Vec<u8>)> = fixture
        .members
        .iter()
        .filter(|member| {
            !extra.iter().any(|item| item.0 == member.0)
                && !links.iter().any(|link| link.0 == member.0)
        })
        .cloned()
        .collect();
    members.extend(
        extra
            .iter()
            .map(|pair| (pair.0.to_owned(), pair.1.to_vec())),
    );
    members
}

fn oci_index_tar(
    path: &Path,
    layers: &[Vec<u8>],
    architecture: &str,
    nest: bool,
    extra: &[(&str, &[u8])],
    links: &[(&str, &str)],
) -> OciIndexFixture {
    let fixture = oci_index_fixture(layers, architecture, nest);
    let members = oci_index_members(&fixture, extra, links);
    let files: Vec<(&str, &[u8])> = members
        .iter()
        .map(|pair| (pair.0.as_str(), pair.1.as_slice()))
        .collect();
    oci_tar(path, &files, links);
    if path.to_string_lossy().ends_with(".gz") {
        let tar = fs::read(path).expect("read archive");
        fs::write(path, dx_archive::gzip(&tar).expect("gzip")).expect("write gz");
    }
    fixture
}

fn oci_write_dir(dir: &Path, members: &[(String, Vec<u8>)], links: &[(&str, &str)]) {
    if dir.exists() {
        fs::remove_dir_all(dir).expect("clear dir");
    }
    fs::create_dir_all(dir).expect("dir");
    for member in members {
        let path = dir.join(&member.0);
        fs::create_dir_all(path.parent().expect("parent")).expect("parents");
        fs::write(path, &member.1).expect("write member");
    }
    for &(name, target) in links {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("parents");
        #[cfg(unix)]
        symlink(target, path).expect("symlink");
        #[cfg(not(unix))]
        fs::copy(
            dir.join(name).parent().expect("parent").join(target),
            dir.join(name),
        )
        .expect("copy link target");
    }
}

fn oci_index_dir(
    dir: &Path,
    layers: &[Vec<u8>],
    architecture: &str,
    nest: bool,
    extra: &[(&str, &[u8])],
    links: &[(&str, &str)],
) -> OciIndexFixture {
    let fixture = oci_index_fixture(layers, architecture, nest);
    oci_write_dir(dir, &oci_index_members(&fixture, extra, links), links);
    fixture
}

#[test]
fn oci_archive_image_id_reads_oci_layout_directories() {
    let scratch = scratch_dir();
    let layers = [oci_test_layer(false), oci_test_layer(true)];
    for (name, nest) in [("flat", false), ("nested", true)] {
        let dir = scratch.path().join(name);
        let fixture = oci_index_dir(&dir, &layers, "amd64", nest, &[], &[]);
        let tar = scratch.path().join(format!("{name}.tar"));
        drop(
            oci_index_tar(&tar, &layers, "amd64", nest, &[], &[])
        );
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
    drop(
        oci_index_dir(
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
        )
    );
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
    drop(
        oci_index_dir(
            &docker_dir,
            &layers,
            "amd64",
            true,
            &[
                ("manifest.json", &docker_manifest),
                ("index.json", b"{not json"),
            ],
            &[],
        )
    );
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
        drop(
            oci_index_dir(&dir, &layers, "amd64", false, &extra, &[])
        );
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
fn oci_layout_reads_oci_layout_directories() {
    let scratch = scratch_dir();
    let layers = [oci_test_layer(false), oci_test_layer(true)];
    let tar = scratch.path().join("index.tar");
    drop(
        oci_index_tar(&tar, &layers, "amd64", true, &[], &[])
    );
    let dir = scratch.path().join("index");
    drop(
        oci_index_dir(&dir, &layers, "amd64", true, &[], &[])
    );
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
    drop(
        oci_index_dir(&arm, &layers, "arm64", false, &[], &[])
    );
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
    drop(
        oci_index_tar(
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
        )
    );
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
        drop(
            oci_index_tar(&docker_archive, &layers, "amd64", true, &extra, &[])
        );
        assert_eq!(
            oci_declared_image_id(&docker_archive, "linux/amd64").expect(name),
            oci_digest(&docker_fixture.config),
            "{name}"
        );
    }
}

fn oci_raw_tar(path: &Path, dirs: &[&str], files: &[(String, Vec<u8>)]) {
    let mut tar = RawTar::new();
    for dir in dirs {
        tar.add_dir(dir).expect("append dir");
    }
    for pair in files {
        tar.add_file(&pair.0, &pair.1).expect("append");
    }
    fs::write(path, tar.finish().expect("tar")).expect("write archive");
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
                (nondistributable_manifest.0.as_str(), nondistributable_manifest.1.as_slice()),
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
    let nested_body = oci_index_body(&[image.clone(), image.clone()]);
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
        drop(
            oci_index_tar(&archive, &layers, "amd64", false, &extra, &[])
        );
        assert_eq!(
            oci_declared_image_id(&archive, "linux/amd64").expect(case),
            oci_digest(&fixture.config),
            "{case}"
        );
    }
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
    drop(
        oci_index_tar(&arm, &layers, "arm64", false, &[], &[])
    );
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

fn oci_layout_json(layout: &Path) -> (serde_json::Value, serde_json::Value) {
    let blobs = layout.join("blobs").join("sha256");
    let read = |digest: &str| {
        let body = fs::read_to_string(
            blobs.join(digest.get(7..).expect("string slice within bounds")),
        )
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
        let (image, _) = oci_save(
            scratch.path(),
            name,
            slice::from_ref(bytes),
            "linux/amd64",
        );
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
    let mid = flipped.len().div_euclid(2);
    flipped[mid] ^= 0xff;
    for (name, bytes) in [
        ("outer_truncated", outer[..outer.len().div_euclid(2)].to_vec()),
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

#[test]
fn oci_paths_reject_invalid_zstd() {
    let scratch = scratch_dir();
    let mut zstd = ZSTD_MAGIC.to_vec();
    zstd.extend_from_slice(b"not a real zstd frame");
    let tar = oci_test_layer(false);
    let config = oci_config("amd64", &[&tar]);
    let layer = scratch.path().join("zstd_layer.tar");
    oci_tar(
        &layer,
        &[
            (
                "manifest.json",
                b"[{\"Config\":\"c.json\",\"Layers\":[\"l/layer.tar\"]}]",
            ),
            ("c.json", &config),
            ("l/layer.tar", &zstd),
        ],
        &[],
    );
    let (valid, _) = oci_save(
        scratch.path(),
        "valid.tar",
        slice::from_ref(&tar),
        "linux/amd64",
    );
    let mut outer = ZSTD_MAGIC.to_vec();
    outer.extend_from_slice(&fs::read(&valid).expect("read valid"));
    let archive = scratch.path().join("zstd_image.tar");
    fs::write(&archive, outer).expect("write image");
    for (name, image, want) in [
        ("layer", layer, "is not valid zstd"),
        (
            "archive",
            archive,
            "unsupported image archive compression zstd",
        ),
    ] {
        let outdir = scratch.path().join(name);
        fs::create_dir_all(&outdir).expect("outdir");
        let error = oci_build_layout(
            &image,
            &outdir,
            "registry.invalid",
            "demo/app",
            "1.0.0",
            "linux/amd64",
        )
        .expect_err(name);
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{name}");
        let message = error.to_string();
        assert!(message.contains(want), "{name}: {message}");
        assert!(
            !message.contains("diff_ids do not match"),
            "{name}: {message}"
        );
        let id_error = oci_declared_image_id(&image, "linux/amd64")
            .expect_err(name)
            .to_string();
        assert!(id_error.contains(want), "{name}: {id_error}");
        assert!(
            fs::read_dir(&outdir).expect("outdir").next().is_none(),
            "{name}"
        );
    }
}

fn zstd_frame(data: &[u8]) -> Vec<u8> {
    encoding::compress_to_vec(data, CompressionLevel::Fastest)
}

fn le_bytes(value: u32) -> [u8; 4] {
    let mut out = [0_u8; 4];
    for (index, slot) in out.iter_mut().enumerate() {
        let shift = u32::try_from(index).expect("index").saturating_mul(8);
        *slot = u8::try_from(value.checked_shr(shift).unwrap_or(0) & 0xff).expect("byte");
    }
    out
}

fn skippable_frame(length: u32, body: &[u8]) -> Vec<u8> {
    let mut frame = vec![0x50, 0x2A, 0x4D, 0x18];
    frame.extend_from_slice(&le_bytes(length));
    frame.extend_from_slice(body);
    frame
}

#[test]
fn oci_read_layer_hashes_every_zstd_frame() {
    let (first, second) = (b"first frame data".to_vec(), b"second frame data".to_vec());
    let joined = [first.as_slice(), second.as_slice()].concat();
    let want = format!("sha256:{}", dx_digest::sha256_hex(&joined));
    let plain = [zstd_frame(&first), zstd_frame(&second)].concat();
    let skipped = [
        zstd_frame(&first),
        skippable_frame(4, b"junk"),
        zstd_frame(&second),
    ]
    .concat();
    for (name, blob) in [("plain", plain), ("skippable", skipped)] {
        let layer = oci_read_layer(blob.as_slice(), name, None).expect(name);
        assert_eq!(layer.diff_id, want, "{name}");
    }
}

#[test]
fn oci_read_layer_rejects_bad_zstd_tails() {
    let good = zstd_frame(b"frame");
    let mut garbage = good.clone();
    garbage.extend_from_slice(b"trailing garbage");
    let mut short = good;
    short.extend_from_slice(&skippable_frame(8, b"abc"));
    for (name, blob) in [("garbage", garbage), ("short", short)] {
        let error = oci_read_layer(blob.as_slice(), name, None).expect_err(name);
        assert!(error.to_string().contains("is not valid zstd"), "{error}");
    }
}

#[test]
fn oci_paths_accept_multi_frame_zstd_layer() {
    let scratch = scratch_dir();
    let tar = oci_test_layer(false);
    let (head, tail) = tar.split_at(tar.len().div_euclid(2));
    let zstd = [zstd_frame(head), zstd_frame(tail)].concat();
    let config = oci_config("amd64", &[&tar]);
    let image = scratch.path().join("multi_frame.tar");
    oci_tar(
        &image,
        &[
            (
                "manifest.json",
                b"[{\"Config\":\"c.json\",\"Layers\":[\"l/layer.tar\"]}]",
            ),
            ("c.json", &config),
            ("l/layer.tar", &zstd),
        ],
        &[],
    );
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    drop(
        oci_build_layout(
            &image,
            &outdir,
            "registry.invalid",
            "demo/app",
            "1.0.0",
            "linux/amd64",
        )
        .expect("multi-frame layer")
    );
}

#[test]
fn archive_image_hashes_every_zstd_frame() {
    let scratch = scratch_dir();
    let tar = oci_test_layer(false);
    let (head, tail) = tar.split_at(tar.len().div_euclid(2));
    let layer = scratch.path().join("multi.tar.zst");
    fs::write(&layer, [zstd_frame(head), zstd_frame(tail)].concat()).expect("layer");
    let out = scratch.path().join("out.tar");
    drop(
        archive_image(&[layer.as_path()], "linux/amd64", &[], &out).expect("archive")
    );
    let archive = oci_read_archive(&out, None, None).expect("read");
    let config: serde_json::Value = serde_json::from_slice(&archive.config).expect("config");
    assert_eq!(
        config["rootfs"]["diff_ids"][0],
        format!("sha256:{}", dx_digest::sha256_hex(&tar)).as_str()
    );
}

#[test]
fn oci_paths_accept_zstd_layer() {
    let scratch = scratch_dir();
    let tar = oci_test_layer(false);
    let zstd = encoding::compress_to_vec(
        tar.as_slice(),
        CompressionLevel::Fastest,
    );
    let config = oci_config("amd64", &[&tar]);
    let image = scratch.path().join("zstd_layer.tar");
    oci_tar(
        &image,
        &[
            (
                "manifest.json",
                b"[{\"Config\":\"c.json\",\"Layers\":[\"l/layer.tar\"]}]",
            ),
            ("c.json", &config),
            ("l/layer.tar", &zstd),
        ],
        &[],
    );
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    let layout = oci_build_layout(
        &image,
        &outdir,
        "registry.invalid",
        "demo/app",
        "1.0.0",
        "linux/amd64",
    )
    .expect("zstd layer");
    let (manifest, _) = oci_layout_json(&layout);
    assert_eq!(manifest["layers"][0]["digest"], oci_digest(&zstd).as_str());
    assert_eq!(
        fs::read(
            layout
                .join("blobs/sha256")
                .join(dx_digest::sha256_hex(&zstd))
        )
        .expect("zstd blob"),
        zstd
    );
}

fn elf_header(machine: u16) -> Vec<u8> {
    let mut header = vec![0_u8; 64];
    header[..4].copy_from_slice(b"\x7fELF");
    header[4] = 2;
    header[5] = 1;
    header[6] = 1;
    header[16..18].copy_from_slice(&le_bytes(2)[..2]);
    header[18..20].copy_from_slice(&le_bytes(u32::from(machine))[..2]);
    header
}

#[test]
fn oci_layout_platform_matches_the_artifact_bytes() {
    let scratch = scratch_dir();
    for (platform, machine, architecture) in [
        ("linux/amd64", 0x3eu16, "amd64"),
        ("linux/arm64", 0xb7u16, "arm64"),
    ] {
        let elf = elf_header(machine);
        let tar = tar_archive([("app", elf.as_slice(), 0o755)].into_iter()).expect("tar");
        let name = format!("{architecture}.tar");
        let (image, _) = oci_save(scratch.path(), &name, &[tar], platform);
        let outdir = scratch.path().join(architecture);
        fs::create_dir_all(&outdir).expect("outdir");
        let layout = oci_build_layout(
            &image,
            &outdir,
            "registry.invalid",
            "demo/app",
            "1.0.0",
            platform,
        )
        .expect("layout");
        let (manifest, config) = oci_layout_json(&layout);
        let blob = manifest["layers"][0]["digest"].as_str().expect("digest");
        let stored = fs::read(
            layout
                .join("blobs")
                .join("sha256")
                .join(blob.get(7..).expect("string slice within bounds")),
        )
        .expect("layer blob");
        let mut first = None;
        dx_archive::visit_tar(
            stored.as_slice(),
            Limits::default(),
            |_, _, body| {
                if first.is_none() {
                    let mut bytes = Vec::new();
                    let _read = body.read_to_end(&mut bytes)?;
                    first = Some(bytes);
                }
                Ok(())
            },
        )
        .expect("entries");
        let bytes = first.expect("entry");
        let observed = match u16::from(bytes[19])
            .saturating_mul(256)
            .saturating_add(u16::from(bytes[18]))
        {
            0x3e => "amd64",
            0xb7 => "arm64",
            other => panic!("unexpected e_machine {other:#x}"),
        };
        assert_eq!(config["architecture"], observed, "{platform}");
        assert_eq!(config["architecture"], architecture, "{platform}");
        assert_eq!(config["os"], "linux", "{platform}");
    }
    let (arm, _) = oci_save(
        scratch.path(),
        "mismatch.tar",
        &[oci_test_layer(false)],
        "linux/arm64",
    );
    let outdir = scratch.path().join("mismatch");
    fs::create_dir_all(&outdir).expect("outdir");
    let error = oci_build_layout(
        &arm,
        &outdir,
        "registry.invalid",
        "demo/app",
        "1.0.0",
        "linux/amd64",
    )
    .expect_err("arm64 config staged as amd64");
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert!(error.to_string().contains("linux/arm64"), "{error}");
    assert!(fs::read_dir(&outdir).expect("outdir").next().is_none());
}

#[test]
fn oci_layout_rejects_missing_and_unsupported_platforms() {
    let scratch = scratch_dir();
    let (image, _) = oci_save(
        scratch.path(),
        "oci_demo.tar",
        &[oci_test_layer(false)],
        "linux/amd64",
    );
    let outdir = scratch.path().join("out");
    fs::create_dir_all(&outdir).expect("outdir");
    for platform in [
        "",
        "windows/amd64",
        "linux/riscv64",
        "amd64",
        "linux/arm64/v8",
    ] {
        let error = oci_build_layout(
            &image,
            &outdir,
            "registry.invalid",
            "demo/app",
            "1.0.0",
            platform,
        )
        .expect_err("unsupported platform");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{platform}");
        assert!(error.to_string().contains("platform"), "{platform}");
    }
    assert!(fs::read_dir(&outdir).expect("outdir").next().is_none());
}

#[test]
fn oci_layout_media_type_follows_the_layer_bytes() {
    let scratch = scratch_dir();
    for name in ["oci_demo.tar", "oci_demo.tar.gz"] {
        let (image, _) = oci_save(
            scratch.path(),
            name,
            &[oci_test_layer(false), oci_test_layer(true)],
            "linux/amd64",
        );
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
        let (manifest, _) = oci_layout_json(&layout);
        assert_eq!(
            manifest["layers"][0]["mediaType"], "application/vnd.oci.image.layer.v1.tar",
            "{name}"
        );
        assert_eq!(
            manifest["layers"][1]["mediaType"], "application/vnd.oci.image.layer.v1.tar+gzip",
            "{name}"
        );
    }
}

#[test]
fn oci_layout_keeps_every_docker_save_layer_and_the_config() {
    let scratch = scratch_dir();
    let plain =
        tar_archive([("etc/demo.conf", b"demo=1\n".as_slice(), 0o644)].into_iter()).expect("tar");
    let gz_tar =
        tar_archive([("app/hello", b"hello\n".as_slice(), 0o755)].into_iter()).expect("tar");
    let gz = dx_archive::gzip(&gz_tar).expect("gzip");
    let config = oci_config("amd64", &[&plain, &gz_tar]);
    let config_hex = dx_digest::sha256_hex(&config);
    let plain_hex = dx_digest::sha256_hex(&plain);
    let gz_hex = dx_digest::sha256_hex(&gz);
    let docker_manifest = format!(
        "[{{\"Config\":\"blobs/sha256/{config_hex}\",\"RepoTags\":[\"demo:1\"],\"Layers\":[\"blobs/sha256/{plain_hex}\",\"blobs/sha256/{gz_hex}\"]}}]"
    );
    let image = scratch.path().join("image.tar");
    let config_name = format!("blobs/sha256/{config_hex}");
    let plain_name = format!("blobs/sha256/{plain_hex}");
    let gz_name = format!("blobs/sha256/{gz_hex}");
    oci_tar(
        &image,
        &[
            (gz_name.as_str(), &gz),
            ("manifest.json", docker_manifest.as_bytes()),
            (config_name.as_str(), &config),
            (plain_name.as_str(), &plain),
        ],
        &[],
    );
    let outdir = scratch.path().join("out");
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
    let blobs = layout.join("blobs").join("sha256");
    let (manifest, parsed_config) = oci_layout_json(&layout);
    let config_digest = manifest["config"]["digest"]
        .as_str()
        .expect("config digest");
    assert_eq!(config_digest, format!("sha256:{config_hex}"));
    assert_eq!(
        oci_declared_image_id(&image, "linux/amd64").expect("id"),
        config_digest
    );
    assert_eq!(manifest["config"]["size"], config.len());
    assert_eq!(
        fs::read(blobs.join(&config_hex)).expect("config blob"),
        config
    );
    assert_eq!(
        parsed_config["config"]["Env"],
        serde_json::json!(["PATH=/usr/bin", "DEMO=1"])
    );
    assert_eq!(
        parsed_config["config"]["Entrypoint"],
        serde_json::json!(["/app/hello"])
    );
    let layers = manifest["layers"].as_array().expect("layers");
    assert_eq!(layers.len(), 2);
    for (layer, (hex, bytes)) in layers.iter().zip([(&plain_hex, &plain), (&gz_hex, &gz)]) {
        assert_eq!(layer["digest"], format!("sha256:{hex}"));
        assert_eq!(layer["size"], bytes.len());
        assert_eq!(fs::read(blobs.join(hex)).expect("layer blob"), *bytes);
    }
    let mut stored: Vec<String> = fs::read_dir(&blobs)
        .expect("blobs")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    stored.sort();
    assert_eq!(stored.len(), 4, "{stored:?}");
}

fn fake_live_push(fake: &FakeRegistry, image: &Path, outdir: &Path, platform: &str) -> i32 {
    let target = registry::RegistryRef {
        endpoint: registry::Endpoint::for_test(&fake.origin),
        name: "demo/app".to_owned(),
    };
    oci_live_push_to(
        &http::test_client(),
        &target,
        image,
        outdir,
        &OciPush {
            registry: "registry.invalid",
            repository: "demo/app",
            tag: "1.2.3",
            platform,
            creds: registry::Credentials {
                user: "me",
                secret: FAKE_SECRET,
            },
            sign: None,
        },
    )
}

#[test]
fn oci_live_push_pushes_the_staged_layout_digest() {
    let scratch = scratch_dir();
    let (image, id) = oci_save(
        scratch.path(),
        "image.tar.gz",
        &[oci_test_layer(false), oci_test_layer(true)],
        "linux/amd64",
    );
    let dry = scratch.path().join("dry");
    fs::create_dir_all(&dry).expect("outdir");
    let layout = oci_build_layout(
        &image,
        &dry,
        "registry.invalid",
        "demo/app",
        "1.2.3",
        "linux/amd64",
    )
    .expect("layout");
    let (manifest, _) = oci_layout_json(&layout);
    assert_eq!(manifest["config"]["digest"].as_str(), Some(id.as_str()));
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(layout.join("index.json")).expect("index"))
            .expect("index json");
    let staged = index["manifests"][0]["digest"]
        .as_str()
        .expect("digest")
        .to_owned();
    let fake = FakeRegistry::start(FakeConfig {
        challenge: FakeChallenge::Bearer,
        ..FakeConfig::default()
    });
    let live = scratch.path().join("live");
    fs::create_dir_all(&live).expect("outdir");
    assert_eq!(fake_live_push(&fake, &image, &live, "linux/amd64"), 0_i32);
    let requests = fake.requests();
    let manifest_put = requests.last().expect("manifest");
    assert_eq!(manifest_put.path, "/v2/demo/app/manifests/1.2.3");
    assert_eq!(manifest_put.body_digest, staged);
    let blobs: Vec<&str> = requests
        .iter()
        .filter(|request| request.method == "PUT" && request.path.contains("/blobs/uploads/"))
        .map(|request| request.body_digest.as_str())
        .collect();
    assert!(blobs.contains(&id.as_str()), "{blobs:?}");
}

#[test]
fn oci_live_push_rejects_what_the_layout_rejects() {
    let scratch = scratch_dir();
    let layers = [oci_test_layer(false)];
    let (arm, _) = oci_save(scratch.path(), "arm.tar", &layers, "linux/arm64");
    let (tgz, _) = oci_save(scratch.path(), "image.tgz", &layers, "linux/amd64");
    let (amd, _) = oci_save(scratch.path(), "amd.tar", &layers, "linux/amd64");
    let cases = [
        ("arm64 image", &arm, "linux/amd64"),
        ("tgz suffix", &tgz, "linux/amd64"),
        ("s390x platform", &amd, "linux/s390x"),
    ];
    let fake = FakeRegistry::start(FakeConfig::default());
    for (name, image, platform) in cases {
        let outdir = scratch.path().join(name.replace(' ', "_"));
        fs::create_dir_all(&outdir).expect("outdir");
        let layout = oci_build_layout(
            image,
            &outdir,
            "registry.invalid",
            "demo/app",
            "1.2.3",
            platform,
        )
        .expect_err(name);
        assert_eq!(
            layout.kind(),
            io::ErrorKind::InvalidInput,
            "{name}: {layout}"
        );
        assert_eq!(
            fs::read_dir(&outdir).expect("read outdir").count(),
            0,
            "{name}"
        );
        let declared = oci_declared_image_id(image, platform)
            .expect_err(name)
            .to_string();
        if name == "arm64 image" {
            assert!(layout.to_string().contains("linux/arm64"), "{layout}");
            assert!(declared.contains("linux/arm64"), "{declared}");
        }
        assert_eq!(fake_live_push(&fake, image, &outdir, platform), 1_i32, "{name}");
        assert!(fake.requests().is_empty(), "{name}");
    }
    let outdir = scratch.path().join("arm_ok");
    fs::create_dir_all(&outdir).expect("outdir");
    assert_eq!(fake_live_push(&fake, &arm, &outdir, "linux/arm64"), 0_i32);
    assert!(!fake.requests().is_empty());
}

#[test]
fn oci_live_push_stops_before_manifest_on_blob_failure() {
    let scratch = scratch_dir();
    let (image, _) = oci_save(
        scratch.path(),
        "image.tar",
        &[oci_test_layer(false)],
        "linux/amd64",
    );
    let fake = FakeRegistry::start(FakeConfig {
        fail: vec![("PUT".to_owned(), "/blobs/uploads/".to_owned(), 500_u16)],
        ..FakeConfig::default()
    });
    assert_eq!(
        fake_live_push(&fake, &image, scratch.path(), "linux/amd64"),
        1_i32
    );
    let requests = fake.requests();
    assert!(requests.iter().any(|request| request.path.contains("/blobs/uploads/")));
    assert!(requests.iter().all(|request| !request.path.contains("/manifests/")));
}

#[test]
fn oci_live_push_output_has_no_credentials() {
    const CHILD: &str = "DX_OCI_LIVE_PUSH_CHILD";
    if env::var_os(CHILD).is_some() {
        let scratch = scratch_dir();
        let (image, _) = oci_save(
            scratch.path(),
            "image.tar",
            &[oci_test_layer(false)],
            "linux/amd64",
        );
        for (challenge, secret) in [
            (FakeChallenge::Bearer, FAKE_SECRET),
            (FakeChallenge::Bearer, "wrong"),
            (FakeChallenge::Basic, "wrong"),
        ] {
            let fake = FakeRegistry::start(FakeConfig {
                challenge,
                secret: secret.to_owned(),
                ..FakeConfig::default()
            });
            let code = fake_live_push(&fake, &image, scratch.path(), "linux/amd64");
            assert_eq!(code, i32::from(secret != FAKE_SECRET));
        }
        return;
    }
    let run = process::Command::new(env::current_exe().expect("test binary"))
        .args([
            "oci::tests::oci_live_push_output_has_no_credentials",
            "--exact",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .output()
        .expect("spawn child");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(run.status.success(), "{text}");
    assert!(text.contains("oci_deploy: pushed registry.invalid/demo/app:1.2.3@sha256:"));
    assert!(text.contains(registry::OCI_BAD_CREDENTIALS), "{text}");
    let basic = http::basic_auth("me", FAKE_SECRET);
    for secret in [
        FAKE_SECRET,
        FAKE_TOKEN,
        basic.as_str(),
        basic.get(6..).expect("string slice within bounds"),
    ] {
        assert!(!text.contains(secret), "{text}");
    }
}

fn oci_write_accepted_archives(dir: &Path, layer: &[u8], config: &[u8], twice: &[u8]) {
    let manifest_two = b"[{\"Config\":\"c.json\",\"Layers\":[\"a/layer.tar\",\"b/layer.tar\"]}]";
    let id_name = dx_digest::sha256_hex(config);
    let legacy_manifest =
        format!("[{{\"Config\":\"{id_name}.json\",\"Layers\":[\"{id_name}/layer.tar\"]}}]");
    let legacy_config = format!("{id_name}.json");
    let legacy_layer = format!("{id_name}/layer.tar");
    oci_tar(
        &dir.join("legacy.tar"),
        &[
            ("manifest.json", legacy_manifest.as_bytes()),
            (legacy_config.as_str(), config),
            (legacy_layer.as_str(), layer),
        ],
        &[],
    );
    let blob_manifest =
        format!("[{{\"Config\":\"blobs/sha256/{id_name}\",\"Layers\":[\"./a/layer.tar\"]}}]");
    let blob_config = format!("blobs/sha256/{id_name}");
    oci_tar(
        &dir.join("blobs.tar"),
        &[
            ("manifest.json", blob_manifest.as_bytes()),
            (blob_config.as_str(), config),
            ("a/layer.tar", layer),
        ],
        &[],
    );
    oci_tar(
        &dir.join("linked.tar"),
        &[
            ("manifest.json", manifest_two),
            ("c.json", twice),
            ("a/layer.tar", layer),
        ],
        &[("b/layer.tar", "../a/layer.tar")],
    );
}

#[test]
fn oci_paths_reject_rootfs_and_inconsistent_archives() {
    let scratch = scratch_dir();
    let layer = oci_test_layer(false);
    let other = tar_archive([("other", b"other\n".as_slice(), 0o644)].into_iter()).expect("tar");
    let config = oci_config("amd64", &[&layer]);
    let twice = oci_config("amd64", &[&layer, &layer]);
    let both = |name: &str| {
        let image = scratch.path().join(name);
        let outdir = scratch.path().join(name.replace('.', "_"));
        fs::create_dir_all(&outdir).expect("outdir");
        let id = oci_declared_image_id(&image, "linux/amd64");
        let layout = oci_build_layout(
            &image,
            &outdir,
            "registry.invalid",
            "demo/app",
            "1.0.0",
            "linux/amd64",
        );
        (id, layout, outdir)
    };
    let manifest_one = b"[{\"Config\":\"c.json\",\"Layers\":[\"a/layer.tar\"]}]";
    fs::write(scratch.path().join("rootfs.tar"), &layer).expect("rootfs");
    oci_tar(
        &scratch.path().join("missing.tar"),
        &[("manifest.json", manifest_one), ("c.json", &config)],
        &[],
    );
    oci_tar(
        &scratch.path().join("mismatch.tar"),
        &[
            ("manifest.json", manifest_one),
            ("c.json", &config),
            ("a/layer.tar", &other),
        ],
        &[],
    );
    oci_tar(
        &scratch.path().join("escape.tar"),
        &[("manifest.json", manifest_one), ("c.json", &config)],
        &[("a/layer.tar", "../../etc/passwd")],
    );
    for (name, want) in [
        ("rootfs.tar", "no manifest.json"),
        ("missing.tar", "missing its layer 'a/layer.tar'"),
        ("mismatch.tar", "diff_ids do not match"),
        ("escape.tar", "escapes the archive"),
    ] {
        let (id_result, layout_result, outdir) = both(name);
        let id_error = id_result.expect_err(name).to_string();
        assert!(id_error.contains(want), "{name}: {id_error}");
        let error = layout_result.expect_err(name);
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{name}");
        assert!(error.to_string().contains(want), "{name}: {error}");
        assert!(
            fs::read_dir(&outdir).expect("outdir").next().is_none(),
            "{name}"
        );
    }
    oci_write_accepted_archives(scratch.path(), &layer, &config, &twice);
    for (name, body) in [
        ("legacy.tar", &config),
        ("blobs.tar", &config),
        ("linked.tar", &twice),
    ] {
        let want = format!("sha256:{}", dx_digest::sha256_hex(body));
        let (id, layout, _) = both(name);
        assert_eq!(id.expect(name), want, "{name}");
        let (manifest, _) = oci_layout_json(&layout.expect(name));
        assert_eq!(manifest["config"]["digest"], want.as_str(), "{name}");
    }
}

#[test]
fn archive_image_writes_a_deterministic_docker_save_archive() {
    let scratch = scratch_dir();
    let plain = scratch.path().join("plain.tar");
    let gz = scratch.path().join("gz.tar.gz");
    fs::write(&plain, oci_test_layer(false)).expect("plain");
    fs::write(&gz, oci_test_layer(true)).expect("gz");
    let first = scratch.path().join("first.tar");
    let second = scratch.path().join("second.tar");
    let layers = [plain.as_path(), gz.as_path()];
    let id = archive_image(&layers, "linux/arm64", &["/app/hello"], &first).expect("first");
    let again = archive_image(&layers, "linux/arm64", &["/app/hello"], &second).expect("again");
    assert_eq!(id, again);
    assert_eq!(
        fs::read(&first).expect("first"),
        fs::read(&second).expect("second")
    );
    let archive = oci_read_archive(&first, None, None).expect("read");
    assert_eq!(archive.config_digest, id);
    let config: serde_json::Value = serde_json::from_slice(&archive.config).expect("config");
    assert_eq!(config["architecture"], "arm64");
    assert_eq!(config["os"], "linux");
    assert_eq!(config["created"], "1970-01-01T00:00:00Z");
    assert_eq!(
        config["config"]["Entrypoint"],
        serde_json::json!(["/app/hello"])
    );
    let tar_digest = format!("sha256:{}", dx_digest::sha256_hex(&oci_test_layer(false)));
    assert_eq!(
        config["rootfs"]["diff_ids"],
        serde_json::json!([tar_digest, tar_digest])
    );
    assert_eq!(archive.layers.len(), 2);
    assert_eq!(archive.layers[0].digest, tar_digest);
    assert_ne!(archive.layers[1].digest, tar_digest);
    let out = scratch.path().join("bad.tar");
    for (set, platform) in [
        (&[][..], "linux/amd64"),
        (&layers[..], "windows/amd64"),
        (&layers[..], ""),
    ] {
        let error = archive_image(set, platform, &[], &out).expect_err(platform);
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{platform}");
    }
    assert!(!out.exists());
    let good = scratch.path().join("good.tar.zst");
    let plain_bytes = fs::read(&plain).expect("plain");
    fs::write(
        &good,
        encoding::compress_to_vec(
            plain_bytes.as_slice(),
            CompressionLevel::Fastest,
        ),
    )
    .expect("good zst");
    drop(
        archive_image(&[good.as_path()], "linux/amd64", &[], &out).expect("valid zstd layer")
    );
    fs::remove_file(&out).expect("remove");
    let zst = scratch.path().join("zst.tar.zst");
    let mut zstd = ZSTD_MAGIC.to_vec();
    zstd.extend_from_slice(b"not a real zstd frame");
    fs::write(&zst, zstd).expect("zst");
    let error = archive_image(&[plain.as_path(), zst.as_path()], "linux/amd64", &[], &out)
        .expect_err("zstd");
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert!(error.to_string().contains("is not valid zstd"), "{error}");
    assert!(!out.exists());
}

#[test]
fn oci_sign_plan_lines_name_the_two_cosign_commands() {
    let reference = "ghcr.io/o/app@sha256:ab";
    let key = oci_sign_plan_lines(
        "auto",
        Some(&SignIdentity::Key),
        reference,
        Some("s.spdx.json"),
        "",
    )
    .join("\n");
    assert!(key.contains("COSIGN_KEY"), "{key}");
    let sign = key
        .lines()
        .find(|line| line.contains("cosign sign "))
        .expect("sign line");
    assert!(sign.ends_with(reference), "{sign}");
    let attest = key
        .lines()
        .find(|line| line.contains("cosign attest "))
        .expect("attest line");
    assert!(attest.contains("--predicate s.spdx.json"), "{attest}");
    assert!(attest.ends_with(reference), "{attest}");
    let none = oci_sign_plan_lines("auto", None, reference, None, "ghcr.io/o/sigs").join("\n");
    assert!(none.contains("cosign sign"), "{none}");
    assert!(!none.contains("cosign attest"), "{none}");
    assert!(none.contains("ghcr.io/o/sigs"), "{none}");
    let off = oci_sign_plan_lines("off", None, reference, None, "").join("\n");
    assert!(off.contains("sign: off"), "{off}");
    assert!(!off.contains("cosign"), "{off}");
}

#[cfg(unix)]
fn oci_signed_push(scratch: &Path, sign_exit: u8) -> SignedPush {
    let (image, _) = oci_save(
        scratch,
        "image.tar.gz",
        &[oci_test_layer(false)],
        "linux/amd64",
    );
    let log = scratch.join("cosign.log");
    let seen = scratch.join("docker_config.seen");
    let cosign = scratch.join("cosign");
    dx_testing::shell_script(
        &cosign,
        &format!(
            "if [ \"$1\" = version ]; then echo 'GitVersion:    v0.0.1'; exit 0; fi\n\
             test -n \"$(find \"$DOCKER_CONFIG/config.json\" -perm 600)\" || exit 3\n\
             test -n \"$(find \"$DOCKER_CONFIG\" -maxdepth 0 -perm 700)\" || exit 4\n\
             echo \"$DOCKER_CONFIG\" > '{}'\necho \"$*\" >> '{}'\n\
             if [ \"$1\" = sign ]; then exit {sign_exit}; fi\n",
            seen.display(),
            log.display()
        ),
    );
    let sha256 = dx_digest::sha256_file_hex(&cosign).expect("hash");
    let sbom = scratch.join("s.spdx.json");
    fs::write(&sbom, "{}").expect("sbom");
    let fake = FakeRegistry::start(FakeConfig::default());
    let target = registry::RegistryRef {
        endpoint: registry::Endpoint::for_test(&fake.origin),
        name: "demo/app".to_owned(),
    };
    let outdir = scratch.join("live");
    fs::create_dir_all(&outdir).expect("outdir");
    let cosign_path = cosign.to_string_lossy().into_owned();
    let code = oci_live_push_to(
        &http::test_client(),
        &target,
        &image,
        &outdir,
        &OciPush {
            registry: "registry.invalid",
            repository: "demo/app",
            tag: "1.2.3",
            platform: "linux/amd64",
            creds: registry::Credentials {
                user: "me",
                secret: FAKE_SECRET,
            },
            sign: Some(OciSign {
                pin: CosignPin {
                    path: &cosign_path,
                    version: "v0.0.1",
                    sha256: &sha256,
                },
                identity: &SignIdentity::Key,
                sbom: Some(&sbom),
            }),
        },
    );
    let digest = fake
        .requests()
        .last()
        .expect("manifest")
        .body_digest
        .clone();
    SignedPush {
        code,
        digest,
        docker_config: fs::read_to_string(&seen)
            .unwrap_or_default()
            .trim()
            .to_owned(),
        log: fs::read_to_string(&log).unwrap_or_default(),
        outdir,
        sbom,
    }
}

#[cfg(unix)]
fn assert_login_cleaned_up(push: &SignedPush) {
    assert!(!push.docker_config.is_empty(), "cosign ran with a login");
    let docker_config = Path::new(&push.docker_config);
    assert!(
        !docker_config.starts_with(&push.outdir),
        "{} is inside outdir",
        docker_config.display()
    );
    assert!(
        !docker_config.exists(),
        "{} was left behind",
        docker_config.display()
    );
    for entry in walk_files(&push.outdir) {
        let body = fs::read(&entry).expect("read outdir file");
        assert!(
            !String::from_utf8_lossy(&body).contains("\"auths\""),
            "{} holds a docker login",
            entry.display()
        );
    }
}

#[cfg(unix)]
fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            files.extend(walk_files(&path));
        } else {
            files.push(path);
        }
    }
    files
}

#[cfg(unix)]
#[test]
fn oci_live_push_signs_and_attests_the_pushed_digest() {
    let scratch = scratch_dir();
    let push = oci_signed_push(scratch.path(), 0_u8);
    assert_eq!(push.code, 0_i32);
    let reference = format!("registry.invalid/demo/app@{}", push.digest);
    let lines: Vec<&str> = push.log.lines().collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("sign "), "{lines:?}");
    assert!(lines[0].ends_with(&reference), "{lines:?}");
    assert!(lines[1].starts_with("attest "), "{lines:?}");
    assert!(
        lines[1].contains(&format!("--predicate {}", push.sbom.display())),
        "{lines:?}"
    );
    assert!(lines[1].ends_with(&reference), "{lines:?}");
    assert_login_cleaned_up(&push);
}

#[cfg(unix)]
#[test]
fn oci_live_push_removes_the_login_when_signing_fails() {
    let scratch = scratch_dir();
    let push = oci_signed_push(scratch.path(), 1_u8);
    assert_eq!(push.code, 1_i32);
    let reference = format!("registry.invalid/demo/app@{}", push.digest);
    let lines: Vec<&str> = push.log.lines().collect();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("sign "), "{lines:?}");
    assert!(lines[0].ends_with(&reference), "{lines:?}");
    assert_login_cleaned_up(&push);
}

#[cfg(unix)]
fn run_cosign(cosign: &Path, args: &[&str], home: &Path) -> Result<String, String> {
    let out = process::Command::new(cosign)
        .args(args)
        .env("COSIGN_PASSWORD", "")
        .env("DOCKER_CONFIG", home)
        .env("HOME", home)
        .output()
        .map_err(|error| format!("spawn cosign: {error}"))?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    if out.status.success() {
        Ok(text)
    } else {
        Err(format!("cosign {}: {text}", args.join(" ")))
    }
}

#[cfg(unix)]
fn verify_pushed_signatures(cosign: &Path, home: &Path, fake: &FakeRegistry, host: &str, public: &Path) {
    let digest = fake
        .requests()
        .into_iter()
        .find(|request| request.method == "PUT" && request.path.contains("/manifests/1.2.3"))
        .expect("tag push")
        .body_digest;
    let reference = format!("{host}/demo/app@{digest}");
    let public_key = public.to_str().expect("utf8");
    let verify = [
        "verify",
        "--key",
        public_key,
        "--insecure-ignore-tlog=true",
        &reference,
    ];
    drop(run_cosign(cosign, &verify, home).expect("cosign verify"));
    let attestation = [
        "verify-attestation",
        "--type",
        "spdxjson",
        "--key",
        public_key,
        "--insecure-ignore-tlog=true",
        &reference,
    ];
    drop(run_cosign(cosign, &attestation, home).expect("cosign verify-attestation"));
    let other = home.join("other");
    drop(
        run_cosign(
            cosign,
            &[
                "generate-key-pair",
                "--output-key-prefix",
                other.to_str().expect("utf8"),
            ],
            home,
        )
        .expect("generate-key-pair"),
    );
    let wrong_key = home.join("other.pub");
    let wrong = [
        "verify",
        "--key",
        wrong_key.to_str().expect("utf8"),
        "--insecure-ignore-tlog=true",
        &reference,
    ];
    drop(run_cosign(cosign, &wrong, home).expect_err("wrong key must not verify"));
}

#[cfg(unix)]
#[test]
fn oci_live_push_signature_and_attestation_verify_with_pinned_cosign() {
    if env_test_in_child(
        "oci::tests::oci_live_push_signature_and_attestation_verify_with_pinned_cosign",
    ) {
        return;
    }
    let scratch = scratch_dir();
    let dir = scratch.path();
    let cosign = dx_testing::env_file("DX_COSIGN_BIN");
    let home = dir.join("home");
    fs::create_dir_all(&home).expect("home");
    let prefix = dir.join("k");
    drop(
        run_cosign(
            &cosign,
            &[
                "generate-key-pair",
                "--output-key-prefix",
                prefix.to_str().expect("utf8"),
            ],
            &home,
        )
        .expect("generate-key-pair"),
    );
    let key = fs::read_to_string(dir.join("k.key")).expect("key");
    let public = dir.join("k.pub");
    let offline = dir.join("cosign-offline");
    let script = format!(
        "case \"$1\" in sign|attest) exec '{0}' \"$@\" --use-signing-config=false --tlog-upload=false ;; esac\nexec '{0}' \"$@\"\n",
        cosign.display()
    );
    with_env(&[], || dx_testing::shell_script(&offline, &script));
    let sha256 = dx_digest::sha256_file_hex(&offline).expect("hash");
    let version_text = run_cosign(&cosign, &["version"], &home).expect("version");
    let version = signing::cosign_git_version(&version_text)
        .expect("GitVersion")
        .to_owned();
    let (image, _) = oci_save(dir, "image.tar.gz", &[oci_test_layer(true)], "linux/amd64");
    let sbom = dir.join("s.spdx.json");
    fs::write(
        &sbom,
        r#"{"spdxVersion":"SPDX-2.3","dataLicense":"CC0-1.0","SPDXID":"SPDXRef-DOCUMENT","name":"demo","documentNamespace":"https://example.invalid/demo","creationInfo":{"created":"2026-01-01T00:00:00Z","creators":["Tool: dx"]},"packages":[]}"#,
    )
    .expect("sbom");
    let fake = FakeRegistry::start(FakeConfig::default());
    let host = fake.origin.trim_start_matches("http://").to_owned();
    let target = registry::RegistryRef {
        endpoint: registry::Endpoint::for_test(&fake.origin),
        name: "demo/app".to_owned(),
    };
    let live = dir.join("live");
    fs::create_dir_all(&live).expect("outdir");
    let offline_path = offline.to_string_lossy().into_owned();
    let home_text = home.to_string_lossy().into_owned();
    let code = with_env(
        &[
            ("COSIGN_KEY", Some(key.as_str())),
            ("COSIGN_PASSWORD", Some("")),
            ("HOME", Some(home_text.as_str())),
        ],
        || {
            oci_live_push_to(
                &http::test_client(),
                &target,
                &image,
                &live,
                &OciPush {
                    registry: &host,
                    repository: "demo/app",
                    tag: "1.2.3",
                    platform: "linux/amd64",
                    creds: registry::Credentials {
                        user: "me",
                        secret: FAKE_SECRET,
                    },
                    sign: Some(OciSign {
                        pin: CosignPin {
                            path: &offline_path,
                            version: &version,
                            sha256: &sha256,
                        },
                        identity: &SignIdentity::Key,
                        sbom: Some(&sbom),
                    }),
                },
            )
        },
    );
    assert_eq!(code, 0_i32);
    verify_pushed_signatures(&cosign, &home, &fake, &host, &public);
}
