#![deny(clippy::indexing_slicing, clippy::string_slice)]

extern crate alloc;

mod cli;
pub mod entry;

use alloc::fmt;
use core::error::Error;
use dx_atomic_fs::path_io::{self, PathIoError};
use object::{
    Architecture, BinaryFormat, Endianness, Object as _, U16Bytes, U32Bytes, pod::from_bytes,
};
use std::path::{Path, PathBuf, StripPrefixError};

const MSF_MAGIC: &[u8] = b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\0\0\0";

#[derive(Debug)]
#[non_exhaustive]
pub enum SymbolsError {
    AgeMismatch {
        binary: u32,
        pdb: u32,
    },
    ArchMismatch {
        binary: String,
        debug: String,
        other: &'static str,
    },
    BadHeader {
        what: &'static str,
    },
    BuildIdMismatch {
        binary: String,
        debug: String,
    },
    Corrupt {
        source: object::Error,
        what: &'static str,
    },
    DsymUnreadable {
        bundle: PathBuf,
        source: PathIoError,
    },
    DwarfCount {
        bundle: PathBuf,
        found: usize,
    },
    DwarfOutsideBundle {
        bundle: PathBuf,
        dwarf: PathBuf,
        source: StripPrefixError,
    },
    GuidMismatch {
        binary: String,
        pdb: String,
    },
    Io(PathIoError),
    MachineMismatch {
        binary: u16,
        pdb: u16,
    },
    NoBuildId {
        what: &'static str,
    },
    NoCodeView,
    NoDbiStream,
    NoInfoStream,
    NoPdbName,
    NoUuid {
        what: &'static str,
    },
    PdbCorrupt,
    Truncated {
        what: &'static str,
    },
    Unreadable {
        format: &'static str,
        source: object::Error,
        what: &'static str,
    },
    UuidMismatch {
        binary: String,
        dsym: String,
    },
    WrongFormat {
        format: &'static str,
        what: &'static str,
    },
}

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Pair {
    pub arch: String,
    pub build_id: String,
}

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DsymPair {
    pub arch: String,
    pub uuid: String,
}

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct PeId {
    pub age: u32,
    pub guid: [u8; 16],
    pub linker_version: String,
    pub machine: u16,
    pub path: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PdbId {
    age: u32,
    guid: [u8; 16],
    machine: u16,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PdbPair {
    age: u32,
    arch: String,
    guid: String,
}

struct Elf {
    arch: Architecture,
    build_id: Vec<u8>,
    machine: u16,
}

impl fmt::Display for SymbolsError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::AgeMismatch { binary, pdb } => {
                write!(f, "age mismatch: binary {binary} pdb {pdb} (stale PDB?)")
            }
            Self::ArchMismatch {
                ref binary,
                ref debug,
                other,
            } => write!(f, "arch mismatch: binary {binary} {other} {debug}"),
            Self::BadHeader { what } => write!(f, "{what} is corrupt"),
            Self::BuildIdMismatch {
                ref binary,
                ref debug,
            } => {
                write!(f, "build-id mismatch: binary {binary} debug file {debug}")
            }
            Self::Corrupt { ref source, what } => write!(f, "{what} is corrupt: {source}"),
            Self::DsymUnreadable {
                ref bundle,
                ref source,
            } => {
                write!(f, "{}: cannot read dSYM: {source}", bundle.display())
            }
            Self::DwarfCount { ref bundle, found } => write!(
                f,
                "{}: want one DWARF file, found {found}",
                bundle.display()
            ),
            Self::DwarfOutsideBundle {
                ref bundle,
                ref dwarf,
                ..
            } => {
                write!(f, "{} is not inside {}", dwarf.display(), bundle.display())
            }
            Self::GuidMismatch {
                ref binary,
                ref pdb,
            } => write!(
                f,
                "guid mismatch: binary {binary} pdb {pdb} (stale or wrong PDB?)"
            ),
            Self::Io(ref error) => error.fmt(f),
            Self::MachineMismatch { binary, pdb } => write!(
                f,
                "arch mismatch: binary machine {binary:#x} pdb machine {pdb:#x}"
            ),
            Self::NoBuildId { what } => write!(f, "{what} has no build-id"),
            Self::NoCodeView => f.write_str("binary has no CodeView record"),
            Self::NoDbiStream => f.write_str("pdb has no DBI stream"),
            Self::NoInfoStream => f.write_str("pdb has no info stream"),
            Self::NoPdbName => f.write_str("pdb has no file name"),
            Self::NoUuid { what } => write!(f, "{what} has no LC_UUID"),
            Self::PdbCorrupt => f.write_str("pdb is truncated or corrupt"),
            Self::Truncated { what } => write!(f, "{what} is truncated"),
            Self::Unreadable {
                format,
                ref source,
                what,
            } => write!(f, "{what} is not a readable {format} file: {source}"),
            Self::UuidMismatch {
                ref binary,
                ref dsym,
            } => {
                write!(
                    f,
                    "uuid mismatch: binary {binary} dSYM {dsym} (stale dSYM?)"
                )
            }
            Self::WrongFormat { format, what } => {
                write!(f, "{what} is not {} {format} file", article(format))
            }
        }
    }
}

