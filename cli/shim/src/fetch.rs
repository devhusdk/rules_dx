//! Downloads, verifies and caches the pinned `dx` binary.

use core::fmt::Display;
use std::fs;
#[cfg(unix)]
use std::fs::Permissions;
use std::io;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::protocol::LaunchError;
use dx_atomic_fs::StagedFile;
use dx_error::stdio;
use dx_http::{Client, Error as HttpError, Settings};
#[cfg(unix)]
use dx_os_sys::signals;

const MAX_BINARY_BYTES: u64 = 512 * 1024 * 1024;
const MAX_SIDECAR_BYTES: u64 = 4 * 1024;

const NEXT_STEP: &str = "; check network and proxy settings, see https://github.com/devhusdk/rules_dx/blob/main/docs/proxy-and-ca.md";

#[cfg(windows)]
static INTERRUPT_PATH: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Where the expected sha256 of a download comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChecksumSource {
    /// A hash pinned in `.dx/pins`.
    Pinned(String),
    /// The `.sha256` file published next to the release asset.
    Sidecar,
}

/// One download of a release asset.
#[derive(Debug)]
pub struct Request<'req> {
    asset: &'req str,
    checksum: &'req ChecksumSource,
    dest: &'req Path,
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
    /// Describes the download of `asset` at `url` into `dest`.
    #[inline]
    #[must_use]
    pub const fn new(
        version: &'req str,
        asset: &'req str,
        url: &'req str,
        dest: &'req Path,
        checksum: &'req ChecksumSource,
    ) -> Self {
        Self {
            asset,
            checksum,
            dest,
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
        std::process::exit(match event {
            CtrlEvent::C => 130,
            CtrlEvent::Break | CtrlEvent::Close | CtrlEvent::Logoff | CtrlEvent::Shutdown => 143,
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

/// Returns `dest` once it holds a verified binary, downloading it when needed.
///
/// # Errors
///
/// Fails when the download, the checksum or the cache write fails.
#[inline]
pub fn ensure(request: &Request<'_>) -> Result<PathBuf, LaunchError> {
    if cached(request.dest, Some(request.checksum)) {
        return Ok(request.dest.to_path_buf());
    }
    install(request)
}

/// Whether `dest` already holds the binary the checksum names.
#[inline]
#[must_use]
pub fn cached(dest: &Path, checksum: Option<&ChecksumSource>) -> bool {
    if !dest.is_file() {
        return false;
    }
    let Some(ChecksumSource::Pinned(hash)) = checksum else {
        return true;
    };
    let Some(want) = parse_hash(hash) else {
        return false;
    };
    if let Ok(stamped) = fs::read_to_string(stamp_path(dest)) {
        return dx_digest::verify(&want, stamped.trim());
    }
    if file_matches(dest, &want) {
        write_stamp(dest, &want);
        return true;
    }
    false
}

/// The sidecar file that records the verified hash of `dest`.
#[inline]
#[must_use]
pub fn stamp_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(".sha256");
    PathBuf::from(name)
}

/// Downloads the asset, verifies its sha256 and moves it into place.
///
/// # Errors
///
/// Fails when the cache is not writable, the download fails or the hash differs.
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
    let want = match request.checksum {
        &ChecksumSource::Sidecar => sidecar(&client, request)?,
        ChecksumSource::Pinned(hash) => parse_hash(hash).ok_or_else(|| {
            LaunchError::failure(format!("bad pinned sha256 for {}: '{hash}'", request.url))
        })?,
    };
    dx_atomic_fs::remove_stale_staging(dest);
    let mut part = PartFile::create(dest).map_err(|error| not_writable(&error))?;
    let got = download(&client, request, &mut part)?;
    if !dx_digest::verify(&want, &got) {
        return Err(LaunchError::failure(mismatch_message(
            request.url,
            &want,
            &got,
        )));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        part.staged
            .file_mut()
            .set_permissions(Permissions::from_mode(0o755))
            .map_err(|error| not_writable(&error))?;
    }
    remove_stamp(dest).map_err(|error| not_writable(&error))?;
    part.persist(dest, &want)
        .map_err(|error| not_writable(&error))?;
    write_stamp(dest, &want);
    Ok(dest.to_path_buf())
}

/// The lowercase sha256 in `text`, when it is one.
#[inline]
#[must_use]
pub fn parse_hash(text: &str) -> Option<String> {
    dx_digest::is_hex_any_case(text, dx_digest::DIGEST_LEN).then(|| text.to_ascii_lowercase())
}

fn mismatch_message(url: &str, want: &str, got: &str) -> String {
    format!(
        "sha256 mismatch for {url}: want '{want}', got {got}; refusing to run it; retry, and if it repeats a proxy may be rewriting downloads{NEXT_STEP}"
    )
}

fn http_status_message(code: u16, url: &str) -> String {
    format!("download failed (HTTP {code}): {url}{NEXT_STEP}")
}

fn download_failed_message(url: &str, error: &dyn Display) -> String {
    format!("download failed: {url}: {error}{NEXT_STEP}")
}

fn file_matches(path: &Path, want: &str) -> bool {
    dx_digest::sha256_file_hex(path).is_ok_and(|got| dx_digest::verify(want, &got))
}

fn write_stamp(dest: &Path, sha256: &str) {
    let stamp = stamp_path(dest);
    if let Err(err) = dx_atomic_fs::write_atomic(&stamp, format!("{sha256}\n").as_bytes()) {
        stdio::eprint_line(format_args!(
            "dx: warning: cannot write {}: {err}",
            stamp.display()
        ));
    }
}

fn remove_stamp(dest: &Path) -> io::Result<()> {
    match fs::remove_file(stamp_path(dest)) {
        Err(err) if err.kind() != ErrorKind::NotFound => Err(err),
        Ok(()) | Err(_) => Ok(()),
    }
}

fn client(url: &str) -> Result<Client, LaunchError> {
    Client::new(Settings {
        https_only: url.starts_with("https://"),
        user_agent: "rules_dx".to_owned(),
        ..Settings::default()
    })
    .map_err(|error| LaunchError::failure(format!("{error}{NEXT_STEP}")))
}

fn fetch_message(request: &Request<'_>, error: HttpError) -> String {
    match error {
        HttpError::Status { code: 404, url } => format!(
            "dx {} has no release asset {} (HTTP 404): {url}",
            request.version, request.asset
        ),
        HttpError::Status { code, url } => http_status_message(code, &url),
        HttpError::Transport { url, message } => download_failed_message(&url, &message),
        HttpError::TooLarge { url, limit } => {
            download_failed_message(&url, &format!("larger than {limit} bytes"))
        }
        HttpError::Write { message, url: _ } | HttpError::Blocked(message) => message,
        HttpError::Config(message) => format!("{message}{NEXT_STEP}"),
    }
}

fn download(
    client: &Client,
    request: &Request<'_>,
    part: &mut PartFile,
) -> Result<String, LaunchError> {
    let path = part.staged.path().to_path_buf();
    client
        .download_into(request.url, &[], part.staged.file_mut(), MAX_BINARY_BYTES)
        .map_err(|error| match error {
            HttpError::Write { message, url: _ } => {
                format!("cannot write {}: {message}", path.display())
            }
            other @ (HttpError::Config(_)
            | HttpError::Blocked(_)
            | HttpError::Status { url: _, code: _ }
            | HttpError::Transport { url: _, message: _ }
            | HttpError::TooLarge { url: _, limit: _ }) => fetch_message(request, other),
        })
        .map_err(LaunchError::failure)
}

fn sidecar(client: &Client, request: &Request<'_>) -> Result<String, LaunchError> {
    let url = format!("{}.sha256", request.url);
    let text = client
        .text(&url, &[], MAX_SIDECAR_BYTES)
        .map_err(|error| LaunchError::failure(fetch_message(request, error)))?;
    let first = text.split_whitespace().next().unwrap_or("");
    parse_hash(first).ok_or_else(|| LaunchError::failure(format!("{url} holds no sha256")))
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

#[cfg(not(any(unix, windows)))]
const fn watch_interrupt(_path: &Path) {}

#[cfg(not(any(unix, windows)))]
const fn clear_interrupt() {}

#[cfg(test)]
mod tests {
    use super::{download_failed_message, http_status_message, mismatch_message};

    const DOC: &str = "see https://github.com/devhusdk/rules_dx/blob/main/docs/proxy-and-ca.md";

    #[test]
    fn mismatch_points_at_retry_and_proxies() {
        assert_eq!(
            mismatch_message("https://h/dx", "aa", "bb"),
            format!(
                "sha256 mismatch for https://h/dx: want 'aa', got bb; refusing to run it; retry, and if it repeats a proxy may be rewriting downloads; check network and proxy settings, {DOC}"
            )
        );
    }

    #[test]
    fn http_status_points_at_proxy_docs() {
        assert_eq!(
            http_status_message(503, "https://h/dx"),
            format!(
                "download failed (HTTP 503): https://h/dx; check network and proxy settings, {DOC}"
            )
        );
    }

    #[test]
    fn transport_failure_points_at_proxy_docs() {
        assert_eq!(
            download_failed_message("https://h/dx", &"reset"),
            format!(
                "download failed: https://h/dx: reset; check network and proxy settings, {DOC}"
            )
        );
    }
}
