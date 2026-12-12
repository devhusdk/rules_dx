use crate::constants::{
    AMBIENT_MARKER, HOME_MARKER, MACOS_DENIED_MARKER, MISS_MARKER, NETWORK_MARKER,
    SDK_DIR_PREFIXES, SDK_DIRS, TOOL_DIRS, WINDOWS_DENIED_MARKER, WINDOWS_PASSTHROUGH,
};
use crate::probes::covers;
use dx_path::host::Os;
use std::env;
use std::fs;
use std::path;
use std::path::Path;
use std::path::PathBuf;

#[inline]
pub fn tool_dirs(os: Os) -> Vec<PathBuf> {
    match os {
        Os::Windows => windows_host_dirs(),
        _ => TOOL_DIRS.iter().map(PathBuf::from).collect(),
    }
}

#[inline]
pub fn sdk_candidates(os: Os) -> Vec<PathBuf> {
    if os == Os::Windows {
        return windows_host_dirs();
    }
    let mut dirs: Vec<PathBuf> = SDK_DIRS.iter().map(PathBuf::from).collect();
    for dir_prefix in SDK_DIR_PREFIXES {
        let (parent, prefix) = (&dir_prefix.0, &dir_prefix.1);
        let Ok(entries) = fs::read_dir(parent) else {
            continue;
        };
        let mut found: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
            .map(|entry| entry.path())
            .collect();
        found.sort();
        dirs.extend(found);
    }
    dirs
}

#[must_use]
#[inline]
pub fn action_path(
    os: Os,
    system_root: Option<&str>,
    shim_dir: Option<&Path>,
    applets: &Path,
) -> String {
    if os != Os::Windows {
        return applets.display().to_string();
    }
    let root = system_root.unwrap_or(r"C:\Windows");
    let mut dirs = vec![
        format!(r"{root}\System32"),
        root.to_owned(),
        format!(r"{root}\System32\WindowsPowerShell\v1.0"),
    ];
    dirs.extend(shim_dir.map(|dir| dir.to_string_lossy().into_owned()));
    dirs.join(";")
}

pub(crate) fn real_home(
    os: Os,
    userprofile: Option<PathBuf>,
    passwd: Option<PathBuf>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    match os {
        Os::Windows => userprofile,
        _ => passwd.or(home),
    }
}

pub(crate) fn ambient_is_masked(
    os: Os,
    tools: &[PathBuf],
    sdk_dirs: &[PathBuf],
    path: &Path,
) -> bool {
    tools.iter().any(|tool| tool == path)
        || (os == Os::Windows && sdk_dirs.iter().any(|dir| covers(dir, path)))
}

pub(crate) fn ambient_shim_path(os: Os, shim_dir: &Path, ambient: &str) -> Option<PathBuf> {
    (os == Os::Windows).then(|| shim_dir.join(format!("{ambient}.cmd")))
}

pub(crate) fn applets_dir(
    os: Os,
    coreutils: impl FnOnce() -> Vec<PathBuf>,
) -> Result<PathBuf, String> {
    if os == Os::Windows {
        return Ok(PathBuf::new());
    }
    let files = coreutils();
    let dir = files
        .first()
        .and_then(|file| file.parent())
        .ok_or("DX_COREUTILS is empty")?;
    path::absolute(dir).map_err(|error| format!("applet directory: {error}"))
}

pub(crate) fn host_bash(
    os: Os,
    bazel_sh: Option<&Path>,
    system_drive: &str,
    program_files: Option<&str>,
    system_root: &str,
) -> Result<Option<PathBuf>, String> {
    if os != Os::Windows {
        return Ok(None);
    }
    let program_files =
        program_files.map_or_else(|| format!(r"{system_drive}\Program Files"), str::to_owned);
    let candidates = [
        PathBuf::from(format!(r"{system_drive}\msys64\usr\bin\bash.exe")),
        PathBuf::from(format!(r"{program_files}\Git\usr\bin\bash.exe")),
    ];
    windows_bash(bazel_sh, system_root, &candidates)
        .map(Some)
        .ok_or_else(|| "no MSYS bash: set BAZEL_SH".to_owned())
}

#[inline]
pub fn windows_bash(
    bazel_sh: Option<&Path>,
    system_root: &str,
    candidates: &[PathBuf],
) -> Option<PathBuf> {
    let root = PathBuf::from(system_root.to_lowercase());
    bazel_sh
        .into_iter()
        .chain(candidates.iter().map(PathBuf::as_path))
        .filter(|path| !PathBuf::from(path.to_string_lossy().to_lowercase()).starts_with(&root))
        .find(|path| path.is_file())
        .map(Path::to_path_buf)
}

