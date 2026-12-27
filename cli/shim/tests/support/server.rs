extern crate alloc;

use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;
use dx_archive::{TarWriter, ZipWriter};
use dx_shim::protocol;
use std::collections::HashMap;
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::thread;

#[derive(Clone, Debug)]
pub enum Reply {
    Ok(Vec<u8>),
    Stall,
    Status(u16),
    Truncated(Vec<u8>, usize),
}

#[derive(Debug)]
pub struct Server {
    base: String,
    hits: Arc<AtomicUsize>,
    routes: Arc<Mutex<HashMap<String, Reply>>>,
}

impl Server {
    #[must_use]
    pub fn base(&self) -> &str {
        &self.base
    }

    #[must_use]
    pub fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    pub fn release(&self, version: &str, asset: &str, body: &[u8]) -> io::Result<()> {
        let member = if asset.starts_with("dx-windows-") {
            "dx.exe"
        } else {
            "dx"
        };
        self.release_member(version, asset, member, body)
    }

    pub fn release_member(
        &self,
        version: &str,
        asset: &str,
        member: &str,
        body: &[u8],
    ) -> io::Result<()> {
        let name = protocol::archive_name(asset);
        let packed = if asset.starts_with("dx-windows-") {
            let mut zip = ZipWriter::new();
            zip.add_file(member, body, 0o755)?;
            zip.finish()?
        } else {
            let mut tar = TarWriter::new();
            tar.add_file(member, body, 0o755)?;
            tar.finish()?
        };
        self.route(&format!("/v{version}/{name}"), Reply::Ok(packed));
        Ok(())
    }

    pub fn route(&self, path: &str, reply: Reply) {
        if let Ok(mut routes) = self.routes.lock() {
            drop(routes.insert(format!("/releases{path}"), reply));
        }
    }

    pub fn start() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let base = format!("http://{}/releases", listener.local_addr()?);
        let routes: Arc<Mutex<HashMap<String, Reply>>> = Arc::default();
        let hits = Arc::new(AtomicUsize::new(0));
        let (routes_in, hits_in) = (Arc::clone(&routes), Arc::clone(&hits));
        drop(thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = Arc::clone(&routes_in);
                let _previous = hits_in.fetch_add(1, Ordering::SeqCst);
                drop(thread::spawn(move || serve(stream, &shared)));
            }
        }));
        Ok(Self { base, hits, routes })
    }

    #[must_use]
    pub fn url(&self, version: &str, asset: &str) -> String {
        format!("{}/v{version}/{}", self.base, protocol::archive_name(asset))
    }
}

fn serve(stream: TcpStream, routes: &Mutex<HashMap<String, Reply>>) {
    let Ok(clone) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(clone);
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
        .ok()
        .and_then(|table| table.get(&path).cloned())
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
    out.write_all(&[0u8; 1024])?;
    out.flush()
}

pub fn dead_base() -> io::Result<String> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    drop(listener);
    Ok(format!("http://{addr}/releases"))
}

#[must_use]
pub fn host_asset() -> Option<(String, String)> {
    let (os, arch) = protocol::host_platform();
    let platform = protocol::platform(os, arch)?;
    Some((
        protocol::asset_name(platform),
        protocol::cache_file_name(platform),
    ))
}
