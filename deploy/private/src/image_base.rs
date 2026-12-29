use crate::{OciLayout, oci_visit_layer};
use alloc::collections::{BTreeMap, BTreeSet};
use core::error;
use core::fmt::{self, Display};
use core::iter;
use dx_archive::{Entry, EntryKind};
use dx_binfmt::ElfLinkage;
use dx_host_env::Arch;
use std::collections::HashSet;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const LINK_HOPS: usize = 40;

const SCRIPT_DEPTH: usize = 4;

const SCRIPT_LINE_BYTES: u64 = 256;

const OPAQUE: &str = ".wh..wh..opq";

const WHITEOUT: &str = ".wh.";

const WHITEOUT_METADATA: &str = ".wh..wh.";

#[derive(Debug)]
pub(crate) enum ImageBaseError {
    Copy {
        path: PathBuf,
        source: io::Error,
    },
    Layer {
        path: PathBuf,
        source: io::Error,
    },
    MissingFrameworks {
        frameworks: Vec<String>,
        image: String,
    },
    RuntimeConfig {
        path: PathBuf,
        source: io::Error,
    },
    Unfit {
        bases: Vec<UnfitBase>,
        image: String,
        program: String,
    },
}

#[derive(Debug)]
pub(crate) struct UnfitBase {
    name: String,
    problems: Vec<String>,
}

impl Display for ImageBaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Copy {
                ref path,
                ref source,
            } => write!(f, "cannot copy {}: {source}", path.display()),
            Self::Layer {
                ref path,
                ref source,
            } => write!(f, "cannot read image layer {}: {source}", path.display()),
            Self::MissingFrameworks {
                ref frameworks,
                ref image,
            } => write!(
                f,
                "{image}: the app cannot start in the image, which has no {}\n\
                 The dotnet base has only Microsoft.NETCore.App. With runtime = True the image also has Microsoft.AspNetCore.App.",
                frameworks.join(" and no ")
            ),
            Self::RuntimeConfig {
                ref path,
                ref source,
            } => write!(
                f,
                "cannot read the runtime config {}: {source}",
                path.display()
            ),
            Self::Unfit {
                ref bases,
                ref image,
                ref program,
            } => {
                write!(f, "{image}: {program} cannot start in the image")?;
                for base in bases {
                    for problem in &base.problems {
                        write!(f, "\n  base {}: {problem}", base.name)?;
                    }
                }
                f.write_str("\nPick a base that has these files, or link the binary statically.")
            }
        }
    }
}

impl error::Error for ImageBaseError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::Copy { ref source, .. }
            | Self::Layer { ref source, .. }
            | Self::RuntimeConfig { ref source, .. } => Some(source),
            Self::MissingFrameworks { .. } | Self::Unfit { .. } => None,
        }
    }
}

pub(crate) struct ImageBases<'args> {
    bases: Vec<(&'args str, &'args Path)>,
    image: &'args str,
    layers: Vec<&'args Path>,
    programs: Vec<&'args str>,
    runtime_config: Option<&'args Path>,
}

impl<'args> ImageBases<'args> {
    fn choose(&self) -> Result<&'args Path, ImageBaseError> {
        let needed = self.runtime_config.map_or(Ok(Vec::new()), |path| {
            read_frameworks(path).map_err(|source| ImageBaseError::RuntimeConfig {
                path: path.to_path_buf(),
                source,
            })
        })?;
        let mut unfit = Vec::new();
        let mut failing = BTreeSet::new();
        for &(name, layout) in &self.bases {
            let base = OciLayout::read(layout).map_err(|source| ImageBaseError::Layer {
                path: layout.to_path_buf(),
                source,
            })?;
            let mut root = Rootfs::default();
            for layer in base
                .layers
                .iter()
                .map(PathBuf::as_path)
                .chain(self.layers.iter().copied())
            {
                root.apply(layer).map_err(|source| ImageBaseError::Layer {
                    path: layer.to_path_buf(),
                    source,
                })?;
            }
            let mut problems = Vec::new();
            for &program in &self.programs {
                let found = root.start_problems(program, &base.architecture);
                if !found.is_empty() {
                    let _new = failing.insert(program);
                }
                problems.extend(found);
            }
            if problems.is_empty() {
                let host = self.programs.first().copied().unwrap_or_default();
                let frameworks = root.missing_frameworks(host, &needed);
                if frameworks.is_empty() {
                    return Ok(layout);
                }
                return Err(ImageBaseError::MissingFrameworks {
                    frameworks,
                    image: self.image.to_owned(),
                });
            }
            unfit.push(UnfitBase {
                name: name.to_owned(),
                problems,
            });
        }
        Err(ImageBaseError::Unfit {
            bases: unfit,
            image: self.image.to_owned(),
            program: failing.into_iter().collect::<Vec<_>>().join(" and "),
        })
    }

    pub(crate) fn parse(args: &'args [String]) -> Option<Self> {
        let [image, program, options @ ..] = args else {
            return None;
        };
        let mut parsed = Self {
            bases: Vec::new(),
            image,
            layers: Vec::new(),
            programs: vec![program],
            runtime_config: None,
        };
        for option in options.chunks(2) {
            match option {
                [flag, value] if flag == "--base" => {
                    let (name, layout) = value.split_once('=')?;
                    parsed.bases.push((name, Path::new(layout)));
                }
                [flag, value] if flag == "--layer" => parsed.layers.push(Path::new(value)),
                [flag, value] if flag == "--program" => parsed.programs.push(value),
                [flag, value] if flag == "--runtime-config" => {
                    parsed.runtime_config = Some(Path::new(value));
                }
                _ => return None,
            }
        }
        (!parsed.bases.is_empty()).then_some(parsed)
    }
}

