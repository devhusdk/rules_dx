//! Local release server and host asset helpers for the shim tests.
#![expect(dead_code, reason = "each test uses a subset of the helpers")]

extern crate alloc;

use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
use std::collections::HashMap;
use std::fs;
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::Mutex;
use std::thread;

pub(crate) use dx_digest::sha256_hex;

type Routes = Arc<Mutex<HashMap<String, Reply>>>;

#[derive(Clone)]
pub(crate) enum Reply {
    Ok(Vec<u8>),
    Stall,
    Status(u16),
    Truncated(Vec<u8>, usize),
}

pub(crate) struct Server {
    base: String,
    hits: Arc<AtomicUsize>,
    routes: Routes,
}

impl Server {
    pub(crate) fn base(&self) -> &str {
        &self.base
    }

    pub(crate) fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    pub(crate) fn release(&self, version: &str, asset: &str, body: &[u8], sidecar_for: &[u8]) {
        self.route(&format!("/v{version}/{asset}"), Reply::Ok(body.to_vec()));
        self.route(
            &format!("/v{version}/{asset}.sha256"),
            Reply::Ok(format!("{}  {asset}\n", sha256_hex(sidecar_for)).into_bytes()),
        );
    }

    pub(crate) fn route(&self, path: &str, reply: Reply) {
        drop(
            self.routes
                .lock()
                .expect("routes")
                .insert(format!("/releases{path}"), reply),
        );
    }

    pub(crate) fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}/releases", listener.local_addr().expect("addr"));
        let routes: Routes = Arc::default();
        let hits = Arc::new(AtomicUsize::new(0));
        let routes_in = Arc::clone(&routes);
        let hits_in = Arc::clone(&hits);
        drop(thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let conn_routes = Arc::clone(&routes_in);
                let _prior = hits_in.fetch_add(1, Ordering::SeqCst);
                drop(thread::spawn(move || serve(stream, &conn_routes)));
            }
        }));
        Self { base, hits, routes }
    }

    pub(crate) fn url(&self, version: &str, asset: &str) -> String {
        format!("{}/v{version}/{asset}", self.base)
    }
}

pub(crate) fn dead_base() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    drop(listener);
    format!("http://{addr}/releases")
}

pub(crate) fn host_asset() -> (String, String) {
    let (os, arch) = dx_shim::protocol::host_platform();
    let platform = dx_shim::protocol::platform(os, arch).expect("supported host");
    (
        dx_shim::protocol::asset_name(platform),
        dx_shim::protocol::cache_file_name(platform),
    )
}

pub(crate) fn leftovers(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| {
                    Path::new(name)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("part"))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn respond(out: &mut TcpStream, code: u16, body: &[u8], length: usize) -> io::Result<()> {
    write!(
        out,
        "HTTP/1.1 {code} X\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
    )?;
    out.write_all(body)?;
    out.flush()
}

fn respond_partial(out: &mut TcpStream) -> io::Result<()> {
    write!(
        out,
        "HTTP/1.1 200 X\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\n"
    )?;
    out.write_all(&[0_u8; 1024])?;
    out.flush()
}

fn serve(stream: TcpStream, routes: &Mutex<HashMap<String, Reply>>) {
    let mut reader = BufReader::new(stream.try_clone().expect("clone"));
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let path = line.split_whitespace().nth(1).unwrap_or("").to_owned();
    loop {
        let mut header = String::new();
        match reader.read_line(&mut header) {
            Ok(0) | Err(_) => break,
            Ok(_) if header == "\r\n" => break,
            Ok(_) => {}
        }
    }
    let reply = routes
        .lock()
        .expect("routes")
        .get(&path)
        .cloned()
        .unwrap_or(Reply::Status(404));
    let mut out = stream;
    drop(match reply {
        Reply::Ok(body) => respond(&mut out, 200, &body, body.len()),
        Reply::Truncated(body, claimed) => respond(&mut out, 200, &body, claimed),
        Reply::Status(code) => respond(&mut out, code, b"", 0),
        Reply::Stall => {
            drop(respond_partial(&mut out));
            drop(out.set_read_timeout(Some(Duration::from_secs(60))));
            drop(io::copy(&mut reader, &mut io::sink()));
            Ok(())
        }
    });
}
