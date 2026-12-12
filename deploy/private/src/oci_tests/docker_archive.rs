use super::fixtures::{oci_config, oci_tar};
use super::layout::oci_layout_json;
use crate::archive::ZSTD_MAGIC;
use crate::archive::archive_image;
use crate::archive::tar_archive;
use crate::oci::oci_build_layout;
use crate::oci::oci_declared_image_id;
use crate::oci::oci_read_archive;
use crate::test_support::oci_test_layer;
use crate::test_support::scratch_dir;
use ruzstd::encoding;
use ruzstd::encoding::CompressionLevel;
use std::fs;
use std::io;
use std::path::Path;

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
        encoding::compress_to_vec(plain_bytes.as_slice(), CompressionLevel::Fastest),
    )
    .expect("good zst");
    drop(archive_image(&[good.as_path()], "linux/amd64", &[], &out).expect("valid zstd layer"));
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
