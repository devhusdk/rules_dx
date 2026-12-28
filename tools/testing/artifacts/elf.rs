use object::elf::{DT_NEEDED, DT_RPATH, DT_RUNPATH, FileHeader32, FileHeader64};
use object::read::elf::{Dyn as _, FileHeader};
use object::{Endianness, FileKind};
use std::fs;
use std::path::Path;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Dynamic {
    pub needed: Vec<String>,
    pub rpath: Vec<String>,
    pub runpath: Vec<String>,
    pub versions: Vec<String>,
}

impl Dynamic {
    #[must_use]
    #[inline]
    pub fn glibc(&self) -> Option<(u32, u32)> {
        self.versions
            .iter()
            .filter_map(|version| glibc_version(version.strip_prefix("GLIBC_")?))
            .max()
    }
}

#[must_use]
#[inline]
pub fn glibc_version(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    Some((major, minor))
}

fn read<H>(data: &[u8]) -> object::Result<Dynamic>
where
    H: FileHeader<Endian = Endianness>,
{
    let header = H::parse(data)?;
    let endian = header.endian()?;
    let sections = header.sections(endian, data)?;
    let mut found = Dynamic::default();
    let Some((entries, link)) = sections.dynamic(endian, data)? else {
        return Ok(found);
    };
    let strings = sections.strings(endian, data, link)?;
    for entry in entries {
        let text = || {
            entry
                .string(endian, strings)
                .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        };
        let paths = || -> object::Result<Vec<String>> {
            Ok(text()?.split(':').map(str::to_owned).collect())
        };
        match entry.tag32(endian) {
            Some(DT_NEEDED) => found.needed.push(text()?),
            Some(DT_RPATH) => found.rpath.extend(paths()?),
            Some(DT_RUNPATH) => found.runpath.extend(paths()?),
            _ => {}
        }
    }
    if let Some((mut files, names)) = sections.gnu_verneed(endian, data)? {
        let version_names = sections.strings(endian, data, names)?;
        while let Some((_, mut versions)) = files.next()? {
            while let Some(version) = versions.next()? {
                let name = version.name(endian, version_names)?;
                found
                    .versions
                    .push(String::from_utf8_lossy(name).into_owned());
            }
        }
    }
    Ok(found)
}

#[must_use]
#[inline]
pub fn dynamic(path: &Path) -> Option<Dynamic> {
    let data = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let read = match FileKind::parse(data.as_slice()).ok()? {
        FileKind::Elf32 => read::<FileHeader32<Endianness>>(&data),
        FileKind::Elf64 => read::<FileHeader64<Endianness>>(&data),
        _ => return None,
    };
    Some(read.unwrap_or_else(|error| panic!("{}: {error}", path.display())))
}
