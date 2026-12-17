use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use dx_digest::{DIGEST_LEN, Fields, RawDigest};
use dx_os_sys_core::fs as os_fs;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

const TABLE_MAGIC: [u8; 4] = *b"DXDT";
const CACHE_MAGIC: [u8; 4] = *b"DXSC";
const FORMAT_VERSION: u8 = 1;
const CACHE_FORMAT_VERSION: u8 = 2;
const RACY_WINDOW_NANOS: u64 = 2_000_000_000;
const MIN_CHUNK: usize = 64;
const FLAG_EXEC: u8 = 1;
const FLAG_LINK: u8 = 2;

static SCANNED: Mutex<Option<(PathBuf, Arc<Table>)>> = Mutex::new(None);

#[derive(Debug, thiserror::Error)]
pub enum DigestTableError {
    #[error("cannot read {path}: {source}")]
    Read { path: PathBuf, source: io::Error },
    #[error("digest table is not version {FORMAT_VERSION} or is truncated")]
    Malformed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub digest: RawDigest,
    pub exec: bool,
    pub link: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Table(BTreeMap<String, Entry>);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diff {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub modified: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScanStats {
    pub hashed: usize,
    pub reused: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    size: u64,
    mtime: u64,
    ctime: u64,
    file: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Probe {
    Link(String),
    File(PathBuf, Option<Stamp>, bool),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Cached {
    stamp: Stamp,
    content: RawDigest,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatCache {
    scanned: u64,
    files: BTreeMap<String, Cached>,
}

impl Table {
    #[must_use]
    #[inline]
    pub fn get(&self, path: &str) -> Option<&Entry> {
        self.0.get(path)
    }

    #[must_use]
    #[inline]
    pub fn file_digest(&self, path: &str) -> Option<String> {
        self.0
            .get(path)
            .filter(|entry| entry.link.is_none())
            .map(|entry| dx_digest::to_hex(&entry.digest))
    }

    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Entry)> {
        self.0.iter().map(|(path, entry)| (path.as_str(), entry))
    }

    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    #[inline]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = header(TABLE_MAGIC, FORMAT_VERSION);
        put_varint(&mut out, self.0.len() as u64);
        for (path, entry) in &self.0 {
            put_bytes(&mut out, path.as_bytes());
            out.extend_from_slice(&entry.digest);
            let flags =
                (u8::from(entry.exec) * FLAG_EXEC) | (u8::from(entry.link.is_some()) * FLAG_LINK);
            out.push(flags);
            if let Some(target) = &entry.link {
                put_bytes(&mut out, target.as_bytes());
            }
        }
        out
    }

    #[inline]
    pub fn decode(bytes: &[u8]) -> Result<Self, DigestTableError> {
        let mut reader = Reader::new(bytes, TABLE_MAGIC, FORMAT_VERSION)?;
        let count = reader.varint()?;
        let mut files = Vec::new();
        for _ in 0..count {
            let path = reader.string()?;
            let digest = reader.digest()?;
            let flags = reader.byte()?;
            let link = if flags & FLAG_LINK == 0 {
                None
            } else {
                Some(reader.string()?)
            };
            let entry = Entry {
                digest,
                exec: flags & FLAG_EXEC != 0,
                link,
            };
            files.push((path, entry));
        }
        reader.finish()?;
        Ok(Self(files.into_iter().collect()))
    }
}

#[must_use]
#[inline]
pub fn diff(old: &Table, new: &Table) -> Diff {
    let mut changes = Diff::default();
    for (path, entry) in &new.0 {
        match old.0.get(path) {
            None => changes.added.push(path.clone()),
            Some(before) if before != entry => changes.modified.push(path.clone()),
            Some(_) => {}
        }
    }
    changes.removed = old
        .0
        .keys()
        .filter(|path| !new.0.contains_key(*path))
        .cloned()
        .collect();
    changes
}

impl Diff {
    #[must_use]
    #[inline]
    pub fn paths(&self) -> Vec<&str> {
        let mut all: Vec<&str> = self
            .added
            .iter()
            .chain(&self.removed)
            .chain(&self.modified)
            .map(String::as_str)
            .collect();
        all.sort_unstable();
        all
    }

    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.modified.is_empty()
    }
}

impl StatCache {
    #[must_use]
    #[inline]
    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|bytes| Self::decode(&bytes).ok())
            .unwrap_or_default()
    }