impl Error for SymbolsError {
    #[inline]
    fn cause(&self) -> Option<&dyn Error> {
        self.source()
    }

    #[inline]
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match *self {
            Self::Corrupt { ref source, .. } | Self::Unreadable { ref source, .. } => Some(source),
            Self::DsymUnreadable { ref source, .. } | Self::Io(ref source) => Some(source),
            Self::DwarfOutsideBundle { ref source, .. } => Some(source),
            Self::AgeMismatch { .. }
            | Self::ArchMismatch { .. }
            | Self::BadHeader { .. }
            | Self::BuildIdMismatch { .. }
            | Self::DwarfCount { .. }
            | Self::GuidMismatch { .. }
            | Self::MachineMismatch { .. }
            | Self::NoBuildId { .. }
            | Self::NoCodeView
            | Self::NoDbiStream
            | Self::NoInfoStream
            | Self::NoPdbName
            | Self::NoUuid { .. }
            | Self::PdbCorrupt
            | Self::Truncated { .. }
            | Self::UuidMismatch { .. }
            | Self::WrongFormat { .. } => None,
        }
    }
}

impl From<PathIoError> for SymbolsError {
    #[inline]
    fn from(error: PathIoError) -> Self {
        Self::Io(error)
    }
}

fn article(format: &str) -> &'static str {
    if format.starts_with('E') { "an" } else { "a" }
}

fn read(bytes: &[u8], what: &'static str) -> Result<Elf, SymbolsError> {
    let not_elf = SymbolsError::WrongFormat {
        format: "ELF",
        what,
    };
    let file = match object::File::parse(bytes) {
        Ok(file) => file,
        Err(source) if bytes.starts_with(b"\x7fELF") => {
            return Err(SymbolsError::Corrupt { source, what });
        }
        Err(_) => return Err(not_elf),
    };
    if file.format() != BinaryFormat::Elf {
        return Err(not_elf);
    }
    let build_id = file
        .build_id()
        .map_err(|source| SymbolsError::Corrupt { source, what })?
        .ok_or(SymbolsError::NoBuildId { what })?
        .to_vec();
    let machine = u16_at(bytes, 18, file.endianness()).ok_or(SymbolsError::BadHeader { what })?;
    Ok(Elf {
        arch: file.architecture(),
        build_id,
        machine,
    })
}

#[inline]
pub fn check_pair(binary: &[u8], debug: &[u8]) -> Result<Pair, SymbolsError> {
    let bin = read(binary, "binary")?;
    let dbg = read(debug, "debug file")?;
    if bin.build_id != dbg.build_id {
        return Err(SymbolsError::BuildIdMismatch {
            binary: hex::encode(&bin.build_id),
            debug: hex::encode(&dbg.build_id),
        });
    }
    if bin.machine != dbg.machine || bin.arch != dbg.arch {
        return Err(SymbolsError::ArchMismatch {
            binary: format!("{:?}", bin.arch),
            debug: format!("{:?}", dbg.arch),
            other: "debug file",
        });
    }
    Ok(Pair {
        arch: format!("{:?}", bin.arch).to_lowercase(),
        build_id: hex::encode(&bin.build_id),
    })
}

fn macho_uuid(bytes: &[u8], what: &'static str) -> Result<([u8; 16], String), SymbolsError> {
    let format = "Mach-O";
    let file = object::File::parse(bytes).map_err(|source| SymbolsError::Unreadable {
        format,
        source,
        what,
    })?;
    if file.format() != BinaryFormat::MachO {
        return Err(SymbolsError::WrongFormat { format, what });
    }
    let uuid = file
        .mach_uuid()
        .map_err(|source| SymbolsError::Corrupt { source, what })?
        .ok_or(SymbolsError::NoUuid { what })?;
    Ok((uuid, format!("{:?}", file.architecture()).to_lowercase()))
}

