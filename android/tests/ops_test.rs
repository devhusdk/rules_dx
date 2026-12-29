#[cfg(test)]
mod tests {
    use dx_android_ops::util::Captured;
    use dx_android_ops::{apk_set, check, sign};
    use dx_testing::cli::strings;
    use dx_testing::path_text;
    use std::fs;
    use std::path::{Path, PathBuf};

    #[test]
    fn apk_set_reason_reads_the_first_bundletool_error() {
        let log = "note\n[BT:1.18.1] Error: no match\n[BT:1.18.1] Error: second\n";
        assert_eq!(apk_set::reason(log), "no match");
        assert_eq!(apk_set::reason("plain failure"), "");
    }

    #[test]
    fn a_failed_tool_says_why() {
        for (code, text, why) in [
            (
                Some(1i32),
                "\n  at Main\nkeystore password was incorrect\n",
                "keystore password was incorrect",
            ),
            (Some(1i32), "", "tool failed with exit 1"),
            (None, "half a line", "tool was killed by signal 9"),
        ] {
            let failure = match code {
                Some(_) => "tool failed with exit 1",
                None => "tool was killed by signal 9",
            };
            let ran = Captured {
                code,
                failure: failure.to_owned(),
                text: text.to_owned(),
            };
            assert_eq!(ran.why(), why);
        }
    }

    #[test]
    fn check_flags_collect_packages_and_abis() {
        let wants = check::parse(&strings(&[
            "a.apk",
            "--abi",
            "x86_64",
            "b.aab",
            "--abi",
            "arm64-v8a",
        ]))
        .unwrap();
        assert_eq!(wants.abis, strings(&["x86_64", "arm64-v8a"]));
        assert_eq!(wants.packages, ["a.apk", "b.aab"].map(PathBuf::from));
        for (args, wanted) in [
            (&["--abi"][..], "--abi needs an ABI name"),
            (&["--abi", ""], "--abi needs an ABI name"),
            (&["--other"], "unknown argument '--other'"),
        ] {
            assert_eq!(check::parse(&strings(args)), Err(wanted.to_owned()));
        }
    }

    #[test]
    fn check_wants_every_abi_only_of_an_app_with_native_code() {
        let packages = |apk: &[&str], aab: &[&str]| {
            [
                (Path::new("a.apk"), strings(apk)),
                (Path::new("a.aab"), strings(aab)),
            ]
        };
        let abis = strings(&["arm64-v8a", "x86_64"]);
        let arm = "lib/arm64-v8a/libapp.so";
        let intel = "lib/x86_64/libapp.so";
        let bundled = ["base/lib/arm64-v8a/libapp.so", "base/lib/x86_64/libapp.so"];
        for (apk, aab, wanted) in [
            (&["classes.dex"][..], &["base/dex/classes.dex"][..], Ok(())),
            (&[arm, intel], &bundled, Ok(())),
            (
                &[arm],
                &bundled,
                Err("a.apk packages no x86_64 library".to_owned()),
            ),
            (
                &[arm, intel],
                &[],
                Err("a.aab packages no arm64-v8a library".to_owned()),
            ),
        ] {
            assert_eq!(check::missing_abis(&packages(apk, aab), &abis), wanted);
        }
    }

    #[test]
    fn check_finds_manifest_references_without_a_resource() {
        let manifest = r#"<application android:icon="0x7f020000" android:label="0x7f010000" android:theme="0x01030005">"#;
        let label = "0x7f010000 - string/app_name\n\t(default) - [STR] \"App\"\n";
        assert_eq!(check::unresolved(manifest, label), ["0x7f020000"]);
        let both = format!("{label}0x7f020000 - drawable/icon\n");
        let none: [&str; 0] = [];
        assert_eq!(check::unresolved(manifest, &both), none);
    }

    #[test]
    fn check_names_signature_entries_and_libraries() {
        for name in [
            "META-INF/CERT.RSA",
            "META-INF/CERT.SF",
            "META-INF/A.DSA",
            "META-INF/A.EC",
        ] {
            assert!(check::signature_entry(name), "{name}");
        }
        for name in [
            "META-INF/MANIFEST.MF",
            "META-INF/a/CERT.RSA",
            "META-INF/.RSA",
            "lib/CERT.RSA",
        ] {
            assert!(!check::signature_entry(name), "{name}");
        }
        for (name, abi) in [
            ("base/lib/x86_64/libapp.so", Some("x86_64")),
            ("lib/arm64-v8a/libapp.so", Some("arm64-v8a")),
            ("base/lib/x86_64/deep/libapp.so", None),
            ("feature/lib/x86_64/libapp.so", None),
            ("base/lib/x86_64/.so", None),
            ("lib/x86_64/notes.txt", None),
        ] {
            assert_eq!(check::library_abi(name), abi, "{name}");
        }
    }

    #[test]
    fn check_reads_every_entry_back() {
        let scratch = dx_test_scratch::tempdir("entries_intact");
        let dir = scratch.path();
        let good = dir.join("good.zip");
        let mut writer = dx_archive_testing::RawZip::new();
        writer
            .add_file("AndroidManifest.xml", b"manifest bytes")
            .unwrap();
        writer.add_dir("META-INF").unwrap();
        fs::write(&good, writer.finish().unwrap()).unwrap();
        assert!(check::entries_intact(&good));
        let mut bytes = fs::read(&good).unwrap();
        let at = bytes
            .windows(8)
            .position(|window| window == b"manifest")
            .unwrap();
        bytes[at] ^= 0xff;
        let bad = dir.join("bad.zip");
        fs::write(&bad, bytes).unwrap();
        assert!(!check::entries_intact(&bad));
        assert!(!check::entries_intact(&dir.join("missing.zip")));
    }

