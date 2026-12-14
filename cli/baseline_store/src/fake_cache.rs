use core::convert::Infallible;
use core::future::{Ready, ready};
use std::collections::HashMap;
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use prost::Message as _;
use tokio_stream::wrappers::TcpListenerStream;
use tonic::body::Body;
use tonic::codegen::{BoxFuture, Context, Poll, Service, http};
use tonic::server::{Grpc, NamedService};
use tonic::transport::Server;
use tonic::{Request, Response, Status, Streaming};
use tonic_prost::ProstCodec;

use crate::proto::{
    ActionResult, BYTESTREAM_READ, BYTESTREAM_WRITE, GET_ACTION_RESULT, GetActionResultRequest,
    ReadRequest, ReadResponse, UPDATE_ACTION_RESULT, UpdateActionResultRequest, WriteRequest,
    WriteResponse,
};

const READ_CHUNK: usize = 256 * 1024;

#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) ac: HashMap<String, Vec<u8>>,
    pub(crate) cas: HashMap<String, Vec<u8>>,
    pub(crate) headers: Vec<HashMap<String, String>>,
    pub(crate) writes: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Protocol {
    Grpc,
    Http,
}

#[derive(Debug, Clone)]
pub(crate) struct FakeCache {
    pub(crate) state: Arc<Mutex<State>>,
    pub(crate) url: String,
}

impl FakeCache {
    pub(crate) fn start(protocol: Protocol) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let url = match protocol {
            Protocol::Grpc => serve_grpc(Arc::clone(&state)),
            Protocol::Http => serve_http(Arc::clone(&state)),
        };
        Self { state, url }
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

#[derive(Debug)]
pub(crate) struct Proxy {
    dropped: Arc<AtomicUsize>,
    live: Arc<Mutex<Vec<TcpStream>>>,
    pub(crate) url: String,
}

impl Proxy {
    pub(crate) fn start(upstream: &FakeCache) -> Self {
        let (scheme, address) = upstream.url.split_once("://").unwrap();
        let address = address.to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("{scheme}://{}", listener.local_addr().unwrap());
        let dropped = Arc::new(AtomicUsize::new(0));
        let live = Arc::new(Mutex::new(Vec::new()));
        let (refuse, held) = (Arc::clone(&dropped), Arc::clone(&live));
        drop(thread::spawn(move || {
            for client in listener.incoming() {
                let client = client.unwrap();
                let pending = refuse.load(Ordering::SeqCst);
                if pending > 0 {
                    refuse.store(pending - 1, Ordering::SeqCst);
                    client.shutdown(Shutdown::Both).unwrap();
                    continue;
                }
                let server = TcpStream::connect(&address).unwrap();
                held.lock()
                    .unwrap()
                    .extend([client.try_clone().unwrap(), server.try_clone().unwrap()]);
                pipe(client.try_clone().unwrap(), server.try_clone().unwrap());
                pipe(server, client);
            }
        }));
        Self { dropped, live, url }
    }

    pub(crate) fn drop_next(&self, connections: usize) {
        self.dropped.store(connections, Ordering::SeqCst);
    }

    pub(crate) fn sever(&self) {
        for stream in self.live.lock().unwrap().drain(..) {
            drop(stream.shutdown(Shutdown::Both));
        }
    }
}

fn pipe(mut from: TcpStream, mut to: TcpStream) {
    drop(thread::spawn(move || {
        drop(io::copy(&mut from, &mut to));
        drop(to.shutdown(Shutdown::Both));
    }));
}

fn record(state: &Mutex<State>, headers: &http::HeaderMap) {
    let seen = headers
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                value.to_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    state.lock().unwrap().headers.push(seen);
}

struct Handler<F>(F);

impl<Req, Resp, F> Service<Request<Req>> for Handler<F>
where
    F: FnMut(Request<Req>) -> Result<Response<Resp>, Status>,
{
    type Response = Response<Resp>;
    type Error = Status;
    type Future = Ready<Result<Response<Resp>, Status>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Status>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: Request<Req>) -> Self::Future {
        ready((self.0)(req))
    }
}

struct Writer(Arc<Mutex<State>>);

impl Service<Request<Streaming<WriteRequest>>> for Writer {
    type Response = Response<WriteResponse>;
    type Error = Status;
    type Future = BoxFuture<Response<WriteResponse>, Status>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Status>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: Request<Streaming<WriteRequest>>) -> Self::Future {
        let state = Arc::clone(&self.0);
        Box::pin(async move {
            let mut stream = req.into_inner();
            let mut resource = String::new();
            let mut data = Vec::new();
            while let Some(chunk) = stream.message().await? {
                if resource.is_empty() {
                    resource = chunk.resource_name;
                }
                assert_eq!(usize::try_from(chunk.write_offset).unwrap(), data.len());
                data.extend(chunk.data);
                if chunk.finish_write {
                    break;
                }
            }
            let parts: Vec<&str> = resource.split('/').collect();
            let hash = parts[parts.len() - 2].to_owned();
            let committed_size = i64::try_from(data.len()).unwrap();
            let mut held = state.lock().unwrap();
            held.writes += 1;
            drop(held.cas.insert(hash, data));
            Ok(Response::new(WriteResponse { committed_size }))
        })
    }
}

#[derive(Clone)]
struct GrpcFake {
    state: Arc<Mutex<State>>,
}

#[derive(Clone)]
struct ActionCache(GrpcFake);

#[derive(Clone)]
struct ByteStream(GrpcFake);

impl NamedService for ActionCache {
    const NAME: &'static str = "build.bazel.remote.execution.v2.ActionCache";
}

