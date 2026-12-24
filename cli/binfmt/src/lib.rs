use core::fmt;
use object::elf;
use object::macho;
use object::pe;
use object::pod;
use object::read::elf::ElfFile;
use object::read::elf::FileHeader;
use object::read::elf::{Dyn as _, ProgramHeader as _};
use object::read::macho::MachOFatFile;
use object::read::macho::{FatArch, LoadCommandVariant, MachHeader};
use object::read::pe::{ImageNtHeaders, ImageOptionalHeader as _, PeFile};
use object::{FileKind, LittleEndian, Object as _, ObjectSection as _};

const DELAY_LOAD_USES_RVAS: u32 = 1;

const WASM_MACHINE: &str = "wasm32";

const WASM_MAGIC: &[u8] = b"\0asm\x01\0\0\0";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Abi {
    Apple { minos: String, platform: String },
    Gnu,
    Msvc { subsystem: String },
    Musl,
    Static,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Elf,
    MachO,
    Pe,
    Wasm,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub abi: Abi,
    pub format: Format,
    pub machine: String,
    pub needed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElfLinkage {
    pub interpreter: Option<String>,
    pub machine: String,
    pub needed: Vec<String>,
    pub rpath: Option<String>,
    pub runpath: Option<String>,
    pub soname: Option<String>,
}

impl fmt::Display for Error {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl core::error::Error for Error {}

impl Format {
    #[must_use]
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Elf => "elf",
            Self::MachO => "macho",
            Self::Pe => "pe",
            Self::Wasm => "wasm",
        }
    }
}

impl Abi {
    #[must_use]
    #[inline]
    pub fn name(&self) -> String {
        match *self {
            Self::Gnu => "gnu".to_owned(),
            Self::Musl => "musl".to_owned(),
            Self::Static => "static".to_owned(),
            Self::Apple {
                ref platform,
                ref minos,
            } => format!("{platform} {minos}"),
            Self::Msvc { ref subsystem } => format!("msvc {subsystem}"),
        }
    }
}

fn apple_platform(raw: u32) -> String {
    match raw {
        macho::PLATFORM_MACOS => "macos".to_owned(),
        macho::PLATFORM_IOS => "ios".to_owned(),
        macho::PLATFORM_TVOS => "tvos".to_owned(),
        macho::PLATFORM_WATCHOS => "watchos".to_owned(),
        macho::PLATFORM_MACCATALYST => "maccatalyst".to_owned(),
        macho::PLATFORM_IOSSIMULATOR => "iossimulator".to_owned(),
        _ => format!("platform-{raw}"),
    }
}

fn apple_version(raw: u32) -> String {
    let (major, minor, patch) = (raw >> 16i32, (raw >> 8i32) & 0xff, raw & 0xff);
    if patch == 0 {
        format!("{major}.{minor}")
    } else {
        format!("{major}.{minor}.{patch}")
    }
}

fn bytes_at<const N: usize>(data: &[u8], at: usize) -> Option<[u8; N]> {
    data.get(at..at.checked_add(N)?)?.try_into().ok()
}

#[must_use]
#[inline]
pub fn elf_machine_name(raw: u16) -> String {
    match raw {
        elf::EM_386 => "x86".to_owned(),
        elf::EM_ARM => "arm".to_owned(),
        elf::EM_X86_64 => "x86_64".to_owned(),
        elf::EM_AARCH64 => "aarch64".to_owned(),
        elf::EM_RISCV => "riscv".to_owned(),
        _ => format!("elf-0x{raw:x}"),
    }
}

fn elf_producers<H>(bytes: &[u8]) -> Vec<String>
where
    H: FileHeader<Endian = object::Endianness>,
{
    let comment = || {
        let file = ElfFile::<H>::parse(bytes).ok()?;
        file.section_by_name(".comment")?.data().ok()
    };
    let Some(data) = comment() else {
        return Vec::new();
    };
    data.split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .map(utf8)
        .fold(Vec::new(), |mut found, producer| {
            if !found.contains(&producer) {
                found.push(producer);
            }
            found
        })
}

fn fail(what: &str, error: impl fmt::Display) -> Error {
    Error(format!("{what}: {error}"))
}