#[inline]
pub fn check_dsym(binary: &[u8], dwarf: &[u8]) -> Result<DsymPair, SymbolsError> {
    let (bin_uuid, bin_arch) = macho_uuid(binary, "binary")?;
    let (dsym_uuid, dsym_arch) = macho_uuid(dwarf, "dSYM")?;
    if bin_uuid != dsym_uuid {
        return Err(SymbolsError::UuidMismatch {
            binary: hex::encode(bin_uuid),
            dsym: hex::encode(dsym_uuid),
        });
    }
    if bin_arch != dsym_arch {
        return Err(SymbolsError::ArchMismatch {
            binary: bin_arch,
            debug: dsym_arch,
            other: "dSYM",
        });
    }
    Ok(DsymPair {
        arch: bin_arch,
        uuid: hex::encode(bin_uuid),
    })
}

#[inline]
pub fn dwarf_file(bundle: &Path) -> Result<PathBuf, SymbolsError> {
    let dir = bundle.join("Contents/Resources/DWARF");
    let listed = path_io::read_dir(&dir).map_err(|source| SymbolsError::DsymUnreadable {
        bundle: bundle.to_path_buf(),
        source,
    })?;
    match <[PathBuf; 1]>::try_from(listed) {
        Ok([file]) => Ok(file),
        Err(files) => Err(SymbolsError::DwarfCount {
            bundle: bundle.to_path_buf(),
            found: files.len(),
        }),
    }
}

pub(crate) fn dsym_manifest(
    binary: &Path,
    bundle: &Path,
    tool: &str,
) -> Result<serde_json::Value, SymbolsError> {
    let bin = path_io::read(binary)?;
    let dwarf = dwarf_file(bundle)?;
    let dbg = path_io::read(&dwarf)?;
    let pair = check_dsym(&bin, &dbg)?;
    let rel = dwarf
        .strip_prefix(bundle)
        .map_err(|source| SymbolsError::DwarfOutsideBundle {
            bundle: bundle.to_path_buf(),
            dwarf: dwarf.clone(),
            source,
        })?;
    Ok(serde_json::json!({
        "uuid": pair.uuid,
        "arch": pair.arch,
        "sha256": dx_digest::sha256_hex(&bin),
        "dwarf": rel.to_string_lossy().replace('\\', "/"),
        "dsymutil": tool,
    }))
}

fn u16_at(bytes: &[u8], at: usize, endian: Endianness) -> Option<u16> {
    let (value, _) = from_bytes::<U16Bytes<Endianness>>(bytes.get(at..)?).ok()?;
    Some(value.get(endian))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let (value, _) = from_bytes::<U32Bytes<Endianness>>(bytes.get(at..)?).ok()?;
    Some(value.get(Endianness::Little))
}

fn to_usize(value: u32) -> Result<usize, SymbolsError> {
    usize::try_from(value).or(Err(SymbolsError::PdbCorrupt))
}

#[inline]
pub fn pe_codeview(bytes: &[u8]) -> Result<PeId, SymbolsError> {
    let (what, format) = ("binary", "PE");
    let file = object::File::parse(bytes).map_err(|source| SymbolsError::Unreadable {
        format,
        source,
        what,
    })?;
    if file.format() != BinaryFormat::Pe {
        return Err(SymbolsError::WrongFormat { format, what });
    }
    let cv = file
        .pdb_info()
        .map_err(|source| SymbolsError::Corrupt { source, what })?
        .ok_or(SymbolsError::NoCodeView)?;
    let truncated = SymbolsError::Truncated { what };
    let Some(nt_offset) = u32_at(bytes, 0x3c).and_then(|value| usize::try_from(value).ok()) else {
        return Err(truncated);
    };
    let machine = nt_offset
        .checked_add(4)
        .and_then(|at| u16_at(bytes, at, Endianness::Little));
    let version = nt_offset
        .checked_add(26)
        .and_then(|at| bytes.get(at..))
        .and_then(|rest| rest.get(..2));
    let (Some(machine), Some(&[major, minor])) = (machine, version) else {
        return Err(truncated);
    };
    Ok(PeId {
        age: cv.age(),
        guid: cv.guid(),
        linker_version: format!("{major}.{minor}"),
        machine,
        path: String::from_utf8_lossy(cv.path()).into_owned(),
    })
}

fn block_at(bytes: &[u8], block: usize, index: usize) -> Option<&[u8]> {
    let start = index.checked_mul(block)?;
    bytes.get(start..start.checked_add(block)?)
}

