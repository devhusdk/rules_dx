use super::error::MavenError;
use pgp::composed::{
    ArmorOptions, Deserializable as _, DetachedSignature, EncryptionCaps, KeyType,
    SecretKeyParamsBuilder, SignedPublicKey, SubkeyParamsBuilder,
};
use pgp::crypto::hash::HashAlgorithm;
use pgp::crypto::sym::SymmetricKeyAlgorithm;
use pgp::types::{S2kParams, StringToKey, Timestamp};
use rand::rngs::StdRng;
use rand::{Rng as _, SeedableRng as _};
use std::sync::OnceLock;

mod api;
mod classified;
mod coordinates;
mod gate;
mod launch;
mod pom;
mod repo;
mod signing;
mod upload;

const PASSPHRASE: &str = "maven-test-passphrase";

fn maven_verify_detached(public_armored: &str, data: &[u8], asc: &str) -> Result<(), MavenError> {
    let (public, _) = SignedPublicKey::from_armor_single(public_armored.as_bytes())
        .map_err(MavenError::SigningKey)?;
    let (signature, _) =
        DetachedSignature::from_armor_single(asc.as_bytes()).map_err(MavenError::Signature)?;
    if signature.verify(&public, data).is_ok()
        || public
            .public_subkeys
            .iter()
            .any(|sub| signature.verify(sub, data).is_ok())
    {
        Ok(())
    } else {
        Err(MavenError::SignatureMismatch)
    }
}

pub(crate) fn central_pom(group: &str, artifact: &str, version: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<project xmlns=\"http://maven.apache.org/POM/4.0.0\">\n  <modelVersion>4.0.0</modelVersion>\n  <groupId>{group}</groupId>\n  <artifactId>{artifact}</artifactId>\n  <version>{version}</version>\n  <packaging>jar</packaging>\n  <name>{artifact}</name>\n  <description>Test &amp; demo.</description>\n  <url>https://example.com/{artifact}</url>\n  <licenses><license><name>MIT</name></license></licenses>\n  <developers><developer><name>dx</name></developer></developers>\n  <scm>\n    <connection>scm:git:https://example.com/{artifact}.git</connection>\n    <developerConnection>scm:git:ssh://git@example.com/{artifact}.git</developerConnection>\n    <url>https://example.com/{artifact}</url>\n  </scm>\n</project>\n"
    )
}

fn test_key(signing_subkey: bool) -> (String, String) {
    static WITH_SUBKEY: OnceLock<(String, String)> = OnceLock::new();
    static PRIMARY_ONLY: OnceLock<(String, String)> = OnceLock::new();
    let cell = if signing_subkey {
        &WITH_SUBKEY
    } else {
        &PRIMARY_ONLY
    };
    cell.get_or_init(|| generate_test_key(signing_subkey))
        .clone()
}

fn key_created() -> Timestamp {
    Timestamp::from_secs(1_700_000_000)
}

fn cheap_s2k(rng: &mut StdRng) -> S2kParams {
    let mut iv = [0u8; 16];
    rng.fill(&mut iv[..]);
    S2kParams::Cfb {
        sym_alg: SymmetricKeyAlgorithm::AES128,
        s2k: StringToKey::new_iterated(rng, HashAlgorithm::Sha256, 0),
        iv: iv.to_vec().into(),
    }
}

fn generate_test_key(signing_subkey: bool) -> (String, String) {
    let mut rng = StdRng::seed_from_u64(u64::from(signing_subkey));
    let mut params = SecretKeyParamsBuilder::default();
    let _unused1 = params
        .key_type(KeyType::Ed25519Legacy)
        .can_certify(true)
        .can_sign(!signing_subkey)
        .can_encrypt(EncryptionCaps::None)
        .created_at(key_created())
        .passphrase(Some(PASSPHRASE.to_owned()))
        .s2k(Some(cheap_s2k(&mut rng)))
        .primary_user_id("dx maven test <maven-test@example.invalid>".into());
    if signing_subkey {
        let mut sub = SubkeyParamsBuilder::default();
        let _unused2 = sub
            .key_type(KeyType::Ed25519Legacy)
            .can_sign(true)
            .can_encrypt(EncryptionCaps::None)
            .created_at(key_created())
            .passphrase(Some(PASSPHRASE.to_owned()))
            .s2k(Some(cheap_s2k(&mut rng)));
        let _unused3 = params.subkeys(vec![sub.build().expect("subkey params")]);
    }
    let secret = params
        .build()
        .expect("key params")
        .generate(&mut rng)
        .expect("generate key");
    let public = secret.to_public_key();
    (
        secret
            .to_armored_string(ArmorOptions::default())
            .expect("armor secret"),
        public
            .to_armored_string(ArmorOptions::default())
            .expect("armor public"),
    )
}