    #[inline]
    pub fn store(&self, path: &Path) -> io::Result<()> {
        dx_atomic_fs::write_scratch(path, &self.encode())
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = header(CACHE_MAGIC, CACHE_FORMAT_VERSION);
        put_varint(&mut out, self.scanned);
        put_varint(&mut out, self.files.len() as u64);
        for (path, cached) in &self.files {
            put_bytes(&mut out, path.as_bytes());
            put_varint(&mut out, cached.stamp.size);
            put_varint(&mut out, cached.stamp.mtime);
            put_varint(&mut out, cached.stamp.ctime);
            put_varint(&mut out, cached.stamp.file);
            out.extend_from_slice(&cached.content);
        }
        out
    }

    fn decode(bytes: &[u8]) -> Result<Self, DigestTableError> {
        let mut reader = Reader::new(bytes, CACHE_MAGIC, CACHE_FORMAT_VERSION)?;
        let scanned = reader.varint()?;
        let count = reader.varint()?;
        let mut files = Vec::new();
        for _ in 0..count {
            let path = reader.string()?;
            let stamp = Stamp {
                size: reader.varint()?,
                mtime: reader.varint()?,
                ctime: reader.varint()?,
                file: reader.varint()?,
            };
            let content = reader.digest()?;
            files.push((path, Cached { stamp, content }));
        }
        reader.finish()?;
        Ok(Self {
            scanned,
            files: files.into_iter().collect(),
        })
    }

    fn trusts(&self, path: &str, stamp: Option<Stamp>) -> Option<RawDigest> {
        let stamp = stamp?;
        let cached = self
            .files
            .get(path)
            .filter(|cached| cached.stamp == stamp)?;
        let settled = |time: u64| self.scanned.saturating_sub(time) > RACY_WINDOW_NANOS;
        (settled(stamp.mtime) && settled(stamp.ctime)).then_some(cached.content)
    }
}

#[inline]
pub fn scan(root: &Path) -> Result<Table, DigestTableError> {
    scan_at(root, SystemTime::now())
}

fn scan_at(root: &Path, now: SystemTime) -> Result<Table, DigestTableError> {
    let path = dx_path::state::digest_stat_cache_path(root);
    let mut cache = StatCache::load(&path);
    let known = cache.files.len();
    let (table, stats) = scan_with(root, &mut cache, now)?;
    if stats.hashed > 0 || stats.reused != known {
        drop(cache.store(&path));
    }
    *SCANNED.lock().unwrap_or_else(PoisonError::into_inner) =
        Some((root.to_path_buf(), Arc::new(table.clone())));
    Ok(table)
}

#[must_use]
#[inline]
pub fn last_scan(root: &Path) -> Option<Arc<Table>> {
    SCANNED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .filter(|(scanned, _)| scanned == root)
        .map(|(_, table)| Arc::clone(table))
}

#[must_use]
#[inline]
pub fn digests_of(root: &Path, rels: &[String]) -> Option<Vec<RawDigest>> {
    digests_cached_in(&dx_path::state::input_stat_cache_path(root), root, rels)
}

#[must_use]
#[inline]
pub fn digests_cached_in(path: &Path, root: &Path, rels: &[String]) -> Option<Vec<RawDigest>> {
    digests_at(path, root, rels, SystemTime::now())
}

fn digests_at(
    path: &Path,
    root: &Path,
    rels: &[String],
    now: SystemTime,
) -> Option<Vec<RawDigest>> {
    let cache = StatCache::load(path);
    let scanned = nanos(now);
    let mut known: Vec<Option<RawDigest>> = Vec::with_capacity(rels.len());
    let mut pending = Vec::new();
    let mut next = BTreeMap::new();
    for (index, rel) in rels.iter().enumerate() {
        let full = root.join(rel);
        let meta = fs::metadata(&full).ok().filter(fs::Metadata::is_file)?;
        let stamp = stamp_of(&full, &meta);
        let trusted = cache.trusts(rel, stamp);
        if let (Some(content), Some(stamp)) = (trusted, stamp) {
            let _unused = next.insert(rel.clone(), Cached { stamp, content });
        } else {
            pending.push((index, rel.clone(), full, stamp));
        }
        known.push(trusted);
    }
    let hashed = hash_all(
        &pending
            .iter()
            .map(|(_, rel, full, stamp)| (rel.clone(), full.clone(), *stamp, false))
            .collect::<Vec<_>>(),
    )
    .ok()?;
    if hashed.len() != pending.len() {
        return None;
    }
    for ((index, _, _, _), (rel, stamp, _, content)) in pending.iter().zip(hashed) {
        if let Some(stamp) = stamp {
            let _unused = next.insert(rel, Cached { stamp, content });
        }
        *known.get_mut(*index)? = Some(content);
    }
    for (rel, cached) in &cache.files {
        if !next.contains_key(rel) && still_trusted(&cache, root, rel, cached.stamp) {
            let _unused = next.insert(rel.clone(), cached.clone());
        }
    }
    if next != cache.files {
        let fresh = StatCache {
            scanned,
            files: next,
        };
        if let Some(dir) = path.parent() {
            drop(fs::create_dir_all(dir));
        }
        drop(fresh.store(path));
    }
    known.into_iter().collect()
}

