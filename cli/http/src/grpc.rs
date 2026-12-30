use alloc::sync::Arc;
use core::fmt::Display;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use rustls_platform_verifier::BuilderVerifierExt as _;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::net::TcpStream;
use tokio::runtime;
use tokio::time;
use tokio_rustls::TlsConnector;
use ureq::http::{Request, Uri};
use ureq::tls::RootCerts;
use ureq::{Proxy, ProxyProtocol};

use crate::{Client, Error, Response, ring_provider};

const PROXY_ANSWER_LIMIT: usize = 8 * 1024;

trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

impl Client {
    #[inline]
    pub fn grpc_unary(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        message: &[u8],
        keep: usize,
    ) -> Result<Response, Error> {
        let proxy = self
            .proxies
            .for_url(url)
            .map_err(|error| failed(url, error))?;
        let runtime = runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| failed(url, error))?;
        let answer = runtime.block_on(async {
            let connected = time::timeout(
                self.settings.connect_timeout,
                connect(url, proxy, &self.roots),
            )
            .await
            .map_err(|error| failed(url, error))??;
            time::timeout(
                self.settings.idle_timeout,
                exchange(connected, url, headers, message, keep),
            )
            .await
            .map_err(|error| failed(url, error))?
        });
        runtime.shutdown_background();
        answer
    }
}

fn failed(url: &str, error: impl Display) -> Error {
    Error::Transport {
        url: url.to_owned(),
        message: error.to_string(),
    }
}

async fn connect(
    url: &str,
    proxy: Option<Proxy>,
    roots: &RootCerts,
) -> Result<Box<dyn Stream>, Error> {
    let uri: Uri = url.parse().map_err(|error| failed(url, error))?;
    let secure = uri.scheme_str() == Some("https");
    let host = uri
        .host()
        .ok_or_else(|| failed(url, "the URL has no host"))?;
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
    let tcp = match proxy.filter(|proxy| !proxy.is_no_proxy(&uri)) {
        Some(proxy) => tunnel(url, &proxy, &format!("{host}:{port}")).await?,
        None => TcpStream::connect((bare, port))
            .await
            .map_err(|error| failed(url, error))?,
    };
    if !secure {
        return Ok(Box::new(tcp));
    }
    let name = ServerName::try_from(bare.to_owned()).map_err(|error| failed(url, error))?;
    let tls = TlsConnector::from(Arc::new(tls_config(url, roots)?))
        .connect(name, tcp)
        .await
        .map_err(|error| failed(url, error))?;
    Ok(Box::new(tls))
}

fn tls_config(url: &str, roots: &RootCerts) -> Result<ClientConfig, Error> {
    let builder = ClientConfig::builder_with_provider(Arc::new(ring_provider::provider()))
        .with_safe_default_protocol_versions()
        .map_err(|error| failed(url, error))?;
    let mut config = if let RootCerts::Specific(certs) = roots {
        let mut store = RootCertStore::empty();
        for cert in certs.iter() {
            store
                .add(CertificateDer::from(cert.der().to_vec()))
                .map_err(|error| failed(url, error))?;
        }
        builder.with_root_certificates(store).with_no_client_auth()
    } else {
        builder
            .with_platform_verifier()
            .map_err(|error| failed(url, error))?
            .with_no_client_auth()
    };
    config.alpn_protocols = vec![b"h2".to_vec()];
    Ok(config)
}

async fn tunnel(url: &str, proxy: &Proxy, target: &str) -> Result<TcpStream, Error> {
    if proxy.protocol() != ProxyProtocol::Http {
        return Err(failed(url, "gRPC needs an http:// proxy"));
    }
    let bare = proxy.host().trim_start_matches('[').trim_end_matches(']');
    let mut stream = TcpStream::connect((bare, proxy.port()))
        .await
        .map_err(|error| failed(url, error))?;
    let mut request = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");
    if let Some(user) = proxy.username() {
        let secret = proxy.password().unwrap_or_default();
        let encoded = STANDARD.encode(format!("{user}:{secret}"));
        request.extend(["Proxy-Authorization: Basic ", encoded.as_str(), "\r\n"]);
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|error| failed(url, error))?;
    let mut answer = Vec::new();
    while !answer.ends_with(b"\r\n\r\n") {
        if answer.len() >= PROXY_ANSWER_LIMIT {
            return Err(failed(url, "the proxy answer is too long"));
        }
        answer.push(stream.read_u8().await.map_err(|error| failed(url, error))?);
    }
    let text = String::from_utf8_lossy(&answer);
    let status = text.split_whitespace().nth(1);
    if status != Some("200") {
        let refused = status.unwrap_or("no status");
        return Err(failed(
            url,
            format!("the proxy refused the tunnel: {refused}"),
        ));
    }
    Ok(stream)
}

async fn exchange(
    io: Box<dyn Stream>,
    url: &str,
    headers: &[(&str, &str)],
    message: &[u8],
    keep: usize,
) -> Result<Response, Error> {
    let broken = |error: h2::Error| failed(url, error);
    let (sender, connection) = h2::client::handshake(io).await.map_err(broken)?;
    let driver = tokio::spawn(connection);
    let mut request = Request::post(url);
    for &(name, value) in headers {
        request = request.header(name, value);
    }
    let request = request.body(()).map_err(|error| failed(url, error))?;
    let mut sender = sender.ready().await.map_err(broken)?;
    let (response, mut stream) = sender.send_request(request, false).map_err(broken)?;
    stream
        .send_data(Bytes::copy_from_slice(message), true)
        .map_err(broken)?;
    let (parts, mut body) = response.await.map_err(broken)?.into_parts();
    let mut received = Vec::new();
    while let Some(chunk) = body.data().await {
        let chunk = chunk.map_err(broken)?;
        body.flow_control()
            .release_capacity(chunk.len())
            .map_err(broken)?;
        received.extend(chunk.iter().take(keep.saturating_sub(received.len())));
    }
    let mut response_headers = parts.headers;
    if let Some(trailers) = body.trailers().await.map_err(broken)? {
        response_headers.extend(trailers);
    }
    driver.abort();
    Ok(Response {
        body: received,
        headers: response_headers,
        status: parts.status.as_u16(),
    })
}
