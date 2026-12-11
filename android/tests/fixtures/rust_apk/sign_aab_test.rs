//! Signs an aab through the dx runner and checks the signature, secrecy and every refusal path.

#[cfg(test)]
mod sign_support;

#[cfg(test)]
mod tests {
    use crate::sign_support::{
        STORE_SECRET, Signer, combined, extract, java_tool, javabase, keygen, tree_contains,
    };
    use dx_testing::CommandExt as _;
    use dx_testing::path_text;
    use std::fs;
    use std::path::Path;
    use std::process::{Command, Output};
    use std::thread;

    const GERMAN: [(&str, Option<&str>); 3] = [
        ("LANG", Some("de_DE.UTF-8")),
        ("LC_ALL", Some("de_DE.UTF-8")),
        (
            "JAVA_TOOL_OPTIONS",
            Some("-Duser.language=de -Duser.country=DE"),
        ),
    ];

    #[cfg(unix)]
    fn symlink(target: &Path, link: &Path) {
        std::os::unix::fs::symlink(target, link).expect("symlink");
    }

    #[cfg(windows)]
    fn symlink(target: &Path, link: &Path) {
        std::os::windows::fs::symlink_file(target, link).expect("symlink");
    }

    fn jarsigner(javabase: &Path, args: &[&str], bundle: &Path) -> Output {
        Command::new(java_tool(javabase, "jarsigner"))
            .args(["-verify"])
            .args(args)
            .arg(bundle)
            .run_output()
            .expect("jarsigner runs")
    }

    fn verified(javabase: &Path, bundle: &Path, what: &str) -> String {
        let run = jarsigner(javabase, &["-verbose", "-certs"], bundle);
        let text = combined(&run);
        assert!(run.status.success(), "jarsigner rejects the {what}\n{text}");
        text
    }

    fn assert_identity(text: &str, name: &str, algorithm: &str) {
        assert!(
            text.contains(name),
            "runner is not the supplied test identity {name}\n{text}"
        );
        assert!(
            text.contains(&format!("Signature algorithm: {algorithm}")),
            "signature is not {algorithm}\n{text}"
        );
    }

    fn signs(runner: &Signer, what: &str, changes: &[(&str, Option<&str>)]) {
        let (code, log) = runner.run(changes);
        assert_eq!(code, Some(0i32), "{what}\n{log}");
    }

    fn fails(
        runner: &Signer,
        out: &Path,
        label: &str,
        pattern: &str,
        want: i32,
        changes: &[(&str, Option<&str>)],
    ) {
        let out_text = path_text(out);
        let mut all = vec![("DX_SIGN_OUT", Some(out_text.as_str()))];
        all.extend_from_slice(changes);
        let failure = runner.expect_failure(&[out], label, pattern, want, &all);
        assert!(
            !failure.contains(STORE_SECRET),
            "{label} leaked the password"
        );
    }

    fn is_verified(text: &str) -> bool {
        text.lines().any(|line| line.starts_with("jar verified"))
    }

    #[test]
    fn signs_verifies_and_refuses() {
        let scratch = dx_test_scratch::scratch("sign").expect("scratch");
        let work = scratch.path();
        let javabase = javabase();
        let signer_bin = dx_testing::env_file("SIGN_SIGNER");
        let unsigned = dx_testing::env_file("SIGN_UNSIGNED");
        let malformed = dx_testing::env_file("SIGN_MALFORMED");
        let bundletool = dx_testing::env_file("SIGN_BUNDLETOOL");
        let keystore = work.join("test.jks");
        let store_pass = work.join("store.pass");
        let signed = work.join("signed.aab");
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
            signer_bin,
            vec![
                ("BUILD_WORKING_DIRECTORY", path_text(work)),
                ("DX_SIGN_AAB", path_text(&unsigned)),
                ("DX_SIGN_BUNDLETOOL", path_text(&bundletool)),
                ("DX_SIGN_JAVABASE", path_text(&javabase)),
                ("DX_SIGN_KEYSTORE", path_text(&keystore)),
                ("DX_SIGN_STORE_PASS_FILE", path_text(&store_pass)),
                ("DX_SIGN_KEY_ALIAS", "dxtest".to_owned()),
                ("DX_SIGN_OUT", path_text(&signed)),
            ],
        );

        assert!(
            !is_verified(&combined(&jarsigner(&javabase, &[], &unsigned))),
            "fixture is already signed"
        );

