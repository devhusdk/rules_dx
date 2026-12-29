use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};

use crate::invalid;

#[inline]
pub fn hardlink_duplicates(source: impl Read, sink: impl Write) -> io::Result<()> {
    let mut archive = tar::Archive::new(source);
    let mut builder = tar::Builder::new(sink);
    let mut names = HashSet::new();
    let mut originals = HashMap::new();
    for item in archive.entries()? {
        let mut entry = item?;
        let mut header = entry.header().clone();
        let path = entry.path()?.into_owned();
        if !names.insert(path.clone()) {
            return Err(invalid(format!("tar holds {} twice", path.display())));
        }
        if let Some(target) = entry.link_name()? {
            builder.append_link(&mut header, &path, target)?;
            continue;
        }
        let mut data = Vec::new();
        let _read = entry.read_to_end(&mut data)?;
        header.set_size(u64::try_from(data.len()).map_err(io::Error::other)?);
        if header.entry_type().is_file() && !data.is_empty() {
            let key = (
                dx_digest::blake3(&data),
                header.mode()?,
                header.uid()?,
                header.gid()?,
            );
            if let Some(original) = originals.get(&key) {
                header.set_entry_type(tar::EntryType::Link);
                header.set_size(0);
                builder.append_link(&mut header, &path, original)?;
                continue;
            }
            let _replaced = originals.insert(key, path.clone());
        }
        builder.append_data(&mut header, &path, data.as_slice())?;
    }
    builder.into_inner()?.flush()
}
