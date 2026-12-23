#[cfg(test)]
mod tests {
    use dx_testing::{env_file, env_file_ending, read_json, sha256_file};
    use serde_json::{Value, json};
    use std::fs;

    #[test]
    fn every_host_packs_a_linux_image() {
        let digest = |variable: &str| sha256_file(&env_file(variable)).expect(variable);
        let path = env_file_ending("DX_APPIMAGE_FILES", ".AppImage");
        let image = fs::read(&path).expect("image");
        let runtime = fs::read(env_file("DX_APPIMAGE_RUNTIME")).expect("runtime");
        let squashfs = image
            .strip_prefix(runtime.as_slice())
            .expect("runtime prefix");
        assert!(
            squashfs.starts_with(b"hsqs"),
            "no squashfs behind the runtime"
        );

        let identity: Value =
            read_json(&env_file_ending("DX_APPIMAGE_FILES", ".identity.json")).expect("identity");
        assert_eq!(identity["arch"], "aarch64");
        assert_eq!(identity["image_sha256"], sha256_file(&path).expect("image"));
        assert_eq!(
            identity["files"],
            json!({
                "dxhello.desktop": digest("DX_APPIMAGE_DESKTOP"),
                "dxhello.png": digest("DX_APPIMAGE_ICON"),
                "usr/bin/dxhello": digest("DX_APPIMAGE_BINARY"),
                "usr/lib/libdup.so": digest("DX_APPIMAGE_LIB"),
                "usr/share/dxhello/fixtures/dxhello/greeting.txt": digest("DX_APPIMAGE_DATA"),
                "usr/share/licenses/dxhello/NOTICE.txt": digest("DX_APPIMAGE_NOTICE"),
            })
        );
    }
}
