use std::collections::HashSet;
use std::fs::File;
use std::io;
use std::path::Path;
use zip::result::ZipError;
use zip::{ZipArchive, ZipWriter};

const ORIGINAL: &str = ".uninstrumented";

pub(crate) fn restore_classes(jar: &Path, into: &Path) -> io::Result<()> {
    let mut zip = match ZipArchive::new(File::open(jar)?) {
        Ok(zip) => zip,
        Err(ZipError::Io(err)) => return Err(err),
        Err(_) => return Ok(()),
    };
    let mut restored = HashSet::new();
    for name in zip.file_names() {
        if let Some(class) = name?.strip_suffix(ORIGINAL) {
            let _new = restored.insert(class.to_owned());
        }
    }
    if restored.is_empty() {
        return Ok(());
    }
    let mut out = ZipWriter::new(File::create(into)?);
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index)?;
        let name = entry.name()?.into_owned();
        if let Some(class) = name.strip_suffix(ORIGINAL) {
            out.raw_copy_file_rename(entry, class)?;
        } else if !restored.contains(&name) {
            out.raw_copy_file(entry)?;
        }
    }
    let _file = out.finish()?;
    Ok(())
}