        let (code, log) = runner.run(&[]);
        assert_eq!(code, Some(0i32), "signing failed\n{log}");
        assert!(signed.is_file(), "no signed bundle written");
        let verify = verified(&javabase, &signed, "signed bundle");
        assert!(
            is_verified(&verify),
            "signed bundle does not verify\n{verify}"
        );
        assert_identity(&verify, "CN=dx disposable test key", "SHA256withRSA");
        let validate = Command::new(&bundletool)
            .arg(format!("--jvm_flag=-Djava.io.tmpdir={}", path_text(work)))
            .arg("validate")
            .arg(format!("--bundle={}", path_text(&signed)))
            .run_output()
            .expect("bundletool runs");
        assert!(
            validate.status.success(),
            "bundletool rejects the signed bundle"
        );
        assert!(!log.contains(STORE_SECRET), "password reached the log");
        let extracted = work.join("x");
        extract(&javabase, &signed, &extracted);
        assert!(
            extracted
                .join("base/manifest/AndroidManifest.xml")
                .is_file(),
            "signed bundle did not extract"
        );
        assert!(
            !tree_contains(&extracted, STORE_SECRET),
            "password reached the bundle"
        );
        assert_ne!(
            fs::read(&unsigned).expect("unsigned"),
            fs::read(&signed).expect("signed"),
            "signed bundle equals the unsigned input"
        );
        let presigned = work.join("presigned.aab");
        let _bytes = fs::copy(&signed, &presigned).expect("presigned copy");
        let presigned_text = path_text(&presigned);
        let ec = work.join("ec.jks");
        let split = work.join("split.jks");
        let split_text = path_text(&split);
        let key_pass = work.join("key.pass");
        fs::write(&key_pass, "dx-key-secret\n").expect("key pass");
        let wrong_text = path_text(&wrong_pass);
        let missing_jks = path_text(&work.join("missing.jks"));
        let missing_pass = path_text(&work.join("missing.pass"));
        let none = path_text(&work.join("none"));
        let unsigned_text = path_text(&unsigned);
        let malformed_text = path_text(&malformed);
        let runner = &runner;
        let javabase = &javabase;

