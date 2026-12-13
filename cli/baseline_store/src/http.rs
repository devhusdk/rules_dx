use std::env;

use dx_http::{Body, CA_BUNDLE_ENV, Client, Method, Settings};

use crate::StoreError;
use crate::config::Endpoint;

pub(crate) struct HttpCache {
    base: String,
    client: Client,
    headers: Vec<(String, String)>,
    url: String,
}

impl HttpCache {
    pub(crate) fn connect(
        endpoint: &Endpoint,
        headers: Vec<(String, String)>,
    ) -> Result<Self, StoreError> {
        if endpoint.tls_client_certificate.is_some() || endpoint.tls_client_key.is_some() {
            return Err(StoreError::Config {
                flag: "--tls_client_certificate".to_owned(),
                reason: "dx reads HTTP caches without client certificates".to_owned(),
            });
        }
        let settings = Settings {
            https_only: false,
            connect_timeout: endpoint.timeout,
            idle_timeout: endpoint.timeout,
            ..Settings::default()
        };
        let ca = endpoint
            .tls_certificate
            .as_ref()
            .map(|path| path.display().to_string());
        let client = Client::with_env(settings, |name| {
            if name == CA_BUNDLE_ENV && ca.is_some() {
                return ca.clone();
            }
            env::var(name).ok()
        })
        .map_err(|error| StoreError::Config {
            flag: "--tls_certificate".to_owned(),
            reason: error.to_string(),
        })?;
        Ok(Self {
            base: endpoint.origin.clone(),
            client,
            headers,
            url: endpoint.url.clone(),
        })
    }

    fn header_refs(&self) -> Vec<(&str, &str)> {
        self.headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect()
    }

    fn failed(&self, reason: String) -> StoreError {
        StoreError::Remote {
            url: self.url.clone(),
            reason,
        }
    }

    pub(crate) fn get(
        &self,
        kind: &str,
        hash: &str,
        limit: u64,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let url = format!("{}/{kind}/{hash}", self.base);
        let response = self
            .client
            .send(
                Method::Get,
                &url,
                &self.header_refs(),
                Body::Empty,
                limit.saturating_add(1),
            )
            .map_err(|error| self.failed(error.to_string()))?;
        match response.status {
            404 => Ok(None),
            200..=299 if u64::try_from(response.body.len()).unwrap_or(u64::MAX) <= limit => {
                Ok(Some(response.body))
            }
            200..=299 => Err(StoreError::Corrupt {
                url: self.url.clone(),
            }),
            code => Err(self.failed(format!("GET /{kind}/ returned HTTP {code}"))),
        }
    }

    pub(crate) fn put(&self, kind: &str, hash: &str, data: &[u8]) -> Result<(), StoreError> {
        let url = format!("{}/{kind}/{hash}", self.base);
        let response = self
            .client
            .send(Method::Put, &url, &self.header_refs(), Body::Bytes(data), 0)
            .map_err(|error| self.failed(error.to_string()))?;
        match response.status {
            200..=299 => Ok(()),
            code => Err(self.failed(format!("PUT /{kind}/ returned HTTP {code}"))),
        }
    }
}