#[must_use]
#[inline]
pub fn windows_tool_dirs(
    program_files: Option<&Path>,
    local_app_data: Option<&Path>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut versioned_under = |parent: PathBuf, prefix: &str, sub: &str| {
        let Ok(entries) = fs::read_dir(&parent) else {
            return;
        };
        let mut found: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(prefix))
            .map(|entry| entry.path().join(sub))
            .collect();
        found.sort();
        dirs.extend(found);
    };
    if let Some(root) = program_files {
        versioned_under(root.to_path_buf(), "Python", "");
        versioned_under(root.join("Java"), "jdk", "bin");
        versioned_under(root.join("Eclipse Adoptium"), "jdk", "bin");
        versioned_under(root.to_path_buf(), "nodejs", "");
        versioned_under(root.to_path_buf(), "LLVM", "bin");
    }
    if let Some(local) = local_app_data {
        versioned_under(local.join("Programs").join("Python"), "Python", "");
    }
    dirs.into_iter()
        .filter_map(|dir| canonical(&dir))
        .filter(|dir| dir.is_dir())
        .collect()
}

#[must_use]
#[inline]
pub fn msvc_denies_apply(os: Os, msvc: bool) -> bool {
    os == Os::Windows && msvc
}

#[must_use]
#[inline]
pub fn windows_msvc_denies(
    program_files: Option<&Path>,
    program_files_x86: Option<&Path>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for (root, name) in [
        (program_files_x86, "Microsoft Visual Studio"),
        (program_files, "Microsoft Visual Studio"),
        (program_files_x86, "Windows Kits"),
        (program_files, "Windows Kits"),
        (program_files_x86, "Microsoft SDKs"),
    ] {
        if let Some(dir) = root.map(|base| base.join(name)).filter(|dir| dir.is_dir())
            && !dirs.contains(&dir)
        {
            dirs.push(dir);
        }
    }
    dirs
}

pub(crate) fn canonical(path: &Path) -> Option<PathBuf> {
    fs::canonicalize(path)
        .ok()
        .map(|real| dx_path::without_verbatim(&real))
}

pub(crate) fn windows_dir(
    name: &str,
    fallback: impl FnOnce() -> Option<PathBuf>,
) -> Option<PathBuf> {
    env::var_os(name).map(PathBuf::from).or_else(fallback)
}

pub(crate) fn windows_host_dirs() -> Vec<PathBuf> {
    let drive = env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
    let program_files = windows_dir("ProgramFiles", || {
        Some(PathBuf::from(format!(r"{drive}\Program Files")))
    });
    let local = windows_dir("LOCALAPPDATA", || {
        env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(r"AppData\Local"))
    });
    windows_tool_dirs(program_files.as_deref(), local.as_deref())
}

#[must_use]
#[inline]
pub const fn network_evidence(os: Os) -> &'static str {
    match os {
        Os::Macos => "sandbox-exec profile, loopback only",
        Os::Windows => "AppContainer without network capabilities",
        _ => "fresh network namespace with loopback only",
    }
}

#[must_use]
#[inline]
pub fn shell_flag(bash: Option<&Path>, os: Os) -> Option<String> {
    bash.filter(|_| os == Os::Windows)
        .map(|bash| format!("--shell_executable={}", bash.display()))
}

#[must_use]
#[inline]
pub fn markers(os: Os) -> (&'static str, &'static str, &'static str) {
    match os {
        Os::Macos => (MACOS_DENIED_MARKER, MACOS_DENIED_MARKER, HOME_MARKER),
        Os::Windows => (AMBIENT_MARKER, WINDOWS_DENIED_MARKER, HOME_MARKER),
        _ => (AMBIENT_MARKER, NETWORK_MARKER, HOME_MARKER),
    }
}

#[must_use]
#[inline]
pub fn windows_passthrough(vs_denied: bool) -> Vec<&'static str> {
    WINDOWS_PASSTHROUGH
        .iter()
        .copied()
        .filter(|key| !(vs_denied && key.starts_with("BAZEL_VC")))
        .collect()
}

#[must_use]
#[inline]
pub fn miss_marker(os: Os) -> &'static str {
    match os {
        Os::Macos => MACOS_DENIED_MARKER,
        _ => MISS_MARKER,
    }
}
