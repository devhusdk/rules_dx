//! Inspects a built rust aab: base manifest facts, packaged native libraries and bundle entries.

#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::package::{elf_facts, zip_entry, zip_listing};
    use dx_testing::path_text;
    use std::path::Path;

    fn machine(abi: &str) -> &'static str {
        match abi {
            "arm64-v8a" => "aarch64",
            "x86_64" => "x86_64",
            other => panic!("unknown abi {other}"),
        }
    }

    fn xpath(aab: &Path, tmp: &Path, query: &str) -> String {
        let run = dx_testing::command_for(&dx_testing::env_file("INSPECT_BUNDLETOOL"), &[])
            .expect("bundletool command")
            .arg(format!("--jvm_flag=-Djava.io.tmpdir={}", path_text(tmp)))
            .args(["dump", "manifest"])
            .arg(format!("--bundle={}", path_text(aab)))
            .args(["--module=base", &format!("--xpath={query}")])
            .run_output()
            .expect("bundletool runs");
        assert!(run.status.success(), "bundletool xpath {query} failed");
        String::from_utf8_lossy(&run.stdout).trim().to_owned()
    }

    #[test]
    fn aab_packages_what_the_manifest_declares() {
        let aab = dx_testing::env_file("INSPECT_AAB");
        let app_id = dx_testing::env_text("INSPECT_APP_ID");
        let lib = dx_testing::env_text("INSPECT_LIB");
        let abis_text = dx_testing::env_text("INSPECT_ABIS");
        let abis: Vec<&str> = abis_text.split(',').collect();
        let min_sdk = dx_testing::env_text("INSPECT_MIN_SDK");
        let version_code = dx_testing::env_text("INSPECT_VERSION_CODE");
        let version_name = dx_testing::env_text("INSPECT_VERSION_NAME");
        let scratch = dx_test_scratch::scratch("inspect_aab").expect("scratch");
        let tmp = scratch.path();

        let facts = [
            ("/manifest/@package", app_id.as_str(), "package"),
            (
                "/manifest/@android:versionCode",
                &version_code,
                "version code",
            ),
            (
                "/manifest/@android:versionName",
                &version_name,
                "version name",
            ),
            (
                "/manifest/uses-sdk/@android:minSdkVersion",
                &min_sdk,
                "min sdk",
            ),
            (
                "/manifest/uses-sdk/@android:targetSdkVersion",
                "34",
                "target sdk",
            ),
            (
                "/manifest/application/activity/meta-data[@android:name='android.app.lib_name']/@android:value",
                &lib,
                "lib name",
            ),
        ];
        for (query, want, what) in facts {
            assert_eq!(xpath(&aab, tmp, query), want, "bundle misses {what} {want}");
        }

        let listing = zip_listing(&aab);
        for name in [
            "base/manifest/AndroidManifest.xml",
            "base/assets/message.txt",
            "base/resources.pb",
        ] {
            assert!(
                listing.iter().any(|entry| entry == name),
                "bundle misses {name}"
            );
        }
        assert!(
            listing.iter().any(|entry| {
                entry
                    .strip_prefix("base/dex/classes")
                    .and_then(|rest| rest.strip_suffix(".dex"))
                    .is_some_and(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))
            }),
            "bundle misses base dex"
        );
        for abi in &abis {
            let so = format!("base/lib/{abi}/lib{lib}.so");
            let bytes = zip_entry(&aab, &so).unwrap_or_else(|| panic!("bundle misses {so}"));
            let elf = elf_facts(&bytes);
            assert_eq!(elf.machine, machine(abi), "{so} is not built for {abi}");
            assert!(
                elf.symbols
                    .iter()
                    .any(|name| name == "ANativeActivity_onCreate"),
                "{so} does not export ANativeActivity_onCreate"
            );
        }
        for other in ["arm64-v8a", "x86_64"] {
            assert!(
                abis.contains(&other)
                    || !listing
                        .iter()
                        .any(|name| name.starts_with(&format!("base/lib/{other}/"))),
                "bundle packages unrequested abi {other}"
            );
        }
    }
}
