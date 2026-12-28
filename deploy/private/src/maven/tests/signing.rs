use super::{PASSPHRASE, maven_verify_detached, test_key};
use crate::maven::error::MavenError;
use crate::maven::signing::{MavenSigner, maven_sign_detached};
use crate::test_support::scratch_dir;
use pgp::composed::{
    ArmorOptions, Deserializable as _, DetachedSignature, EncryptionCaps, KeyType,
    SecretKeyParamsBuilder, SignedSecretKey, SubkeyParamsBuilder,
};
use pgp::crypto::hash::HashAlgorithm;
use pgp::packet::{SignatureConfig, SignatureType, Subpacket, SubpacketData};
use pgp::types::{Duration, KeyDetails as _, Password, Timestamp};
use rand::SeedableRng as _;
use rand::rngs::StdRng;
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

fn rotated_key() -> SignedSecretKey {
    let mut rng = StdRng::seed_from_u64(7);
    let subkey = |created: u32| {
        SubkeyParamsBuilder::default()
            .key_type(KeyType::Ed25519Legacy)
            .can_sign(true)
            .can_encrypt(EncryptionCaps::None)
            .created_at(Timestamp::from_secs(created))
            .build()
            .expect("subkey params")
    };
    SecretKeyParamsBuilder::default()
        .key_type(KeyType::Ed25519Legacy)
        .can_certify(true)
        .can_encrypt(EncryptionCaps::None)
        .created_at(Timestamp::from_secs(1_700_000_000))
        .primary_user_id("dx maven test <maven-test@example.invalid>".into())
        .subkeys(vec![subkey(1_700_000_000), subkey(1_700_000_100)])
        .build()
        .expect("key params")
        .generate(&mut rng)
        .expect("generate key")
}

fn sign_again(key: &mut SignedSecretKey, subkey: usize, typ: SignatureType, lifetime: Option<u32>) {
    let mut config = SignatureConfig::v4(typ, key.primary_key.algorithm(), HashAlgorithm::Sha256);
    let mut packets = vec![
        SubpacketData::SignatureCreationTime(Timestamp::from_secs(4_000_000_000)),
        SubpacketData::KeyFlags(key.secret_subkeys[subkey].signatures[0].key_flags()),
    ];
    packets
        .extend(lifetime.map(|secs| SubpacketData::KeyExpirationTime(Duration::from_secs(secs))));
    config.hashed_subpackets = packets
        .into_iter()
        .map(|data| Subpacket::regular(data).expect("subpacket"))
        .collect();
    let signature = config
        .sign_subkey_binding(
            &key.primary_key,
            key.primary_key.public_key(),
            &Password::empty(),
            key.secret_subkeys[subkey].key.public_key(),
        )
        .expect("sign binding");
    key.secret_subkeys[subkey].signatures.push(signature);
}

fn signed_by(key: &SignedSecretKey) -> Result<usize, MavenError> {
    let armored = key
        .to_armored_string(ArmorOptions::default())
        .expect("armor");
    let signer = MavenSigner::from_armored(&armored, "")?;
    let scratch = scratch_dir();
    let file = scratch.path().join("a.jar");
    fs::write(&file, b"payload").expect("write");
    let asc = fs::read_to_string(maven_sign_detached(&signer, &file).expect("sign")).expect("asc");
    let (signature, _) = DetachedSignature::from_armor_single(asc.as_bytes()).expect("signature");
    Ok(key
        .secret_subkeys
        .iter()
        .position(|sub| {
            signature
                .signature
                .verify(sub.key.public_key(), &b"payload"[..])
                .is_ok()
        })
        .expect("a subkey signed"))
}

#[test]
fn maven_signer_takes_the_newest_subkey_that_is_neither_revoked_nor_expired() {
    let mut key = rotated_key();
    assert_eq!(signed_by(&key).expect("both usable"), 1);
    sign_again(&mut key, 1, SignatureType::SubkeyRevocation, None);
    assert_eq!(signed_by(&key).expect("one revoked"), 0);
    sign_again(&mut key, 0, SignatureType::SubkeyBinding, Some(1));
    assert!(matches!(signed_by(&key), Err(MavenError::NoUsableSubkey)));
}
