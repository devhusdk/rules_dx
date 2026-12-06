//! Packs an application directory into an `AppImage`.

#![deny(clippy::indexing_slicing, clippy::string_slice)]
#![expect(
    clippy::disallowed_methods,
    reason = "runs local tools that exit on their own"
)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use std::env;
use std::ffi::OsStr;

const FIXED_ARGS: usize = 13;

/// Entry.
#[derive(Debug, PartialEq, Eq)]
pub enum Entry {
    /// File copied to a path inside the `AppImage`.
    Data {
        /// Path of the file inside the `AppImage`.
        rel: String,
        /// Source file on disk.
        src: PathBuf,
    },
    /// Lib.
    Lib(PathBuf),
    /// Notice.
    Notice(PathBuf),
}

/// Request.
#[derive(Debug)]
pub struct Request {
    /// Arch.
    pub arch: String,
    /// Binary.
    pub binary: PathBuf,
    /// Desktop.
    pub desktop: PathBuf,
    /// Entries.
    pub entries: Vec<Entry>,
    /// Icon.
    pub icon: PathBuf,
    /// Identity.
    pub identity: PathBuf,
    /// Image.
    pub image: PathBuf,
    /// Name.
    pub name: String,
    /// Runtime.
    pub runtime: PathBuf,
    /// Runtime version.
    pub runtime_version: String,
    /// Squashfs version.
    pub squashfs_version: String,
    /// Tool version.
    pub tool_version: String,
    /// Tools.
    pub tools: PathBuf,
    /// Version.
    pub version: String,
}

/// Parse.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn parse(args: &[String]) -> Result<Request, String> {
    let [
        tools,
        runtime,
        name,
        version,
        image,
        identity,
        binary,
        desktop,
        icon,
        arch,
        tool_version,
        runtime_version,
        squashfs_version,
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
        squashfs_version: squashfs_version.clone(),
        tool_version: tool_version.clone(),
        tools: tools.into(),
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
            .ok_or_else(|| format!("malformed data entry '{entry}'"))?;
        return Ok(Entry::Data {
            rel: rel.to_owned(),
            src: src.into(),
        });
    }
    Err(format!("unknown entry '{entry}'"))
}

pub use dx_digest::sha256_hex;

fn hash_file(path: &Path) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|error| format!("open {}: {error}", path.display()))?;
    dx_digest::sha256_reader_hex(file).map_err(|error| format!("read {}: {error}", path.display()))
}

/// Highest glibc.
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

/// Interpreter.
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

fn copy(src: &Path, dest: &Path) -> Result<(), String> {
    let parent = dest.parent().unwrap_or(Path::new(""));
    fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
    if fs::symlink_metadata(dest).is_ok() {
        return Err(format!(
            "copy {} to {}: destination exists",
            src.display(),
            dest.display()
        ));
    }
    fs::copy(src, dest)
        .map(|_| ())
        .map_err(|error| format!("copy {} to {}: {error}", src.display(), dest.display()))?;
    let mode = fs::metadata(dest)
        .map_err(|error| format!("stat {}: {error}", dest.display()))?
        .permissions()
        .mode();
    let wanted = (mode | 0o644) & !0o022;
    fs::set_permissions(dest, fs::Permissions::from_mode(wanted))
        .map_err(|error| format!("chmod {}: {error}", dest.display()))
}

fn base(path: &Path) -> Result<&OsStr, String> {
    path.file_name()
        .ok_or_else(|| format!("{} has no file name", path.display()))
}

fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, PathBuf>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|error| format!("read {}: {error}", dir.display()))? {
        let item = entry.map_err(|error| format!("read {}: {error}", dir.display()))?;
        let kind = item
            .file_type()
            .map_err(|error| format!("stat {}: {error}", item.path().display()))?;
        if kind.is_dir() {
            walk(&item.path(), root, out)?;
        } else if kind.is_file() {
            let rel = item
                .path()
                .strip_prefix(root)
                .map_err(|error| error.to_string())?
                .to_string_lossy()
                .into_owned();
            out.insert(rel, item.path());
        }
    }
    Ok(())
}

/// Pack.
///
/// # Errors
///
/// Returns an error when the operation fails.
#[inline]
pub fn pack(request: &Request) -> Result<(), String> {
    let work = PathBuf::from(format!("{}.work", request.image.display()));
    dx_atomic_fs::discard_dir(&work);
    let result = pack_in(request, &work);
    dx_atomic_fs::discard_dir(&work);
    result
}