    #[test]
    fn check_refuses_an_apk_that_release_signing_cannot_use() {
        let scratch = dx_test_scratch::tempdir("check_apk");
        let bundletool = scratch.path().join("bundletool");
        let apk = scratch.path().join("app.apk");
        fs::write(&bundletool, "").unwrap();
        let args = strings(&[&path_text(&bundletool), &path_text(&apk)]);
        for (name, broken, wanted) in [
            ("classes.dex", false, Some("has no AndroidManifest.xml")),
            ("../AndroidManifest.xml", false, Some("has corrupt entries")),
            ("AndroidManifest.xml", true, Some("has corrupt entries")),
            ("AndroidManifest.xml", false, None),
        ] {
            let mut writer = dx_archive_testing::RawZip::new();
            writer.add_file(name, b"package bytes").unwrap();
            let mut bytes = writer.finish().unwrap();
            if broken {
                let at = bytes
                    .windows(7)
                    .position(|window| window == b"package")
                    .unwrap();
                bytes[at] ^= 0xff;
            }
            fs::write(&apk, bytes).unwrap();
            let wanted_failure = wanted.map(|reason| (1, format!("{} {reason}", apk.display())));
            assert_eq!(
                check::run(&args)
                    .err()
                    .map(|failure| (failure.code, failure.message)),
                wanted_failure,
                "{name}, broken: {broken}"
            );
        }
    }

    #[test]
    fn check_rejects_a_bad_invocation_with_exit_code_two() {
        let no_args = check::run(&[]).unwrap_err();
        assert_eq!(no_args.code, 2);
        assert!(
            no_args.message.starts_with("usage: check "),
            "{}",
            no_args.message
        );
        let no_bundletool =
            check::run(&strings(&["/nonexistent/bundletool", "a.apk"])).unwrap_err();
        assert_eq!(
            (no_bundletool.code, no_bundletool.message.as_str()),
            (2, "no bundletool at /nonexistent/bundletool")
        );
    }

    #[test]
    fn sign_flags_let_the_last_one_win() {
        let args = strings(&["--java=a", "--java-extra=x", "--java=b", "--schemes=v2,v3"]);
        assert_eq!(sign::flag(&args, "java"), "b");
        assert_eq!(sign::flag(&args, "schemes"), "v2,v3");
        assert_eq!(sign::flag(&args, "zipalign"), "");
    }

    #[test]
    fn sign_schemes_turn_each_apksigner_flag_on_or_off() {
        assert_eq!(
            sign::scheme_flags(&["v1", "v3"]),
            strings(&[
                "--v1-signing-enabled",
                "true",
                "--v2-signing-enabled",
                "false",
                "--v3-signing-enabled",
                "true",
                "--v4-signing-enabled",
                "false",
            ])
        );
        assert_eq!(sign::wants_v4(&["v1", "v2"]), Ok(false));
        assert_eq!(sign::wants_v4(&["v2", "v4"]), Ok(true));
        assert_eq!(sign::wants_v4(&["v3", "v4"]), Ok(true));
        assert_eq!(
            sign::wants_v4(&["v1", "v4"]),
            Err("scheme v4 needs v2 or v3")
        );
    }

    #[test]
    fn sign_picks_the_algorithm_of_the_upload_key() {
        assert_eq!(
            sign::signature_algorithm(
                "Alias name: a\nSubject Public Key Algorithm: 2048-bit RSA key\n"
            ),
            Some("SHA256withRSA")
        );
        assert_eq!(
            sign::signature_algorithm("Subject Public Key Algorithm: 256-bit EC (secp256r1) key\n"),
            Some("SHA256withECDSA")
        );
        assert_eq!(
            sign::signature_algorithm("Subject Public Key Algorithm: 2048-bit DSA key\n"),
            None
        );
        assert_eq!(sign::signature_algorithm("nothing"), None);
    }

    #[test]
    fn sign_accepts_only_a_verified_bundle() {
        let ran = |code: i32, text: &str| Captured {
            code: Some(code),
            failure: String::new(),
            text: text.to_owned(),
        };
        let plain = Some("signed App Bundle failed verification");
        assert_eq!(sign::verify_error(&ran(0i32, "jar verified.\n")), None);
        assert_eq!(sign::verify_error(&ran(0i32, "jar is unsigned.\n")), plain);
        assert_eq!(
            sign::verify_error(&ran(
                4i32,
                "jar verified, with signer errors.\nself-signed\n"
            )),
            None
        );
        assert_eq!(sign::verify_error(&ran(4i32, "jar verified.\n")), plain);
        assert_eq!(
            sign::verify_error(&ran(
                4i32,
                "jar verified.\nself-signed\ncertificate has expired\n"
            )),
            Some(
                "signed App Bundle failed verification: the certificate is expired or not yet valid"
            )
        );
        assert_eq!(sign::verify_error(&ran(1i32, "jar verified.\n")), plain);
    }
}
