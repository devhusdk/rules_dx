//! Signs an apk through the dx runner and checks the signature, alignment, secrecy and every refusal path.

#[cfg(test)]
mod sign_support;

#[cfg(test)]
mod tests {
    use crate::sign_support::{
        STORE_SECRET, Signer, combined, extract, javabase, keygen, real_path, tree_contains,
    };
    use dx_testing::CommandExt as _;
    use dx_testing::path_text;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::thread;

    fn apksigner(java: &Path, jar: &Path, args: &[&str], apk: &Path) -> Output {
        Command::new(java)
            .arg("-jar")
            .arg(jar)
            .args(args)
            .arg(apk)
            .run_output()
            .expect("apksigner runs")
    }

    fn assert_v4(
        runner: &Signer,
        work: &Path,
        java: &Path,
        jar: &Path,
        name: &str,
        changes: &[(&str, Option<&str>)],
    ) {
        let out = work.join(format!("{name}.apk"));
        let idsig = work.join(format!("{name}.apk.idsig"));
        let (code, log) = runner.run(changes);
        assert_eq!(code, Some(0i32), "v4 signing failed\n{log}");
        assert!(
            out.is_file() && idsig.is_file(),
            "v4 run wrote no apk or idsig\n{log}"
        );
        let suffix = format!("{name}.apk.idsig");
        assert!(
            log.lines().any(|line| line
                .find("wrote ")
                .is_some_and(|at| line[at..].contains(&suffix))),
            "log misses the idsig path\n{log}"
        );
        let verify = Command::new(java)
            .arg("-jar")
            .arg(jar)
            .args(["verify", "-v", "--v4-signature-file"])
            .arg(&idsig)
            .arg(&out)
            .run_output()
            .expect("apksigner runs");
        let text = combined(&verify);
        assert!(
            verify.status.success(),
            "apksigner rejects the v4 signature\n{text}"
        );
        assert!(
            text.contains("Verified using v4 scheme (APK Signature Scheme v4): true"),
            "v4 scheme missing\n{text}"
        );
        assert!(
            !log.contains(STORE_SECRET)
                && !dx_testing::contains_bytes(
                    &fs::read(&idsig).expect("idsig"),
                    STORE_SECRET.as_bytes()
                ),
            "password reached the log or idsig"
        );
    }