#[inline]
pub fn inspect(bytes: &[u8]) -> Result<Vec<Image>, Error> {
    if bytes.starts_with(WASM_MAGIC) {
        return Ok(vec![Image {
            format: Format::Wasm,
            machine: WASM_MACHINE.to_owned(),
            abi: Abi::Static,
            needed: Vec::new(),
        }]);
    }
    let kind = FileKind::parse(bytes).map_err(|error| fail("unknown binary format", error))?;
    match kind {
        FileKind::Elf32 | FileKind::Elf64 => Ok(vec![inspect_elf(bytes)?]),
        FileKind::MachO32 => Ok(vec![inspect_macho::<
            macho::MachHeader32<object::Endianness>,
        >(bytes)?]),
        FileKind::MachO64 => Ok(vec![inspect_macho::<
            macho::MachHeader64<object::Endianness>,
        >(bytes)?]),
        FileKind::MachOFat32 => inspect_fat::<macho::FatArch32>(bytes),
        FileKind::MachOFat64 => inspect_fat::<macho::FatArch64>(bytes),
        FileKind::Pe32 => Ok(vec![inspect_pe::<pe::ImageNtHeaders32>(bytes)?]),
        FileKind::Pe64 => Ok(vec![inspect_pe::<pe::ImageNtHeaders64>(bytes)?]),
        other => Err(Error(format!("unsupported binary format {other:?}"))),
    }
}

#[inline]
pub fn elf_linkage(bytes: &[u8]) -> Result<ElfLinkage, Error> {
    match FileKind::parse(bytes).map_err(|error| fail("unknown binary format", error))? {
        FileKind::Elf32 => read_elf::<elf::FileHeader32<object::Endianness>>(bytes),
        FileKind::Elf64 => read_elf::<elf::FileHeader64<object::Endianness>>(bytes),
        other => Err(Error(format!("{other:?} is not an ELF file"))),
    }
}

fn loaded_bytes<H>(
    segments: &[H::ProgramHeader],
    endian: object::Endianness,
    bytes: &[u8],
    address: u64,
    size: u64,
) -> Option<Vec<u8>>
where
    H: FileHeader<Endian = object::Endianness>,
{
    let size = usize::try_from(size)
        .ok()
        .filter(|size| *size <= bytes.len())?;
    let mut loaded = Vec::with_capacity(size);
    while loaded.len() < size {
        let at = address.checked_add(loaded.len() as u64)?;
        let part = segments
            .iter()
            .filter(|segment| segment.p_type(endian) == elf::PT_LOAD)
            .find_map(|segment| {
                let skipped = at.checked_sub(segment.p_vaddr(endian).into())?;
                segment
                    .data(endian, bytes)
                    .ok()?
                    .get(usize::try_from(skipped).ok()?..)
                    .filter(|part| !part.is_empty())
            })?;
        loaded.extend(part.iter().take(size.saturating_sub(loaded.len())));
    }
    Some(loaded)
}

fn read_elf<H>(bytes: &[u8]) -> Result<ElfLinkage, Error>
where
    H: FileHeader<Endian = object::Endianness>,
{
    let header = H::parse(bytes).map_err(|error| fail("bad ELF header", error))?;
    let endian = header
        .endian()
        .map_err(|error| fail("bad ELF header", error))?;
    let segments = header
        .program_headers(endian, bytes)
        .map_err(|error| fail("bad ELF program headers", error))?;
    let mut linkage = ElfLinkage {
        interpreter: None,
        machine: elf_machine_name(header.e_machine(endian)),
        needed: Vec::new(),
        rpath: None,
        runpath: None,
        soname: None,
    };
    for segment in segments {
        if let Some(found) = segment
            .interpreter(endian, bytes)
            .map_err(|error| fail("bad ELF interpreter", error))?
        {
            linkage.interpreter = Some(utf8(found));
        }
        let Some(entries) = segment
            .dynamic(endian, bytes)
            .map_err(|error| fail("bad ELF dynamic segment", error))?
        else {
            continue;
        };
        let (mut strtab, mut strsz) = (None, 0u64);
        let mut named = Vec::new();
        for entry in entries {
            match entry.tag32(endian) {
                Some(elf::DT_NULL) => break,
                Some(elf::DT_STRTAB) => strtab = Some(entry.d_val(endian).into()),
                Some(elf::DT_STRSZ) => strsz = entry.d_val(endian).into(),
                Some(tag @ (elf::DT_NEEDED | elf::DT_RPATH | elf::DT_RUNPATH | elf::DT_SONAME)) => {
                    named.push((tag, entry));
                }
                _ => {}
            }
        }
        if named.is_empty() {
            continue;
        }
        let address =
            strtab.ok_or_else(|| Error("ELF dynamic segment has no string table".to_owned()))?;
        let table = loaded_bytes::<H>(segments, endian, bytes, address, strsz)
            .ok_or_else(|| Error("ELF dynamic string table is outside the file".to_owned()))?;
        let strings = object::read::StringTable::new(table.as_slice(), 0, table.len() as u64);
        for (tag, entry) in named {
            let text = entry
                .string(endian, strings)
                .map(utf8)
                .map_err(|error| fail("bad ELF dynamic string", error))?;
            match tag {
                elf::DT_NEEDED => linkage.needed.push(text),
                elf::DT_RPATH => linkage.rpath = Some(text),
                elf::DT_RUNPATH => linkage.runpath = Some(text),
                _ => linkage.soname = Some(text),
            }
        }
    }
    Ok(linkage)
}