fn still_trusted(cache: &StatCache, root: &Path, rel: &str, stamp: Stamp) -> bool {
    let full = root.join(rel);
    fs::metadata(&full)
        .ok()
        .filter(fs::Metadata::is_file)
        .and_then(|meta| stamp_of(&full, &meta))
        == Some(stamp)
        && cache.trusts(rel, Some(stamp)).is_some()
}

fn stamp_of(full: &Path, meta: &fs::Metadata) -> Option<Stamp> {
    let change = os_fs::change(full, meta).ok()?;
    Some(Stamp {
        size: meta.len(),
        mtime: meta.modified().map_or(0, nanos),
        ctime: change.ctime_nanos,
        file: change.file_id,
    })
}

#[inline]
pub fn scan_with(
    root: &Path,
    cache: &mut StatCache,
    now: SystemTime,
) -> Result<(Table, ScanStats), DigestTableError> {
    let scanned = nanos(now);
    let mut files = Vec::new();
    let mut entries = Vec::new();
    for (rel, probe) in probe_all(root, crate::tree_paths(root), workers())? {
        match probe {
            Probe::Link(target) => {
                let digest = combine(&[0; DIGEST_LEN], false, Some(&target));
                entries.push((
                    rel,
                    Entry {
                        digest,
                        exec: false,
                        link: Some(target),
                    },
                ));
            }
            Probe::File(full, stamp, exec) => files.push((rel, full, stamp, exec)),
        }
    }
    let mut stats = ScanStats::default();
    let mut pending = Vec::new();
    let mut next = Vec::new();
    for (rel, full, stamp, exec) in files {
        match (cache.trusts(&rel, stamp), stamp) {
            (Some(content), Some(stamp)) => {
                stats.reused += 1;
                next.push((rel.clone(), Cached { stamp, content }));
                entries.push((rel, file_entry(&content, exec)));
            }
            _ => pending.push((rel, full, stamp, exec)),
        }
    }
    stats.hashed = pending.len();
    for (rel, stamp, exec, content) in hash_all(&pending)? {
        if let Some(stamp) = stamp {
            next.push((rel.clone(), Cached { stamp, content }));
        }
        entries.push((rel, file_entry(&content, exec)));
    }
    *cache = StatCache {
        scanned,
        files: next.into_iter().collect(),
    };
    Ok((Table(entries.into_iter().collect()), stats))
}

fn file_entry(content: &RawDigest, exec: bool) -> Entry {
    Entry {
        digest: combine(content, exec, None),
        exec,
        link: None,
    }
}

type Hashed = (String, Option<Stamp>, bool, RawDigest);

fn workers() -> usize {
    thread::available_parallelism().map_or(1, usize::from)
}

fn in_chunks<T, R, F>(items: &[T], workers: usize, work: F) -> Result<Vec<R>, DigestTableError>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> Result<R, DigestTableError> + Sync,
{
    let chunk = items.len().div_ceil(workers.max(1)).max(MIN_CHUNK);
    let work = &work;
    thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(chunk)
            .map(|batch| scope.spawn(move || batch.iter().map(work).collect::<Result<Vec<R>, _>>()))
            .collect();
        let mut out = Vec::with_capacity(items.len());
        for handle in handles {
            match handle.join() {
                Ok(done) => out.extend(done?),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        Ok(out)
    })
}

