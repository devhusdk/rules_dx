use super::fixtures::{oci_config, oci_digest, oci_save, oci_tar};
use super::layout::oci_layout_json;
use crate::archive::ZSTD_MAGIC;
use crate::archive::archive_image;
use crate::oci::oci_build_layout;
use crate::oci::oci_declared_image_id;
use crate::oci::oci_read_archive;
use crate::oci::oci_read_layer;
use crate::test_support::oci_test_layer;
use crate::test_support::scratch_dir;
use core::slice;
use ruzstd::encoding;
use ruzstd::encoding::CompressionLevel;
use std::fs;
use std::io;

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

pub(super) fn le_bytes(value: u32) -> [u8; 4] {
    let mut out = [0u8; 4];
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
        .expect("multi-frame layer"),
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
    drop(archive_image(&[layer.as_path()], "linux/amd64", &[], &out).expect("archive"));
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
    let zstd = encoding::compress_to_vec(tar.as_slice(), CompressionLevel::Fastest);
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
