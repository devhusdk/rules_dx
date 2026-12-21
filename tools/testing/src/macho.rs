use object::macho::{MachHeader32, MachHeader64};
use object::read::macho::{
    FatArch, LoadCommandVariant, MachHeader, MachOFatFile32, MachOFatFile64,
};
use object::{Endianness, FileKind};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Links {
    pub dylibs: BTreeSet<String>,
    pub rpaths: Vec<String>,
}

fn read_thin<H>(data: &[u8], links: &mut Links) -> object::Result<()>
where
    H: MachHeader<Endian = Endianness>,
{
    let header = H::parse(data, 0)?;
    let endian = header.endian()?;
    let mut commands = header.load_commands(endian, data, 0)?;
    while let Some(command) = commands.next()? {
        let text = |name| {
            command
                .string(endian, name)
                .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        };
        match command.variant()? {
            LoadCommandVariant::Dylib(dylib) => {
                let _new = links.dylibs.insert(text(dylib.dylib.name)?);
            }
            LoadCommandVariant::Rpath(rpath) => links.rpaths.push(text(rpath.path)?),
            _ => {}
        }
    }
    Ok(())
}

fn read_fat<A: FatArch>(data: &[u8], arches: &[A], links: &mut Links) -> object::Result<()> {
    for arch in arches {
        let slice = arch.data(data)?;
        match FileKind::parse(slice)? {
            FileKind::MachO32 => read_thin::<MachHeader32<Endianness>>(slice, links)?,
            FileKind::MachO64 => read_thin::<MachHeader64<Endianness>>(slice, links)?,
            _ => {}
        }
    }
    Ok(())
}

#[must_use]
#[inline]
pub fn links(path: &Path) -> Option<Links> {
    let data = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let mut links = Links::default();
    let read = match FileKind::parse(data.as_slice()).ok()? {
        FileKind::MachO32 => read_thin::<MachHeader32<Endianness>>(&data, &mut links),
        FileKind::MachO64 => read_thin::<MachHeader64<Endianness>>(&data, &mut links),
        FileKind::MachOFat32 => MachOFatFile32::parse(data.as_slice())
            .and_then(|fat| read_fat(&data, fat.arches(), &mut links)),
        FileKind::MachOFat64 => MachOFatFile64::parse(data.as_slice())
            .and_then(|fat| read_fat(&data, fat.arches(), &mut links)),
        _ => return None,
    };
    read.unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    Some(links)
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if out.file_name().is_some() && out.pop() => {}
            other => out.push(other),
        }
    }
    out
}

fn resolve(image: &Path, dep: &str, rpaths: &[String]) -> Option<PathBuf> {
    let dir = image.parent()?;
    let loader_relative = |path: &str| {
        path.strip_prefix("@loader_path")
            .or_else(|| path.strip_prefix("@executable_path"))
            .map(|tail| dir.join(tail.trim_start_matches('/')))
    };
    let candidate = match dep.strip_prefix("@rpath/") {
        Some(rest) => rpaths
            .iter()
            .map(|rpath| loader_relative(rpath).unwrap_or_else(|| PathBuf::from(rpath)))
            .map(|base| base.join(rest))
            .find(|path| path.exists()),
        None => loader_relative(dep).filter(|path| path.exists()),
    };
    candidate.map(|path| normalize(&path))
}

#[must_use]
#[inline]
pub fn unresolved_loads(images: impl IntoIterator<Item = PathBuf>) -> Vec<String> {
    let mut queue: Vec<PathBuf> = images.into_iter().collect();
    let mut seen = BTreeSet::new();
    let mut missing = Vec::new();
    while let Some(image) = queue.pop() {
        if !seen.insert(image.clone()) {
            continue;
        }
        let Some(links) = links(&image) else {
            missing.push(format!("{} is not a Mach-O image", image.display()));
            continue;
        };
        for dep in &links.dylibs {
            if Path::new(dep).starts_with("/usr/lib") || Path::new(dep).starts_with("/System") {
                continue;
            }
            match resolve(&image, dep, &links.rpaths) {
                Some(resolved) => queue.push(resolved),
                None => missing.push(format!("{} loads {dep}", image.display())),
            }
        }
    }
    missing
}