fn probe_all(
    root: &Path,
    rels: Vec<String>,
    workers: usize,
) -> Result<Vec<(String, Probe)>, DigestTableError> {
    let probes = in_chunks(&rels, workers, |rel| probe(root.join(rel)))?;
    Ok(rels
        .into_iter()
        .zip(probes)
        .filter_map(|(rel, probe)| Some((rel, probe?)))
        .collect())
}

fn probe(full: PathBuf) -> Result<Option<Probe>, DigestTableError> {
    let Some(meta) = ok_or_vanished(&full, fs::symlink_metadata(&full))? else {
        return Ok(None);
    };
    if meta.file_type().is_symlink() {
        let target = ok_or_vanished(&full, fs::read_link(&full))?;
        return Ok(target.map(|target| Probe::Link(target.to_string_lossy().into_owned())));
    }
    let stamp = stamp_of(&full, &meta);
    let exec = os_fs::is_executable(&meta);
    Ok(Some(Probe::File(full, stamp, exec)))
}

fn hash_all(
    pending: &[(String, PathBuf, Option<Stamp>, bool)],
) -> Result<Vec<Hashed>, DigestTableError> {
    let contents = in_chunks(pending, workers(), |entry| {
        ok_or_vanished(&entry.1, dx_digest::blake3_file(&entry.1))
    })?;
    Ok(pending
        .iter()
        .zip(contents)
        .filter_map(|((rel, _, stamp, exec), content)| Some((rel.clone(), *stamp, *exec, content?)))
        .collect())
}

fn ok_or_vanished<T>(path: &Path, result: io::Result<T>) -> Result<Option<T>, DigestTableError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(DigestTableError::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn combine(content: &RawDigest, exec: bool, link: Option<&str>) -> RawDigest {
    let mut fields = Fields::new();
    fields.field(content);
    fields.field(&[u8::from(exec)]);
    fields.field(link.map_or(&b"file"[..], |_| &b"link"[..]));
    fields.field(link.unwrap_or_default().as_bytes());
    fields.blake3()
}

fn nanos(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |since| {
        u64::try_from(since.as_nanos()).unwrap_or(u64::MAX)
    })
}

fn header(magic: [u8; 4], version: u8) -> Vec<u8> {
    let mut out = magic.to_vec();
    out.push(version);
    out
}

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(u8::try_from(value & 0x7f).unwrap_or_default() | 0x80);
        value >>= 7;
    }
    out.push(u8::try_from(value).unwrap_or_default());
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    put_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

struct Reader<'bytes> {
    rest: &'bytes [u8],
}

impl<'bytes> Reader<'bytes> {
    fn new(bytes: &'bytes [u8], magic: [u8; 4], version: u8) -> Result<Self, DigestTableError> {
        let rest = bytes
            .strip_prefix(&magic)
            .and_then(|tail| tail.strip_prefix(&[version]))
            .ok_or(DigestTableError::Malformed)?;
        Ok(Self { rest })
    }

    fn take(&mut self, len: usize) -> Result<&'bytes [u8], DigestTableError> {
        let (head, tail) = self
            .rest
            .split_at_checked(len)
            .ok_or(DigestTableError::Malformed)?;
        self.rest = tail;
        Ok(head)
    }

    fn byte(&mut self) -> Result<u8, DigestTableError> {
        self.take(1)?
            .first()
            .copied()
            .ok_or(DigestTableError::Malformed)
    }

    fn varint(&mut self) -> Result<u64, DigestTableError> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f)
                .checked_shl(shift)
                .ok_or(DigestTableError::Malformed)?;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(DigestTableError::Malformed)
    }

    fn string(&mut self) -> Result<String, DigestTableError> {
        let len =
            usize::try_from(self.varint()?).map_err(|_ignored| DigestTableError::Malformed)?;
        String::from_utf8(self.take(len)?.to_vec()).map_err(|_ignored| DigestTableError::Malformed)
    }

    fn digest(&mut self) -> Result<RawDigest, DigestTableError> {
        self.take(DIGEST_LEN)?
            .try_into()
            .map_err(|_ignored| DigestTableError::Malformed)
    }

    fn finish(&self) -> Result<(), DigestTableError> {
        self.rest
            .is_empty()
            .then_some(())
            .ok_or(DigestTableError::Malformed)
    }
}

#[cfg(test)]
#[path = "digest_table_tests.rs"]
mod tests;
