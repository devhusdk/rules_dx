#![deny(clippy::indexing_slicing, clippy::string_slice)]

mod desktop;
mod squashfs;

use std::collections::BTreeMap;
use std::collections::btree_map::Entry as Slot;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use squashfs::Node;

pub use dx_digest::sha256_hex;

const FIXED_ARGS: usize = 10;

#[derive(Debug, PartialEq, Eq)]
pub enum Entry {
    Data { rel: String, src: PathBuf },
    Lib(PathBuf),
    Notice(PathBuf),
}

#[derive(Debug)]
pub struct Request {
    pub arch: String,
    pub binary: PathBuf,
    pub desktop: PathBuf,
    pub entries: Vec<Entry>,
    pub icon: PathBuf,
    pub identity: PathBuf,
    pub image: PathBuf,
    pub name: String,
    pub runtime: PathBuf,
    pub runtime_version: String,
    pub version: String,
}

#[inline]
pub fn parse(args: &[String]) -> Result<Request, String> {
    let [
        runtime,
        name,
        version,
        image,
        identity,
        binary,
        desktop,
        icon,
        arch,
        runtime_version,
        rest @ ..,
    ] = args
    else {
        return Err(format!(
            "expected at least {FIXED_ARGS} arguments, got {}",
            args.len()
        ));
    };
    let entries = rest
        .iter()
        .map(|entry| parse_entry(entry))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Request {
        arch: arch.clone(),
        binary: binary.into(),
        desktop: desktop.into(),
        entries,
        icon: icon.into(),
        identity: identity.into(),
        image: image.into(),
        name: name.clone(),
        runtime: runtime.into(),
        runtime_version: runtime_version.clone(),
        version: version.clone(),
    })
}

fn parse_entry(entry: &str) -> Result<Entry, String> {
    if let Some(path) = entry.strip_prefix("lib:") {
        return Ok(Entry::Lib(path.into()));
    }
    if let Some(path) = entry.strip_prefix("notice:") {
        return Ok(Entry::Notice(path.into()));
    }
    if let Some(rest) = entry.strip_prefix("data:") {
        let (rel, src) = rest
            .split_once(':')
            .filter(|(rel, _)| !rel.split('/').any(|part| ["", ".", ".."].contains(&part)))
            .ok_or_else(|| format!("malformed data entry '{entry}'"))?;
        return Ok(Entry::Data {
            rel: rel.to_owned(),
            src: src.into(),
        });
    }
    Err(format!("unknown entry '{entry}'"))
}

fn hash_file(path: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|error| format!("open {}: {error}", path.display()))?;
    dx_digest::sha256_reader_hex(file).map_err(|error| format!("read {}: {error}", path.display()))
}

#[must_use]
#[inline]
pub fn highest_glibc(bytes: &[u8]) -> Option<Vec<u64>> {
    const MARK: &[u8] = b"GLIBC_";
    let mut best: Option<Vec<u64>> = None;
    let mut rest = bytes;
    while let Some(offset) = find(rest, MARK) {
        let Some(after) = rest.get(offset + MARK.len()..) else {
            break;
        };
        let len = after
            .iter()
            .take_while(|byte| byte.is_ascii_digit() || **byte == b'.')
            .count();
        let Some((digits, tail)) = after.split_at_checked(len) else {
            break;
        };
        rest = tail;
        let text = String::from_utf8_lossy(digits);
        let parts: Vec<u64> = text
            .trim_end_matches('.')
            .split('.')
            .map_while(|part| part.parse().ok())
            .collect();
        if parts.len() >= 2 && best.as_ref().is_none_or(|current| parts > *current) {
            best = Some(parts);
        }
    }
    best
}

#[must_use]
#[inline]
pub fn interpreter(bytes: &[u8]) -> Option<String> {
    const LIB: &[u8] = b"/lib";
    const LD: &[u8] = b"/ld-linux";
    let mut found: Vec<String> = Vec::new();
    let mut rest = bytes;
    while let Some(offset) = find(rest, LIB) {
        let Some(candidate) = rest.get(offset..) else {
            break;
        };
        let Some(after_lib) = candidate.get(LIB.len()..) else {
            break;
        };
        let digits = after_lib
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        let Some(ld_tail) = after_lib
            .get(digits..)
            .and_then(|tail| tail.strip_prefix(LD))
        else {
            rest = after_lib;
            continue;
        };
        let name = ld_tail
            .iter()
            .take_while(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(byte))
            .count();
        let Some((path, tail)) = candidate.split_at_checked(LIB.len() + digits + LD.len() + name)
        else {
            break;
        };
        found.push(String::from_utf8_lossy(path).into_owned());
        rest = tail;
    }
    found.sort();
    found.into_iter().next()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn base(path: &Path) -> Result<&str, String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("{} has no file name", path.display()))
}