fn inspect_elf(bytes: &[u8]) -> Result<Image, Error> {
    let linkage = elf_linkage(bytes)?;
    let abi = match linkage.interpreter {
        None => Abi::Static,
        Some(path)
            if path
                .rsplit('/')
                .next()
                .is_some_and(|name| name.contains("musl")) =>
        {
            Abi::Musl
        }
        Some(_) => Abi::Gnu,
    };
    Ok(Image {
        format: Format::Elf,
        machine: linkage.machine,
        abi,
        needed: sorted(linkage.needed),
    })
}

fn inspect_fat<A>(bytes: &[u8]) -> Result<Vec<Image>, Error>
where
    A: FatArch,
{
    let fat =
        MachOFatFile::<A>::parse(bytes).map_err(|error| fail("bad Mach-O fat header", error))?;
    let mut images = Vec::new();
    for arch in fat.arches() {
        let slice = arch
            .data(bytes)
            .map_err(|error| fail("bad Mach-O fat slice", error))?;
        match FileKind::parse(slice).map_err(|error| fail("bad Mach-O fat slice", error))? {
            FileKind::MachO32 => images.push(inspect_macho::<
                macho::MachHeader32<object::Endianness>,
            >(slice)?),
            FileKind::MachO64 => images.push(inspect_macho::<
                macho::MachHeader64<object::Endianness>,
            >(slice)?),
            other => return Err(Error(format!("Mach-O fat slice is {other:?}"))),
        }
    }
    if images.is_empty() {
        return Err(Error("Mach-O fat binary has no slices".to_owned()));
    }
    Ok(images)
}

fn inspect_macho<H>(bytes: &[u8]) -> Result<Image, Error>
where
    H: MachHeader<Endian = object::Endianness>,
{
    let header = H::parse(bytes, 0).map_err(|error| fail("bad Mach-O header", error))?;
    let endian = header
        .endian()
        .map_err(|error| fail("bad Mach-O header", error))?;
    let mut commands = header
        .load_commands(endian, bytes, 0)
        .map_err(|error| fail("bad Mach-O load commands", error))?;
    let mut abi = None;
    let mut needed = Vec::new();
    while let Some(command) = commands
        .next()
        .map_err(|error| fail("bad Mach-O load command", error))?
    {
        match command
            .variant()
            .map_err(|error| fail("bad Mach-O load command", error))?
        {
            LoadCommandVariant::Dylib(dylib) => {
                let name = command
                    .string(endian, dylib.dylib.name)
                    .map_err(|error| fail("bad Mach-O dylib name", error))?;
                needed.push(utf8(name));
            }
            LoadCommandVariant::BuildVersion(build) => {
                abi = Some(Abi::Apple {
                    minos: apple_version(build.minos.get(endian)),
                    platform: apple_platform(build.platform.get(endian)),
                });
            }
            LoadCommandVariant::VersionMin(min) if abi.is_none() => {
                let platform = match command.cmd() {
                    macho::LC_VERSION_MIN_MACOSX => macho::PLATFORM_MACOS,
                    macho::LC_VERSION_MIN_IPHONEOS => macho::PLATFORM_IOS,
                    macho::LC_VERSION_MIN_TVOS => macho::PLATFORM_TVOS,
                    macho::LC_VERSION_MIN_WATCHOS => macho::PLATFORM_WATCHOS,
                    _ => continue,
                };
                abi = Some(Abi::Apple {
                    minos: apple_version(min.version.get(endian)),
                    platform: apple_platform(platform),
                });
            }
            _ => {}
        }
    }
    Ok(Image {
        format: Format::MachO,
        machine: macho_machine_name(header.cputype(endian)),
        abi: abi.ok_or_else(|| Error("Mach-O image has no build version".to_owned()))?,
        needed: sorted(needed),
    })
}