fn pack_in(request: &Request, work: &Path) -> Result<(), String> {
    let name = &request.name;
    let app = work.join(format!("{name}.AppDir"));
    let share = app.join("usr/share").join(name);
    let licenses = app.join("usr/share/licenses").join(name);
    for dir in [
        app.join("usr/bin"),
        app.join("usr/lib"),
        share.clone(),
        licenses.clone(),
    ] {
        fs::create_dir_all(&dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    }

    let exe = app.join("usr/bin").join(name);
    copy(&request.binary, &exe)?;
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755))
        .map_err(|error| format!("chmod {}: {error}", exe.display()))?;
    let desktop = app.join(format!("{name}.desktop"));
    copy(&request.desktop, &desktop)?;
    let extension = if request.icon.extension().is_some_and(|ext| ext == "svg") {
        "svg"
    } else {
        "png"
    };
    copy(&request.icon, &app.join(format!("{name}.{extension}")))?;
    std::os::unix::fs::symlink(format!("usr/bin/{name}"), app.join("AppRun"))
        .map_err(|error| format!("link AppRun: {error}"))?;

    let mut libs = Vec::new();
    for entry in &request.entries {
        match *entry {
            Entry::Lib(ref src) => {
                let dest = app.join("usr/lib").join(base(src)?);
                copy(src, &dest)?;
                libs.push(dest);
            }
            Entry::Notice(ref src) => copy(src, &licenses.join(base(src)?))?,
            Entry::Data { ref rel, ref src } => copy(src, &share.join(rel))?,
        }
    }

    check_desktop(&desktop, name)?;
    run_tool(request, &app, &tool_path(request, work)?)?;

    let binary_bytes = fs::read(&request.binary)
        .map_err(|error| format!("read {}: {error}", request.binary.display()))?;
    let mut glibc = highest_glibc(&binary_bytes);
    for lib in &libs {
        let bytes = fs::read(lib).map_err(|error| format!("read {}: {error}", lib.display()))?;
        glibc = glibc.max(highest_glibc(&bytes));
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

    let mut files = BTreeMap::new();
    walk(&app, &app, &mut files)?;
    let mut digests = serde_json::Map::new();
    for (rel, path) in &files {
        digests.insert(rel.clone(), Value::String(hash_file(path)?));
    }
    let identity = json!({
        "name": name,
        "version": request.version,
        "arch": request.arch,
        "appimagetool": request.tool_version,
        "runtime": {
            "version": request.runtime_version,
            "sha256": hash_file(&request.runtime)?,
        },
        "mksquashfs": request.squashfs_version,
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

fn check_desktop(desktop: &Path, name: &str) -> Result<(), String> {
    let text = fs::read_to_string(desktop)
        .map_err(|error| format!("read {}: {error}", desktop.display()))?;
    let exec = format!("Exec={name}");
    let ok = text.lines().any(|line| {
        line.strip_prefix(&exec)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    });
    if ok {
        Ok(())
    } else {
        Err(format!("{name}.desktop must have Exec={name}"))
    }
}

/// FILE COMMAND.
pub const FILE_COMMAND: &str = "file";

/// Refuse file.
#[must_use]
#[inline]
pub fn refuse_file() -> u8 {
    eprintln!("dx_appimage: the file command is not provided; set ARCH and pass --no-appstream");
    2
}

/// Run.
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

fn tool_path(request: &Request, work: &Path) -> Result<PathBuf, String> {
    let tools = std::path::absolute(&request.tools).map_err(|error| error.to_string())?;
    let dir = work.join("path");
    fs::create_dir_all(&dir).map_err(|error| format!("create {}: {error}", dir.display()))?;
    let entries =
        fs::read_dir(&tools).map_err(|error| format!("read {}: {error}", tools.display()))?;
    for listing in entries {
        let entry = listing.map_err(|error| error.to_string())?;
        std::os::unix::fs::symlink(entry.path(), dir.join(entry.file_name()))
            .map_err(|error| format!("link {}: {error}", entry.path().display()))?;
    }
    let me = env::current_exe().map_err(|error| error.to_string())?;
    std::os::unix::fs::symlink(me, dir.join(FILE_COMMAND))
        .map_err(|error| format!("link {FILE_COMMAND}: {error}"))?;
    Ok(dir)
}

fn run_tool(request: &Request, app: &Path, path: &Path) -> Result<(), String> {
    let output = Command::new(path.join("appimagetool"))
        .arg("--runtime-file")
        .arg(&request.runtime)
        .arg("--no-appstream")
        .arg(app)
        .arg(&request.image)
        .env_clear()
        .env("PATH", path)
        .env("ARCH", &request.arch)
        .env("LC_ALL", "C")
        .env("SOURCE_DATE_EPOCH", "0")
        .output()
        .map_err(|error| format!("run appimagetool: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "appimagetool failed with {}\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WRITE_IMAGE: &str = r#"echo image > "$5""#;

    struct Fixture {
        dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new(tool_body: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            fs::create_dir_all(root.join("tools")).unwrap();
            let tool = root.join("tools/appimagetool");
            fs::write(&tool, format!("#!/bin/sh\n{tool_body}\n")).unwrap();
            fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
            fs::write(root.join("runtime"), "runtime").unwrap();
            fs::write(
                root.join("bin"),
                b"\0/lib64/ld-linux-x86-64.so.2\0GLIBC_2.31\0",
            )
            .unwrap();
            fs::write(root.join("app.desktop"), "[Desktop Entry]\nExec=app\n").unwrap();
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
                squashfs_version: "4.6".into(),
                tool_version: "13".into(),
                tools: self.path("tools"),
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
        parse_entry("other:x").unwrap_err();
        parse_entry("data:nocolon").unwrap_err();
        parse(&[]).unwrap_err();
    }

    #[test]
    fn desktop_exec_must_match_the_name() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("app.desktop");
        fs::write(&file, "[Desktop Entry]\nExec=app %U\n").unwrap();
        check_desktop(&file, "app").unwrap();
        assert!(check_desktop(&file, "ap").is_err());
        fs::write(&file, "[Desktop Entry]\nExec=application\n").unwrap();
        assert!(check_desktop(&file, "app").is_err());
    }

    #[test]
    fn copy_makes_files_readable_and_not_writable_by_others() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::write(&src, "x").unwrap();
        fs::set_permissions(&src, fs::Permissions::from_mode(0o400)).unwrap();
        let dest = dir.path().join("sub/dest");
        copy(&src, &dest).unwrap();
        let mode = fs::metadata(&dest).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o644);
    }

    #[test]
    fn copy_refuses_an_existing_destination() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::write(&src, "new").unwrap();
        let dest = dir.path().join("dest");
        fs::write(&dest, "old").unwrap();
        let error = copy(&src, &dest).unwrap_err();
        assert!(error.ends_with("destination exists"), "{error}");
        assert_eq!(fs::read_to_string(&dest).unwrap(), "old");
    }

    fn fails(request: &Request, needle: &str) {
        let error = pack(request).unwrap_err();
        assert!(error.contains(needle), "{error} lacks {needle}");
    }

    #[test]
    fn pack_writes_the_identity() {
        let fixture = Fixture::new(WRITE_IMAGE);
        let request = fixture.request();
        pack(&request).unwrap();
        let text = fs::read_to_string(&request.identity).unwrap();
        let identity: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(identity["name"], "app");
        assert_eq!(identity["min_glibc"], "2.34");
        assert_eq!(identity["interpreter"], "/lib64/ld-linux-x86-64.so.2");
        assert_eq!(identity["runtime"]["sha256"], sha256_hex(b"runtime"));
        assert_eq!(identity["image_sha256"], sha256_hex(b"image\n"));
        let files = identity["files"].as_object().unwrap();
        assert!(files.contains_key("usr/bin/app"));
        assert!(files.contains_key("usr/lib/liby.so"));
        assert!(files.contains_key("usr/share/licenses/app/NOTICE"));
        assert!(files.contains_key("usr/share/app/sub/data.txt"));
        assert!(files.contains_key("app.svg"));
        assert!(!request.image.with_extension("AppImage.work").exists());
        let leftovers: Vec<_> = fs::read_dir(fixture.dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name.to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn pack_uses_png_for_other_icons_and_empty_glibc_without_markers() {
        let fixture = Fixture::new(WRITE_IMAGE);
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
    fn copy_reports_an_uncreatable_parent() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::write(&src, "x").unwrap();
        let blocker = dir.path().join("blocker");
        fs::write(&blocker, "").unwrap();
        let error = copy(&src, &blocker.join("sub/dest")).unwrap_err();
        assert!(error.starts_with("create "), "{error}");
    }

    #[test]
    fn pack_reports_input_errors() {
        let fixture = Fixture::new(WRITE_IMAGE);
        let mut request = fixture.request();
        request.binary = fixture.path("missing");
        fails(&request, "copy");

        request = fixture.request();
        fs::write(fixture.path("app.desktop"), "Exec=other\n").unwrap();
        fails(&request, "must have Exec=app");
        fs::write(fixture.path("app.desktop"), "Exec=app\n").unwrap();

        request.entries = vec![Entry::Lib(PathBuf::from("/"))];
        fails(&request, "has no file name");
        request.entries = vec![Entry::Notice(PathBuf::from("/"))];
        fails(&request, "has no file name");

        request = fixture.request();
        request.desktop = fixture.path("missing");
        fails(&request, "copy");

        request = fixture.request();
        request.icon = fixture.path("missing");
        fails(&request, "copy");

        request = fixture.request();
        request.runtime = fixture.path("missing");
        fails(&request, "open");

        request = fixture.request();
        request.runtime = fixture.dir.path().to_path_buf();
        fails(&request, "read");
    }

    #[test]
    fn pack_refuses_clashing_entries() {
        let fixture = Fixture::new(WRITE_IMAGE);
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
    fn pack_reports_output_errors() {
        let fixture = Fixture::new(WRITE_IMAGE);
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
    fn pack_reports_tool_errors() {
        let failing = Fixture::new("echo out\necho err >&2\nexit 3");
        fails(&failing.request(), "appimagetool failed");
        fails(&failing.request(), "err");

        let silent = Fixture::new("exit 0");
        fails(&silent.request(), "open");

        let missing = Fixture::new(WRITE_IMAGE);
        fs::remove_file(missing.path("tools/appimagetool")).unwrap();
        fails(&missing.request(), "run appimagetool");

        let mut request = missing.request();
        request.tools = missing.path("nowhere");
        fails(&request, "read");

        fs::write(missing.path("tools/file"), "").unwrap();
        fails(&missing.request(), "link file");
    }

    #[test]
    fn pack_reports_inputs_removed_by_the_tool() {
        let binary = Fixture::new("");
        let body = format!(
            "/bin/rm \"{}\"\n{WRITE_IMAGE}",
            binary.path("bin").display()
        );
        fs::write(
            binary.path("tools/appimagetool"),
            format!("#!/bin/sh\n{body}\n"),
        )
        .unwrap();
        fails(&binary.request(), "read");

        let lib = Fixture::new("/bin/rm \"$4/usr/lib/liby.so\"");
        fails(&lib.request(), "read");
    }

    #[test]
    fn walk_reports_unreadable_directories_and_foreign_roots() {
        let dir = tempfile::tempdir().unwrap();
        let mut out = BTreeMap::new();
        assert!(walk(&dir.path().join("none"), dir.path(), &mut out).is_err());
        fs::write(dir.path().join("f"), "").unwrap();
        assert!(walk(dir.path(), &dir.path().join("elsewhere"), &mut out).is_err());
        assert!(out.is_empty());
    }

    #[test]
    fn hash_file_reports_unreadable_paths() {
        let dir = tempfile::tempdir().unwrap();
        hash_file(&dir.path().join("none")).unwrap_err();
        hash_file(dir.path()).unwrap_err();
        let file = dir.path().join("big");
        fs::write(&file, vec![7u8; (1 << 16) + 5]).unwrap();
        assert_eq!(
            hash_file(&file).unwrap(),
            sha256_hex(&vec![7u8; (1 << 16) + 5])
        );
    }

    #[test]
    fn run_refuses_the_file_command_and_reports_failures() {
        assert_eq!(refuse_file(), 2);
        assert_eq!(run(&[]), 1);
        let fixture = Fixture::new(WRITE_IMAGE);
        let request = fixture.request();
        let mut args: Vec<String> = [
            &request.tools,
            &request.runtime,
            &PathBuf::from("app"),
            &PathBuf::from("1.0.0"),
            &request.image,
            &request.identity,
            &request.binary,
            &request.desktop,
            &request.icon,
            &PathBuf::from("x86_64"),
            &PathBuf::from("13"),
            &PathBuf::from("2024"),
            &PathBuf::from("4.6"),
        ]
        .iter()
        .map(|item| item.display().to_string())
        .collect();
        assert_eq!(run(&args), 0);
        args.push("bogus:x".into());
        assert_eq!(run(&args), 1);
    }
}
