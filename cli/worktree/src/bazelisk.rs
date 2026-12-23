use core::fmt::{self, Display, Formatter};
use dx_atomic_fs::path_io::{self, PathIoError, if_exists};
use dx_path::host::Os;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const RECENT_SECS: u64 = 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Bazelisk {
    pub home: PathBuf,
    pub pinned: Option<String>,
}

impl Bazelisk {
    #[must_use]
    #[inline]
    pub const fn new(home: PathBuf, pinned: Option<String>) -> Self {
        Self { home, pinned }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Binary {
    pub dir: PathBuf,
    pub metadata: Vec<(PathBuf, u64)>,
}

impl Binary {
    pub(crate) fn unchanged(&self) -> bool {
        self.metadata
            .iter()
            .all(|(path, seen)| modified(path) == Some(*seen))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    fork: String,
    newest: bool,
    version: String,
}

impl Pin {
    #[must_use]
    #[inline]
    pub fn accepts(&self, version: &str) -> bool {
        if self.newest {
            version.starts_with(&self.version)
        } else {
            version == self.version
        }
    }
}

impl Display for Pin {
    #[inline]
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let any = if self.newest { "x" } else { "" };
        write!(f, "{}{any}", self.version)
    }
}

struct Entry {
    fork: String,
    hash: String,
    keep: bool,
    modified: u64,
    path: PathBuf,
    version: String,
}

pub(crate) fn from_env(env_get: &dyn Fn(&str) -> Option<String>, os: Os) -> Option<Bazelisk> {
    let set = |name: &str| env_get(name).filter(|value| !value.is_empty());
    let home = if let Some(dir) = set("BAZELISK_HOME") {
        PathBuf::from(dir)
    } else {
        match os {
            Os::Windows => PathBuf::from(set("LOCALAPPDATA")?).join("bazelisk"),
            Os::Macos => PathBuf::from(set("HOME")?)
                .join("Library")
                .join("Caches")
                .join("bazelisk"),
            _ => set("XDG_CACHE_HOME")
                .filter(|cache| cache.starts_with('/'))
                .map(PathBuf::from)
                .or_else(|| set("HOME").map(|home| PathBuf::from(home).join(".cache")))?
                .join("bazelisk"),
        }
    };
    Some(Bazelisk::new(home, set("USE_BAZEL_VERSION")))
}

pub(crate) fn pin(value: &str) -> Option<Pin> {
    let value = value.trim();
    let (fork, version) = value.split_once('/').unwrap_or(("bazelbuild", value));
    let make = |wanted: String, newest| {
        Some(Pin {
            fork: fork.to_owned(),
            newest,
            version: wanted,
        })
    };
    if fork.is_empty() || fork.contains(['/', '\\']) {
        return None;
    }
    if version.is_empty() || version == "latest" {
        return make(String::new(), true);
    }
    if let Some(prefix) = version
        .strip_suffix(".x")
        .or_else(|| version.strip_suffix(".*"))
    {
        return if release(prefix) {
            make(format!("{prefix}."), true)
        } else {
            None
        };
    }
    let fixed = version.starts_with(|first: char| first.is_ascii_digit())
        && !version
            .split(['.', '-'])
            .any(|part| part == "x" || part == "*");
    if fixed || commit(version) {
        make(version.to_owned(), false)
    } else {
        None
    }
}

fn commit(version: &str) -> bool {
    version.len() == 40 && version.chars().all(|c| c.is_ascii_hexdigit())
}

pub(crate) fn checkout_pin(checkout: &Path) -> Option<Pin> {
    let read = |name: &str| {
        path_io::read_to_string_if_exists(&checkout.join(name))
            .ok()
            .map(Option::unwrap_or_default)
    };
    let from_rc = read(".bazeliskrc")?.lines().find_map(|line| {
        line.trim()
            .strip_prefix("USE_BAZEL_VERSION=")
            .map(str::to_owned)
    });
    let value = match from_rc {
        Some(value) => value,
        None => read(".bazelversion")?
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned(),
    };
    pin(&value)
}

#[must_use]
#[inline]
pub fn release_pin(checkout: &Path) -> Option<Pin> {
    checkout_pin(checkout).filter(|pin| !pin.version.is_empty() && !commit(&pin.version))
}

pub(crate) fn unpinned(home: &Path, pins: &[Pin], now: u64) -> Result<Vec<Binary>, PathIoError> {
    let downloads = home.join("downloads");
    let mut entries = Vec::new();
    for fork in read_dir(&downloads.join("metadata"))? {
        let Some(fork_name) = file_name(&fork) else {
            continue;
        };
        for path in read_dir(&fork)? {
            let Some(version) = file_name(&path).as_deref().and_then(version_of) else {
                continue;
            };
            let Some(text) = path_io::read_to_string_if_exists(&path)? else {
                continue;
            };
            let modified = modified(&path).unwrap_or(now);
            entries.push(Entry {
                fork: fork_name.clone(),
                hash: text.trim().to_owned(),
                keep: now.saturating_sub(modified) < RECENT_SECS,
                modified,
                path,
                version,
            });
        }
    }
    for pin in pins {
        if pin.newest {
            let newest = entries
                .iter_mut()
                .filter(|entry| {
                    entry.fork == pin.fork && release(&entry.version) && pin.accepts(&entry.version)
                })
                .max_by_key(|entry| numbers(&entry.version));
            if let Some(entry) = newest {
                entry.keep = true;
            }
        } else {
            for entry in &mut entries {
                entry.keep |= entry.fork == pin.fork && pin.accepts(&entry.version);
            }
        }
    }
    let mut binaries: Vec<Binary> = Vec::new();
    for entry in entries.iter().filter(|entry| !entry.keep) {
        let valid = !entry.hash.is_empty() && entry.hash.chars().all(|c| c.is_ascii_hexdigit());
        let shared = entries
            .iter()
            .any(|other| other.keep && other.hash == entry.hash);
        let dir = downloads.join("sha256").join(&entry.hash);
        if !valid || shared || !dir.is_dir() {
            continue;
        }
        let metadata = (entry.path.clone(), entry.modified);
        match binaries.iter_mut().find(|binary| binary.dir == dir) {
            Some(binary) => binary.metadata.push(metadata),
            None => binaries.push(Binary {
                dir,
                metadata: vec![metadata],
            }),
        }
    }
    binaries.sort_by(|left, right| left.dir.cmp(&right.dir));
    Ok(binaries)
}

pub(crate) fn pinned_labels(pins: &[Pin], labels: &[String]) -> Vec<String> {
    let mut kept = Vec::new();
    for pin in pins {
        if pin.newest {
            kept.extend(
                labels
                    .iter()
                    .filter(|label| release(label) && label.starts_with(&pin.version))
                    .max_by_key(|label| numbers(label))
                    .cloned(),
            );
        } else {
            kept.push(pin.version.clone());
        }
    }
    kept
}

pub(crate) fn last_used(binary: &Binary, labels: &HashMap<String, u64>) -> u64 {
    binary
        .metadata
        .iter()
        .map(|(path, seen)| {
            let ran = file_name(path)
                .as_deref()
                .and_then(version_of)
                .and_then(|version| labels.get(&version).copied())
                .unwrap_or(0);
            ran.max(*seen)
        })
        .max()
        .unwrap_or(0)
}

fn version_of(name: &str) -> Option<String> {
    let mut parts = name.strip_prefix("bazel-")?.rsplitn(3, '-');
    let (_arch, _os, version) = (parts.next()?, parts.next()?, parts.next()?);
    (!version.is_empty()).then(|| version.to_owned())
}

fn release(version: &str) -> bool {
    !version.is_empty()
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

fn numbers(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

fn read_dir(dir: &Path) -> Result<Vec<PathBuf>, PathIoError> {
    let list = |source| PathIoError::List {
        path: dir.to_path_buf(),
        source,
    };
    if_exists(fs::read_dir(dir))
        .map_err(list)?
        .into_iter()
        .flatten()
        .map(|entry| entry.map(|found| found.path()).map_err(list))
        .collect()
}

fn file_name(path: &Path) -> Option<String> {
    path.file_name()?.to_str().map(str::to_owned)
}

pub(crate) fn modified(path: &Path) -> Option<u64> {
    let time = fs::metadata(path).and_then(|meta| meta.modified()).ok()?;
    Some(time.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 60 * 60;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let owned: Vec<(String, String)> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        move |name| {
            owned
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        }
    }

    fn install(home: &Path, fork: &str, name: &str, hash: &str, secs: u64) -> PathBuf {
        let downloads = home.join("downloads");
        let metadata = downloads.join("metadata").join(fork).join(name);
        dx_test_scratch::write(&downloads, &format!("metadata/{fork}/{name}"), hash).unwrap();
        dx_test_scratch::write(&downloads, &format!("sha256/{hash}/bin/bazel"), "bin").unwrap();
        fs::File::options()
            .write(true)
            .open(&metadata)
            .unwrap()
            .set_modified(UNIX_EPOCH + core::time::Duration::from_secs(secs))
            .unwrap();
        downloads.join("sha256").join(hash)
    }

    #[test]
    fn home_follows_bazelisk_lookup_order() {
        for os in [Os::Linux, Os::Macos, Os::Windows] {
            let explicit = from_env(&env(&[("BAZELISK_HOME", "/b"), ("HOME", "/h")]), os).unwrap();
            assert_eq!(explicit.home, PathBuf::from("/b"));
            let pinned = from_env(
                &env(&[
                    ("HOME", "/h"),
                    ("LOCALAPPDATA", "C:/l"),
                    ("USE_BAZEL_VERSION", "8.1.0"),
                ]),
                os,
            )
            .unwrap();
            assert_eq!(pinned.pinned.as_deref(), Some("8.1.0"));
        }
    }

    #[test]
    fn windows_home_is_under_localappdata() {
        let local = from_env(&env(&[("LOCALAPPDATA", "C:/l")]), Os::Windows).unwrap();
        assert_eq!(local.home, PathBuf::from("C:/l").join("bazelisk"));
        assert_eq!(from_env(&env(&[("HOME", "/h")]), Os::Windows), None);
    }

    #[test]
    fn macos_home_is_under_library_caches() {
        let mac = from_env(&env(&[("HOME", "/h"), ("XDG_CACHE_HOME", "/x")]), Os::Macos).unwrap();
        assert_eq!(mac.home, PathBuf::from("/h/Library/Caches/bazelisk"));
        assert_eq!(from_env(&env(&[("XDG_CACHE_HOME", "/x")]), Os::Macos), None);
    }

    #[test]
    fn linux_home_follows_xdg_then_dot_cache() {
        let xdg = from_env(&env(&[("HOME", "/h"), ("XDG_CACHE_HOME", "/x")]), Os::Linux).unwrap();
        assert_eq!(xdg.home, PathBuf::from("/x/bazelisk"));
        let relative =
            from_env(&env(&[("HOME", "/h"), ("XDG_CACHE_HOME", "x")]), Os::Linux).unwrap();
        assert_eq!(relative.home, PathBuf::from("/h/.cache/bazelisk"));
        assert_eq!(from_env(&env(&[]), Os::Linux), None);
    }

    #[test]
    fn versions_pin_exactly_or_to_the_newest_release() {
        for (value, want) in [
            ("9.4.0", Some(("bazelbuild", "9.4.0", false))),
            (
                "devhusdk/9.4.0-dx14\n",
                Some(("devhusdk", "9.4.0-dx14", false)),
            ),
            ("9.0.0rc3", Some(("bazelbuild", "9.0.0rc3", false))),
            (
                "0086084cb0ecdf744c824cffb3dedf28c914132d",
                Some((
                    "bazelbuild",
                    "0086084cb0ecdf744c824cffb3dedf28c914132d",
                    false,
                )),
            ),
            ("", Some(("bazelbuild", "", true))),
            ("latest", Some(("bazelbuild", "", true))),
            ("fork/latest", Some(("fork", "", true))),
            ("8.x", Some(("bazelbuild", "8.", true))),
            ("8.1.*", Some(("bazelbuild", "8.1.", true))),
            ("/8.1.0", None),
            ("a\\b/8.1.0", None),
            ("8.1.x-dx1", None),
            ("9.*-rc1", None),
            ("ae86084cb0ecdf744c824cffb3dedf28c91413zz", None),
            ("ae86084", None),
            ("latest-1", None),
            ("last_green", None),
            ("rolling", None),
            ("x.x", None),
        ] {
            let got = pin(value);
            assert_eq!(
                got.as_ref()
                    .map(|pin| (pin.fork.as_str(), pin.version.as_str(), pin.newest)),
                want,
                "{value:?}"
            );
        }
    }

    #[test]
    fn a_checkout_pins_its_bazeliskrc_over_its_bazelversion() {
        let scratch = dx_test_scratch::tempdir("dx-worktree-bazelisk-");
        let root = scratch.path();
        assert_eq!(checkout_pin(root), pin("latest"));
        dx_test_scratch::write(root, ".bazelversion", "8.1.0\n").unwrap();
        assert_eq!(checkout_pin(root), pin("8.1.0"));
        dx_test_scratch::write(root, ".bazeliskrc", "USE_BAZEL_VERSION=last_green\n").unwrap();
        assert_eq!(checkout_pin(root), None);
        dx_test_scratch::write(root, ".bazeliskrc", "BAZELISK_BASE_URL=x\n").unwrap();
        assert_eq!(checkout_pin(root), pin("8.1.0"));
    }

    #[test]
    fn a_checkout_with_an_unreadable_version_file_has_an_unknown_pin() {
        for name in [".bazeliskrc", ".bazelversion"] {
            let scratch = dx_test_scratch::tempdir("dx-worktree-bazelisk-");
            let file = scratch.path().join(name);
            fs::write(&file, b"8.1.0 \xff\n").unwrap();
            assert_eq!(checkout_pin(scratch.path()), None, "{name}: not UTF-8");
            fs::remove_file(&file).unwrap();
            fs::create_dir_all(&file).unwrap();
            assert_eq!(checkout_pin(scratch.path()), None, "{name}: a directory");
        }
    }

    #[test]
    fn a_release_pin_accepts_only_the_versions_it_names() {
        let scratch = dx_test_scratch::tempdir("dx-worktree-bazelisk-");
        let root = scratch.path();
        assert_eq!(release_pin(root), None);
        for (value, name, accepted, refused) in [
            ("8.1.0\n", "8.1.0", "8.1.0", "8.1.0-dx1"),
            (
                "devhusdk/9.4.0-dx14\n",
                "9.4.0-dx14",
                "9.4.0-dx14",
                "9.4.0-dx1",
            ),
            ("8.x\n", "8.x", "8.10.0", "80.1.0"),
            ("8.1.*\n", "8.1.x", "8.1.2", "8.10.0"),
            ("devhusdk/9.x\n", "9.x", "9.4.0-dx14", "8.4.0"),
        ] {
            dx_test_scratch::write(root, ".bazelversion", value).unwrap();
            let pin = release_pin(root).expect(value);
            assert_eq!(pin.to_string(), name);
            assert!(pin.accepts(accepted), "{value:?} {accepted}");
            assert!(!pin.accepts(refused), "{value:?} {refused}");
        }
        for value in [
            "latest\n",
            "last_green\n",
            "0086084cb0ecdf744c824cffb3dedf28c914132d\n",
        ] {
            dx_test_scratch::write(root, ".bazelversion", value).unwrap();
            assert_eq!(release_pin(root), None, "{value:?}");
        }
    }

    #[test]
    fn a_floating_pin_keeps_the_newest_matching_release() {
        let scratch = dx_test_scratch::tempdir("dx-worktree-bazelisk-");
        let home = scratch.path();
        let now = 100 * DAY;
        let eight = install(home, "bazelbuild", "bazel-8.10.0-linux-x86_64", "a1", 0);
        let older_eight = install(home, "bazelbuild", "bazel-8.9.0-linux-x86_64", "a2", 0);
        let nine = install(home, "bazelbuild", "bazel-9.1.0-linux-x86_64", "a3", 0);
        let candidate = install(home, "bazelbuild", "bazel-10.0.0rc1-linux-x86_64", "a4", 0);
        let dirs = |pins: &[Pin]| -> Vec<PathBuf> {
            unpinned(home, pins, now)
                .expect("read")
                .into_iter()
                .map(|binary| binary.dir)
                .collect()
        };
        assert_eq!(
            dirs(&[pin("latest").unwrap()]),
            [eight, older_eight.clone(), candidate.clone()]
        );
        assert_eq!(dirs(&[pin("8.x").unwrap()]), [older_eight, nine, candidate]);
        assert_eq!(dirs(&[pin("fork/latest").unwrap()]).len(), 4);
    }

    #[test]
    fn metadata_that_names_no_download_offers_nothing_to_delete() {
        for hash in ["", "../other", "..", "cafe-1", "beef"] {
            let scratch = dx_test_scratch::tempdir("dx-worktree-bazelisk-");
            let home = scratch.path();
            let _old = install(home, "bazelbuild", "bazel-7.0.0-linux-x86_64", "aa", 0);
            for dir in ["other", "sha256/cafe-1"] {
                fs::create_dir_all(home.join("downloads").join(dir)).unwrap();
            }
            let metadata = home.join("downloads/metadata/bazelbuild/bazel-7.0.0-linux-x86_64");
            fs::write(&metadata, hash).unwrap();
            assert_eq!(
                unpinned(home, &[], u64::MAX).expect("read"),
                Vec::new(),
                "{hash:?}"
            );
        }
    }

    #[test]
    fn a_binary_with_two_old_names_is_offered_once_with_both() {
        let scratch = dx_test_scratch::tempdir("dx-worktree-bazelisk-");
        let home = scratch.path();
        let dir = install(home, "bazelbuild", "bazel-7.0.0-linux-x86_64", "aa", 0);
        assert_eq!(
            install(home, "devhusdk", "bazel-7.0.0-linux-x86_64", "aa", 0),
            dir
        );
        let found = unpinned(home, &[], 100 * DAY).expect("read");
        let offered: Vec<(&Path, usize)> = found
            .iter()
            .map(|binary| (binary.dir.as_path(), binary.metadata.len()))
            .collect();
        assert_eq!(offered, [(dir.as_path(), 2)]);
    }

    #[test]
    fn the_newest_installed_label_a_floating_pin_accepts_is_kept() {
        let labels = ["8.9.0", "8.10.0", "8.11.0rc1", "9.1.0", "80.1.0"].map(str::to_owned);
        let pins = ["8.x", "9.4.0-dx14", "7.x"].map(|value| pin(value).unwrap());
        assert_eq!(pinned_labels(&pins, &labels), ["8.10.0", "9.4.0-dx14"]);
    }

    #[test]
    fn unpinned_lists_old_versions_no_pin_names() {
        let scratch = dx_test_scratch::tempdir("dx-worktree-bazelisk-");
        let home = scratch.path();
        let now = 100 * DAY;
        let kept = install(home, "devhusdk", "bazel-9.4.0-dx14-linux-x86_64", "aa", 0);
        let older = install(home, "devhusdk", "bazel-9.4.0-dx1-linux-x86_64", "bb", 0);
        let other_fork = install(home, "bazelbuild", "bazel-9.4.0-dx14-linux-x86_64", "cc", 0);
        let prefix = install(
            home,
            "devhusdk",
            "bazel-9.4.0-dx14-rc1-linux-x86_64",
            "dd",
            0,
        );
        let fresh = install(
            home,
            "bazelbuild",
            "bazel-8.0.0-linux-x86_64",
            "ee",
            now - 60,
        );
        let _unused1 = install(home, "bazelbuild", "bazel-7.0.0-linux-x86_64", "aa", 0);
        let pins = vec![pin("devhusdk/9.4.0-dx14").unwrap()];
        let found = unpinned(home, &pins, now).expect("read");
        let dirs: Vec<PathBuf> = found.iter().map(|binary| binary.dir.clone()).collect();
        let mut want = vec![older, other_fork, prefix];
        want.sort();
        assert_eq!(dirs, want);
        assert!(
            !dirs.contains(&kept),
            "a pinned binary stays, with every name for it"
        );
        assert!(
            !dirs.contains(&fresh),
            "a binary fetched in the last day stays"
        );
        assert_eq!(
            found[0].metadata,
            vec![(
                home.join("downloads/metadata/devhusdk/bazel-9.4.0-dx1-linux-x86_64"),
                0
            )]
        );
    }
}
