#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::{contains_bytes, path_text};
    use dx_testing_artifacts::package::{elf_facts, zip_entry, zip_listing};

    #[test]
    fn apk_packages_what_the_manifest_declares() {
        let apk = dx_testing::env_file("INSPECT_APK");
        let app_id = dx_testing::env_text("INSPECT_APP_ID");
        let lib = dx_testing::env_text("INSPECT_LIB");
        let abis_text = dx_testing::env_text("INSPECT_ABIS");
        let min_sdk = dx_testing::env_text("INSPECT_MIN_SDK");
        let label = dx_testing::env_text("INSPECT_LABEL");
        let activity = dx_testing::env_text("INSPECT_ACTIVITY");
        let symbol = dx_testing::env_text("INSPECT_SYMBOL");
        let asset = dx_testing::read_bytes(&dx_testing::env_file("INSPECT_ASSET"));

        let run = dx_testing::command_for(&dx_testing::env_file("DX_AAPT"), &[])
            .expect("aapt command")
            .args(["dump", "badging"])
            .arg(&apk)
            .run_output()
            .expect("aapt runs");
        assert!(run.status.success(), "aapt dump badging failed");
        let badging = String::from_utf8_lossy(&run.stdout);
        for want in [
            format!("package: name='{app_id}'"),
            format!("sdkVersion:'{min_sdk}'"),
            format!("application-label:'{label}'"),
            format!("launchable-activity: name='{activity}'"),
            "uses-permission: name='android.permission.VIBRATE'".to_owned(),
        ] {
            assert!(badging.contains(&want), "badging misses {want}\n{badging}");
        }

        let dex = zip_entry(&apk, "classes.dex").expect("apk has classes.dex");
        for class in ["NativeBridge", "Report", "MainActivity"] {
            let descriptor = format!("Lorg/example/adoptandroid/{class};");
            assert!(
                contains_bytes(&dex, descriptor.as_bytes()),
                "dex misses {class}"
            );
        }

        assert_eq!(
            zip_entry(&apk, "assets/greeting.txt").expect("apk has the asset"),
            asset,
            "packaged asset differs from the source asset"
        );

        let listing = zip_listing(&apk);
        for abi in abis_text.split(',') {
            let so = format!("lib/{abi}/lib{lib}.so");
            assert!(listing.contains(&so), "apk misses {so}");
            let facts = elf_facts(&zip_entry(&apk, &so).expect("lib is in the apk"));
            assert!(facts.symbols.contains(&symbol), "{so} misses {symbol}");
            assert_eq!(
                facts.android_api_level.map(|level| level.to_string()),
                Some(min_sdk.clone()),
                "{so} is built for another API level than the manifest declares"
            );
        }

        let signature = dx_testing::command_for(&dx_testing::env_file("DX_JAVA"), &[])
            .expect("java command")
            .arg("-jar")
            .arg(dx_testing::env_file("DX_APKSIGNER_JAR"))
            .arg("verify")
            .arg(&apk)
            .run_output()
            .expect("apksigner runs");
        assert!(
            signature.status.success(),
            "apksigner rejects {}\n{}",
            path_text(&apk),
            String::from_utf8_lossy(&signature.stderr)
        );
    }
}
