use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::mem;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::ZlibEncoder;

const MAGIC: u32 = 0x7371_7368;
const VERSION: [u16; 2] = [4, 0];
const ZLIB: u16 = 1;
const BLOCK_LOG: u16 = 17;
const BLOCK_SIZE: u32 = 1 << BLOCK_LOG;
const NO_FRAGMENTS: u16 = 0x10;
const NO_XATTRS: u16 = 0x200;
const SUPERBLOCK_SIZE: usize = 96;
const PADDING: u64 = 4096;

const METADATA_SIZE: usize = 8192;
const RAW_METADATA: u16 = 1 << 15;
const RAW_BLOCK: u32 = 1 << 24;
const HEADER_ENTRIES: usize = 256;
const ABSENT: u32 = u32::MAX;
const NO_TABLE: u64 = u64::MAX;

const DIR: u16 = 1;
const FILE: u16 = 2;
const SYMLINK: u16 = 3;
const EXTENDED_DIR: u16 = 8;
const EXTENDED_FILE: u16 = 9;

const ROOT: u32 = 1;

#[derive(Debug)]
pub(crate) enum Node {
    File { mode: u16, source: PathBuf },
    Symlink(String),
}

enum Tree<'nodes> {
    Dir(Dir<'nodes>),
    Leaf(&'nodes Node),
}

type Dir<'nodes> = BTreeMap<&'nodes str, Tree<'nodes>>;

#[derive(Clone, Copy)]
struct Position {
    block: u32,
    offset: u16,
}

struct Entry<'nodes> {
    inode: u32,
    kind: u16,
    name: &'nodes str,
    position: Position,
}

#[derive(Default)]
struct Metadata {
    pending: Vec<u8>,
    written: Vec<u8>,
}

impl Metadata {
    fn append(&mut self, bytes: &[u8]) -> Result<Position, String> {
        let position = Position {
            block: narrow(self.written.len())?,
            offset: narrow(self.pending.len())?,
        };
        self.pending.extend_from_slice(bytes);
        while let Some((block, rest)) = self.pending.split_at_checked(METADATA_SIZE) {
            self.written.extend(metadata_block(block)?);
            self.pending = rest.to_vec();
        }
        Ok(position)
    }

    fn finish(mut self) -> Result<Vec<u8>, String> {
        if !self.pending.is_empty() {
            self.written.extend(metadata_block(&self.pending)?);
        }
        Ok(self.written)
    }
}

struct Writer<'out> {
    inodes: Metadata,
    listings: Metadata,
    next: u32,
    out: &'out mut File,
    start: u64,
}

