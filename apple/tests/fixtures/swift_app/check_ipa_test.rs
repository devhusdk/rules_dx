//! Unpacks the device ledger ipa and checks its Info.plist facts, provisioning, architecture, platform and ledger symbol.

#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use dx_testing::package::{zip_entry, zip_listing};
    use dx_testing::path_text;
    use std::path::Path;

    fn tool_stdout(program: &str, args: &[&str], file: &Path) -> String {
        let run = std::process::Command::new(program)
            .args(args)
            .arg(file)
            .run_output()
            .unwrap_or_else(|error| panic!("{program} runs: {error}"));
        assert!(
            run.status.success(),
            "{program} failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        String::from_utf8_lossy(&run.stdout).trim().to_owned()
    }

    fn plist_value(plist: &Path, key: &str) -> String {
        tool_stdout("plutil", &["-extract", key, "raw", "-o", "-"], plist)
    }

    #[test]
    fn device_ipa_carries_the_expected_bundle() {
        let ipa = dx_testing::env_file_ending("IPA", ".ipa");
        let bundle_id = dx_testing::env_text("BUNDLE_ID");
        let platform_name = dx_testing::env_text("PLATFORM_NAME");
        let platform_id = dx_testing::env_text("LOAD_PLATFORM");
        let scratch = dx_test_scratch::tempdir("check_ipa");

        let listing = zip_listing(&ipa);
        let plist_entry = listing
            .iter()
            .find(|name| {
                name.strip_prefix("Payload/")
                    .and_then(|rest| rest.strip_suffix(".app/Info.plist"))
                    .is_some_and(|app| !app.is_empty() && !app.contains('/'))
            })
            .unwrap_or_else(|| panic!("no Info.plist in {}", path_text(&ipa)));
        let app = plist_entry
            .strip_suffix("Info.plist")
            .expect("plist entry suffix");
        let plist = scratch.path().join("Info.plist");
        std::fs::write(
            &plist,
            zip_entry(&ipa, plist_entry).expect("Info.plist entry"),
        )
        .expect("write Info.plist");

        assert_eq!(
            plist_value(&plist, "CFBundleIdentifier"),
            bundle_id,
            "CFBundleIdentifier"
        );
        assert_eq!(
            plist_value(&plist, "MinimumOSVersion"),
            "17.0",
            "MinimumOSVersion"
        );
        assert_eq!(
            plist_value(&plist, "DTPlatformName"),
            platform_name,
            "DTPlatformName"
        );
        if platform_name == "iphoneos" {
            assert!(
                listing
                    .iter()
                    .any(|name| *name == format!("{app}embedded.mobileprovision")),
                "embedded.mobileprovision missing"
            );
        }

        let exe_name = plist_value(&plist, "CFBundleExecutable");
        let exe_entry = format!("{app}{exe_name}");
        let exe = scratch.path().join(&exe_name);
        std::fs::write(
            &exe,
            zip_entry(&ipa, &exe_entry).unwrap_or_else(|| panic!("{exe_entry} missing")),
        )
        .expect("write executable");

        assert_eq!(tool_stdout("lipo", &["-archs"], &exe), "arm64", "archs");
        let load_commands = tool_stdout("otool", &["-l"], &exe);
        assert!(
            load_commands
                .lines()
                .any(|line| line.starts_with(' ')
                    && line.trim() == format!("platform {platform_id}")),
            "platform {platform_id} not found"
        );
        assert!(
            tool_stdout("nm", &[], &exe).contains("_ledger_total"),
            "_ledger_total not found"
        );
    }
}
