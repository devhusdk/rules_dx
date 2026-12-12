use super::fixtures::oci_save;
use super::layout::oci_layout_json;
use super::zstd::le_bytes;
use crate::archive::tar_archive;
use crate::oci::oci_build_layout;
use crate::test_support::oci_test_layer;
use crate::test_support::scratch_dir;
use dx_archive::Limits;
use std::fs;
use std::io;

fn elf_header(machine: u16) -> Vec<u8> {
    let mut header = vec![0u8; 64];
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
        dx_archive::visit_tar(stored.as_slice(), Limits::default(), |_, _, body| {
            if first.is_none() {
                let mut bytes = Vec::new();
                let _read = body.read_to_end(&mut bytes)?;
                first = Some(bytes);
            }
            Ok(())
        })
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
