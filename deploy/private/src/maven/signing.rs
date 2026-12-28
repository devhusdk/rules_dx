use super::error::MavenError;
use pgp::composed::{
    ArmorOptions, Deserializable as _, DetachedSignature, SignedSecretKey, SignedSecretSubKey,
};
use pgp::crypto::hash::HashAlgorithm;
use pgp::packet::{SecretKey, SecretSubkey, Signature, SignatureType};
use pgp::types::{Duration, KeyDetails as _, Password, Timestamp};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

enum MavenSigningKey {
    Primary(SecretKey),
    Subkey(SecretSubkey),
}

fn latest_binding(sub: &SignedSecretSubKey) -> Option<&Signature> {
    sub.signatures
        .iter()
        .filter(|signature| signature.typ() == Some(SignatureType::SubkeyBinding))
        .max_by_key(|signature| signature.created().map(Timestamp::as_secs))
}

fn is_usable(sub: &SignedSecretSubKey, now: Timestamp) -> bool {
    let revoked = sub
        .signatures
        .iter()
        .any(|signature| signature.typ() == Some(SignatureType::SubkeyRevocation));
    let lifetime = latest_binding(sub)
        .and_then(Signature::key_expiration_time)
        .map_or(0, Duration::as_secs);
    let expired =
        lifetime > 0 && sub.key.created_at().as_secs().saturating_add(lifetime) <= now.as_secs();
    !revoked && !expired
}

pub(crate) struct MavenSigner {
    key: MavenSigningKey,
}

impl MavenSigner {
    pub(crate) fn from_armored(key: &str, passphrase: &str) -> Result<Self, MavenError> {
        let (secret, _) =
            SignedSecretKey::from_armor_single(key.as_bytes()).map_err(MavenError::SigningKey)?;
        let password = Password::from(passphrase);
        let signing: Vec<SignedSecretSubKey> = secret
            .secret_subkeys
            .into_iter()
            .filter(|sub| latest_binding(sub).is_some_and(|binding| binding.key_flags().sign()))
            .collect();
        let mut key_next = if signing.is_empty() {
            MavenSigningKey::Primary(secret.primary_key)
        } else {
            let now = Timestamp::now();
            signing
                .into_iter()
                .filter(|sub| is_usable(sub, now))
                .max_by_key(|sub| sub.key.created_at().as_secs())
                .map(|sub| MavenSigningKey::Subkey(sub.key))
                .ok_or(MavenError::NoUsableSubkey)?
        };
        let unlocked = match key_next {
            MavenSigningKey::Primary(ref mut primary) => primary.remove_password(&password),
            MavenSigningKey::Subkey(ref mut sub) => sub.remove_password(&password),
        };
        unlocked.map_err(MavenError::Passphrase)?;
        Ok(Self { key: key_next })
    }

    pub(super) fn verify(&self, data: &[u8], asc: &str) -> Result<(), MavenError> {
        let (signature, _) =
            DetachedSignature::from_armor_single(asc.as_bytes()).map_err(MavenError::Signature)?;
        let ok = match self.key {
            MavenSigningKey::Primary(ref key) => signature.verify(&key.public_key(), data).is_ok(),
            MavenSigningKey::Subkey(ref key) => signature.verify(&key.public_key(), data).is_ok(),
        };
        if ok {
            Ok(())
        } else {
            Err(MavenError::SignatureMismatch)
        }
    }
}

pub(crate) fn maven_sign_detached(signer: &MavenSigner, path: &Path) -> io::Result<PathBuf> {
    let data = fs::read(path)?;
    let fail = |_| io::Error::other(format!("maven signing: cannot sign {}", path.display()));
    let rng = rand::thread_rng();
    let empty = Password::empty();
    let signature = match signer.key {
        MavenSigningKey::Primary(ref key) => DetachedSignature::sign_binary_data(
            rng,
            key,
            &empty,
            HashAlgorithm::Sha256,
            data.as_slice(),
        ),
        MavenSigningKey::Subkey(ref key) => DetachedSignature::sign_binary_data(
            rng,
            key,
            &empty,
            HashAlgorithm::Sha256,
            data.as_slice(),
        ),
    }
    .map_err(fail)?;
    let armored = signature
        .to_armored_string(ArmorOptions::default())
        .map_err(fail)?;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".asc");
    let out = path.with_file_name(name);
    fs::write(&out, armored.as_bytes())?;
    Ok(out)
}