fn file(source: &Path) -> Result<Node, String> {
    let mut start = Vec::new();
    let _size = File::open(source)
        .and_then(|file| file.take(4).read_to_end(&mut start))
        .map_err(|error| format!("read {}: {error}", source.display()))?;
    let runs = start.starts_with(b"\x7fELF") || start.starts_with(b"#!");
    Ok(Node::File {
        mode: if runs { 0o755 } else { 0o644 },
        source: source.to_path_buf(),
    })
}

fn layout(request: &Request) -> Result<BTreeMap<String, Node>, String> {
    let name = &request.name;
    let extension = if request.icon.extension().is_some_and(|ext| ext == "svg") {
        "svg"
    } else {
        "png"
    };
    let icon = format!("{name}.{extension}");
    let mut nodes = BTreeMap::from([
        (
            "AppRun".to_owned(),
            Node::Symlink(format!("usr/bin/{name}")),
        ),
        (".DirIcon".to_owned(), Node::Symlink(icon.clone())),
        (
            format!("usr/bin/{name}"),
            Node::File {
                mode: 0o755,
                source: request.binary.clone(),
            },
        ),
        (format!("{name}.desktop"), file(&request.desktop)?),
        (icon, file(&request.icon)?),
    ]);
    for entry in &request.entries {
        let (dest, source) = match *entry {
            Entry::Lib(ref src) => (format!("usr/lib/{}", base(src)?), src),
            Entry::Notice(ref src) => (format!("usr/share/licenses/{name}/{}", base(src)?), src),
            Entry::Data { ref rel, ref src } => (format!("usr/share/{name}/{rel}"), src),
        };
        match nodes.entry(dest) {
            Slot::Vacant(slot) => {
                let _node = slot.insert(file(source)?);
            }
            Slot::Occupied(slot) => {
                return Err(format!(
                    "copy {} to {}: destination exists",
                    source.display(),
                    slot.key()
                ));
            }
        }
    }
    Ok(nodes)
}

fn write_image(request: &Request, nodes: &BTreeMap<String, Node>) -> Result<(), String> {
    let mut runtime = File::open(&request.runtime)
        .map_err(|error| format!("open {}: {error}", request.runtime.display()))?;
    let mut image = File::create(&request.image)
        .map_err(|error| format!("create {}: {error}", request.image.display()))?;
    let _size = io::copy(&mut runtime, &mut image)
        .map_err(|error| format!("copy {}: {error}", request.runtime.display()))?;
    squashfs::append(&mut image, nodes)?;
    dx_os_sys_core::fs::set_executable(&request.image)
        .map_err(|error| format!("chmod {}: {error}", request.image.display()))
}

#[inline]
pub fn pack(request: &Request) -> Result<(), String> {
    let name = &request.name;
    let desktop_entry = fs::read_to_string(&request.desktop)
        .map_err(|error| format!("read {}: {error}", request.desktop.display()))?;
    desktop::check(&desktop_entry, name).map_err(|error| format!("{name}.desktop: {error}"))?;
    let nodes = layout(request)?;
    write_image(request, &nodes)?;

    let binary_bytes = fs::read(&request.binary)
        .map_err(|error| format!("read {}: {error}", request.binary.display()))?;
    let mut glibc = highest_glibc(&binary_bytes);
    for entry in &request.entries {
        if let Entry::Lib(ref lib) = *entry {
            let bytes =
                fs::read(lib).map_err(|error| format!("read {}: {error}", lib.display()))?;
            glibc = glibc.max(highest_glibc(&bytes));
        }
    }
    let min_glibc = glibc
        .map(|parts| {
            parts
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(".")
        })
        .unwrap_or_default();

    let mut digests = serde_json::Map::new();
    for (path, node) in &nodes {
        if let Node::File { ref source, .. } = *node {
            let _previous = digests.insert(path.clone(), Value::String(hash_file(source)?));
        }
    }
    let identity = json!({
        "name": name,
        "version": request.version,
        "arch": request.arch,
        "runtime": {
            "version": request.runtime_version,
            "sha256": hash_file(&request.runtime)?,
        },
        "interpreter": interpreter(&binary_bytes).unwrap_or_default(),
        "min_glibc": min_glibc,
        "image_sha256": hash_file(&request.image)?,
        "files": Value::Object(digests),
    });
    let mut text = serde_json::to_string_pretty(&identity).map_err(|error| error.to_string())?;
    text.push('\n');
    dx_atomic_fs::write_scratch(&request.identity, text.as_bytes())
        .map_err(|error| format!("write identity: {error}"))
}

