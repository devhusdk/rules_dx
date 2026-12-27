#[cfg(test)]
mod tests {

    use dx_archive::{read_zip_member, zip_names};
    use dx_testing::contains_bytes;
    use std::env;
    use std::fs::File;

    fn var(name: &str) -> String {
        env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
    }

    fn names() -> Vec<String> {
        let path = dx_testing::env_file("DX_APK");
        let file =
            File::open(&path).unwrap_or_else(|error| panic!("open {}: {error}", path.display()));
        zip_names(file).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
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
        let path = dx_testing::env_file("DX_APK");
        let mut manifest = read_zip_member(&path, "AndroidManifest.xml", 0x0010_0000u64)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
            .expect("AndroidManifest.xml");
        manifest.retain(|byte| *byte != 0);
        for want in [var("DX_APK_APP_ID"), var("DX_APK_ACTIVITY")] {
            assert!(
                contains_bytes(&manifest, want.as_bytes()),
                "manifest misses {want}"
            );
        }
    }
}