pub(crate) fn check_image_base(bases: &ImageBases<'_>, stamp: &Path) -> Result<(), ImageBaseError> {
    let _chosen = bases.choose()?;
    fs::write(stamp, b"").map_err(|source| ImageBaseError::Copy {
        path: stamp.to_path_buf(),
        source,
    })
}

pub(crate) fn write_image_base(bases: &ImageBases<'_>, out: &Path) -> Result<(), ImageBaseError> {
    copy_layout(bases.choose()?, out)
}

fn copy_layout(from: &Path, to: &Path) -> Result<(), ImageBaseError> {
    let failed = |source| ImageBaseError::Copy {
        path: from.to_path_buf(),
        source,
    };
    fs::create_dir_all(to).map_err(failed)?;
    for item in fs::read_dir(from).map_err(failed)? {
        let name = item.map_err(failed)?.file_name();
        let source = from.join(&name);
        if source.is_dir() {
            copy_layout(&source, &to.join(&name))?;
        } else {
            let _bytes = fs::copy(&source, to.join(&name)).map_err(failed)?;
        }
    }
    Ok(())
}

#[derive(Clone)]
enum Content {
    Dir,
    Elf(Result<ElfLinkage, dx_binfmt::Error>),
    Other,
    Script(String),
    Symlink(String),
}

struct Node {
    content: Content,
    layer: usize,
}

struct Loaded<'root> {
    linkage: &'root ElfLinkage,
    loader: Option<usize>,
    origin: String,
    path: String,
}

#[derive(Default)]
struct Rootfs {
    layer: usize,
    nodes: BTreeMap<String, Node>,
}

impl Rootfs {
    fn add(&mut self, entry: &Entry<'_>, body: &mut dyn Read) -> io::Result<()> {
        let (dir, name) = split_path(entry.name);
        let parent = self
            .walk(dir)
            .ok_or_else(|| io::Error::other(format!("'{}' has a broken parent", entry.name)))?;
        if name == OPAQUE {
            self.hide(|path| parent.is_empty() || is_below(path, &parent));
            return Ok(());
        }
        if name.starts_with(WHITEOUT_METADATA) {
            return Ok(());
        }
        if let Some(hidden) = name.strip_prefix(WHITEOUT) {
            let hidden = join(&parent, hidden);
            self.hide(|path| path == hidden || is_below(path, &hidden));
            return Ok(());
        }
        let content = match entry.kind {
            EntryKind::Dir => Content::Dir,
            EntryKind::File => read_content(body)?,
            EntryKind::HardLink => {
                let target = entry.link_target.unwrap_or_default();
                self.find(target).cloned().ok_or_else(|| {
                    io::Error::other(format!(
                        "'{}' links to '{target}', which is missing",
                        entry.name
                    ))
                })?
            }
            EntryKind::Symlink => {
                Content::Symlink(entry.link_target.unwrap_or_default().to_owned())
            }
            EntryKind::Other => Content::Other,
        };
        for (end, _) in parent.match_indices('/') {
            if let Some(ancestor) = parent.get(..end) {
                self.put(ancestor.to_owned(), Content::Dir);
            }
        }
        if !parent.is_empty() {
            self.put(parent.clone(), Content::Dir);
        }
        self.put(join(&parent, name), content);
        Ok(())
    }

    fn apply(&mut self, layer: &Path) -> io::Result<()> {
        self.layer = self.layer.saturating_add(1);
        oci_visit_layer(layer, |entry, body| self.add(entry, body))
    }

    fn find(&self, path: &str) -> Option<&Content> {
        self.nodes.get(&self.walk(path)?).map(|node| &node.content)
    }

    fn hide(&mut self, hidden: impl Fn(&str) -> bool) {
        let current = self.layer;
        self.nodes
            .retain(|path, node| node.layer == current || !hidden(path));
    }

    fn library(&self, path: &str, machine: &str) -> Option<&ElfLinkage> {
        match self.find(path)? {
            Content::Elf(Ok(linkage)) if linkage.machine == machine => Some(linkage),
            _ => None,
        }
    }