impl Writer<'_> {
    fn table(&mut self, bytes: &[u8]) -> Result<u64, String> {
        let position = self
            .out
            .stream_position()
            .map_err(|error| unwritable(&error))?
            - self.start;
        self.out
            .write_all(bytes)
            .map_err(|error| unwritable(&error))?;
        Ok(position)
    }

    fn dir(
        &mut self,
        children: &Dir<'_>,
        inode: u32,
        parent: Option<u32>,
    ) -> Result<Position, String> {
        let first = self.next;
        self.next += narrow::<_, u32>(children.len())?;
        let mut entries = Vec::new();
        for ((name, child), number) in children.iter().zip(first..) {
            let (kind, position) = match *child {
                Tree::Dir(ref nested) => (DIR, self.dir(nested, number, Some(inode))?),
                Tree::Leaf(&Node::File { mode, ref source }) => {
                    (FILE, self.file(mode, source, number)?)
                }
                Tree::Leaf(Node::Symlink(target)) => (SYMLINK, self.symlink(target, number)?),
            };
            entries.push(Entry {
                inode: number,
                kind,
                name,
                position,
            });
        }
        let subdirs = entries.iter().filter(|entry| entry.kind == DIR).count();
        let listing = listing(&entries)?;
        let position = self.listings.append(&listing)?;
        let mut bytes = header(EXTENDED_DIR, 0o755, inode);
        put32(
            &mut bytes,
            &[
                narrow(subdirs + 2)?,
                narrow(listing.len() + 3)?,
                position.block,
                parent.unwrap_or(self.next),
            ],
        );
        put16(&mut bytes, &[0, position.offset]);
        put32(&mut bytes, &[ABSENT]);
        self.inodes.append(&bytes)
    }

    fn file(&mut self, mode: u16, source: &Path, inode: u32) -> Result<Position, String> {
        let unreadable = |error| format!("read {}: {error}", source.display());
        let file = File::open(source).map_err(unreadable)?;
        let start = self.table(&[])?;
        let mut size = 0;
        let mut blocks = Vec::new();
        loop {
            let mut block = Vec::new();
            let read = (&file)
                .take(BLOCK_SIZE.into())
                .read_to_end(&mut block)
                .map_err(unreadable)?;
            if read == 0 {
                break;
            }
            size += narrow::<_, u64>(read)?;
            let (body, raw) = compress(block)?;
            blocks.push(narrow::<_, u32>(body.len())? | if raw { RAW_BLOCK } else { 0 });
            self.out
                .write_all(&body)
                .map_err(|error| unwritable(&error))?;
        }
        let mut bytes = header(EXTENDED_FILE, mode, inode);
        put64(&mut bytes, &[start, size, 0]);
        put32(&mut bytes, &[1, ABSENT, 0, ABSENT]);
        put32(&mut bytes, &blocks);
        self.inodes.append(&bytes)
    }

    fn symlink(&mut self, target: &str, inode: u32) -> Result<Position, String> {
        let mut bytes = header(SYMLINK, 0o777, inode);
        put32(&mut bytes, &[1, narrow(target.len())?]);
        bytes.extend_from_slice(target.as_bytes());
        self.inodes.append(&bytes)
    }

    fn finish(mut self, root: Position) -> Result<(), String> {
        let inodes = mem::take(&mut self.inodes).finish()?;
        let inode_table = self.table(&inodes)?;
        let listings = mem::take(&mut self.listings).finish()?;
        let listing_table = self.table(&listings)?;
        let owner = self.table(&metadata_block(&0u32.to_le_bytes())?)?;
        let owner_table = self.table(&owner.to_le_bytes())?;
        let used = self.table(&[])?;
        let _padding = self.table(&vec![0; narrow(used.next_multiple_of(PADDING) - used)?])?;

        let mut superblock = Vec::new();
        put32(
            &mut superblock,
            &[MAGIC, self.next - ROOT, 0, BLOCK_SIZE, 0],
        );
        put16(
            &mut superblock,
            &[ZLIB, BLOCK_LOG, NO_FRAGMENTS | NO_XATTRS, 1],
        );
        put16(&mut superblock, &VERSION);
        put64(
            &mut superblock,
            &[
                (u64::from(root.block) << 16) | u64::from(root.offset),
                used,
                owner_table,
                NO_TABLE,
                inode_table,
                listing_table,
                owner,
                NO_TABLE,
            ],
        );
        self.out
            .seek(SeekFrom::Start(self.start))
            .and_then(|_| self.out.write_all(&superblock))
            .and_then(|()| self.out.seek(SeekFrom::End(0)))
            .map(drop)
            .map_err(|error| unwritable(&error))
    }
}

fn unwritable(error: &io::Error) -> String {
    format!("write the image: {error}")
}

fn narrow<From: Copy + ToString, To: TryFrom<From>>(value: From) -> Result<To, String> {
    To::try_from(value)
        .ok()
        .ok_or_else(|| format!("{} is too large for the image", value.to_string()))
}

fn put16(bytes: &mut Vec<u8>, fields: &[u16]) {
    bytes.extend(fields.iter().flat_map(|field| field.to_le_bytes()));
}

fn put32(bytes: &mut Vec<u8>, fields: &[u32]) {
    bytes.extend(fields.iter().flat_map(|field| field.to_le_bytes()));
}

fn put64(bytes: &mut Vec<u8>, fields: &[u64]) {
    bytes.extend(fields.iter().flat_map(|field| field.to_le_bytes()));
}

