//! Turns an OCI image layout directory into the docker archive container-structure-test loads.

use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{self, BufWriter, Read as _, Write as _};
use std::path::{Path, PathBuf};

const BLOCK: usize = 512;
const BLOCK_BYTES: u64 = 512;
/// A ustar name field holds 100 bytes; layout blob names are `blobs/sha256/` and 64 hex digits.
const NAME_LIMIT: usize = 100;

fn invalid(detail: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, detail)
}

fn layout_blob(layout: &Path, digest: &str) -> io::Result<(String, PathBuf)> {
    let hex = digest
        .strip_prefix("sha256:")
        .filter(|hex| !hex.is_empty() && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(|| invalid(format!("unsupported digest {digest:?}")))?;
    Ok((
        format!("blobs/sha256/{hex}"),
        layout.join("blobs").join("sha256").join(hex),
    ))
}

fn digest_of<'json>(value: &'json Value, what: &str) -> io::Result<&'json str> {
    value
        .get("digest")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(format!("{what} has no digest")))
}

fn put(header: &mut [u8; BLOCK], at: usize, bytes: &[u8]) {
    if let Some(field) = header.get_mut(at..at.saturating_add(bytes.len())) {
        field.copy_from_slice(bytes);
    }
}

fn write_member(
    out: &mut impl io::Write,
    name: &str,
    size: u64,
    body: &mut impl io::Read,
) -> io::Result<()> {
    if name.len() > NAME_LIMIT {
        return Err(invalid(format!("archive member name {name:?} is too long")));
    }
    let mut header = [0u8; BLOCK];
    put(&mut header, 0, name.as_bytes());
    put(&mut header, 100, b"0000644\0");
    put(&mut header, 108, b"0000000\0");
    put(&mut header, 116, b"0000000\0");
    put(&mut header, 124, format!("{size:011o}\0").as_bytes());
    put(&mut header, 136, b"00000000000\0");
    put(&mut header, 148, b"        ");
    put(&mut header, 156, b"0");
    put(&mut header, 257, b"ustar\0");
    put(&mut header, 263, b"00");
    let sum: u32 = header.iter().map(|&byte| u32::from(byte)).sum();
    put(&mut header, 148, format!("{sum:06o}\0 ").as_bytes());
    out.write_all(&header)?;
    let copied = io::copy(body, out)?;
    if copied != size {
        return Err(invalid(format!(
            "{name} is {copied} bytes, expected {size}"
        )));
    }
    let padding = size.next_multiple_of(BLOCK_BYTES).saturating_sub(size);
    let _written = io::copy(&mut io::repeat(0).take(padding), out)?;
    Ok(())
}

/// Writes the docker archive of the image `layout` holds, following an index to its first manifest, to `archive`.
///
/// # Errors
///
/// Returns an error when the layout is unreadable or names no config, or the archive cannot be written.
#[inline]
pub fn docker_archive(layout: &Path, archive: &Path) -> io::Result<()> {
    let read_json = |path: &Path| -> io::Result<Value> {
        serde_json::from_slice(&fs::read(path)?)
            .map_err(|err| invalid(format!("{}: {err}", path.display())))
    };
    let mut document = read_json(&layout.join("index.json"))?;
    let manifest = loop {
        let Some(next) = document.get("manifests").and_then(Value::as_array) else {
            break document;
        };
        let first = next
            .first()
            .ok_or_else(|| invalid("index lists no manifest".to_owned()))?;
        let (_, path) = layout_blob(layout, digest_of(first, "index entry")?)?;
        document = read_json(&path)?;
    };
    let config = manifest
        .get("config")
        .ok_or_else(|| invalid("manifest has no config".to_owned()))?;
    let layers = manifest
        .get("layers")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("manifest has no layers".to_owned()))?;
    let config_member = layout_blob(layout, digest_of(config, "config")?)?;
    let config_name = config_member.0.clone();
    let mut members = vec![config_member];
    let mut layer_names = Vec::with_capacity(layers.len());
    for layer in layers {
        let member = layout_blob(layout, digest_of(layer, "layer")?)?;
        layer_names.push(member.0.clone());
        if !members.iter().any(|entry| entry.0 == member.0) {
            members.push(member);
        }
    }
    let listing =
        json!([{ "Config": config_name, "RepoTags": [], "Layers": layer_names }]).to_string();
    let mut out = BufWriter::new(File::create(archive)?);
    write_member(
        &mut out,
        "manifest.json",
        u64::try_from(listing.len()).map_err(|err| invalid(err.to_string()))?,
        &mut listing.as_bytes(),
    )?;
    for member in &members {
        let size = fs::metadata(&member.1)?.len();
        write_member(&mut out, &member.0, size, &mut File::open(&member.1)?)?;
    }
    out.write_all(&[0u8; BLOCK * 2])?;
    out.flush()
}