    fn link_problems(&self, program: &str, linkage: &ElfLinkage) -> Vec<String> {
        let Some(interpreter) = linkage.interpreter.as_deref() else {
            return Vec::new();
        };
        let machine = linkage.machine.as_str();
        let Some(loader) = self.library(interpreter, machine) else {
            return vec![format!(
                "the {machine} ELF interpreter {interpreter} of {program} is not in the image"
            )];
        };
        let mut names = HashSet::from([split_path(interpreter).1.to_owned()]);
        names.extend(loader.soname.clone());
        let start = self.walk(program).unwrap_or_default();
        let mut objects = vec![Loaded {
            linkage,
            loader: None,
            origin: split_path(&start).0.to_owned(),
            path: program.to_owned(),
        }];
        let mut problems = Vec::new();
        let mut next = 0;
        while let Some(object) = objects.get(next) {
            let mut found = Vec::new();
            for name in &object.linkage.needed {
                if !names.insert(name.clone()) {
                    continue;
                }
                let library = search_paths(&objects, next, name)
                    .into_iter()
                    .find_map(|candidate| Some((self.library(&candidate, machine)?, candidate)));
                let Some((library, path)) = library else {
                    problems.push(format!(
                        "the {machine} library {name}, needed by {}, is not in the image",
                        object.path
                    ));
                    continue;
                };
                names.extend(library.soname.clone());
                found.push(Loaded {
                    linkage: library,
                    loader: Some(next),
                    origin: split_path(&path).0.to_owned(),
                    path,
                });
            }
            objects.extend(found);
            next = next.saturating_add(1);
        }
        problems
    }

    fn missing_frameworks(&self, host: &str, needed: &[String]) -> Vec<String> {
        let host = self.walk(host).unwrap_or_default();
        let shared = join(split_path(&host).0, "shared");
        needed
            .iter()
            .filter(|name| !matches!(self.find(&join(&shared, name)), Some(Content::Dir)))
            .cloned()
            .collect()
    }

    fn put(&mut self, path: String, content: Content) {
        let replaced = self.nodes.get(&path).map(|node| &node.content);
        if matches!(replaced, Some(Content::Dir)) && !matches!(content, Content::Dir) {
            self.nodes.retain(|below, _| !is_below(below, &path));
        }
        let _replaced = self.nodes.insert(
            path,
            Node {
                content,
                layer: self.layer,
            },
        );
    }

    fn start_problems(&self, program: &str, architecture: &str) -> Vec<String> {
        let mut current = program;
        for _ in 0..=SCRIPT_DEPTH {
            match self.find(current) {
                None => return vec![format!("{current} is not in the image")],
                Some(Content::Script(interpreter)) => current = interpreter,
                Some(Content::Elf(Ok(linkage))) => {
                    let machine = linkage.machine.as_str();
                    if Arch::parse(machine).map(Arch::oci) == Some(architecture) {
                        return self.link_problems(current, linkage);
                    }
                    return vec![format!(
                        "{current} is a program for {machine}, but the image is for {architecture}"
                    )];
                }
                Some(Content::Elf(Err(error))) => {
                    return vec![format!("{current} is not a valid ELF program: {error}")];
                }
                Some(Content::Dir | Content::Other | Content::Symlink(_)) => {
                    return vec![format!(
                        "{current} is neither an ELF program nor a #! script"
                    )];
                }
            }
        }
        vec![format!("{program} has too many nested #! interpreters")]
    }

    fn walk(&self, path: &str) -> Option<String> {
        let mut at = String::new();
        let mut hops = 0usize;
        let mut rest: Vec<&str> = path.split('/').rev().collect();
        while let Some(part) = rest.pop() {
            match part {
                "" | "." => {}
                ".." => {
                    if !at.is_empty() && !self.nodes.contains_key(&at) {
                        return None;
                    }
                    at.truncate(split_path(&at).0.len());
                }
                _ => {
                    let next = join(&at, part);
                    if let Some(Content::Symlink(target)) =
                        self.nodes.get(&next).map(|node| &node.content)
                    {
                        hops = hops.saturating_add(1);
                        if hops > LINK_HOPS {
                            return None;
                        }
                        if target.starts_with('/') {
                            at.clear();
                        }
                        rest.extend(target.split('/').rev());
                    } else {
                        at = next;
                    }
                }
            }
        }
        Some(at)
    }
}

fn expand(paths: &str, object: &Loaded<'_>) -> Vec<String> {
    let lib = multiarch_lib(&object.linkage.machine);
    let origin = format!("/{}", object.origin.trim_start_matches('/'));
    paths
        .split(':')
        .map(|dir| {
            dir.replace("${LIB}", &lib)
                .replace("$LIB", &lib)
                .replace("${ORIGIN}", &origin)
                .replace("$ORIGIN", &origin)
        })
        .collect()
}

fn is_below(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir)
        .is_some_and(|rest| rest.starts_with('/'))
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

fn multiarch_lib(machine: &str) -> String {
    format!("lib/{machine}-linux-gnu")
}

fn read_content(body: &mut dyn Read) -> io::Result<Content> {
    let mut bytes = Vec::new();
    let _head = body.take(4).read_to_end(&mut bytes)?;
    if bytes == b"\x7fELF" {
        let _rest = body.read_to_end(&mut bytes)?;
        return Ok(Content::Elf(dx_binfmt::elf_linkage(&bytes)));
    }
    if !bytes.starts_with(b"#!") {
        return Ok(Content::Other);
    }
    let _line = body.take(SCRIPT_LINE_BYTES).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let interpreter = text
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("#!"))
        .and_then(|line| line.split_whitespace().next());
    Ok(interpreter.map_or(Content::Other, |path| Content::Script(path.to_owned())))
}

