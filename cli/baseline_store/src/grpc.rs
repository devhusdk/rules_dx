use core::ops::Range;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use dx_digest::sha256_hex;
use tokio::runtime::{Builder, Runtime};
use tonic::client::Grpc;
use tonic::codegen::http::uri::PathAndQuery;
use tonic::metadata::{AsciiMetadataKey, AsciiMetadataValue};
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Endpoint as Target, Identity};
use tonic::{Code, Request, Status};
use tonic_prost::ProstCodec;

use crate::config::{Endpoint, Protocol};
use crate::proto::{
    ActionResult, BYTESTREAM_READ, BYTESTREAM_WRITE, Digest, GET_ACTION_RESULT,
    GetActionResultRequest, ReadRequest, ReadResponse, UPDATE_ACTION_RESULT,
    UpdateActionResultRequest, WriteRequest,
};
use crate::{StoreError, error_chain};

const CHUNK: usize = 1 << 20;
const MAX_MESSAGE: usize = 64 << 20;

pub(crate) struct GrpcCache {
    channel: Channel,
    instance_name: String,
    metadata: Vec<(AsciiMetadataKey, AsciiMetadataValue)>,
    runtime: Runtime,
    url: String,
}

fn config(flag: &str, reason: String) -> StoreError {
    StoreError::Config {
        flag: flag.to_owned(),
        reason,
    }
}

fn read(flag: &str, path: &Path) -> Result<Vec<u8>, StoreError> {
    fs::read(path).map_err(|error| config(flag, format!("cannot read {}: {error}", path.display())))
}

fn tls_config(endpoint: &Endpoint) -> Result<ClientTlsConfig, StoreError> {
    let tls = ClientTlsConfig::new().domain_name(endpoint.host.clone());
    let tls = match endpoint.tls_certificate.as_deref() {
        Some(path) => tls.ca_certificate(Certificate::from_pem(read("--tls_certificate", path)?)),
        None => tls.with_native_roots(),
    };
    match (
        endpoint.tls_client_certificate.as_deref(),
        endpoint.tls_client_key.as_deref(),
    ) {
        (Some(cert), Some(key)) => Ok(tls.identity(Identity::from_pem(
            read("--tls_client_certificate", cert)?,
            read("--tls_client_key", key)?,
        ))),
        (None, None) => Ok(tls),
        (Some(_), None) | (None, Some(_)) => Err(config(
            "--tls_client_certificate",
            "set both --tls_client_certificate and --tls_client_key".to_owned(),
        )),
    }
}

fn metadata(
    headers: &[(String, String)],
) -> Result<Vec<(AsciiMetadataKey, AsciiMetadataValue)>, StoreError> {
    headers
        .iter()
        .map(|(name, value)| {
            let key = AsciiMetadataKey::from_bytes(name.to_ascii_lowercase().as_bytes()).map_err(
                |_error| {
                    config(
                        "--remote_header",
                        format!("header name {name} is not valid"),
                    )
                },
            )?;
            let mut value = AsciiMetadataValue::try_from(value.as_str()).map_err(|_error| {
                config(
                    "--remote_header",
                    format!("the value of header {name} is not visible ASCII"),
                )
            })?;
            value.set_sensitive(true);
            Ok((key, value))
        })
        .collect()
}

fn upload_id(hash: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let seed = sha256_hex(format!("{hash}:{nanos}:{}", std::process::id()).as_bytes());
    let part = |range: Range<usize>| seed.get(range).unwrap_or_default();
    format!(
        "{}-{}-{}-{}-{}",
        part(0..8),
        part(8..12),
        part(12..16),
        part(16..20),
        part(20..32)
    )
}

fn write_requests(resource: &str, data: &[u8]) -> Vec<WriteRequest> {
    let chunks: Vec<&[u8]> = if data.is_empty() {
        vec![data]
    } else {
        data.chunks(CHUNK).collect()
    };
    let last = chunks.len().saturating_sub(1);
    let mut offset = 0usize;
    let mut requests = Vec::with_capacity(chunks.len());
    for (index, chunk) in chunks.into_iter().enumerate() {
        requests.push(WriteRequest {
            resource_name: if index == 0 {
                resource.to_owned()
            } else {
                String::new()
            },
            write_offset: i64::try_from(offset).unwrap_or(i64::MAX),
            finish_write: index == last,
            data: chunk.to_vec(),
        });
        offset = offset.saturating_add(chunk.len());
    }
    requests
}

