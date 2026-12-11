//! Inspects a built shared-rust apk: badging, packaged assets, exported symbols and the signature.

#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::package::{elf_facts, zip_entry, zip_listing};
    use dx_testing::path_text;

    fn machine(abi: &str) -> &'static str {
        match abi {
            "arm64-v8a" => "aarch64",
            "x86_64" => "x86_64",
            other => panic!("unknown abi {other}"),
        }
    }

    #[test]
    fn apk_packages_the_shared_tasks() {
        let apk = dx_testing::env_file("INSPECT_APK");
        let app_id = dx_testing::env_text("INSPECT_APP_ID");
        let lib = dx_testing::env_text("INSPECT_LIB");
        let abis_text = dx_testing::env_text("INSPECT_ABIS");
        let abis: Vec<&str> = abis_text.split(',').collect();
        let min_sdk = dx_testing::env_text("INSPECT_MIN_SDK");
        let label = dx_testing::env_text("INSPECT_LABEL");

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
            "launchable-activity: name='android.app.NativeActivity'".to_owned(),
        ] {
            assert!(badging.contains(&want), "badging misses {want}\n{badging}");
        }

        for (name, source) in [
            ("assets/board.txt", "INSPECT_BOARD"),
            ("assets/notes.txt", "INSPECT_NOTES"),
        ] {
            let packaged = zip_entry(&apk, name).unwrap_or_else(|| panic!("apk misses {name}"));
            let expected = dx_testing::read_bytes(&dx_testing::env_file(source));
            assert!(
                packaged == expected,
                "packaged {name} differs from {source}"
            );
        }

        let listing = zip_listing(&apk);
        for abi in &abis {
            let so = format!("lib/{abi}/lib{lib}.so");
            let bytes = zip_entry(&apk, &so).unwrap_or_else(|| panic!("apk misses {so}"));
            let elf = elf_facts(&bytes);
            assert_eq!(elf.machine, machine(abi), "{so} is not built for {abi}");
            for symbol in ["ANativeActivity_onCreate", "tasks_load", "tasks_apply"] {
                assert!(
                    elf.symbols.iter().any(|name| name == symbol),
                    "{so} misses {symbol}"
                );
            }
        }
        for other in ["arm64-v8a", "x86_64"] {
            assert!(
                abis.contains(&other)
                    || !listing
                        .iter()
                        .any(|name| name.contains(&format!("lib/{other}/"))),
                "apk packages unrequested abi {other}"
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