fn header(kind: u16, mode: u16, inode: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    put16(&mut bytes, &[kind, mode, 0, 0]);
    put32(&mut bytes, &[0, inode]);
    bytes
}

fn compress(bytes: Vec<u8>) -> Result<(Vec<u8>, bool), String> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    let packed = encoder
        .write_all(&bytes)
        .and_then(|()| encoder.finish())
        .map_err(|error| format!("compress: {error}"))?;
    Ok(if packed.len() < bytes.len() {
        (packed, false)
    } else {
        (bytes, true)
    })
}

fn metadata_block(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (body, raw) = compress(bytes.to_vec())?;
    let size = narrow::<_, u16>(body.len())? | if raw { RAW_METADATA } else { 0 };
    Ok([size.to_le_bytes().as_slice(), &body].concat())
}

fn listing(entries: &[Entry<'_>]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut rest = entries;
    while let Some(head) = rest.first() {
        let count = rest
            .iter()
            .take(HEADER_ENTRIES)
            .take_while(|entry| entry.position.block == head.position.block)
            .count();
        let (run, tail) = rest.split_at(count);
        put32(
            &mut bytes,
            &[narrow(count - 1)?, head.position.block, head.inode],
        );
        for entry in run {
            let length: u8 = narrow(entry.name.len() - 1)?;
            put16(
                &mut bytes,
                &[
                    entry.position.offset,
                    narrow(entry.inode - head.inode)?,
                    entry.kind,
                    length.into(),
                ],
            );
            bytes.extend_from_slice(entry.name.as_bytes());
        }
        rest = tail;
    }
    Ok(bytes)
}

fn insert<'nodes>(
    dir: &mut Dir<'nodes>,
    path: &'nodes str,
    node: &'nodes Node,
) -> Result<(), String> {
    let Some((name, rest)) = path.split_once('/') else {
        let _vacant = dir.insert(path, Tree::Leaf(node));
        return Ok(());
    };
    match *dir.entry(name).or_insert_with(|| Tree::Dir(Dir::new())) {
        Tree::Dir(ref mut children) => insert(children, rest, node),
        Tree::Leaf(_) => Err(format!("{name} is both a file and a directory")),
    }
}

pub(crate) fn append(out: &mut File, nodes: &BTreeMap<String, Node>) -> Result<(), String> {
    let mut root = Dir::new();
    for (path, node) in nodes {
        insert(&mut root, path, node)?;
    }
    let mut writer = Writer {
        inodes: Metadata::default(),
        listings: Metadata::default(),
        next: ROOT + 1,
        start: out.stream_position().map_err(|error| unwritable(&error))?,
        out,
    };
    let _superblock = writer.table(&[0; SUPERBLOCK_SIZE])?;
    let position = writer.dir(&root, ROOT, None)?;
    writer.finish(position)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(out: &mut File, nodes: &[(&str, &Path)]) -> Result<(), String> {
        let tree = nodes
            .iter()
            .map(|&(path, source)| {
                let node = Node::File {
                    mode: 0o644,
                    source: source.to_path_buf(),
                };
                (path.to_owned(), node)
            })
            .collect();
        append(out, &tree)
    }

    #[test]
    fn paths_that_cannot_be_stored_fail() {
        let scratch = dx_test_scratch::tempdir("dx-squashfs-");
        let source = scratch.path().join("source");
        std::fs::write(&source, "x").unwrap();
        let mut out = File::create(scratch.path().join("image")).unwrap();
        write(&mut out, &[("a/b", &source), ("a/c", &source)]).unwrap();
        let clash = write(&mut out, &[("a", &source), ("a/b", &source)]).unwrap_err();
        assert_eq!(clash, "a is both a file and a directory");
        write(&mut out, &[(&"n".repeat(256), &source)]).unwrap();
        let long = write(&mut out, &[(&"n".repeat(257), &source)]).unwrap_err();
        assert!(long.contains("too large"), "{long}");
        let missing = write(&mut out, &[("a", &scratch.path().join("none"))]).unwrap_err();
        assert!(missing.starts_with("read "), "{missing}");
    }
}
