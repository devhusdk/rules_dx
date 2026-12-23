use super::*;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use core::cell::Cell;
#[cfg(windows)]
use dx_process_core::capture;

const SFX: &str = "TVotc3R1Yi1jb250YWlucy1uby1zaWduYXR1cmU3eryvJxwABIK7nK4aAAAAAAAAAKgAAAAAAAAA6mj8PAEAA2Jhc2gAAQAGd3JhcHBlcgABAAJnaXQAAQQGAAMJCAsHCgG0Lue0PsAhBk0Ef+sABwsDAAEhIQEWASEhARYBISEBFgwEBwMACAoB3IIFvtKEVM98YY5RAAAFAxFhAHUAcwByAC8AYgBpAG4ALwBiAGEAcwBoAC4AZQB4AGUAAABjAG0AZAAvAGcAaQB0AC4AZQB4AGUAAAB1AGMAcgB0ADYANAAvAGIAaQBuAC8AZwBpAHQALgBlAHgAZQAAAAAA";
const SFX_SHA256: &str = "148b60fa773848f72622ebd9745e5ce3fe63a812e59c421612ac518c99c1aacf";
const ESCAPING: &str = "TVotc3R1Yi1jb250YWlucy1uby1zaWduYXR1cmU3eryvJxwABL7Cv3gHAAAAAAAAAEYAAAAAAAAAe46MmQEAAmJhZAABBAYAAQkHCgGWt3CYAAcLAQABISEBFgwDAAgKAfs5K4IAAAUBER0ALgAuAC8AZQBzAGMAYQBwAGUALgB0AHgAdAAAAAAA";

fn bytes(encoded: &str) -> Vec<u8> {
    STANDARD.decode(encoded).expect("fixture")
}

fn fixture_pin() -> Pin {
    Pin {
        arch: "x86_64",
        prefix: "ucrt64",
        sha256: SFX_SHA256,
        url: "https://example.com/v1.0.0.windows.1/PortableGit-1.0.0.1-64-bit.7z.exe",
        version: "1.0.0.1",
    }
}

fn portable_git() -> PortableGit {
    PortableGit {
        prefix: "ucrt64",
        root: PathBuf::from("/pg"),
    }
}

fn writes_sfx<'input>(
    sha: &'input str,
    calls: &'input Cell<u32>,
) -> impl Fn(&Path) -> Result<String, String> + 'input {
    move |dest| {
        calls.set(calls.get() + 1);
        fs::write(dest, bytes(SFX)).map_err(|error| error.to_string())?;
        Ok(sha.to_owned())
    }
}

#[test]
fn each_windows_architecture_gets_its_own_build() {
    for (arch, is_arm) in [("x86_64", false), ("aarch64", true)] {
        let pin = pin_for(arch).expect(arch);
        assert_eq!(pin.asset().contains("arm64"), is_arm, "{pin:?}");
        assert_eq!(pin.prefix.contains("arm64"), is_arm, "{pin:?}");
    }
    assert_eq!(pin_for("riscv64"), None);
}

#[test]
fn extract_finds_the_archive_after_the_executable_stub() {
    let dir = dx_test_scratch::tempdir("dx-portable-git-");
    let sfx = dir.path().join("sfx.exe");
    fs::write(&sfx, bytes(SFX)).unwrap();
    let dest = dir.path().join("out");
    extract_sfx(&sfx, &dest).expect("extract");
    assert_eq!(fs::read(dest.join("usr/bin/bash.exe")).unwrap(), b"bash");
    assert_eq!(fs::read(dest.join("cmd/git.exe")).unwrap(), b"wrapper");
    assert_eq!(fs::read(dest.join("ucrt64/bin/git.exe")).unwrap(), b"git");
}

#[test]
fn extract_rejects_a_file_without_an_archive() {
    let dir = dx_test_scratch::tempdir("dx-portable-git-");
    let sfx = dir.path().join("sfx.exe");
    fs::write(&sfx, b"MZ plain executable").unwrap();
    let error = extract_sfx(&sfx, &dir.path().join("out")).unwrap_err();
    assert!(error.contains("holds no 7z archive"), "{error}");
}

#[test]
fn extract_never_writes_outside_the_destination() {
    let dir = dx_test_scratch::tempdir("dx-portable-git-");
    let sfx = dir.path().join("sfx.exe");
    fs::write(&sfx, bytes(ESCAPING)).unwrap();
    let dest = dir.path().join("nested").join("out");
    let error = extract_sfx(&sfx, &dest).unwrap_err();
    assert!(error.contains("cannot unpack"), "{error}");
    assert!(!dest.parent().unwrap().join("escape.txt").exists());
    assert!(!dir.path().join("escape.txt").exists());
}

