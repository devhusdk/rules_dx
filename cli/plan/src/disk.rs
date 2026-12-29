use dx_path::host::Os;
use dx_worktree::disk::is_full;
use dx_worktree::ops;
use std::env;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

pub const BAZEL_LOCAL_ENVIRONMENT_EXIT: i32 = 36;

pub(crate) const WARN_BELOW_BYTES: u64 = 20u64 << 30u32;

fn configured_temp_dir() -> Option<PathBuf> {
    temp_dir_for(Os::host(), env::var_os("TMPDIR"))
}

fn temp_dir_for(os: Os, tmpdir: Option<OsString>) -> Option<PathBuf> {
    match os {
        Os::Windows => Some(env::temp_dir()),
        _ => tmpdir.filter(|value| !value.is_empty()).map(PathBuf::from),
    }
}

#[must_use]
#[inline]
pub fn disk_paths(workspace: &Path, argv: &[String]) -> Vec<PathBuf> {
    disk_paths_with(workspace, argv, configured_temp_dir())
}

fn disk_paths_with(workspace: &Path, argv: &[String], temp: Option<PathBuf>) -> Vec<PathBuf> {
    let mut paths = vec![workspace.to_path_buf()];
    let mut words = argv.iter();
    while let Some(arg) = words.next() {
        for flag in ["--output_base", "--output_user_root"] {
            let raw = match arg.strip_prefix(flag) {
                Some("") => words.next().map(String::as_str),
                Some(rest) => rest.strip_prefix('='),
                None => None,
            };
            if let Some(found) = raw.filter(|candidate| !candidate.is_empty()) {
                paths.push(PathBuf::from(found));
            }
        }
    }
    if let Some(home) = dx_process::home_dir() {
        paths.push(home);
    }
    paths.extend(temp);
    let mut seen: Vec<OsString> = Vec::new();
    paths.retain(|path| {
        let key = match path.components().next() {
            Some(Component::Prefix(prefix)) => prefix.as_os_str().to_ascii_uppercase(),
            _ => path.as_os_str().to_owned(),
        };
        if seen.contains(&key) {
            return false;
        }
        seen.push(key);
        true
    });
    paths
}

#[must_use]
#[inline]
pub fn full_message(code: Option<i32>, path: &Path, free: u64) -> String {
    let ended = code.map_or_else(
        || "A signal stopped Bazel".to_owned(),
        |code| format!("Bazel exited {code}"),
    );
    format!(
        "{ended} with {} free at {}; the disk is full",
        ops::size(free),
        path.display()
    )
}

#[must_use]
#[inline]
pub fn low(
    probe: &dyn Fn(&Path) -> Option<u64>,
    workspace: &Path,
    argv: &[String],
    below: u64,
) -> Option<(PathBuf, u64)> {
    tightest(probe, workspace, argv).filter(|&(_, free)| free < below)
}

#[must_use]
#[inline]
pub fn low_message(path: &Path, free: u64) -> String {
    format!(
        "{} free at {}; free disk space with `dx clean --disk --apply`",
        ops::size(free),
        path.display()
    )
}

#[must_use]
#[inline]
pub fn floor_message(path: &Path, free: u64, option: &str) -> String {
    format!(
        "{} free at {}, below {option}, so Bazel deletes cached downloads and repositories; free disk space with `dx clean --disk --apply`",
        ops::size(free),
        path.display()
    )
}

#[must_use]
#[inline]
pub fn shortage(
    probe: &dyn Fn(&Path) -> Option<u64>,
    workspace: &Path,
    argv: &[String],
) -> Option<(PathBuf, u64)> {
    tightest(probe, workspace, argv).filter(|&(_, free)| is_full(free))
}

#[must_use]
#[inline]
pub fn tightest(
    probe: &dyn Fn(&Path) -> Option<u64>,
    workspace: &Path,
    argv: &[String],
) -> Option<(PathBuf, u64)> {
    disk_paths(workspace, argv)
        .into_iter()
        .filter_map(|path| probe(&path).map(|free| (path, free)))
        .min_by_key(|&(_, free)| free)
}

