//! Inspects a built rust apk: manifest facts, packaged native libraries, assets and the signature.

#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::package::{elf_facts, zip_entry, zip_listing};
    use dx_testing::path_text;
    use std::path::Path;

    const SYSTEM_LIBS: [&str; 5] = [
        "libc.so",
        "libdl.so",
        "libm.so",
        "liblog.so",
        "libandroid.so",
    ];

    fn machine(abi: &str) -> &'static str {
        match abi {
            "arm64-v8a" => "aarch64",
            "x86_64" => "x86_64",
            other => panic!("unknown abi {other}"),
        }
    }

    fn aapt(args: &[&str], apk: &Path, rest: &[&str]) -> String {
        let run = dx_testing::command_for(&dx_testing::env_file("DX_AAPT"), &[])
            .expect("aapt command")
            .args(args)
            .arg(apk)
            .args(rest)
            .run_output()
            .expect("aapt runs");
        assert!(run.status.success(), "aapt {args:?} failed");
        String::from_utf8_lossy(&run.stdout).into_owned()
    }

    fn assert_has(text: &str, want: &str, what: &str) {
        assert!(text.contains(want), "{what} misses {want}\n{text}");
    }

    #[test]
    fn apk_packages_what_the_manifest_declares() {
        let apk = dx_testing::env_file("INSPECT_APK");
        let app_id = dx_testing::env_text("INSPECT_APP_ID");
        let lib = dx_testing::env_text("INSPECT_LIB");
        let abis_text = dx_testing::env_text("INSPECT_ABIS");
        let abis: Vec<&str> = abis_text.split(',').collect();
        let min_sdk = dx_testing::env_text("INSPECT_MIN_SDK");
        let version_code = dx_testing::env_text("INSPECT_VERSION_CODE");
        let version_name = dx_testing::env_text("INSPECT_VERSION_NAME");
        let permissions_text = dx_testing::env_text("INSPECT_PERMISSIONS");

        let badging = aapt(&["dump", "badging"], &apk, &[]);
        assert_has(
            &badging,
            &format!("package: name='{app_id}' versionCode='{version_code}'"),
            "badging",
        );
        assert_has(&badging, &format!("sdkVersion:'{min_sdk}'"), "badging");
        assert_has(&badging, "targetSdkVersion:'34'", "badging");
        assert_has(&badging, "application-label:'DX Rust APK'", "badging");
        assert_has(
            &badging,
            "launchable-activity: name='android.app.NativeActivity'",
            "badging",
        );
        for permission in permissions_text.split(',') {
            assert_has(
                &badging,
                &format!("uses-permission: name='{permission}'"),
                "badging",
            );
        }
        assert_has(
            &badging,
            &format!("versionName='{version_name}'"),
            "badging",
        );

        let manifest = aapt(&["dump", "xmltree"], &apk, &["AndroidManifest.xml"]);
        assert_has(&manifest, "android.app.lib_name", "manifest");
        assert_has(&manifest, &format!("\"{lib}\""), "manifest");

        let listing = zip_listing(&apk);
        let so_name = |abi: &str| format!("lib/{abi}/lib{lib}.so");
        for abi in &abis {
            assert!(
                badging
                    .lines()
                    .any(|line| line.starts_with("native-code:") && line.contains(abi)),
                "badging misses abi {abi}\n{badging}"
            );
            let so = so_name(abi);
            assert!(listing.contains(&so), "apk misses {so}");
            let facts = elf_facts(&zip_entry(&apk, &so).expect("lib is in the apk"));
            assert_eq!(facts.machine, machine(abi), "{so} is not built for {abi}");
            assert!(
                facts
                    .symbols
                    .iter()
                    .any(|name| name == "ANativeActivity_onCreate"),
                "{so} does not export ANativeActivity_onCreate"
            );
            for dep in &facts.needed {
                assert!(
                    SYSTEM_LIBS.contains(&dep.as_str()),
                    "{so} needs {dep}, which the apk does not package"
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
        for name in ["assets/message.txt", "resources.arsc"] {
            assert!(
                listing.iter().any(|entry| entry == name),
                "apk misses {name}"
            );
        }

        let java = dx_testing::env_file("DX_JAVA");
        let signature = dx_testing::command_for(&java, &[])
            .expect("java command")
            .arg("-jar")
            .arg(dx_testing::env_file("DX_APKSIGNER_JAR"))
            .args(["verify", "--print-certs"])
            .arg(&apk)
            .run_output()
            .expect("apksigner runs");
        let certs = String::from_utf8_lossy(&signature.stdout);
        assert!(
            signature.status.success() && certs.contains("Signer #1 certificate DN:"),
            "apksigner rejects {}\n{certs}",
            path_text(&apk)
        );
    }
}