impl NamedService for ByteStream {
    const NAME: &'static str = "google.bytestream.ByteStream";
}

impl GrpcFake {
    async fn handle(self, request: http::Request<Body>) -> http::Response<Body> {
        record(&self.state, request.headers());
        let state = self.state;
        match request.uri().path() {
            GET_ACTION_RESULT => {
                let get = Handler(move |call: Request<GetActionResultRequest>| {
                    let hash = call.into_inner().action_digest.unwrap().hash;
                    let held = state.lock().unwrap();
                    let bytes = held
                        .ac
                        .get(&hash)
                        .ok_or_else(|| Status::not_found("no action result"))?;
                    Ok(Response::new(
                        ActionResult::decode(bytes.as_slice()).unwrap(),
                    ))
                });
                Grpc::new(ProstCodec::new()).unary(get, request).await
            }
            UPDATE_ACTION_RESULT => {
                let update = Handler(move |call: Request<UpdateActionResultRequest>| {
                    let call = call.into_inner();
                    let result = call.action_result.unwrap();
                    let mut held = state.lock().unwrap();
                    held.writes += 1;
                    drop(
                        held.ac
                            .insert(call.action_digest.unwrap().hash, result.encode_to_vec()),
                    );
                    Ok(Response::new(result))
                });
                Grpc::new(ProstCodec::new()).unary(update, request).await
            }
            BYTESTREAM_READ => {
                let read = Handler(move |call: Request<ReadRequest>| {
                    let resource = call.into_inner().resource_name;
                    let parts: Vec<&str> = resource.split('/').collect();
                    let hash = parts[parts.len() - 2];
                    let held = state.lock().unwrap();
                    let data = held
                        .cas
                        .get(hash)
                        .ok_or_else(|| Status::not_found("no blob"))?;
                    let chunks: Vec<Result<ReadResponse, Status>> = data
                        .chunks(READ_CHUNK)
                        .map(|chunk| {
                            Ok(ReadResponse {
                                data: chunk.to_vec(),
                            })
                        })
                        .collect();
                    Ok(Response::new(tokio_stream::iter(chunks)))
                });
                Grpc::new(ProstCodec::new())
                    .server_streaming(read, request)
                    .await
            }
            BYTESTREAM_WRITE => {
                Grpc::new(ProstCodec::new())
                    .client_streaming(Writer(state), request)
                    .await
            }
            _ => Status::unimplemented("not faked").into_http(),
        }
    }
}

macro_rules! grpc_service {
    ($name:ident) => {
        impl Service<http::Request<Body>> for $name {
            type Response = http::Response<Body>;
            type Error = Infallible;
            type Future = BoxFuture<http::Response<Body>, Infallible>;

            fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Infallible>> {
                Poll::Ready(Ok(()))
            }

            fn call(&mut self, request: http::Request<Body>) -> Self::Future {
                let fake = self.0.clone();
                Box::pin(async move { Ok(fake.handle(request).await) })
            }
        }
    };
}

grpc_service!(ActionCache);
grpc_service!(ByteStream);

fn serve_grpc(state: Arc<Mutex<State>>) -> String {
    let (sender, receiver) = mpsc::channel();
    let fake = GrpcFake { state };
    drop(thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            sender.send(listener.local_addr().unwrap()).unwrap();
            Server::builder()
                .add_service(ActionCache(fake.clone()))
                .add_service(ByteStream(fake))
                .serve_with_incoming(TcpListenerStream::new(listener))
                .await
                .unwrap();
        });
    }));
    format!("grpc://{}", receiver.recv().unwrap())
}

fn serve_http(state: Arc<Mutex<State>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/cache", listener.local_addr().unwrap());
    drop(thread::spawn(move || {
        for stream in listener.incoming() {
            let state = Arc::clone(&state);
            drop(thread::spawn(move || {
                serve_connection(&state, stream.unwrap());
            }));
        }
    }));
    url
}

fn serve_connection(state: &Mutex<State>, stream: TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut writer = stream;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let mut words = line.split_whitespace();
        let method = words.next().unwrap_or_default().to_owned();
        let path = words.next().unwrap_or_default().to_owned();
        let mut headers = http::HeaderMap::new();
        loop {
            let mut header = String::new();
            let _read = reader.read_line(&mut header).unwrap();
            let header = header.trim_end();
            if header.is_empty() {
                break;
            }
            let (name, value) = header.split_once(':').unwrap();
            let _appended = headers.append(
                http::HeaderName::from_bytes(name.trim().as_bytes()).unwrap(),
                http::HeaderValue::from_str(value.trim()).unwrap(),
            );
        }
        record(state, &headers);
        let length: usize = headers
            .get("content-length")
            .map_or(0, |value| value.to_str().unwrap().parse().unwrap());
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let mut parts = path.rsplitn(3, '/');
        let hash = parts.next().unwrap_or_default().to_owned();
        let kind = parts.next().unwrap_or_default().to_owned();
        let (status, reply) = {
            let mut held = state.lock().unwrap();
            let held = &mut *held;
            let store = if kind == "ac" {
                &mut held.ac
            } else {
                &mut held.cas
            };
            match method.as_str() {
                "PUT" => {
                    drop(store.insert(hash, body));
                    held.writes += 1;
                    ("200 OK", Vec::new())
                }
                _ => store
                    .get(&hash)
                    .map_or(("404 Not Found", Vec::new()), |data| {
                        ("200 OK", data.clone())
                    }),
            }
        };
        write!(
            writer,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n",
            reply.len()
        )
        .unwrap();
        writer.write_all(&reply).unwrap();
        writer.flush().unwrap();
    }
}