fn msf_streams(bytes: &[u8]) -> Result<Vec<Vec<u8>>, SymbolsError> {
    if !bytes.starts_with(MSF_MAGIC) {
        return Err(SymbolsError::WrongFormat {
            format: "PDB",
            what: "pdb",
        });
    }
    let corrupt = || SymbolsError::PdbCorrupt;
    let field = |at: usize| -> Result<usize, SymbolsError> {
        to_usize(u32_at(bytes, at).ok_or_else(corrupt)?)
    };
    let block = field(32)?;
    let dir_bytes = field(44)?;
    let map_block = field(52)?;
    if block == 0 || !block.is_power_of_two() || !bytes.len().is_multiple_of(block) {
        return Err(corrupt());
    }
    let read_blocks = |list: &[u32], len: usize| -> Result<Vec<u8>, SymbolsError> {
        let mut out = Vec::with_capacity(len);
        for &number in list {
            let data = block_at(bytes, block, to_usize(number)?).ok_or_else(corrupt)?;
            out.extend_from_slice(data);
        }
        out.truncate(len);
        Ok(out)
    };
    let numbers = |data: &[u8], count: usize| -> Result<Vec<u32>, SymbolsError> {
        (0..count)
            .map(|index| {
                index
                    .checked_mul(4)
                    .and_then(|at| u32_at(data, at))
                    .ok_or_else(corrupt)
            })
            .collect()
    };
    let map = block_at(bytes, block, map_block).ok_or_else(corrupt)?;
    let dir_blocks = numbers(map, dir_bytes.div_ceil(block))?;
    let dir = read_blocks(&dir_blocks, dir_bytes)?;
    let count = to_usize(u32_at(&dir, 0).ok_or_else(corrupt)?)?;
    let sizes = numbers(dir.get(4..).ok_or_else(corrupt)?, count)?;
    let mut at = count
        .checked_mul(4)
        .and_then(|len| len.checked_add(4))
        .ok_or_else(corrupt)?;
    let mut streams = Vec::new();
    for size in sizes {
        let length = if size == u32::MAX { 0 } else { to_usize(size)? };
        let blocks = length.div_ceil(block);
        let list = numbers(dir.get(at..).ok_or_else(corrupt)?, blocks)?;
        at = blocks
            .checked_mul(4)
            .and_then(|len| at.checked_add(len))
            .ok_or_else(corrupt)?;
        streams.push(read_blocks(&list, length)?);
    }
    Ok(streams)
}

fn pdb_identity(bytes: &[u8]) -> Result<PdbId, SymbolsError> {
    let streams = msf_streams(bytes)?;
    let info = streams
        .get(1)
        .filter(|stream| stream.len() >= 28)
        .ok_or(SymbolsError::NoInfoStream)?;
    let dbi = streams
        .get(3)
        .filter(|stream| stream.len() >= 64)
        .ok_or(SymbolsError::NoDbiStream)?;
    Ok(PdbId {
        age: u32_at(dbi, 8).ok_or(SymbolsError::NoDbiStream)?,
        guid: info
            .get(12..28)
            .and_then(|slice| slice.try_into().ok())
            .ok_or(SymbolsError::NoInfoStream)?,
        machine: u16_at(dbi, 58, Endianness::Little).ok_or(SymbolsError::NoDbiStream)?,
    })
}

fn compare_pdb(pe: &PeId, pdb: &PdbId) -> Result<PdbPair, SymbolsError> {
    if pe.guid != pdb.guid {
        return Err(SymbolsError::GuidMismatch {
            binary: hex::encode(pe.guid),
            pdb: hex::encode(pdb.guid),
        });
    }
    if pe.age != pdb.age {
        return Err(SymbolsError::AgeMismatch {
            binary: pe.age,
            pdb: pdb.age,
        });
    }
    if pe.machine != pdb.machine {
        return Err(SymbolsError::MachineMismatch {
            binary: pe.machine,
            pdb: pdb.machine,
        });
    }
    let arch = match pe.machine {
        0x8664 => "x86_64".to_owned(),
        0xaa64 => "aarch64".to_owned(),
        0x14c => "i386".to_owned(),
        other => format!("machine_{other:#x}"),
    };
    Ok(PdbPair {
        age: pe.age,
        arch,
        guid: hex::encode(pe.guid),
    })
}

pub(crate) fn pdb_manifest(binary: &Path, pdb: &Path) -> Result<serde_json::Value, SymbolsError> {
    let bin = path_io::read(binary)?;
    let dbg = path_io::read(pdb)?;
    let pe = pe_codeview(&bin)?;
    let pair = compare_pdb(&pe, &pdb_identity(&dbg)?)?;
    let name = pdb.file_name().ok_or(SymbolsError::NoPdbName)?;
    Ok(serde_json::json!({
        "guid": pair.guid,
        "age": pair.age,
        "arch": pair.arch,
        "sha256": dx_digest::sha256_hex(&bin),
        "pdb": name.to_string_lossy(),
        "codeview_path": pe.path,
        "linker_version": pe.linker_version,
    }))
}

#[cfg(test)]
mod tests;
