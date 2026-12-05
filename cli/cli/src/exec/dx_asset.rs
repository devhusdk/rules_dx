use std::io::{self, Write};
use std::path::{Path, PathBuf};

use dx_output::{NoticeEvent, OutputMode, notice_event};
use dx_shim::protocol;

use dx_exec_core::common::emit_built;
use dx_exec_core::notice_codes::{CODE_DX_CACHED, CODE_DX_NOT_CACHED};
use std::env;
use std::fs;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Cached {
    Mismatch { version: String, asset: String },
    NoCacheDir { home: &'static str },
    NotPinned { asset: String },
    Placed { version: String, path: PathBuf },
    Present { version: String, path: PathBuf },
    Unsupported { os: String, arch: String },
}

pub(crate) struct Host<'a> {
    pub arch: &'a str,
    pub env_get: protocol::EnvGet<'a>,
    pub exe: &'a Path,
    pub os: &'a str,
    pub workspace: &'a Path,
}

fn read_optional(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn annotate(path: &Path, error: &io::Error) -> String {
    format!("{}: {error}", path.display())
}

pub(crate) fn ensure(host: &Host<'_>) -> Result<Cached, String> {
    let module = host.workspace.join("MODULE.bazel");
    let version = read_optional(&module)
        .map_err(|error| annotate(&module, &error))?
        .and_then(|text| protocol::module_version(&text));
    let Some(platform) = protocol::platform(host.os, host.arch) else {
        return Ok(Cached::Unsupported {
            os: host.os.to_owned(),
            arch: host.arch.to_owned(),
        });
    };
    let asset = protocol::asset_name(platform);
    let Some(version_2) = version else {
        return Ok(Cached::NotPinned { asset });
    };
    let windows = platform.os == "windows";
    let Some(root) = protocol::cache_root(host.env_get, windows).map_err(|error| error.message)?
    else {
        return Ok(Cached::NoCacheDir {
            home: if windows { "USERPROFILE" } else { "HOME" },
        });
    };
    let path = protocol::bin_path(&root, &version_2, platform);
    if path.is_file() {
        return Ok(Cached::Present {
            version: version_2,
            path,
        });
    }
    let pins_file = host.workspace.join(protocol::VERSION_FILE);
    let pin = read_optional(&pins_file)
        .map_err(|error| annotate(&pins_file, &error))?
        .and_then(|text| protocol::pinned_hash(&text, &version_2, &asset));
    let Some(pin_2) = pin else {
        return Ok(Cached::NotPinned { asset });
    };
    let running =
        dx_digest::sha256_file_hex(host.exe).map_err(|error| annotate(host.exe, &error))?;
    if !running.eq_ignore_ascii_case(&pin_2) {
        return Ok(Cached::Mismatch {
            version: version_2,
            asset,
        });
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|error| annotate(dir, &error))?;
    }
    dx_atomic_fs::copy_atomic(host.exe, &path).map_err(|error| annotate(&path, &error))?;
    let copied = dx_digest::sha256_file_hex(&path).map_err(|error| annotate(&path, &error))?;
    if !copied.eq_ignore_ascii_case(&pin_2) {
        dx_atomic_fs::discard_file(&path);
        return Err(format!(
            "{}: the copy does not match the pin in {}",
            path.display(),
            protocol::VERSION_FILE
        ));
    }
    Ok(Cached::Placed {
        version: version_2,
        path,
    })
}

pub(crate) fn notice(cached: &Cached) -> NoticeEvent {
    match cached {
        Cached::NotPinned { asset } => NoticeEvent::info(
            CODE_DX_NOT_CACHED,
            format!(
                "no prebuilt dx ({asset}) is pinned in MODULE.bazel and {}; tools/dx runs dx through Bazel",
                protocol::VERSION_FILE
            ),
        ),
        Cached::Unsupported { os, arch } => NoticeEvent::info(
            CODE_DX_NOT_CACHED,
            format!("no prebuilt dx for {os} {arch}; tools/dx runs dx through Bazel"),
        ),
        Cached::NoCacheDir { home } => NoticeEvent::warning(
            CODE_DX_NOT_CACHED,
            format!("did not cache dx: {home} is not set; set DX_CACHE_DIR"),
        ),
        Cached::Present { version, path } => NoticeEvent::info(
            CODE_DX_CACHED,
            format!("dx {version} is already cached at {}", path.display()),
        ),
        Cached::Placed { version, path } => NoticeEvent::info(
            CODE_DX_CACHED,
            format!("cached dx {version} at {}", path.display()),
        ),
        Cached::Mismatch { version, asset } => NoticeEvent::warning(
            CODE_DX_NOT_CACHED,
            format!(
                "did not cache dx {version}: the running dx is not the {asset} pinned in {}; next: run tools/dx while online so it downloads the pinned dx",
                protocol::VERSION_FILE
            ),
        ),
    }
}

pub(crate) fn cache_running_dx(
    workspace: &Path,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<bool, i32> {
    let (os, arch) = protocol::host_platform();
    let cached = env::current_exe()
        .map_err(|error| format!("locating the running dx: {error}"))
        .and_then(|exe| {
            ensure(&Host {
                workspace,
                env_get: &|name| env::var_os(name),
                os,
                arch,
                exe: &exe,
            })
        });
    report(&cached, output, out, err)
}

fn report(
    cached: &Result<Cached, String>,
    output: OutputMode,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<bool, i32> {
    let notice = match cached {
        Ok(cached_inner) => notice(cached_inner),
        Err(message) => {
            NoticeEvent::warning(CODE_DX_NOT_CACHED, format!("could not cache dx: {message}"))
        }
    };
    if notice.severity == "info" {
        dx_output::write_stderr(err, format_args!("dx: {}\n", notice.message));
    } else {
        dx_output::write_stderr(
            err,
            format_args!("dx: warning: {}: {}\n", notice.code, notice.message),
        );
    }
    if output == OutputMode::Json {
        emit_built(out, notice_event(&notice))?;
    }
    Ok(cached.is_ok())
}

#[cfg(test)]
#[path = "dx_asset_tests.rs"]
mod tests;
