use super::{PASSPHRASE, maven_verify_detached, test_key};
use crate::maven::error::MavenError;
use crate::maven::signing::{MavenSigner, maven_sign_detached};
use crate::test_support::scratch_dir;
use std::fs;

#[test]
fn maven_verify_accepts_gnupg_fixture() {
    let public = fs::read_to_string(dx_testing::env_file("MAVEN_GNUPG_PUBKEY")).expect("pubkey");
    let payload = fs::read(dx_testing::env_file("MAVEN_GNUPG_PAYLOAD")).expect("payload");
    let asc = fs::read_to_string(dx_testing::env_file("MAVEN_GNUPG_SIGNATURE")).expect("asc");
    maven_verify_detached(&public, &payload, &asc).expect("gnupg signature verifies");
    let mut flipped = payload;
    flipped[0] ^= 1;
    assert!(matches!(
        maven_verify_detached(&public, &flipped, &asc),
        Err(MavenError::SignatureMismatch)
    ));
}

#[test]
fn maven_signer_verify_rejects_a_bad_signature() {
    let scratch = scratch_dir();
    let (secret, _) = test_key(true);
    let signer = MavenSigner::from_armored(&secret, PASSPHRASE).expect("signer");
    let (other, _) = test_key(false);
    let other_checked = MavenSigner::from_armored(&other, PASSPHRASE).expect("other signer");
    let file = scratch.path().join("a.jar");
    fs::write(&file, b"payload").expect("write");
    let asc = fs::read_to_string(maven_sign_detached(&signer, &file).expect("sign")).expect("asc");
    signer.verify(b"payload", &asc).expect("good signature");
    assert!(signer.verify(b"tampered", &asc).is_err());
    assert!(other_checked.verify(b"payload", &asc).is_err());
    assert!(signer.verify(b"payload", "not armor").is_err());
}