fn inspect_pe<Pe>(bytes: &[u8]) -> Result<Image, Error>
where
    Pe: ImageNtHeaders,
{
    let file = PeFile::<Pe>::parse(bytes).map_err(|error| fail("bad PE image", error))?;
    let headers = file.nt_headers();
    let mut needed = Vec::new();
    if let Some(table) = file
        .import_table()
        .map_err(|error| fail("bad PE import table", error))?
    {
        let mut descriptors = table
            .descriptors()
            .map_err(|error| fail("bad PE import table", error))?;
        while let Some(descriptor) = descriptors
            .next()
            .map_err(|error| fail("bad PE import descriptor", error))?
        {
            let name = table
                .name(descriptor.name.get(LittleEndian))
                .map_err(|error| fail("bad PE import name", error))?;
            needed.push(utf8(name));
        }
    }
    if let Some(table) = file
        .data_directories()
        .delay_load_import_table(bytes, &file.section_table())
        .map_err(|error| fail("bad PE delay-load table", error))?
    {
        let mut descriptors = table
            .descriptors()
            .map_err(|error| fail("bad PE delay-load table", error))?;
        while let Some(descriptor) = descriptors
            .next()
            .map_err(|error| fail("bad PE delay-load descriptor", error))?
        {
            let stored = descriptor.dll_name_rva.get(LittleEndian);
            let rva = if descriptor.attributes.get(LittleEndian) & DELAY_LOAD_USES_RVAS == 0 {
                u32::try_from(headers.optional_header().image_base())
                    .ok()
                    .and_then(|base| stored.checked_sub(base))
                    .ok_or_else(|| Error("PE delay-load name is outside the image".to_owned()))?
            } else {
                stored
            };
            let name = table
                .name(rva)
                .map_err(|error| fail("bad PE delay-load name", error))?;
            needed.push(utf8(name));
        }
    }
    Ok(Image {
        format: Format::Pe,
        machine: pe_machine_name(headers.file_header().machine.get(LittleEndian)),
        abi: Abi::Msvc {
            subsystem: pe_subsystem(headers.optional_header().subsystem()),
        },
        needed: sorted(needed),
    })
}

#[must_use]
#[inline]
pub fn machine(head: &[u8]) -> Option<String> {
    if head.starts_with(WASM_MAGIC) {
        return Some(WASM_MACHINE.to_owned());
    }
    if head.len() >= 20 && head.starts_with(b"\x7fELF") {
        let pair = bytes_at::<2>(head, 18)?;
        let raw = match *head.get(5)? {
            1 => u16::from_le_bytes(pair),
            2 => u16::from_be_bytes(pair),
            _ => return None,
        };
        return Some(elf_machine_name(raw));
    }
    if head.len() >= 0x40 && head.starts_with(b"MZ") {
        let offset = u32::from_le_bytes(bytes_at::<4>(head, 0x3c)?) as usize;
        let [b'P', b'E', 0, 0, lo, hi] = bytes_at::<6>(head, offset)? else {
            return None;
        };
        return Some(pe_machine_name(u16::from_le_bytes([lo, hi])));
    }
    if let [m0, m1, m2, m3, c0, c1, c2, c3, ..] = *head {
        let cpu = [c0, c1, c2, c3];
        return match [m0, m1, m2, m3] {
            [0xcf | 0xce, 0xfa, 0xed, 0xfe] => Some(macho_machine_name(u32::from_le_bytes(cpu))),
            [0xfe, 0xed, 0xfa, 0xcf | 0xce] => Some(macho_machine_name(u32::from_be_bytes(cpu))),
            _ => None,
        };
    }
    None
}

#[inline]
pub fn machines(bytes: &[u8]) -> Result<Vec<String>, Error> {
    let kind = FileKind::parse(bytes).map_err(|error| fail("unknown binary format", error))?;
    match kind {
        FileKind::Coff => {
            let (header, _) = pod::from_bytes::<pe::ImageFileHeader>(bytes)
                .map_err(|()| Error("COFF object is shorter than its header".to_owned()))?;
            Ok(vec![pe_machine_name(header.machine.get(LittleEndian))])
        }
        FileKind::CoffBig => {
            let (header, _) = pod::from_bytes::<pe::AnonObjectHeaderBigobj>(bytes)
                .map_err(|()| Error("COFF big object is shorter than its header".to_owned()))?;
            Ok(vec![pe_machine_name(header.machine.get(LittleEndian))])
        }
        FileKind::CoffImport => {
            let (header, _) = pod::from_bytes::<pe::ImportObjectHeader>(bytes)
                .map_err(|()| Error("COFF import object is shorter than its header".to_owned()))?;
            Ok(vec![pe_machine_name(header.machine.get(LittleEndian))])
        }
        FileKind::Archive => {
            let archive = object::read::archive::ArchiveFile::parse(bytes)
                .map_err(|error| fail("bad archive", error))?;
            let mut names = Vec::new();
            for member in archive.members() {
                let entry = member.map_err(|error| fail("bad archive member", error))?;
                let data = entry
                    .data(bytes)
                    .map_err(|error| fail("bad archive member", error))?;
                if FileKind::parse(data).is_ok_and(|found| found == FileKind::Archive) {
                    return Err(Error("archive member is another archive".to_owned()));
                }
                names.extend(machines(data)?);
            }
            if names.is_empty() {
                return Err(Error("archive has no members".to_owned()));
            }
            Ok(names)
        }
        FileKind::MachO32 => Ok(vec![macho_header_machine::<
            macho::MachHeader32<object::Endianness>,
        >(bytes)?]),
        FileKind::MachO64 => Ok(vec![macho_header_machine::<
            macho::MachHeader64<object::Endianness>,
        >(bytes)?]),
        _ => Ok(inspect(bytes)?
            .into_iter()
            .map(|image| image.machine)
            .collect()),
    }
}

