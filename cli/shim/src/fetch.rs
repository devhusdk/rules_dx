use core::fmt::Display;
use std::fs::{self, File};
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};

use dx_error::code::ErrorCode;

use crate::protocol::{self, LaunchError};
use dx_archive::{EntryKind, Limits};
use dx_atomic_fs::StagedFile;
use dx_error::{docs_url, stdio};
use dx_http::{Client, Error as HttpError, Settings};
#[cfg(unix)]
use dx_os_sys::signals;
use dx_process_core::shell;
use dx_source_stamp::file_stamp;

const MAX_BINARY_BYTES: u64 = 512 * 1024 * 1024;

const NO_FALLBACK: &str = "; no other dx version runs instead";
const NEXT_STEP: &str = concat!(
    "; check network and proxy settings, see ",
    docs_url!("proxy-and-ca")
);

#[cfg(windows)]
static INTERRUPT_PATH: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

#[derive(Debug)]
pub struct Request<'req> {
    asset: &'req str,
    dest: &'req Path,
    sha256: &'req str,
    url: &'req str,
    version: &'req str,
}

#[cfg(windows)]
struct RemovePart;

struct Watch;

struct PartFile {
    staged: StagedFile,
    watch: Watch,
}

impl<'req> Request<'req> {
    #[inline]
    #[must_use]
    pub const fn new(
        version: &'req str,
        asset: &'req str,
        url: &'req str,
        dest: &'req Path,
        sha256: &'req str,
    ) -> Self {
        Self {
            asset,
            dest,
            sha256,
            url,
            version,
        }
    }
}

#[cfg(windows)]
impl dx_os_sys::console::CtrlHandler for RemovePart {
    fn handle(event: dx_os_sys::console::CtrlEvent) -> bool {
        use dx_os_sys::console::CtrlEvent;
        if let Some(path) = INTERRUPT_PATH.lock().ok().and_then(|slot| slot.clone()) {
            dx_atomic_fs::discard_file(path);
        }
        std::process::exit(if matches!(event, CtrlEvent::Interrupt) {
            130
        } else {
            143
        })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        clear_interrupt();
    }
}

impl PartFile {
    fn create(dest: &Path) -> io::Result<Self> {
        #[cfg(unix)]
        let _held = signals::hold_stop();
        let staged = StagedFile::create(dest)?;
        watch_interrupt(staged.path());
        Ok(Self {
            staged,
            watch: Watch,
        })
    }

