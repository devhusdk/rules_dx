//! Checks the files and the manifest of the signed Flutter fixture APK.

#[cfg(test)]
mod tests {

    use dx_archive::{read_zip_member, zip_names};
    use std::env;
    use std::fs::File;
    use std::path::Path;

    fn var(name: &str) -> String {
        env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
    }

    fn signed_apk() -> String {
        let paths = var("DX_APK");
        paths
            .split_whitespace()
            .find(|path| {
                Path::new(path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("apk"))
                    && !path.ends_with("_unsigned.apk")
            })
            .unwrap_or_else(|| panic!("no signed apk in: {paths}"))
            .to_owned()
    }

    fn names() -> Vec<String> {
        let path = signed_apk();
        let file = File::open(&path).unwrap_or_else(|error| panic!("open {path}: {error}"));
        zip_names(file).unwrap_or_else(|error| panic!("read {path}: {error}"))
    }

    fn contains(haystack: &[u8], needle: &str) -> bool {
        haystack
            .windows(needle.len())
            .any(|window| window == needle.as_bytes())
    }

    #[test]
    fn apk_packages_the_engine_the_app_and_its_assets() {
        let abi = var("DX_APK_ABI");
        let names = names();
        for want in [
            format!("lib/{abi}/libflutter.so"),
            format!("lib/{abi}/libapp.so"),
            "classes.dex".to_owned(),
            "assets/flutter_assets/assets/items.json".to_owned(),
            "assets/flutter_assets/assets/fonts/DxSquare.ttf".to_owned(),
        ] {
            assert!(names.contains(&want), "apk misses {want}: {names:?}");
        }
    }

    #[test]
    fn apk_carries_only_the_requested_abi() {
        let prefix = format!("lib/{}/", var("DX_APK_ABI"));
        let other: Vec<String> = names()
            .into_iter()
            .filter(|name| name.starts_with("lib/") && !name.starts_with(&prefix))
            .collect();
        assert!(other.is_empty(), "apk has other ABIs: {other:?}");
    }

    #[test]
    fn manifest_names_the_package_and_the_activity() {
        let path = signed_apk();
        let mut manifest =
            read_zip_member(Path::new(&path), "AndroidManifest.xml", 1_048_576_u64)
                .unwrap_or_else(|error| panic!("read {path}: {error}"))
                .expect("AndroidManifest.xml");
        manifest.retain(|byte| *byte != 0);
        for want in [var("DX_APK_APP_ID"), var("DX_APK_ACTIVITY")] {
            assert!(contains(&manifest, &want), "manifest misses {want}");
        }
    }
}
