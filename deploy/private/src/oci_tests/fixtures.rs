use crate::archive::GZIP_MAGIC;
use crate::archive::archive_image;
use dx_archive_testing::RawTar;
use flate2::read::MultiGzDecoder;
use std::fs;
use std::io::Read as _;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::Path;
use std::path::PathBuf;

pub(super) const FAKE_SECRET: &str = "s3cret-token-value";

pub(super) type LayoutFiles<'file> = Vec<(&'file str, &'file [u8])>;

pub(super) struct OciIndexFixture {
    pub(super) config: Vec<u8>,
    pub(super) manifest: Vec<u8>,
    pub(super) members: Vec<(String, Vec<u8>)>,
}

pub(super) fn oci_tar(path: &Path, files: &[(&str, &[u8])], links: &[(&str, &str)]) {
    let mut tar = RawTar::new();
    for &(name, body) in files {
        tar.add_file(name, body).expect("append");
    }
    for &(name, target) in links {
        tar.add_symlink(name, target).expect("append link");
    }
    fs::write(path, tar.finish().expect("tar")).expect("write archive");
}

pub(super) fn oci_save(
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

pub(super) fn oci_config(architecture: &str, diff_ids: &[&[u8]]) -> Vec<u8> {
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

pub(super) fn oci_digest(bytes: &[u8]) -> String {
    format!("sha256:{}", dx_digest::sha256_hex(bytes))
}

pub(super) fn oci_blob(bytes: &[u8]) -> String {
    format!("blobs/sha256/{}", dx_digest::sha256_hex(bytes))
}

pub(super) fn oci_descriptor(media_type: &str, body: &[u8]) -> serde_json::Value {
    serde_json::json!({
        "digest": oci_digest(body),
        "mediaType": media_type,
        "size": body.len(),
    })
}

pub(super) fn oci_index_body(manifests: &[serde_json::Value]) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "manifests": manifests,
        "mediaType": "application/vnd.oci.image.index.v1+json",
        "schemaVersion": 2,
    }))
    .expect("index")
}

pub(super) fn oci_manifest_body(config: &[u8], layers: &[serde_json::Value]) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "config": oci_descriptor("application/vnd.oci.image.config.v1+json", config),
        "layers": layers,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "schemaVersion": 2,
    }))
    .expect("manifest")
}

pub(super) fn oci_layer_descriptor(layer: &[u8]) -> serde_json::Value {
    let media_type = if layer.starts_with(&GZIP_MAGIC) {
        "application/vnd.oci.image.layer.v1.tar+gzip"
    } else {
        "application/vnd.oci.image.layer.v1.tar"
    };
    oci_descriptor(media_type, layer)
}

pub(super) fn oci_index_fixture(
    layers: &[Vec<u8>],
    architecture: &str,
    nest: bool,
) -> OciIndexFixture {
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

pub(super) fn oci_index_tar(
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

pub(super) fn oci_write_dir(dir: &Path, members: &[(String, Vec<u8>)], links: &[(&str, &str)]) {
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
        let _unused = fs::copy(
            dir.join(name).parent().expect("parent").join(target),
            dir.join(name),
        )
        .expect("copy link target");
    }
}

pub(super) fn oci_index_dir(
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

pub(super) fn oci_raw_tar(path: &Path, dirs: &[&str], files: &[(String, Vec<u8>)]) {
    let mut tar = RawTar::new();
    for dir in dirs {
        tar.add_dir(dir).expect("append dir");
    }
    for pair in files {
        tar.add_file(&pair.0, &pair.1).expect("append");
    }
    fs::write(path, tar.finish().expect("tar")).expect("write archive");
}