#[must_use]
#[inline]
pub fn run(args: &[String]) -> u8 {
    match parse(args).and_then(|request| pack(&request)) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("dx_appimage: {message}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: &str =
        "[Desktop Entry]\nType=Application\nName=App\nExec=app %U\nIcon=app\nCategories=Utility;\n";

    struct Fixture {
        dir: dx_test_scratch::TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = dx_test_scratch::tempdir("dx-packer-");
            let root = dir.path();
            fs::write(root.join("runtime"), "runtime").unwrap();
            fs::write(
                root.join("bin"),
                b"\0/lib64/ld-linux-x86-64.so.2\0GLIBC_2.31\0",
            )
            .unwrap();
            fs::write(root.join("app.desktop"), DESKTOP).unwrap();
            fs::write(root.join("icon.svg"), "<svg/>").unwrap();
            fs::write(root.join("liby.so"), b"GLIBC_2.34\0").unwrap();
            fs::write(root.join("NOTICE"), "notice").unwrap();
            fs::write(root.join("data.txt"), "data").unwrap();
            Self { dir }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }

        fn request(&self) -> Request {
            Request {
                arch: "x86_64".into(),
                binary: self.path("bin"),
                desktop: self.path("app.desktop"),
                entries: vec![
                    Entry::Lib(self.path("liby.so")),
                    Entry::Notice(self.path("NOTICE")),
                    Entry::Data {
                        rel: "sub/data.txt".into(),
                        src: self.path("data.txt"),
                    },
                ],
                icon: self.path("icon.svg"),
                identity: self.path("identity.json"),
                image: self.path("out.AppImage"),
                name: "app".into(),
                runtime: self.path("runtime"),
                runtime_version: "20240109".into(),
                version: "1.0.0".into(),
            }
        }
    }

    #[test]
    fn glibc_floor_is_the_highest_version() {
        let bytes = b"x GLIBC_2.2.5\0GLIBC_2.34\0GLIBC_2.4\0GLIBC_PRIVATE\0";
        assert_eq!(highest_glibc(bytes), Some(vec![2, 34]));
        assert_eq!(highest_glibc(b"nothing"), None);
        assert_eq!(highest_glibc(b"GLIBC_2.17.1 ").unwrap(), vec![2, 17, 1]);
    }

    #[test]
    fn interpreter_names_the_loader_path() {
        assert_eq!(
            interpreter(b"\0/lib64/ld-linux-x86-64.so.2\0").as_deref(),
            Some("/lib64/ld-linux-x86-64.so.2")
        );
        assert_eq!(
            interpreter(b"\0/lib/ld-linux-aarch64.so.1\0/lib/libc.so").as_deref(),
            Some("/lib/ld-linux-aarch64.so.1")
        );
        assert_eq!(interpreter(b"/lib/libc.so.6"), None);
    }

    #[test]
    fn digest_matches_the_known_value() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn entries_parse_and_reject_unknown_kinds() {
        assert_eq!(
            parse_entry("data:a/b.txt:/src/b.txt"),
            Ok(Entry::Data {
                rel: "a/b.txt".into(),
                src: "/src/b.txt".into()
            })
        );
        assert_eq!(
            parse_entry("lib:/x/liby.so"),
            Ok(Entry::Lib("/x/liby.so".into()))
        );
        assert_eq!(
            parse_entry("notice:/x/NOTICE"),
            Ok(Entry::Notice("/x/NOTICE".into()))
        );
        let _unknown_kind = parse_entry("other:x").unwrap_err();
        for path in ["nocolon", ":src", "a//b:src", "../a:src", "a/.:src"] {
            let error = parse_entry(&format!("data:{path}")).unwrap_err();
            assert!(error.contains("malformed"), "{error}");
        }
        let _no_entries = parse(&[]).unwrap_err();
    }

    fn fails(request: &Request, needle: &str) {
        let error = pack(request).unwrap_err();
        assert!(error.contains(needle), "{error} lacks {needle}");
    }

    #[test]
    fn pack_writes_the_identity() {
        let fixture = Fixture::new();
        let request = fixture.request();
        pack(&request).unwrap();
        let text = fs::read_to_string(&request.identity).unwrap();
        let identity: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(identity["name"], "app");
        assert_eq!(identity["min_glibc"], "2.34");
        assert_eq!(identity["interpreter"], "/lib64/ld-linux-x86-64.so.2");
        assert_eq!(identity["runtime"]["sha256"], sha256_hex(b"runtime"));
        let image = fs::read(&request.image).unwrap();
        assert_eq!(identity["image_sha256"], sha256_hex(&image));
        assert_eq!(image.get(..11), Some(b"runtimehsqs".as_slice()));
        let files = identity["files"].as_object().unwrap();
        assert!(files.contains_key("usr/bin/app"));
        assert!(files.contains_key("usr/lib/liby.so"));
        assert!(files.contains_key("usr/share/licenses/app/NOTICE"));
        assert!(files.contains_key("usr/share/app/sub/data.txt"));
        assert!(files.contains_key("app.svg"));
        let leftovers: Vec<_> = fs::read_dir(fixture.dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name.to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn pack_uses_png_for_other_icons_and_empty_glibc_without_markers() {
        let fixture = Fixture::new();
        fs::write(fixture.path("bin"), "plain").unwrap();
        fs::write(fixture.path("liby.so"), "plain").unwrap();
        fs::write(fixture.path("icon.png"), "png").unwrap();
        let mut request = fixture.request();
        request.icon = fixture.path("icon.png");
        pack(&request).unwrap();
        let text = fs::read_to_string(&request.identity).unwrap();
        let identity: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(identity["min_glibc"], "");
        assert!(
            identity["files"]
                .as_object()
                .unwrap()
                .contains_key("app.png")
        );
    }

    #[test]
    fn pack_refuses_clashing_entries() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.path("other")).unwrap();
        fs::write(fixture.path("other/NOTICE"), "other notice").unwrap();
        let mut request = fixture.request();
        request.entries = vec![
            Entry::Notice(fixture.path("NOTICE")),
            Entry::Notice(fixture.path("other/NOTICE")),
        ];
        fails(&request, "destination exists");
    }

    #[test]
    fn hash_file_reports_unreadable_paths() {
        let dir = dx_test_scratch::tempdir("dx-packer-");
        let _missing = hash_file(&dir.path().join("none")).unwrap_err();
        let _directory = hash_file(dir.path()).unwrap_err();
        let file = dir.path().join("big");
        fs::write(&file, vec![7u8; (1 << 16) + 5]).unwrap();
        assert_eq!(
            hash_file(&file).unwrap(),
            sha256_hex(&vec![7u8; (1 << 16) + 5])
        );
    }
    #[test]
    fn layout_gives_programs_and_only_programs_the_execute_bit() {
        let fixture = Fixture::new();
        fs::write(fixture.path("data.txt"), "#!/bin/sh\n").unwrap();
        fs::write(fixture.path("liby.so"), b"\x7fELF\x02").unwrap();
        let nodes = layout(&fixture.request()).unwrap();
        let programs: Vec<&str> = nodes
            .iter()
            .filter(|&(_, node)| matches!(*node, Node::File { mode: 0o755, .. }))
            .map(|(path, _)| path.as_str())
            .collect();
        assert_eq!(
            programs,
            [
                "usr/bin/app",
                "usr/lib/liby.so",
                "usr/share/app/sub/data.txt"
            ]
        );
    }

    #[test]
    fn pack_reports_input_errors() {
        let fixture = Fixture::new();
        for clear in [
            |request: &mut Request, missing| request.binary = missing,
            |request: &mut Request, missing| request.desktop = missing,
            |request: &mut Request, missing| request.icon = missing,
            |request: &mut Request, missing| request.runtime = missing,
            |request: &mut Request, missing| request.entries = vec![Entry::Lib(missing)],
        ] {
            let mut request = fixture.request();
            clear(&mut request, fixture.path("missing"));
            fails(&request, "missing");
        }

        let mut request = fixture.request();
        request.entries = vec![Entry::Lib(PathBuf::from("/"))];
        fails(&request, "has no file name");
        request.entries = vec![Entry::Notice(PathBuf::from("/"))];
        fails(&request, "has no file name");

        fs::write(
            fixture.path("app.desktop"),
            DESKTOP.replace("=app", "=other"),
        )
        .unwrap();
        fails(&fixture.request(), "app.desktop: ");
    }

    #[test]
    fn pack_reports_output_errors() {
        let fixture = Fixture::new();
        fs::write(fixture.path("blocker"), "").unwrap();
        let mut request = fixture.request();
        request.image = fixture.path("blocker/out.AppImage");
        fails(&request, "create");

        request = fixture.request();
        request.identity = fixture.path("blocker/identity.json");
        fails(&request, "write identity");

        request = fixture.request();
        request.identity = fixture.path("occupied");
        fs::create_dir_all(fixture.path("occupied/child")).unwrap();
        fails(&request, "write identity");
    }

    #[test]
    fn run_packs_the_arguments_and_reports_failures() {
        assert_eq!(run(&[]), 1);
        let fixture = Fixture::new();
        let request = fixture.request();
        let mut args: Vec<String> = [
            &request.runtime,
            &PathBuf::from("app"),
            &PathBuf::from("1.0.0"),
            &request.image,
            &request.identity,
            &request.binary,
            &request.desktop,
            &request.icon,
            &PathBuf::from("x86_64"),
            &PathBuf::from("2024"),
        ]
        .iter()
        .map(|item| item.display().to_string())
        .collect();
        assert_eq!(run(&args), 0);
        args.push("bogus:x".into());
        assert_eq!(run(&args), 1);
    }
}