fn macho_header_machine<H>(bytes: &[u8]) -> Result<String, Error>
where
    H: MachHeader<Endian = object::Endianness>,
{
    let header = H::parse(bytes, 0).map_err(|error| fail("bad Mach-O header", error))?;
    let endian = header
        .endian()
        .map_err(|error| fail("bad Mach-O header", error))?;
    Ok(macho_machine_name(header.cputype(endian)))
}

#[must_use]
#[inline]
pub fn macho_machine_name(raw: u32) -> String {
    match raw {
        macho::CPU_TYPE_X86 => "x86".to_owned(),
        macho::CPU_TYPE_X86_64 => "x86_64".to_owned(),
        macho::CPU_TYPE_ARM => "arm".to_owned(),
        macho::CPU_TYPE_ARM64 => "aarch64".to_owned(),
        _ => format!("macho-0x{raw:x}"),
    }
}

#[must_use]
#[inline]
pub fn pe_machine_name(raw: u16) -> String {
    match raw {
        pe::IMAGE_FILE_MACHINE_I386 => "x86".to_owned(),
        pe::IMAGE_FILE_MACHINE_AMD64 => "x86_64".to_owned(),
        pe::IMAGE_FILE_MACHINE_ARM64 => "aarch64".to_owned(),
        pe::IMAGE_FILE_MACHINE_ARMNT => "arm".to_owned(),
        _ => format!("pe-0x{raw:x}"),
    }
}

fn pe_subsystem(raw: u16) -> String {
    match raw {
        pe::IMAGE_SUBSYSTEM_WINDOWS_CUI => "console".to_owned(),
        pe::IMAGE_SUBSYSTEM_WINDOWS_GUI => "windows".to_owned(),
        _ => format!("subsystem-{raw}"),
    }
}

#[must_use]
#[inline]
pub fn producers(bytes: &[u8]) -> Vec<String> {
    match FileKind::parse(bytes) {
        Ok(FileKind::Elf32) => elf_producers::<elf::FileHeader32<object::Endianness>>(bytes),
        Ok(FileKind::Elf64) => elf_producers::<elf::FileHeader64<object::Endianness>>(bytes),
        Ok(FileKind::Pe32 | FileKind::Pe64) => rich_producers(bytes),
        _ => Vec::new(),
    }
}

fn rich_entries(bytes: &[u8]) -> Option<Vec<String>> {
    const DANS: u32 = 0x536e_6144;
    let word = |at: usize| bytes_at::<4>(bytes, at).map(u32::from_le_bytes);
    let lfanew = word(0x3c)? as usize;
    let stub = bytes.get(..lfanew).unwrap_or(bytes);
    let rich = stub.windows(4).rposition(|window| window == b"Rich")?;
    let key = word(rich + 4)?;
    let start = (0x40..rich)
        .step_by(4)
        .find(|at| word(*at).is_some_and(|raw| raw ^ key == DANS))?;
    let mut found = Vec::new();
    for at in (start + 16..rich.saturating_sub(7)).step_by(8) {
        let id = word(at)? ^ key;
        let count = word(at + 4)?;
        if count ^ key == 0 {
            continue;
        }
        let producer = format!("msvc {}.{}", id >> 16i32, id & 0xffff);
        if !found.contains(&producer) {
            found.push(producer);
        }
    }
    Some(found)
}

fn rich_producers(bytes: &[u8]) -> Vec<String> {
    rich_entries(bytes).unwrap_or_default()
}

fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names.dedup();
    names
}

fn utf8(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests;