        thread::scope(|scope| {
            let mut tasks = Vec::new();
            tasks.push(scope.spawn(|| {
                let keypass_out = path_text(&work.join("keypass.aab"));
                signs(
                    runner,
                    "signing with a key password file failed",
                    &[
                        ("DX_SIGN_KEY_PASS_FILE", Some(&path_text(&store_pass))),
                        ("DX_SIGN_OUT", Some(&keypass_out)),
                    ],
                );
            }));
            tasks.push(scope.spawn(|| {
                keygen(
                    javabase,
                    &[
                        "-keystore",
                        &path_text(&ec),
                        "-storetype",
                        "PKCS12",
                        "-alias",
                        "dxec",
                        "-keyalg",
                        "EC",
                        "-groupname",
                        "secp256r1",
                        "-validity",
                        "2",
                        "-dname",
                        "CN=dx disposable ec key",
                        "-storepass",
                        STORE_SECRET,
                    ],
                );
                let ec_out = work.join("ec.aab");
                signs(
                    runner,
                    "signing with an EC key failed",
                    &[
                        ("DX_SIGN_KEYSTORE", Some(&path_text(&ec))),
                        ("DX_SIGN_KEY_ALIAS", Some("dxec")),
                        ("DX_SIGN_OUT", Some(&path_text(&ec_out))),
                    ],
                );
                let ec_verify = verified(javabase, &ec_out, "EC-signed bundle");
                assert_identity(&ec_verify, "CN=dx disposable ec key", "SHA256withECDSA");
            }));
            tasks.push(scope.spawn(|| {
                let german_out = path_text(&work.join("german.aab"));
                let mut german = GERMAN.to_vec();
                german.push(("DX_SIGN_OUT", Some(&german_out)));
                signs(runner, "signing under a German locale failed", &german);
                let resigned_out = path_text(&work.join("german-resigned.aab"));
                let mut resigned = GERMAN.to_vec();
                resigned.push(("DX_SIGN_AAB", Some(&presigned_text)));
                resigned.push(("DX_SIGN_OUT", Some(&resigned_out)));
                let (resigned_code, resigned_log) = runner.run(&resigned);
                assert!(
                    resigned_code != Some(0i32) && resigned_log.contains("is already signed"),
                    "an already-signed bundle passed under a German locale\n{resigned_log}"
                );
                fails(
                    runner,
                    &work.join("fail-signed.aab"),
                    "signed input",
                    "is already signed",
                    1,
                    &[("DX_SIGN_AAB", Some(&presigned_text))],
                );
            }));
            tasks.push(scope.spawn(|| {
                keygen(
                    javabase,
                    &[
                        "-keystore",
                        &split_text,
                        "-storetype",
                        "JKS",
                        "-alias",
                        "dxsplit",
                        "-keyalg",
                        "RSA",
                        "-keysize",
                        "2048",
                        "-validity",
                        "2",
                        "-dname",
                        "CN=dx disposable split key",
                        "-storepass",
                        STORE_SECRET,
                        "-keypass",
                        "dx-key-secret",
                    ],
                );
                let split_out = path_text(&work.join("split.aab"));
                signs(
                    runner,
                    "signing with a separate key password failed",
                    &[
                        ("DX_SIGN_KEYSTORE", Some(&split_text)),
                        ("DX_SIGN_KEY_ALIAS", Some("dxsplit")),
                        ("DX_SIGN_KEY_PASS_FILE", Some(&path_text(&key_pass))),
                        ("DX_SIGN_OUT", Some(&split_out)),
                    ],
                );
                fails(
                    runner,
                    &work.join("fail-split.aab"),
                    "separate key password without a key password file",
                    "could not sign",
                    1,
                    &[
                        ("DX_SIGN_KEY_PASS_FILE", None),
                        ("DX_SIGN_KEYSTORE", Some(&split_text)),
                        ("DX_SIGN_KEY_ALIAS", Some("dxsplit")),
                    ],
                );
            }));
            tasks.push(scope.spawn(|| {
                fails(
                    runner,
                    &work.join("fail-password.aab"),
                    "wrong password",
                    "could not sign",
                    1,
                    &[("DX_SIGN_STORE_PASS_FILE", Some(&wrong_text))],
                );
                fails(
                    runner,
                    &work.join("fail-alias.aab"),
                    "wrong alias",
                    "could not sign",
                    1,
                    &[("DX_SIGN_KEY_ALIAS", Some("nokey"))],
                );
            }));
            tasks.push(scope.spawn(|| {
                fails(
                    runner,
                    &work.join("fail-malformed.aab"),
                    "malformed bundle",
                    "bundletool validate rejects",
                    1,
                    &[("DX_SIGN_AAB", Some(&malformed_text))],
                );
                fails(
                    runner,
                    &work.join("fail-overwrite.aab"),
                    "overwrite input",
                    "must not overwrite the input",
                    2,
                    &[("DX_SIGN_OUT", Some(&unsigned_text))],
                );
                let link = work.join("link.aab");
                symlink(&unsigned, &link);
                let link_text = path_text(&link);
                fails(
                    runner,
                    &work.join("fail-link.aab"),
                    "overwrite input through a symlink",
                    "must not overwrite the input",
                    2,
                    &[("DX_SIGN_OUT", Some(&link_text))],
                );
                assert_eq!(
                    fs::read(&unsigned).expect("unsigned"),
                    fs::read(&link).expect("link"),
                    "overwrite through a symlink replaced the input"
                );
            }));
            tasks.push(scope.spawn(|| {
                fails(
                    runner,
                    &work.join("fail-keystore.aab"),
                    "missing keystore",
                    "no keystore at",
                    2,
                    &[("DX_SIGN_KEYSTORE", Some(&missing_jks))],
                );
                fails(
                    runner,
                    &work.join("fail-store-pass.aab"),
                    "missing password file",
                    "no password file at",
                    2,
                    &[("DX_SIGN_STORE_PASS_FILE", Some(&missing_pass))],
                );
                fails(
                    runner,
                    &work.join("fail-key-pass.aab"),
                    "missing key password file",
                    "no key password file at",
                    2,
                    &[("DX_SIGN_KEY_PASS_FILE", Some(&missing_pass))],
                );
                fails(
                    runner,
                    &work.join("fail-unset-keystore.aab"),
                    "unset keystore",
                    "DX_SIGN_KEYSTORE is not set",
                    2,
                    &[("DX_SIGN_KEYSTORE", None)],
                );
                fails(
                    runner,
                    &work.join("fail-unset-alias.aab"),
                    "unset alias",
                    "DX_SIGN_KEY_ALIAS is not set",
                    2,
                    &[("DX_SIGN_KEY_ALIAS", None)],
                );
                fails(
                    runner,
                    &work.join("fail-bundletool.aab"),
                    "missing bundletool",
                    "no bundletool",
                    127,
                    &[("DX_SIGN_BUNDLETOOL", Some(&none))],
                );
                fails(
                    runner,
                    &work.join("fail-jarsigner.aab"),
                    "missing jarsigner",
                    "no jarsigner",
                    127,
                    &[("DX_SIGN_JAVABASE", Some(&none))],
                );
            }));
            for task in tasks {
                task.join().expect("signing case thread");
            }
        });
    }
}
