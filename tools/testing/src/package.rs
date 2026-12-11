use dx_archive::{read_zip_member, zip_names};
use dx_binfmt::{Format, inspect};
use object::{Object as _, ObjectSymbol as _};
use std::fs::File;
use std::path::Path;

const MAX_MEMBER_BYTES: u64 = 1 << 30;

#[derive(Debug)]
pub struct Elf {
    pub machine: String,
    pub needed: Vec<String>,
    pub symbols: Vec<String>,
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

/// Maps an Android ABI name to the ELF machine name its native libraries report.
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