    fn persist(self, dest: &Path, want: &str) -> io::Result<()> {
        let Self { staged, watch } = self;
        drop(watch);
        match staged.commit() {
            Ok(()) => Ok(()),
            Err(_) if file_matches(dest, want) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

#[inline]
pub fn cached(dest: &Path, want: &str) -> Result<bool, LaunchError> {
    let Some(stamp) = stamp(dest, want) else {
        return Ok(false);
    };
    if fs::read_to_string(stamp_path(dest)).is_ok_and(|seen| seen == stamp) {
        return Ok(true);
    }
    let got = dx_digest::sha256_file_hex(dest).map_err(|error| {
        LaunchError::failure(format!("cannot read {}: {error}", dest.display()))
    })?;
    if !dx_digest::verify(want, &got) {
        return Err(LaunchError::failure(changed_message(dest, want, &got)));
    }
    write_stamp(dest, &stamp);
    Ok(true)
}

#[inline]
#[must_use]
pub fn stamp_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(".sha256");
    PathBuf::from(name)
}

#[inline]
pub fn install(request: &Request<'_>) -> Result<PathBuf, LaunchError> {
    let dest = request.dest;
    let dir = dest
        .parent()
        .ok_or_else(|| LaunchError::failure(format!("bad cache path {}", dest.display())))?;
    let not_writable = |error: &dyn Display| {
        LaunchError::failure(format!(
            "cannot write the dx cache at {}: {error}; set DX_CACHE_DIR to a writable directory",
            dir.display()
        ))
    };
    fs::create_dir_all(dir).map_err(|error| not_writable(&error))?;
    let client = client(request.url)?;
    dx_atomic_fs::remove_stale_staging(dest);
    let mut part = PartFile::create(dest).map_err(|error| not_writable(&error))?;
    let archive = download(&client, request, part.staged.path())?;
    unpack(request, archive, part.staged.file_mut()).map_err(|error| {
        LaunchError::of(ErrorCode::FetchFailed, unpack_message(request.url, &error))
    })?;
    let got =
        dx_digest::sha256_file_hex(part.staged.path()).map_err(|error| not_writable(&error))?;
    if !dx_digest::verify(request.sha256, &got) {
        return Err(LaunchError::of(
            ErrorCode::FetchFailed,
            mismatch_message(request.url, request.sha256, &got),
        ));
    }
    dx_os_sys::fs::set_file_executable(part.staged.file_mut(), true)
        .map_err(|error| not_writable(&error))?;
    let _installing = lock_installs(dir).map_err(|error| not_writable(&error))?;
    part.persist(dest, request.sha256)
        .map_err(|error| not_writable(&error))?;
    if let Some(stamp) = stamp(dest, request.sha256) {
        write_stamp(dest, &stamp);
    }
    Ok(dest.to_path_buf())
}

fn lock_installs(dir: &Path) -> io::Result<File> {
    let mut name = dir.as_os_str().to_owned();
    name.push(".lock");
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(PathBuf::from(name))?;
    lock.lock()?;
    Ok(lock)
}

fn changed_message(path: &Path, want: &str, got: &str) -> String {
    let remove = if cfg!(windows) {
        format!("del \"{}\"", path.display())
    } else {
        format!("rm {}", shell::word(&path.to_string_lossy()))
    };
    format!(
        "refusing to run {}: want sha256 {want}, got {got}; delete it with `{remove}`, then run dx again to download it",
        path.display()
    )
}

fn mismatch_message(url: &str, want: &str, got: &str) -> String {
    format!(
        "refusing to run the download from {url}: want sha256 {want}, got {got}; run dx again, and if it repeats a proxy or mirror may be rewriting downloads{NEXT_STEP}"
    )
}

fn unpack_message(url: &str, error: &dyn Display) -> String {
    format!("cannot unpack the download from {url}: {error}; run dx again{NEXT_STEP}")
}

fn http_status_message(code: u16, version: &str, url: &str) -> String {
    format!("download failed for dx {version} (HTTP {code}): {url}{NO_FALLBACK}{NEXT_STEP}")
}

fn download_failed_message(version: &str, url: &str, error: &dyn Display) -> String {
    format!("download failed for dx {version}: {url}: {error}{NO_FALLBACK}{NEXT_STEP}")
}

fn file_matches(path: &Path, want: &str) -> bool {
    dx_digest::sha256_file_hex(path).is_ok_and(|got| dx_digest::verify(want, &got))
}

fn stamp(dest: &Path, sha256: &str) -> Option<String> {
    let meta = fs::metadata(dest).ok().filter(fs::Metadata::is_file)?;
    Some(format!("{sha256} {}\n", file_stamp(dest, &meta).0))
}

fn write_stamp(dest: &Path, stamp: &str) {
    let path = stamp_path(dest);
    if let Err(err) = dx_atomic_fs::write_dx_file(&path, stamp.as_bytes()) {
        stdio::eprint_line(format_args!(
            "dx: warning: cannot write {}: {err}",
            path.display()
        ));
    }
}

fn client(url: &str) -> Result<Client, LaunchError> {
    Client::new(Settings {
        https_only: url.starts_with("https://"),
        user_agent: "rules_dx".to_owned(),
        ..Settings::default()
    })
    .map_err(|error| LaunchError::of(ErrorCode::FetchFailed, format!("{error}{NEXT_STEP}")))
}

fn fetch_message(request: &Request<'_>, staged: &Path, error: HttpError) -> String {
    match error {
        HttpError::Status { code: 404, url } => format!(
            "dx {} has no release asset {} (HTTP 404): {url}",
            request.version, request.asset
        ),
        HttpError::Status { code, url } => http_status_message(code, request.version, &url),
        HttpError::Transport { url, message } => {
            download_failed_message(request.version, &url, &message)
        }
        HttpError::TooLarge { url, limit } => {
            download_failed_message(request.version, &url, &format!("larger than {limit} bytes"))
        }
        HttpError::Write { message, url: _url } => {
            format!("cannot write {}: {message}", staged.display())
        }
        HttpError::Blocked(message) => message,
        error @ HttpError::Tried(_) => format!("{error}{NEXT_STEP}"),
        HttpError::Config(message) => format!("{message}{NEXT_STEP}"),
    }
}

fn download(client: &Client, request: &Request<'_>, staged: &Path) -> Result<Vec<u8>, LaunchError> {
    client
        .bytes(request.url, &[], MAX_BINARY_BYTES)
        .map_err(|error| fetch_message(request, staged, error))
        .map_err(|message| LaunchError::of(ErrorCode::FetchFailed, message))
}

fn unpack(request: &Request<'_>, archive: Vec<u8>, sink: &mut File) -> io::Result<()> {
    let member = protocol::archive_member(request.asset);
    let mut found = false;
    dx_archive::visit(
        Cursor::new(archive),
        protocol::archive_format(request.asset),
        Limits::default(),
        |name, kind, body| {
            if kind == EntryKind::File && name == member {
                found = true;
                let _bytes = io::copy(body, sink)?;
            }
            Ok(())
        },
    )?;
    if found {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("no file {member} in the archive"),
        ))
    }
}