#[must_use]
#[inline]
pub fn warn_below(configured: Option<&str>) -> u64 {
    configured
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(WARN_BELOW_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_unconfigured_tmp_does_not_trigger_the_low_disk_warning() {
        let argv = ["--output_base=/ob".to_owned()];
        let probe = |path: &Path| {
            Some(if path == Path::new("/tmp") {
                3u64 << 30u32
            } else {
                100u64 << 30u32
            })
        };
        for (temp, low_expected) in [(None, false), (Some("/tmp"), true)] {
            let paths = disk_paths_with(Path::new("/ws"), &argv, temp.map(PathBuf::from));
            let tightest = paths
                .iter()
                .filter_map(|path| probe(path))
                .min()
                .expect("probe");
            assert_eq!(tightest < WARN_BELOW_BYTES, low_expected, "{temp:?}");
        }
    }

    #[test]
    fn disk_paths_cover_the_workspace_and_output_roots() {
        let paths = disk_paths(
            Path::new("/ws"),
            &[
                "--output_user_root=/root".to_owned(),
                "--output_base=/ob".to_owned(),
                "build".to_owned(),
            ],
        );
        assert_eq!(paths[0], PathBuf::from("/ws"));
        assert!(paths.contains(&PathBuf::from("/root")), "{paths:?}");
        assert!(paths.contains(&PathBuf::from("/ob")), "{paths:?}");
    }

    #[cfg(windows)]
    #[test]
    fn disk_paths_probe_one_windows_drive_once() {
        let paths = disk_paths(Path::new("C:\\ws"), &["--output_base=c:\\ob".to_owned()]);
        let on_c = paths
            .iter()
            .filter(|path| {
                path.to_string_lossy()
                    .to_ascii_uppercase()
                    .starts_with("C:")
            })
            .count();
        assert_eq!(on_c, 1, "{paths:?}");
    }

    #[test]
    fn disk_paths_probe_temp_only_when_configured() {
        let argv = ["--output_base=/ob".to_owned()];
        let cases = [
            (None, false),
            (Some("/small-tmpfs"), true),
            (Some("/ob"), false),
        ];
        for (temp, probed) in cases {
            let paths = disk_paths_with(Path::new("/ws"), &argv, temp.map(PathBuf::from));
            assert_eq!(
                paths.contains(&PathBuf::from("/small-tmpfs")),
                probed,
                "{temp:?} {paths:?}"
            );
            assert_eq!(
                paths
                    .iter()
                    .filter(|path| **path == Path::new("/ob"))
                    .count(),
                1,
                "{temp:?} {paths:?}"
            );
        }
    }

    #[test]
    fn disk_paths_read_a_separate_value_and_skip_an_empty_one() {
        let paths = disk_paths(
            Path::new("/ws"),
            &[
                "--output_base".to_owned(),
                "/ob".to_owned(),
                "--output_user_root=".to_owned(),
            ],
        );
        assert!(paths.contains(&PathBuf::from("/ob")), "{paths:?}");
        assert!(!paths.contains(&PathBuf::new()), "{paths:?}");
    }

    #[test]
    fn low_message_names_the_free_space_and_the_path() {
        let message = low_message(Path::new("/out"), 512u64 << 20u32);
        assert!(message.contains("free at /out;"), "{message}");
        assert!(message.ends_with("`dx clean --disk --apply`"), "{message}");
    }

    #[test]
    fn low_warns_under_the_floor_and_shortage_only_when_full() {
        let ws = Path::new("/ws");
        let free = |gib: u64| move |_: &Path| Some(gib << 30u32);
        assert!(low(&free(19), ws, &[], WARN_BELOW_BYTES).is_some());
        assert!(low(&free(21), ws, &[], WARN_BELOW_BYTES).is_none());
        assert!(low(&|_| None, ws, &[], WARN_BELOW_BYTES).is_none());
        assert!(low(&free(21), ws, &[], 22u64 << 30u32).is_some());
        assert!(low(&free(19), ws, &[], 0).is_none());
        assert!(shortage(&free(19), ws, &[]).is_none());
    }

    #[test]
    fn the_floor_is_the_configured_byte_count_or_the_default() {
        assert_eq!(warn_below(Some("0")), 0);
        assert_eq!(warn_below(Some(" 123 ")), 123);
        assert_eq!(warn_below(None), WARN_BELOW_BYTES);
        assert_eq!(warn_below(Some("lots")), WARN_BELOW_BYTES);
    }

    #[test]
    fn windows_uses_the_system_temp_dir_and_others_use_a_non_empty_tmpdir() {
        let tmpdir = || Some(OsString::from("/t"));
        assert_eq!(temp_dir_for(Os::Windows, tmpdir()), Some(env::temp_dir()));
        assert_eq!(temp_dir_for(Os::Linux, tmpdir()), Some(PathBuf::from("/t")));
        assert_eq!(temp_dir_for(Os::Macos, tmpdir()), Some(PathBuf::from("/t")));
        assert_eq!(temp_dir_for(Os::Linux, Some(OsString::new())), None);
        assert_eq!(temp_dir_for(Os::Macos, None), None);
    }
}