fn read_frameworks(config: &Path) -> io::Result<Vec<String>> {
    let config: serde_json::Value = serde_json::from_slice(&fs::read(config)?)?;
    let listed = config
        .pointer("/runtimeOptions/frameworks")
        .and_then(serde_json::Value::as_array);
    config
        .pointer("/runtimeOptions/framework")
        .into_iter()
        .chain(listed.into_iter().flatten())
        .map(|framework| {
            framework
                .get("name")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| io::Error::other("a framework has no name"))
        })
        .collect()
}

fn search_paths(objects: &[Loaded<'_>], needing: usize, name: &str) -> Vec<String> {
    if name.contains('/') {
        return vec![name.to_owned()];
    }
    let Some(object) = objects.get(needing) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    if let Some(runpath) = object.linkage.runpath.as_deref() {
        dirs.extend(expand(runpath, object));
    } else {
        let chain = iter::successors(Some(object), |loaded| objects.get(loaded.loader?));
        for loaded in chain.filter(|loaded| loaded.linkage.runpath.is_none()) {
            if let Some(rpath) = loaded.linkage.rpath.as_deref() {
                dirs.extend(expand(rpath, loaded));
            }
        }
    }
    let lib = multiarch_lib(&object.linkage.machine);
    dirs.extend([
        format!("/{lib}"),
        format!("/usr/{lib}"),
        "/lib".to_owned(),
        "/usr/lib".to_owned(),
    ]);
    dirs.iter().map(|dir| format!("{dir}/{name}")).collect()
}

fn split_path(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{archive_image, tar_archive};
    use crate::archive_oci_layout;
    use crate::entry::archiver;
    use dx_archive_testing::RawTar;

    mod elf {
        pub(super) const DT_NEEDED: u32 = 1;
        pub(super) const DT_NULL: u32 = 0;
        pub(super) const DT_RPATH: u32 = 15;
        pub(super) const DT_RUNPATH: u32 = 29;
        pub(super) const DT_SONAME: u32 = 14;
        pub(super) const DT_STRSZ: u32 = 10;
        pub(super) const DT_STRTAB: u32 = 5;
        pub(super) const EM_AARCH64: u16 = 183;
        pub(super) const EM_X86_64: u16 = 62;
        pub(super) const ET_DYN: u16 = 3;
        pub(super) const PF_R: u32 = 4;
        pub(super) const PT_DYNAMIC: u32 = 2;
        pub(super) const PT_INTERP: u32 = 3;
        pub(super) const PT_LOAD: u32 = 1;
    }

    const LOADER: &str = "/lib64/ld-linux-x86-64.so.2";

    const LIBS: &str = "usr/lib/x86_64-linux-gnu";

    fn elf_file(machine: u16, interpreter: Option<&str>, dynamic: &[(u32, &str)]) -> Vec<u8> {
        let mut strings = vec![0u8];
        let mut place = |text: &str| {
            let at = strings.len() as u64;
            strings.extend_from_slice(text.as_bytes());
            strings.push(0);
            at
        };
        let interp = interpreter.map(|path| (0x1000 + place(path), path.len() as u64 + 1));
        let mut entries: Vec<(u32, u64)> = dynamic
            .iter()
            .map(|&(tag, text)| (tag, place(text)))
            .collect();
        entries.push((elf::DT_STRTAB, 0x1000));
        entries.push((elf::DT_STRSZ, strings.len() as u64));
        entries.push((elf::DT_NULL, 0));
        let table_at = 0x1000 + strings.len().next_multiple_of(8) as u64;
        let table_len = entries.len() as u64 * 16;
        let mut segments = vec![
            (elf::PT_LOAD, 0, table_at + table_len),
            (elf::PT_DYNAMIC, table_at, table_len),
        ];
        segments.extend(interp.map(|(at, len)| (elf::PT_INTERP, at, len)));

        let mut file = vec![0x7f, b'E', b'L', b'F', 2, 1, 1, 0];
        file.resize(16, 0);
        file.extend_from_slice(&elf::ET_DYN.to_le_bytes());
        file.extend_from_slice(&machine.to_le_bytes());
        file.extend_from_slice(&1u32.to_le_bytes());
        file.extend_from_slice(&0u64.to_le_bytes());
        file.extend_from_slice(&64u64.to_le_bytes());
        file.extend_from_slice(&0u64.to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes());
        let count = u16::try_from(segments.len()).expect("segments");
        for half in [64, 56, count, 64, 0, 0] {
            file.extend_from_slice(&half.to_le_bytes());
        }
        for (kind, at, len) in segments {
            file.extend_from_slice(&kind.to_le_bytes());
            file.extend_from_slice(&elf::PF_R.to_le_bytes());
            for word in [at, at, at, len, len, 8] {
                file.extend_from_slice(&word.to_le_bytes());
            }
        }
        file.resize(0x1000, 0);
        file.extend_from_slice(&strings);
        file.resize(usize::try_from(table_at).expect("offset"), 0);
        for (tag, value) in entries {
            file.extend_from_slice(&u64::from(tag).to_le_bytes());
            file.extend_from_slice(&value.to_le_bytes());
        }
        file
    }

    fn library(dynamic: &[(u32, &str)]) -> Vec<u8> {
        elf_file(elf::EM_X86_64, None, dynamic)
    }

    fn program(dynamic: &[(u32, &str)]) -> Vec<u8> {
        elf_file(elf::EM_X86_64, Some(LOADER), dynamic)
    }

    enum Item<'item> {
        Bytes(&'item str, Vec<u8>),
        Link(&'item str, &'item str),
    }

    use Item::{Bytes, Link};

    fn layer(items: &[Item<'_>]) -> Vec<u8> {
        let mut tar = RawTar::new();
        for item in items {
            match *item {
                Bytes(name, ref body) => tar.add_file(name, body).expect("file"),
                Link(name, target) => tar.add_symlink(name, target).expect("link"),
            }
        }
        tar.finish().expect("tar")
    }

    fn glibc() -> Vec<Item<'static>> {
        vec![
            Link("lib", "usr/lib"),
            Link("lib64", "usr/lib64"),
            Link(
                "usr/lib64/ld-linux-x86-64.so.2",
                "../lib/x86_64-linux-gnu/ld-linux-x86-64.so.2",
            ),
            Bytes(
                "usr/lib/x86_64-linux-gnu/ld-linux-x86-64.so.2",
                library(&[(elf::DT_SONAME, "ld-linux-x86-64.so.2")]),
            ),
            Bytes(
                "usr/lib/x86_64-linux-gnu/libc.so.6",
                library(&[
                    (elf::DT_SONAME, "libc.so.6"),
                    (elf::DT_NEEDED, "ld-linux-x86-64.so.2"),
                ]),
            ),
            Bytes("var/lib/dpkg/info/libc6:amd64.list", Vec::new()),
        ]
    }

    fn problems(layers: &[Vec<Item<'_>>], start: &str) -> Vec<String> {
        let scratch = dx_test_scratch::tempdir("image-base-rootfs");
        let mut root = Rootfs::default();
        for (index, items) in layers.iter().enumerate() {
            let path = scratch.path().join(format!("{index}.tar"));
            fs::write(&path, layer(items)).expect("layer");
            root.apply(&path).expect("apply");
        }
        root.start_problems(start, "amd64")
    }

    #[test]
    fn a_static_program_starts_without_a_loader() {
        let app = elf_file(elf::EM_X86_64, None, &[]);
        assert_eq!(
            problems(&[vec![Bytes("app/hello", app)]], "/app/hello"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_dynamic_program_needs_its_interpreter_in_the_image() {
        let app = || {
            vec![Bytes(
                "app/hello",
                program(&[(elf::DT_NEEDED, "libc.so.6")]),
            )]
        };
        assert_eq!(
            problems(&[app()], "/app/hello"),
            [
                "the x86_64 ELF interpreter /lib64/ld-linux-x86-64.so.2 of /app/hello is not in the image"
            ]
        );
        assert_eq!(
            problems(&[glibc(), app()], "/app/hello"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn an_interpreter_for_another_machine_does_not_count() {
        let layers = [vec![
            Bytes("app/hello", program(&[])),
            Bytes(
                "lib64/ld-linux-x86-64.so.2",
                elf_file(elf::EM_AARCH64, None, &[]),
            ),
        ]];
        assert_eq!(
            problems(&layers, "/app/hello"),
            [
                "the x86_64 ELF interpreter /lib64/ld-linux-x86-64.so.2 of /app/hello is not in the image"
            ]
        );
    }

    #[test]
    fn every_missing_library_is_named_with_what_needs_it() {
        let app = program(&[
            (elf::DT_NEEDED, "libssl.so.3"),
            (elf::DT_NEEDED, "libdemo.so"),
            (elf::DT_RUNPATH, "$ORIGIN/lib"),
        ]);
        let demo = library(&[(elf::DT_NEEDED, "libdeep.so")]);
        assert_eq!(
            problems(
                &[
                    glibc(),
                    vec![Bytes("app/hello", app), Bytes("app/lib/libdemo.so", demo)]
                ],
                "/app/hello"
            ),
            [
                "the x86_64 library libssl.so.3, needed by /app/hello, is not in the image",
                "the x86_64 library libdeep.so, needed by /app/lib/libdemo.so, is not in the image",
            ]
        );
    }

    #[test]
    fn a_library_finds_its_own_libraries_through_an_inherited_rpath_only() {
        for (tag, found) in [(elf::DT_RPATH, true), (elf::DT_RUNPATH, false)] {
            let app = program(&[(elf::DT_NEEDED, "libdemo.so"), (tag, "${ORIGIN}/lib")]);
            let demo = library(&[(elf::DT_NEEDED, "libdeep.so")]);
            let layers = [
                glibc(),
                vec![
                    Bytes("app/hello", app),
                    Bytes("app/lib/libdemo.so", demo),
                    Bytes("app/lib/libdeep.so", library(&[])),
                ],
            ];
            assert_eq!(problems(&layers, "/app/hello").is_empty(), found, "{tag}");
        }
    }

    #[test]
    fn a_search_path_may_name_the_multiarch_folder() {
        for (tag, dir) in [
            (elf::DT_RPATH, "/opt/demo/$LIB"),
            (elf::DT_RUNPATH, "$ORIGIN/../opt/demo/${LIB}"),
        ] {
            let app = program(&[(elf::DT_NEEDED, "libdemo.so"), (tag, dir)]);
            let layers = [
                glibc(),
                vec![
                    Bytes("app/hello", app),
                    Bytes("opt/demo/lib/x86_64-linux-gnu/libdemo.so", library(&[])),
                ],
            ];
            assert_eq!(
                problems(&layers, "/app/hello"),
                Vec::<String>::new(),
                "{dir}"
            );
        }
    }

    #[test]
    fn origin_is_the_folder_a_program_link_resolves_to() {
        let app = program(&[
            (elf::DT_NEEDED, "libjli.so"),
            (elf::DT_RUNPATH, "$ORIGIN/../lib"),
        ]);
        let layers = [
            glibc(),
            vec![
                Link("usr/bin/java", "/opt/jvm/bin/java"),
                Bytes("opt/jvm/bin/java", app),
                Bytes("opt/jvm/lib/libjli.so", library(&[])),
            ],
        ];
        assert_eq!(problems(&layers, "/usr/bin/java"), Vec::<String>::new());
    }

    #[test]
    fn a_library_loaded_under_its_soname_is_not_searched_again() {
        let app = program(&[
            (elf::DT_NEEDED, "/opt/real.so"),
            (elf::DT_NEEDED, "libreal.so.1"),
        ]);
        let real = library(&[(elf::DT_SONAME, "libreal.so.1")]);
        let layers = [
            glibc(),
            vec![Bytes("app/hello", app), Bytes("opt/real.so", real)],
        ];
        assert_eq!(problems(&layers, "/app/hello"), Vec::<String>::new());
    }

    #[test]
    fn a_script_needs_its_interpreter_in_the_image() {
        let script = || Bytes("app/run", b"#! /usr/bin/env sh\nexit\n".to_vec());
        assert_eq!(
            problems(&[glibc(), vec![script()]], "/app/run"),
            ["/usr/bin/env is not in the image"]
        );
        let env = Bytes("usr/bin/env", program(&[(elf::DT_NEEDED, "libc.so.6")]));
        assert_eq!(
            problems(&[glibc(), vec![script(), env]], "/app/run"),
            Vec::<String>::new()
        );
        let own = Bytes("app/run", b"#!/app/run\n".to_vec());
        assert_eq!(
            problems(&[vec![own]], "/app/run"),
            ["/app/run has too many nested #! interpreters"]
        );
    }

    #[test]
    fn a_program_that_cannot_run_is_named() {
        for (item, problem) in [
            (
                Bytes("app/other", Vec::new()),
                "/app/hello is not in the image",
            ),
            (
                Bytes("app/hello", b"MZ".to_vec()),
                "/app/hello is neither an ELF program nor a #! script",
            ),
            (
                Bytes("app/hello/file", Vec::new()),
                "/app/hello is neither an ELF program nor a #! script",
            ),
            (Link("app/hello", "hello"), "/app/hello is not in the image"),
        ] {
            assert_eq!(problems(&[vec![item]], "/app/hello"), [problem]);
        }
        let cut = problems(
            &[vec![Bytes("app/hello", b"\x7fELF".to_vec())]],
            "/app/hello",
        );
        assert!(
            matches!(cut.as_slice(), [one] if one.starts_with("/app/hello is not a valid ELF program: ")),
            "{cut:?}"
        );
    }

    #[test]
    fn whiteouts_hide_lower_layers_and_keep_their_own() {
        let app = || Bytes("app/hello", program(&[(elf::DT_NEEDED, "libc.so.6")]));
        let libc = format!("{LIBS}/libc.so.6");
        let gone = "the x86_64 library libc.so.6, needed by /app/hello, is not in the image";
        let file = format!("{LIBS}/.wh.libc.so.6");
        assert_eq!(
            problems(
                &[glibc(), vec![Bytes(&file, Vec::new()), app()]],
                "/app/hello"
            ),
            [gone]
        );
        let opaque = format!("{LIBS}/.wh..wh..opq");
        let loader = format!("{LIBS}/ld-linux-x86-64.so.2");
        assert_eq!(
            problems(
                &[
                    glibc(),
                    vec![
                        Bytes(&loader, library(&[])),
                        Bytes(&opaque, Vec::new()),
                        app()
                    ]
                ],
                "/app/hello"
            ),
            [gone]
        );
        assert_eq!(
            problems(
                &[
                    glibc(),
                    vec![
                        Bytes(&loader, library(&[])),
                        Bytes(&libc, library(&[])),
                        Bytes(&opaque, Vec::new()),
                        Bytes(".wh..wh.plnk", Vec::new()),
                        app()
                    ]
                ],
                "/app/hello"
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_file_over_a_folder_hides_what_was_below_it() {
        let app = program(&[(elf::DT_NEEDED, "libc.so.6")]);
        let layers = [
            glibc(),
            vec![
                Bytes("app/hello", app),
                Bytes("usr/lib/x86_64-linux-gnu", Vec::new()),
            ],
        ];
        assert_eq!(
            problems(&layers, "/app/hello"),
            [
                "the x86_64 ELF interpreter /lib64/ld-linux-x86-64.so.2 of /app/hello is not in the image"
            ]
        );
    }

    fn text(path: &Path) -> String {
        path.display().to_string()
    }

    fn layout(dir: &Path, name: &str, platform: &str, items: &[Item<'_>]) -> PathBuf {
        let tar = dir.join(format!("{name}-layer.tar"));
        fs::write(&tar, layer(items)).expect("layer");
        let image = dir.join(format!("{name}.tar"));
        let _id = archive_image(&[&tar], platform, &["/x"], &image).expect("image");
        let out = dir.join(name);
        archive_oci_layout(&image, platform, "demo:1", &out).expect("layout");
        out
    }

    #[test]
    fn the_first_base_the_program_starts_on_is_copied() {
        let scratch = dx_test_scratch::tempdir("image-base-choose");
        let dir = scratch.path();
        let empty = layout(
            dir,
            "static",
            "linux/amd64",
            &[Bytes("etc/passwd", Vec::new())],
        );
        let cc = layout(dir, "cc", "linux/amd64", &glibc());
        let fixed = elf_file(elf::EM_X86_64, None, &[]);
        let dynamic = program(&[(elf::DT_NEEDED, "libc.so.6")]);
        for (name, app, extra, chosen) in [
            ("fixed", &fixed, &fixed, &empty),
            ("dynamic", &dynamic, &fixed, &cc),
            ("extra", &fixed, &dynamic, &cc),
        ] {
            let tar = dir.join(format!("{name}-app.tar"));
            fs::write(
                &tar,
                tar_archive(
                    [
                        ("app/hello", app.as_slice(), 0o755),
                        ("app/worker", extra.as_slice(), 0o755),
                    ]
                    .into_iter(),
                )
                .expect("tar"),
            )
            .expect("app layer");
            let out = dir.join(format!("{name}-base"));
            let argv = [
                "archiver",
                "--image-base",
                &text(&out),
                "//pkg:image",
                "/app/hello",
                "--program",
                "/app/worker",
                "--base",
                &format!("static={}", text(&empty)),
                "--base",
                &format!("cc={}", text(&cc)),
                "--layer",
                &text(&tar),
            ]
            .map(str::to_owned);
            assert_eq!(archiver(&argv), 0, "{name}");
            let index = |layout: &Path| fs::read(layout.join("index.json")).expect("index");
            assert_eq!(index(&out), index(chosen), "{name}");
            assert_eq!(
                OciLayout::read(&out).expect("copied layout").layers.len(),
                1,
                "{name}"
            );
        }
    }

    #[test]
    fn a_base_that_does_not_fit_writes_no_stamp_and_is_explained() {
        let scratch = dx_test_scratch::tempdir("image-base-unfit");
        let dir = scratch.path();
        let empty = layout(
            dir,
            "static",
            "linux/amd64",
            &[Bytes("etc/passwd", Vec::new())],
        );
        let tar = dir.join("app.tar");
        fs::write(&tar, layer(&[Bytes("app/hello", program(&[]))])).expect("app layer");
        let args = [
            "//pkg:image",
            "/app/hello",
            "--base",
            &format!("static={}", text(&empty)),
            "--layer",
            &text(&tar),
        ]
        .map(str::to_owned);
        let bases = ImageBases::parse(&args).expect("arguments");
        let stamp = dir.join("stamp");
        let error = check_image_base(&bases, &stamp).expect_err("no loader");
        assert_eq!(
            error.to_string(),
            "//pkg:image: /app/hello cannot start in the image\n  \
             base static: the x86_64 ELF interpreter /lib64/ld-linux-x86-64.so.2 of /app/hello is not in the image\n\
             Pick a base that has these files, or link the binary statically."
        );
        assert!(!stamp.exists());
    }

    #[test]
    fn an_image_without_a_framework_of_its_app_is_refused() {
        const NETCORE: &str = "Microsoft.NETCore.App";
        const ASPNET: &str = "Microsoft.AspNetCore.App";
        let scratch = dx_test_scratch::tempdir("image-base-frameworks");
        let dir = scratch.path();
        let host = || {
            Bytes(
                "usr/share/dotnet/dotnet",
                elf_file(elf::EM_X86_64, None, &[]),
            )
        };
        let link = || Link("usr/bin/dotnet", "/usr/share/dotnet/dotnet");
        let netcore = || {
            Bytes(
                "usr/share/dotnet/shared/Microsoft.NETCore.App/11.0.1/a.dll",
                Vec::new(),
            )
        };
        let aspnet = || {
            Bytes(
                "usr/share/dotnet/shared/Microsoft.AspNetCore.App/11.0.1/b.dll",
                Vec::new(),
            )
        };
        let console = layout(dir, "console", "linux/amd64", &[host(), link(), netcore()]);
        let web = layout(
            dir,
            "web",
            "linux/amd64",
            &[host(), link(), netcore(), aspnet()],
        );
        let list = |names: &[&str]| {
            let frameworks: Vec<_> = names
                .iter()
                .map(|name| serde_json::json!({"name": name, "version": "11.0.0"}))
                .collect();
            serde_json::json!({"runtimeOptions": {"frameworks": frameworks}})
        };
        let one = serde_json::json!({"runtimeOptions": {"framework": {"name": ASPNET}}});
        let included =
            serde_json::json!({"runtimeOptions": {"includedFrameworks": [{"name": ASPNET}]}});
        let cases = [
            (&console, list(&[NETCORE]), None),
            (&console, list(&[NETCORE, ASPNET]), Some(ASPNET)),
            (&console, one, Some(ASPNET)),
            (&console, included, None),
            (&web, list(&[NETCORE, ASPNET]), None),
            (
                &web,
                list(&[ASPNET, "Microsoft.WindowsDesktop.App"]),
                Some("Microsoft.WindowsDesktop.App"),
            ),
        ];
        let path = dir.join("app.runtimeconfig.json");
        for (base, config, missing) in cases {
            fs::write(&path, config.to_string()).expect("config");
            let args = [
                "//pkg:image",
                "/usr/bin/dotnet",
                "--base",
                &format!("dotnet={}", text(base)),
                "--runtime-config",
                &text(&path),
            ]
            .map(str::to_owned);
            let bases = ImageBases::parse(&args).expect("arguments");
            let expected = missing.map(|name| {
                format!(
                    "//pkg:image: the app cannot start in the image, which has no {name}\n\
                     The dotnet base has only Microsoft.NETCore.App. With runtime = True the image also has Microsoft.AspNetCore.App."
                )
            });
            let found = bases.choose().err().map(|error| error.to_string());
            assert_eq!(found, expected, "{config}");
        }
    }

    #[test]
    fn a_program_for_another_architecture_than_the_image_is_refused() {
        let scratch = dx_test_scratch::tempdir("image-base-architecture");
        let dir = scratch.path();
        for (machine, name) in [(elf::EM_X86_64, "x86_64"), (elf::EM_AARCH64, "aarch64")] {
            let tar = dir.join(format!("{name}.tar"));
            let app = elf_file(machine, None, &[]);
            fs::write(&tar, layer(&[Bytes("app/hello", app)])).expect("app layer");
            for (architecture, fits) in [("amd64", "x86_64"), ("arm64", "aarch64")] {
                let base = layout(
                    dir,
                    &format!("{name}-{architecture}"),
                    &format!("linux/{architecture}"),
                    &[Bytes("etc/passwd", Vec::new())],
                );
                let args = [
                    "//pkg:image",
                    "/app/hello",
                    "--base",
                    &format!("static={}", text(&base)),
                    "--layer",
                    &text(&tar),
                ]
                .map(str::to_owned);
                let bases = ImageBases::parse(&args).expect("arguments");
                let found = match bases.choose() {
                    Ok(_) => Vec::new(),
                    Err(ImageBaseError::Unfit { bases: unfit, .. }) => {
                        unfit.into_iter().flat_map(|tried| tried.problems).collect()
                    }
                    Err(error) => panic!("{name} on {architecture}: {error}"),
                };
                let wanted = if name == fits {
                    Vec::new()
                } else {
                    vec![format!(
                        "/app/hello is a program for {name}, but the image is for {architecture}"
                    )]
                };
                assert_eq!(found, wanted, "{name} on {architecture}");
            }
        }
    }

    #[test]
    fn every_program_that_cannot_start_is_named() {
        let scratch = dx_test_scratch::tempdir("image-base-programs");
        let dir = scratch.path();
        let empty = layout(
            dir,
            "static",
            "linux/amd64",
            &[Bytes("etc/passwd", Vec::new())],
        );
        let tar = dir.join("app.tar");
        let fixed = elf_file(elf::EM_X86_64, None, &[]);
        fs::write(&tar, layer(&[Bytes("app/hello", fixed)])).expect("app layer");
        let args = [
            "//pkg:image",
            "/app/hello",
            "--program",
            "/app/worker",
            "--program",
            "/app/sidecar",
            "--base",
            &format!("static={}", text(&empty)),
            "--layer",
            &text(&tar),
        ]
        .map(str::to_owned);
        let bases = ImageBases::parse(&args).expect("arguments");
        let error = check_image_base(&bases, &dir.join("stamp")).expect_err("missing programs");
        assert_eq!(
            error.to_string(),
            "//pkg:image: /app/sidecar and /app/worker cannot start in the image\n  \
             base static: /app/worker is not in the image\n  \
             base static: /app/sidecar is not in the image\n\
             Pick a base that has these files, or link the binary statically."
        );
    }

    #[test]
    fn incomplete_arguments_are_refused() {
        for args in [
            vec!["//pkg:image", "/app/hello"],
            vec!["//pkg:image", "/app/hello", "--base", "no-equals"],
            vec!["//pkg:image", "/app/hello", "--base"],
            vec!["//pkg:image", "/app/hello", "--base", "a=b", "--other", "x"],
        ] {
            let owned: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            assert!(ImageBases::parse(&owned).is_none(), "{args:?}");
        }
    }
}