#[cfg(unix)]
fn watch_interrupt(path: &Path) {
    if let Err(err) = signals::unlink_on_stop(path) {
        stdio::eprint_line(format_args!(
            "dx: warning: cannot install the interrupt handler: {err}"
        ));
    }
}

#[cfg(unix)]
fn clear_interrupt() {
    signals::keep_on_stop();
}

#[cfg(windows)]
fn watch_interrupt(path: &Path) {
    use std::sync::Once;

    static INSTALL: Once = Once::new();
    if let Ok(mut current) = INTERRUPT_PATH.lock() {
        *current = Some(path.to_path_buf());
    }
    INSTALL.call_once(|| {
        if let Err(err) = dx_os_sys::console::add_handler::<RemovePart>() {
            stdio::eprint_line(format_args!(
                "dx: warning: cannot install the Ctrl-C handler: {err}"
            ));
        }
    });
}

#[cfg(windows)]
fn clear_interrupt() {
    if let Ok(mut current) = INTERRUPT_PATH.lock() {
        *current = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{changed_message, download_failed_message, http_status_message, mismatch_message};
    use std::path::Path;

    const DOC: &str = "see https://devhusdk.github.io/rules_dx/docs/proxy-and-ca.html";

    #[test]
    fn a_changed_binary_names_the_command_that_deletes_it() {
        let remove = if cfg!(windows) {
            "del \"/a b/dx\""
        } else {
            "rm '/a b/dx'"
        };
        assert_eq!(
            changed_message(Path::new("/a b/dx"), "aa", "bb"),
            format!(
                "refusing to run /a b/dx: want sha256 aa, got bb; delete it with `{remove}`, then run dx again to download it"
            )
        );
    }

    #[test]
    fn mismatch_points_at_retry_and_proxies() {
        assert_eq!(
            mismatch_message("https://h/dx", "aa", "bb"),
            format!(
                "refusing to run the download from https://h/dx: want sha256 aa, got bb; run dx again, and if it repeats a proxy or mirror may be rewriting downloads; check network and proxy settings, {DOC}"
            )
        );
    }

    #[test]
    fn http_status_points_at_proxy_docs() {
        assert_eq!(
            http_status_message(503, "1.2.3", "https://h/dx"),
            format!(
                "download failed for dx 1.2.3 (HTTP 503): https://h/dx; no other dx version runs instead; check network and proxy settings, {DOC}"
            )
        );
    }

    #[test]
    fn transport_failure_points_at_proxy_docs() {
        assert_eq!(
            download_failed_message("1.2.3", "https://h/dx", &"reset"),
            format!(
                "download failed for dx 1.2.3: https://h/dx: reset; no other dx version runs instead; check network and proxy settings, {DOC}"
            )
        );
    }
}
