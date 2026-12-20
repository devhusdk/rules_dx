use dx_testing::CommandExt as _;
use object::macho::{MachHeader32, MachHeader64};
use object::read::macho::{
    FatArch, LoadCommandVariant, MachHeader, MachOFatFile32, MachOFatFile64,
};
use object::{Endianness, FileKind};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

const REPO: &str = "+python+python_3_12_aarch64_apple_darwin";
const MODULES: &str = "import ctypes, decimal, hashlib, lzma, readline, sqlite3, ssl, zlib";

#[derive(Default)]
struct Links {
    dylibs: BTreeSet<String>,
    rpaths: Vec<String>,
}

fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read runfiles").flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, found);
        } else {
            found.push(path);
        }
    }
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

fn links(path: &Path) -> Option<Links> {
    let data = fs::read(path).expect("read runfile");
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
            Component::ParentDir if out.file_name().is_some() => {
                let _popped = out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn resolve(image: &Path, dep: &str, rpaths: &[String]) -> Option<PathBuf> {
    let dir = image.parent().expect("image directory");
    let candidate = if let Some(rest) = dep.strip_prefix("@rpath/") {
        rpaths.iter().find_map(|rpath| {
            let base = match rpath
                .strip_prefix("@loader_path")
                .or_else(|| rpath.strip_prefix("@executable_path"))
            {
                Some(tail) => dir.join(tail.trim_start_matches('/')),
                None => PathBuf::from(rpath),
            };
            let path = base.join(rest);
            path.exists().then_some(path)
        })
    } else {
        dep.strip_prefix("@loader_path/")
            .or_else(|| dep.strip_prefix("@executable_path/"))
            .map(|rest| dir.join(rest))
            .filter(|path| path.exists())
    };
    candidate.map(|path| normalize(&path))
}

fn interpreter_images() -> Vec<(PathBuf, Links)> {
    let mut files = Vec::new();
    walk(
        &dx_testing::rlocation(REPO).expect("interpreter repository is in the runfiles"),
        &mut files,
    );
    let images: Vec<(PathBuf, Links)> = files
        .into_iter()
        .filter_map(|path| links(&path).map(|links| (path, links)))
        .collect();
    assert!(
        !images.is_empty(),
        "no Mach-O image of {REPO} in the runfiles"
    );
    images
}

#[test]
fn interpreter_dylibs_are_runfiles_inputs() {
    let mut queue: Vec<PathBuf> = interpreter_images()
        .into_iter()
        .map(|(path, _)| path)
        .collect();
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
    assert_eq!(missing, Vec::<String>::new());
}

#[test]
fn interpreter_imports_native_modules() {
    let python = interpreter_images()
        .into_iter()
        .map(|(path, _)| path)
        .find(|path| path.ends_with("bin/python3.12"))
        .expect("bin/python3.12 is not in the runfiles");
    let done = Command::new(python)
        .args(["-I", "-c", MODULES])
        .run_output()
        .expect("run python");
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
}
