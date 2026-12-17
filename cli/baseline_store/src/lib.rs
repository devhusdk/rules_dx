mod config;
mod credentials;
mod grpc;
mod http;
mod key;
mod proto;

#[cfg(test)]
mod fake_cache;
#[cfg(test)]
mod lib_tests;

use core::fmt;
use std::error::Error;
use std::io::{Read as _, Write as _};
use std::path::Path;

use dx_digest::sha256_hex;
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;

use config::{Endpoint, Protocol};
use grpc::GrpcCache;
use http::HttpCache;
use proto::{ActionResult, Digest, OutputFile};

pub use key::{Key, KeyParts, env_digest, inherited_env, keyed_flags, reruns_every_test};

pub const BASELINE_FILE: &str = "dx-affected-baseline";

const MAX_BLOB: u64 = 1 << 30;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StoreError {
    #[error("remote cache setting {flag}: {reason}")]
    Config { flag: String, reason: String },
    #[error("remote cache {url} returned a baseline that does not match its digest")]
    Corrupt { url: String },
    #[error("credential helper {helper} {reason}")]
    Credentials { helper: String, reason: String },
    #[error("remote cache {url} is read-only for this run")]
    ReadOnly { url: String },
    #[error("remote cache {url}: {reason}")]
    Remote { url: String, reason: String },
}

enum Backend {
    Grpc(Box<GrpcCache>),
    Http(Box<HttpCache>),
}

pub struct Store {
    backend: Backend,
    endpoint: Endpoint,
}

impl fmt::Debug for Store {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Store")
            .field("url", &self.endpoint.url)
            .field("read_only", &self.endpoint.read_only)
            .finish_non_exhaustive()
    }
}

pub(crate) fn error_chain(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        let line = cause.to_string();
        if !text.ends_with(&line) {
            text = format!("{text}: {line}");
        }
        source = cause.source();
    }
    text
}

fn deflate(blob: &[u8], url: &str) -> Result<Vec<u8>, StoreError> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(blob)
        .and_then(|()| encoder.finish())
        .map_err(|error| StoreError::Remote {
            url: url.to_owned(),
            reason: format!("cannot compress the baseline: {error}"),
        })
}

fn inflate(packed: &[u8], url: &str) -> Result<Vec<u8>, StoreError> {
    let mut blob = Vec::new();
    let read = ZlibDecoder::new(packed)
        .take(MAX_BLOB.saturating_add(1))
        .read_to_end(&mut blob);
    match read {
        Ok(_) if u64::try_from(blob.len()).is_ok_and(|len| len <= MAX_BLOB) => Ok(blob),
        _ => Err(StoreError::Corrupt {
            url: url.to_owned(),
        }),
    }
}

fn blob_digest(blob: &[u8]) -> Digest {
    Digest {
        hash: sha256_hex(blob),
        size_bytes: i64::try_from(blob.len()).unwrap_or(i64::MAX),
    }
}

impl Store {
    #[inline]
    pub fn open(options: &[String], workspace: &Path) -> Result<Option<Self>, StoreError> {
        let Some(endpoint) = Endpoint::from_options(options, workspace)? else {
            return Ok(None);
        };
        let mut headers = match endpoint.helper.as_deref() {
            Some(helper) => credentials::helper_headers(
                helper,
                &endpoint.url,
                workspace,
                endpoint.helper_timeout,
            )?,
            None => Vec::new(),
        };
        headers.extend(endpoint.headers.iter().cloned());
        let backend = match endpoint.protocol {
            Protocol::Grpc { .. } => {
                Backend::Grpc(Box::new(GrpcCache::connect(&endpoint, &headers)?))
            }
            Protocol::Http => Backend::Http(Box::new(HttpCache::connect(&endpoint, headers)?)),
        };
        Ok(Some(Self { backend, endpoint }))
    }

    #[must_use]
    #[inline]
    pub const fn read_only(&self) -> bool {
        self.endpoint.read_only
    }

    #[must_use]
    #[inline]
    pub fn url(&self) -> &str {
        &self.endpoint.url
    }

    fn action_result(&self, action: &Digest) -> Result<Option<ActionResult>, StoreError> {
        match self.backend {
            Backend::Grpc(ref cache) => cache.action_result(action, BASELINE_FILE),
            Backend::Http(ref cache) => {
                let Some(bytes) = cache.get("ac", &action.hash, MAX_BLOB)? else {
                    return Ok(None);
                };
                <ActionResult as prost::Message>::decode(bytes.as_slice())
                    .map(Some)
                    .map_err(|_error| StoreError::Corrupt {
                        url: self.endpoint.url.clone(),
                    })
            }
        }
    }

    fn blob(&self, digest: &Digest, size: u64) -> Result<Option<Vec<u8>>, StoreError> {
        match self.backend {
            Backend::Grpc(ref cache) => {
                cache.read_blob(digest, usize::try_from(size).unwrap_or(usize::MAX))
            }
            Backend::Http(ref cache) => cache.get("cas", &digest.hash, size),
        }
    }

    #[inline]
    pub fn get(&self, key: &Key) -> Result<Option<Vec<u8>>, StoreError> {
        if !self.endpoint.accept_cached {
            return Ok(None);
        }
        let Some(result) = self.action_result(&key.digest())? else {
            return Ok(None);
        };
        let Some(file) = result
            .output_files
            .into_iter()
            .find(|file| file.path == BASELINE_FILE)
        else {
            return Ok(None);
        };
        let corrupt = || StoreError::Corrupt {
            url: self.endpoint.url.clone(),
        };
        let digest = file.digest.ok_or_else(corrupt)?;
        let size = u64::try_from(digest.size_bytes)
            .ok()
            .filter(|size| *size <= MAX_BLOB)
            .ok_or_else(corrupt)?;
        let blob = if file.contents.is_empty() && size > 0 {
            let Some(blob) = self.blob(&digest, size)? else {
                return Ok(None);
            };
            blob
        } else {
            file.contents
        };
        if blob_digest(&blob) != digest {
            return Err(corrupt());
        }
        inflate(&blob, &self.endpoint.url).map(Some)
    }

    #[inline]
    pub fn put(&self, key: &Key, blob: &[u8]) -> Result<(), StoreError> {
        if self.endpoint.read_only {
            return Err(StoreError::ReadOnly {
                url: self.endpoint.url.clone(),
            });
        }
        let packed = deflate(blob, &self.endpoint.url)?;
        let digest = blob_digest(&packed);
        let result = ActionResult {
            output_files: vec![OutputFile {
                path: BASELINE_FILE.to_owned(),
                digest: Some(digest.clone()),
                contents: Vec::new(),
            }],
            exit_code: 0,
        };
        let action = key.digest();
        match self.backend {
            Backend::Grpc(ref cache) => {
                cache.write_blob(&digest, &packed)?;
                cache.update_action_result(&action, result)
            }
            Backend::Http(ref cache) => {
                cache.put("cas", &digest.hash, &packed)?;
                cache.put("ac", &action.hash, &prost::Message::encode_to_vec(&result))
            }
        }
    }
}
