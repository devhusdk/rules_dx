use dx_archive::{read_zip_member, zip_names};
use dx_binfmt::{Abi, Format, inspect};
use object::{Object as _, ObjectSection as _, ObjectSymbol as _};
use std::fs::File;
use std::path::Path;

const MAX_MEMBER_BYTES: u64 = 1 << 30;

#[derive(Debug)]
pub struct Elf {
    pub machine: String,
    pub needed: Vec<String>,
    pub symbols: Vec<String>,
    pub android_api_level: Option<u32>,
}

#[derive(Debug)]
pub struct MachO {
    pub machine: String,
    pub platform: String,
    pub needed: Vec<String>,
    pub symbols: Vec<String>,
}

fn android_api_level(file: &object::File<'_>) -> Option<u32> {
    let note = file.section_by_name(".note.android.ident")?.data().ok()?;
    let level = note.get(20..24)?.try_into().ok()?;
    Some(u32::from_le_bytes(level))
}

#[must_use]
#[track_caller]
#[inline]
pub fn elf_facts(bytes: &[u8]) -> Elf {
    let images = inspect(bytes).unwrap_or_else(|error| panic!("inspect ELF: {error}"));
    let [image] = images.as_slice() else {
        panic!("expected one ELF image, found {}", images.len());
    };
    assert_eq!(image.format, Format::Elf, "not an ELF image");
    let file = object::File::parse(bytes).unwrap_or_else(|error| panic!("parse ELF: {error}"));
    let symbols = file
        .dynamic_symbols()
        .filter(object::ObjectSymbol::is_definition)
        .filter_map(|symbol| symbol.name().ok().map(str::to_owned))
        .collect();
    Elf {
        machine: image.machine.clone(),
        needed: image.needed.clone(),
        symbols,
        android_api_level: android_api_level(&file),
    }
}

#[must_use]
#[track_caller]
#[inline]
pub fn macho_facts(bytes: &[u8]) -> MachO {
    let images = inspect(bytes).unwrap_or_else(|error| panic!("inspect Mach-O: {error}"));
    let [image] = images.as_slice() else {
        panic!("expected one Mach-O image, found {}", images.len());
    };
    let Abi::Apple { platform, .. } = &image.abi else {
        panic!("not a Mach-O image: {image:?}");
    };
    let file = object::File::parse(bytes).unwrap_or_else(|error| panic!("parse Mach-O: {error}"));
    let symbols = file
        .symbols()
        .filter(object::ObjectSymbol::is_definition)
        .filter_map(|symbol| symbol.name().ok().map(str::to_owned))
        .collect();
    MachO {
        machine: image.machine.clone(),
        platform: platform.clone(),
        needed: image.needed.clone(),
        symbols,
    }
}

#[must_use]
#[track_caller]
#[inline]
pub fn zip_entry(archive: &Path, name: &str) -> Option<Vec<u8>> {
    read_zip_member(archive, name, MAX_MEMBER_BYTES)
        .unwrap_or_else(|error| panic!("read {name} from {}: {error}", archive.display()))
}

#[must_use]
#[track_caller]
#[inline]
pub fn zip_listing(archive: &Path) -> Vec<String> {
    let file =
        File::open(archive).unwrap_or_else(|error| panic!("open {}: {error}", archive.display()));
    zip_names(file).unwrap_or_else(|error| panic!("list {}: {error}", archive.display()))
}

#[must_use]
#[track_caller]
#[inline]
pub fn abi_machine(abi: &str) -> &'static str {
    match abi {
        "arm64-v8a" => "aarch64",
        "x86_64" => "x86_64",
        other => panic!("unknown abi {other}"),
    }
}
