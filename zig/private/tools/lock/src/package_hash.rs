use crate::manifest::{Manifest, Paths};
use dx_archive::{Entry, EntryKind};
use dx_digest::{RawDigest, Sha256Writer, parse_hex};
use std::collections::BTreeMap;
use std::io::{self, Read, Write as _};

const BASE64_URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

const ID_CHARS: usize = 5;

const DIGEST_BYTES: usize = 25;

#[derive(Debug, Default)]
pub(crate) struct Root(Option<String>);

impl Root {
    pub(crate) fn add(&mut self, entry: &Entry<'_>) {
        let top = match (entry.kind, entry.name.split_once('/')) {
            (EntryKind::HardLink | EntryKind::Other, _) => return,
            (_, Some((top, _))) => top,
            (EntryKind::Dir, None) => entry.name,
            (EntryKind::File | EntryKind::Symlink, None) => "",
        };
        if let Some(root) = &mut self.0 {
            if root != top {
                root.clear();
            }
        } else {
            self.0 = Some(top.to_owned());
        }
    }

    pub(crate) fn dir(&self) -> &str {
        self.0.as_deref().unwrap_or_default()
    }
}

#[derive(Debug)]
pub(crate) struct Contents<'tree> {
    files: BTreeMap<String, RawDigest>,
    paths: &'tree Paths,
    root: &'tree str,
    size: u64,
}

impl<'tree> Contents<'tree> {
    pub(crate) fn add(&mut self, entry: &Entry<'_>, body: &mut dyn Read) -> io::Result<()> {
        let path = if self.root.is_empty() {
            entry.name
        } else {
            entry
                .name
                .strip_prefix(self.root)
                .and_then(|below| below.strip_prefix('/'))
                .unwrap_or(entry.name)
        };
        if entry.kind == EntryKind::Dir || !self.paths.include(path) {
            return Ok(());
        }
        let mut hasher = Sha256Writer::new();
        hasher.write_all(path.as_bytes())?;
        match (entry.kind, entry.link_target) {
            (EntryKind::Symlink, Some(target)) => hasher.write_all(target.as_bytes())?,
            (EntryKind::File | EntryKind::Symlink, _) => {
                hasher.write_all(&[0, 0])?;
                self.size = self.size.saturating_add(io::copy(body, &mut hasher)?);
            }
            (EntryKind::Dir | EntryKind::HardLink | EntryKind::Other, _) => {
                return Err(io::Error::other(format!(
                    "Zig packages hold only files and symlinks, and {path:?} is neither"
                )));
            }
        }
        if self
            .files
            .insert(path.to_owned(), digest(hasher)?)
            .is_some()
        {
            return Err(io::Error::other(format!("archive has {path:?} twice")));
        }
        Ok(())
    }

    pub(crate) const fn new(root: &'tree str, paths: &'tree Paths) -> Self {
        Self {
            files: BTreeMap::new(),
            paths,
            root,
            size: 0,
        }
    }

    pub(crate) fn hash(&self, manifest: &Manifest) -> io::Result<PackageHash> {
        let mut hasher = Sha256Writer::new();
        for file in self.files.values() {
            hasher.write_all(file)?;
        }
        let size = u32::try_from(self.size).unwrap_or(u32::MAX);
        let packed: Vec<u8> = manifest
            .id
            .to_le_bytes()
            .into_iter()
            .chain(size.to_le_bytes())
            .chain(digest(hasher)?.into_iter().take(DIGEST_BYTES))
            .collect();
        let encoded = base64_url(&packed);
        let id: String = encoded.chars().take(ID_CHARS).collect();
        let package = manifest.prefix();
        Ok(PackageHash {
            identity: format!("{package}{id}"),
            text: format!("{package}{encoded}"),
        })
    }
}

#[derive(Debug)]
pub(crate) struct PackageHash {
    pub(crate) identity: String,
    pub(crate) text: String,
}

fn digest(hasher: Sha256Writer) -> io::Result<RawDigest> {
    parse_hex(&hasher.finish_hex()).map_err(io::Error::other)
}

fn base64_url(bytes: &[u8]) -> String {
    let (groups, _) = bytes.as_chunks::<3>();
    groups
        .iter()
        .flat_map(|&[high, middle, low]| {
            let bits = u32::from_be_bytes([0, high, middle, low]);
            [18u32, 12, 6, 0].map(|shift| {
                let index = usize::try_from((bits >> shift) & 0x3f).unwrap_or_default();
                char::from(BASE64_URL.get(index).copied().unwrap_or_default())
            })
        })
        .collect()
}