impl GrpcCache {
    pub(crate) fn connect(
        endpoint: &Endpoint,
        headers: &[(String, String)],
    ) -> Result<Self, StoreError> {
        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| StoreError::Remote {
                url: endpoint.url.clone(),
                reason: format!("cannot start the gRPC client: {error}"),
            })?;
        let mut target = Target::from_shared(endpoint.origin.clone())
            .map_err(|error| config("--remote_cache", error_chain(&error)))?
            .timeout(endpoint.timeout)
            .connect_timeout(endpoint.timeout);
        if endpoint.protocol == (Protocol::Grpc { tls: true }) {
            target = target
                .tls_config(tls_config(endpoint)?)
                .map_err(|error| config("--tls_certificate", error_chain(&error)))?;
        }
        let channel = {
            let _entered = runtime.enter();
            target.connect_lazy()
        };
        Ok(Self {
            channel,
            instance_name: endpoint.instance_name.clone(),
            metadata: metadata(headers)?,
            runtime,
            url: endpoint.url.clone(),
        })
    }

    fn failed(&self, status: &Status) -> StoreError {
        StoreError::Remote {
            url: self.url.clone(),
            reason: format!("{}: {}", status.code(), status.message()),
        }
    }

    fn request<M>(&self, message: M) -> Request<M> {
        let mut request = Request::new(message);
        let map = request.metadata_mut();
        for (key, value) in &self.metadata {
            let _appended = map.append(key.clone(), value.clone());
        }
        request
    }

    fn prefix(&self) -> String {
        if self.instance_name.is_empty() {
            String::new()
        } else {
            format!("{}/", self.instance_name)
        }
    }

    async fn client(&self) -> Result<Grpc<Channel>, StoreError> {
        let mut grpc = Grpc::new(self.channel.clone()).max_decoding_message_size(MAX_MESSAGE);
        grpc.ready().await.map_err(|error| StoreError::Remote {
            url: self.url.clone(),
            reason: error_chain(&error),
        })?;
        Ok(grpc)
    }

    pub(crate) fn action_result(
        &self,
        action: &Digest,
        inline: &str,
    ) -> Result<Option<ActionResult>, StoreError> {
        let message = GetActionResultRequest {
            instance_name: self.instance_name.clone(),
            action_digest: Some(action.clone()),
            inline_output_files: vec![inline.to_owned()],
        };
        self.runtime.block_on(async {
            let mut grpc = self.client().await?;
            let path = PathAndQuery::from_static(GET_ACTION_RESULT);
            match grpc
                .unary(self.request(message), path, ProstCodec::new())
                .await
            {
                Ok(response) => Ok(Some(response.into_inner())),
                Err(status) if status.code() == Code::NotFound => Ok(None),
                Err(status) => Err(self.failed(&status)),
            }
        })
    }

    pub(crate) fn update_action_result(
        &self,
        action: &Digest,
        result: ActionResult,
    ) -> Result<(), StoreError> {
        let message = UpdateActionResultRequest {
            instance_name: self.instance_name.clone(),
            action_digest: Some(action.clone()),
            action_result: Some(result),
        };
        self.runtime.block_on(async {
            let mut grpc = self.client().await?;
            let path = PathAndQuery::from_static(UPDATE_ACTION_RESULT);
            grpc.unary::<_, ActionResult, _>(self.request(message), path, ProstCodec::new())
                .await
                .map(drop)
                .map_err(|status| self.failed(&status))
        })
    }

    pub(crate) fn read_blob(
        &self,
        digest: &Digest,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let message = ReadRequest {
            resource_name: format!(
                "{}blobs/{}/{}",
                self.prefix(),
                digest.hash,
                digest.size_bytes
            ),
            read_offset: 0,
            read_limit: 0,
        };
        self.runtime.block_on(async {
            let mut grpc = self.client().await?;
            let path = PathAndQuery::from_static(BYTESTREAM_READ);
            let mut stream = match grpc
                .server_streaming(
                    self.request(message),
                    path,
                    ProstCodec::<ReadRequest, ReadResponse>::new(),
                )
                .await
            {
                Ok(response) => response.into_inner(),
                Err(status) if status.code() == Code::NotFound => return Ok(None),
                Err(status) => return Err(self.failed(&status)),
            };
            let mut data = Vec::new();
            loop {
                match stream.message().await {
                    Ok(Some(chunk)) => {
                        data.extend(chunk.data);
                        if data.len() > limit {
                            return Err(StoreError::Corrupt {
                                url: self.url.clone(),
                            });
                        }
                    }
                    Ok(None) => return Ok(Some(data)),
                    Err(status) if status.code() == Code::NotFound => return Ok(None),
                    Err(status) => return Err(self.failed(&status)),
                }
            }
        })
    }

    pub(crate) fn write_blob(&self, digest: &Digest, data: &[u8]) -> Result<(), StoreError> {
        let resource = format!(
            "{}uploads/{}/blobs/{}/{}",
            self.prefix(),
            upload_id(&digest.hash),
            digest.hash,
            digest.size_bytes
        );
        let requests = write_requests(&resource, data);
        self.runtime.block_on(async {
            let mut grpc = self.client().await?;
            let path = PathAndQuery::from_static(BYTESTREAM_WRITE);
            let stream = tokio_stream::iter(requests);
            match grpc
                .client_streaming::<_, _, crate::proto::WriteResponse, _>(
                    self.request(stream),
                    path,
                    ProstCodec::new(),
                )
                .await
            {
                Ok(response) if response.get_ref().committed_size == digest.size_bytes => Ok(()),
                Ok(response) => Err(StoreError::Remote {
                    url: self.url.clone(),
                    reason: format!(
                        "the cache kept {} of {} bytes",
                        response.get_ref().committed_size,
                        digest.size_bytes
                    ),
                }),
                Err(status) if status.code() == Code::AlreadyExists => Ok(()),
                Err(status) => Err(self.failed(&status)),
            }
        })
    }
}
