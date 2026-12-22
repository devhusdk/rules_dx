use crate::sign_support::{
    STORE_SECRET, Signer, combined, extract, java_tool, javabase, keygen, tree_contains,
};
use dx_testing::CommandExt as _;
use dx_testing::path_text;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn jarsigner(javabase: &Path, args: &[&str], bundle: &Path) -> Output {
    Command::new(java_tool(javabase, "jarsigner"))
        .args(["-verify"])
        .args(args)
        .arg(bundle)
        .run_output()
        .expect("jarsigner runs")
}

pub(crate) fn verified(javabase: &Path, bundle: &Path, what: &str) -> String {
    let run = jarsigner(javabase, &["-verbose", "-certs"], bundle);
    let text = combined(&run);
    assert!(run.status.success(), "jarsigner rejects the {what}\n{text}");
    text
}

pub(crate) fn assert_identity(text: &str, name: &str, algorithm: &str) {
    assert!(
        text.contains(name),
        "runner is not the supplied test identity {name}\n{text}"
    );
    assert!(
        text.contains(&format!("Signature algorithm: {algorithm}")),
        "signature is not {algorithm}\n{text}"
    );
}

fn is_verified(text: &str) -> bool {
    text.lines().any(|line| line.starts_with("jar verified"))
}

pub(crate) struct Bundle {
    bundletool: PathBuf,
    pub(crate) javabase: PathBuf,
    pub(crate) runner: Signer,
    pub(crate) signed: PathBuf,
    pub(crate) unsigned: PathBuf,
}

impl Bundle {
    pub(crate) fn new(work: &Path) -> Self {
        let javabase = javabase();
        let unsigned = dx_testing::env_file("SIGN_UNSIGNED");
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
        let runner = Signer::new(
            dx_testing::env_file("SIGN_SIGNER"),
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
        Self {
            bundletool,
            javabase,
            runner,
            signed,
            unsigned,
        }
    }

    pub(crate) fn signs_and_verifies(&self, work: &Path) {
        let Self {
            ref bundletool,
            ref javabase,
            ref runner,
            ref signed,
            ref unsigned,
        } = *self;
        assert!(
            !is_verified(&combined(&jarsigner(javabase, &[], unsigned))),
            "fixture is already signed"
        );

        let (code, log) = runner.run(&[]);
        assert_eq!(code, Some(0i32), "signing failed\n{log}");
        assert!(signed.is_file(), "no signed bundle written");
        let verify = verified(javabase, signed, "signed bundle");
        assert!(
            is_verified(&verify),
            "signed bundle does not verify\n{verify}"
        );
        assert_identity(&verify, "CN=dx disposable test key", "SHA256withRSA");
        let validate = Command::new(bundletool)
            .arg(format!("--jvm_flag=-Djava.io.tmpdir={}", path_text(work)))
            .arg("validate")
            .arg(format!("--bundle={}", path_text(signed)))
            .run_output()
            .expect("bundletool runs");
        assert!(
            validate.status.success(),
            "bundletool rejects the signed bundle"
        );
        assert!(!log.contains(STORE_SECRET), "password reached the log");
        let extracted = work.join("x");
        extract(javabase, signed, &extracted);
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
            fs::read(unsigned).expect("unsigned"),
            fs::read(signed).expect("signed"),
            "signed bundle equals the unsigned input"
        );
    }
}