    #[test]
    fn signs_verifies_and_refuses() {
        let scratch = dx_test_scratch::scratch("sign").expect("scratch");
        let work = scratch.path();
        let javabase = javabase();
        let java = real_path(&dx_testing::env_file("SIGN_JAVA"));
        let jar = dx_testing::env_file("SIGN_APKSIGNER_JAR");
        let zipalign = dx_testing::env_file("SIGN_ZIPALIGN");
        let unsigned = dx_testing::env_file("SIGN_UNSIGNED");
        let malformed = dx_testing::env_file("SIGN_MALFORMED");
        let keystore = work.join("test.jks");
        let store_pass = work.join("store.pass");
        let signed = work.join("signed.apk");
        let idsig = work.join("signed.apk.idsig");
        keygen(
            &javabase,
            &[
                "-keystore",
                &path_text(&keystore),
                "-storetype",
                "PKCS12",
                "-alias",
                "dxtest",
                "-keyalg",
                "RSA",
                "-keysize",
                "2048",
                "-validity",
                "2",
                "-dname",
                "CN=dx disposable test key",
                "-storepass",
                STORE_SECRET,
            ],
        );
        fs::write(&store_pass, format!("{STORE_SECRET}\n")).expect("store pass");
        let wrong_pass = work.join("wrong.pass");
        fs::write(&wrong_pass, "wrong-secret\n").expect("wrong pass");
        let runner = Signer::new(
            dx_testing::env_file("SIGN_SIGNER"),
            vec![
                ("BUILD_WORKING_DIRECTORY", path_text(work)),
                ("DX_SIGN_APK", path_text(&unsigned)),
                ("DX_SIGN_ZIPALIGN", path_text(&zipalign)),
                ("DX_SIGN_APKSIGNER_JAR", path_text(&jar)),
                ("DX_SIGN_JAVA", path_text(&java)),
                ("DX_SIGN_SCHEMES", "v1,v2,v3".to_owned()),
                ("DX_SIGN_KEYSTORE", path_text(&keystore)),
                ("DX_SIGN_STORE_PASS_FILE", path_text(&store_pass)),
                ("DX_SIGN_KEY_ALIAS", "dxtest".to_owned()),
                ("DX_SIGN_OUT", path_text(&signed)),
            ],
        );

        assert!(
            !apksigner(&java, &jar, &["verify"], &unsigned)
                .status
                .success(),
            "fixture is already signed"
        );

        fs::write(&idsig, "stale").expect("stale idsig");
        let (code, log) = runner.run(&[]);
        assert_eq!(code, Some(0i32), "signing failed\n{log}");
        assert!(signed.is_file(), "no signed apk written");
        assert!(!idsig.exists(), "stale idsig survived a run without v4");
        let verify = apksigner(
            &java,
            &jar,
            &["verify", "--verbose", "--print-certs"],
            &signed,
        );
        let verify_text = combined(&verify);
        assert!(
            verify.status.success(),
            "apksigner rejects the signed apk\n{verify_text}"
        );
        assert!(
            verify_text.contains("Verified using v3 scheme (APK Signature Scheme v3): true"),
            "v3 scheme missing\n{verify_text}"
        );
        assert!(
            verify_text.contains("CN=dx disposable test key"),
            "runner is not the supplied test identity\n{verify_text}"
        );
        let aligned = Command::new(&zipalign)
            .args(["-c", "-p", "4"])
            .arg(&signed)
            .run_output()
            .expect("zipalign runs");
        assert!(aligned.status.success(), "signed apk is not aligned");
        assert!(!log.contains(STORE_SECRET), "password reached the log");
        let extracted = work.join("x");
        extract(&javabase, &signed, &extracted);
        assert!(
            extracted.join("AndroidManifest.xml").is_file(),
            "signed apk did not extract"
        );
        assert!(
            !tree_contains(&extracted, STORE_SECRET),
            "password reached the apk"
        );
        assert_ne!(
            fs::read(&unsigned).expect("unsigned"),
            fs::read(&signed).expect("signed"),
            "signed apk equals the unsigned input"
        );

        let out_v4: PathBuf = work.join("v4.apk");
        let out_v3_v4: PathBuf = work.join("v34.apk");
        let runner = &runner;
        let java = &java;
        let jar = &jar;
        thread::scope(|scope| {
            let first_task = scope.spawn(|| {
                assert_v4(
                    runner,
                    work,
                    java,
                    jar,
                    "v4",
                    &[
                        ("DX_SIGN_SCHEMES", Some("v2,v4")),
                        ("DX_SIGN_OUT", Some(&path_text(&out_v4))),
                    ],
                );
            });
            let second_task = scope.spawn(|| {
                assert_v4(
                    runner,
                    work,
                    java,
                    jar,
                    "v34",
                    &[
                        ("DX_SIGN_SCHEMES", Some("v3,v4")),
                        ("DX_SIGN_OUT", Some(&path_text(&out_v3_v4))),
                    ],
                );
            });
            let outputs: [&Path; 2] = [&signed, &idsig];
            let fails =
                |label: &str, pattern: &str, want: i32, changes: &[(&str, Option<&str>)]| {
                    let _log = runner.expect_failure(&outputs, label, pattern, want, changes);
                };
            let wrong_pass_text = path_text(&wrong_pass);
            let missing_jks = path_text(&work.join("missing.jks"));
            let missing_pass = path_text(&work.join("missing.pass"));
            let none = path_text(&work.join("none"));
            fails(
                "wrong password",
                "could not sign",
                1,
                &[("DX_SIGN_STORE_PASS_FILE", Some(&wrong_pass_text))],
            );
            fails(
                "wrong alias",
                "could not sign",
                1,
                &[("DX_SIGN_KEY_ALIAS", Some("nokey"))],
            );
            fails(
                "missing keystore",
                "no keystore at",
                2,
                &[("DX_SIGN_KEYSTORE", Some(&missing_jks))],
            );
            fails(
                "missing password file",
                "no password file at",
                2,
                &[("DX_SIGN_STORE_PASS_FILE", Some(&missing_pass))],
            );
            fails(
                "unset keystore",
                "DX_SIGN_KEYSTORE is not set",
                2,
                &[("DX_SIGN_KEYSTORE", None)],
            );
            fails(
                "malformed package",
                "zipalign rejected",
                1,
                &[("DX_SIGN_APK", Some(&path_text(&malformed)))],
            );
            fails(
                "missing zipalign",
                "no zipalign",
                127,
                &[("DX_SIGN_ZIPALIGN", Some(&none))],
            );
            fails(
                "missing apksigner",
                "no apksigner",
                127,
                &[("DX_SIGN_APKSIGNER_JAR", Some(&none))],
            );
            fails(
                "missing java runtime",
                "no java runtime",
                127,
                &[("DX_SIGN_JAVA", Some(&none))],
            );
            fails(
                "v4 only",
                "v4 needs v2 or v3",
                2,
                &[("DX_SIGN_SCHEMES", Some("v4"))],
            );
            first_task.join().expect("v4 thread");
            second_task.join().expect("v34 thread");
        });
    }
}