#[test]
fn ensure_fetches_once_and_reuses_the_cache() {
    let cache = dx_test_scratch::tempdir("dx-portable-git-");
    let calls = Cell::new(0);
    let download = writes_sfx(SFX_SHA256, &calls);
    let first = ensure(cache.path(), &fixture_pin(), &download).expect("first");
    assert_eq!(
        first.root,
        cache.path().join("portable-git").join("1.0.0.1-x86_64")
    );
    assert!(first.bash().is_file());
    assert_eq!(fs::read(first.git_for(None)).unwrap(), b"git");
    assert_eq!(
        fs::read(first.git_for(Some(OsStr::new("UCRT64")))).unwrap(),
        b"wrapper"
    );
    let second = ensure(cache.path(), &fixture_pin(), &download).expect("second");
    assert_eq!(second, first);
    assert_eq!(calls.get(), 1);
    let leftovers: Vec<_> = fs::read_dir(cache.path().join("portable-git"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, ["1.0.0.1-x86_64"]);
}

#[test]
fn ensure_refuses_a_download_with_the_wrong_checksum() {
    let cache = dx_test_scratch::tempdir("dx-portable-git-");
    let calls = Cell::new(0);
    let wrong = "0".repeat(64);
    let error = ensure(cache.path(), &fixture_pin(), &writes_sfx(&wrong, &calls)).unwrap_err();
    assert!(error.contains("expected 148b60fa"), "{error}");
    assert!(
        error.starts_with("PortableGit-1.0.0.1-64-bit.7z.exe has"),
        "{error}"
    );
    let portable = cache.path().join("portable-git");
    assert_eq!(fs::read_dir(portable).unwrap().count(), 0);
}

#[test]
fn ensure_refuses_an_archive_without_the_real_git() {
    let cache = dx_test_scratch::tempdir("dx-portable-git-");
    let calls = Cell::new(0);
    let pin = Pin {
        prefix: "clangarm64",
        ..fixture_pin()
    };
    let error = ensure(cache.path(), &pin, &writes_sfx(SFX_SHA256, &calls)).unwrap_err();
    assert!(error.contains("does not contain clangarm64"), "{error}");
}

#[test]
fn ensure_reports_a_failed_download() {
    let cache = dx_test_scratch::tempdir("dx-portable-git-");
    let error = ensure(cache.path(), &fixture_pin(), &|_| Err("offline".to_owned())).unwrap_err();
    assert_eq!(error, "offline");
}

#[test]
fn ensure_replaces_an_unfinished_install() {
    let cache = dx_test_scratch::tempdir("dx-portable-git-");
    let root = cache.path().join("portable-git").join("1.0.0.1-x86_64");
    fs::create_dir_all(root.join("usr")).unwrap();
    fs::write(root.join("usr").join("stale"), b"x").unwrap();
    let calls = Cell::new(0);
    let git = ensure(
        cache.path(),
        &fixture_pin(),
        &writes_sfx(SFX_SHA256, &calls),
    )
    .unwrap();
    assert!(git.bash().is_file());
    assert!(!root.join("usr").join("stale").exists());
}

#[test]
fn git_starts_without_its_wrapper_only_when_git_sets_up_its_own_path() {
    let git = portable_git();
    let real = Path::new("/pg/ucrt64/bin/git.exe");
    assert_eq!(git.git_for(None), real);
    assert_eq!(git.git_for(Some(OsStr::new(""))), real);
    for shell in ["MSYS", "MINGW64", "UCRT64", "CLANGARM64"] {
        assert_eq!(
            git.git_for(Some(OsStr::new(shell))),
            Path::new("/pg/cmd/git.exe"),
            "{shell}"
        );
    }
}

#[cfg(windows)]
#[test]
fn git_in_an_msys_shell_finds_its_own_sh() {
    let pin = pin_for(ARCH).expect(ARCH);
    let root = dx_test_git::git_program()
        .ancestors()
        .nth(3)
        .expect("PortableGit root");
    let git = PortableGit {
        prefix: pin.prefix,
        root: root.to_path_buf(),
    };
    let shell = "UCRT64";
    let sandbox = dx_test_scratch::tempdir("dx-portable-git-");
    let mut cmd = process::Command::new(git.git_for(Some(OsStr::new(shell))));
    let _args: &mut process::Command = dx_test_git::isolate_git(&mut cmd, sandbox.path())
        .current_dir(sandbox.path())
        .env("MSYSTEM", shell)
        .env("PATH", "")
        .args(["-c", "alias.greet=!echo hello", "greet"]);
    let stdout = capture::run_git_command(&mut cmd, dx_test_wait::time_left()).expect("git greet");
    assert_eq!(String::from_utf8_lossy(&stdout).trim(), "hello");
}

#[test]
fn bazel_env_sets_the_shell_and_orders_path() {
    let git = portable_git();
    let existing = env::join_paths(["/win/System32", "/msvc"]).unwrap();
    let env = git.bazel_env(Some(existing)).unwrap();
    let get = |name: &str| {
        env.iter()
            .find(|entry| entry.0 == name)
            .map(|entry| &entry.1)
    };
    assert_eq!(
        get("BAZEL_SH"),
        Some(&EnvChange::Set(git.bash().into_os_string()))
    );
    let Some(EnvChange::Set(path)) = get("PATH") else {
        panic!("PATH must be set");
    };
    let dirs: Vec<PathBuf> = env::split_paths(path).collect();
    assert_eq!(
        dirs,
        [
            PathBuf::from("/pg/cmd"),
            PathBuf::from("/win/System32"),
            PathBuf::from("/msvc"),
            PathBuf::from("/pg/usr/bin"),
        ]
    );
}

#[test]
fn bazel_env_works_without_an_existing_path() {
    let git = portable_git();
    let env = git.bazel_env(None).unwrap();
    let Some(&(_, EnvChange::Set(ref path))) = env.iter().find(|entry| entry.0 == "PATH") else {
        panic!("PATH must be set");
    };
    let dirs: Vec<PathBuf> = env::split_paths(path)
        .filter(|digit| !digit.as_os_str().is_empty())
        .collect();
    assert_eq!(
        dirs,
        [PathBuf::from("/pg/cmd"), PathBuf::from("/pg/usr/bin")]
    );
}
