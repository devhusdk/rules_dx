use super::scan::{MAX_FILE_BYTES, MAX_FILES};
use alloc::fmt;
use core::error;
use dx_atomic_fs::path_io::PathIoError;
use std::io::Error;
use std::path::PathBuf;

#[derive(Debug)]
pub(crate) enum PagesError {
    AccountMismatch,
    BadId,
    BadUrl,
    BrokenSymlink {
        rel: String,
        source: Error,
    },
    Executable {
        rel: String,
        what: &'static str,
    },
    Identity(String),
    List(PathIoError),
    MalformedOutput(serde_json::Error),
    NoIndex {
        root: PathBuf,
    },
    NoRecord,
    NotUtf8 {
        dir: PathBuf,
        name: String,
    },
    SiteEmpty {
        root: PathBuf,
    },
    SiteMissing {
        root: PathBuf,
        source: Error,
    },
    SiteNotDir {
        root: PathBuf,
    },
    Skipped {
        rel: String,
    },
    Special {
        rel: String,
    },
    Stage {
        rel: String,
        source: Error,
    },
    Stat {
        rel: String,
        source: Error,
    },
    SymlinkNotFile {
        rel: String,
    },
    TooLarge {
        rel: String,
        bytes: u64,
    },
    TooManyFiles,
    UnsafePath {
        rel: String,
        control: bool,
    },
    WrongEnvironment {
        id: String,
        reported: String,
        expected: String,
    },
    WrongProject {
        reported: String,
        project: String,
    },
}

impl fmt::Display for PagesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Identity(ref message) => f.write_str(message),
            Self::AccountMismatch => f.write_str(
                "CLOUDFLARE_ACCOUNT_ID does not match the account_id of this target; publishing nothing",
            ),
            Self::NotUtf8 { ref dir, ref name } => write!(
                f,
                "unsafe path under {}: {name} is not UTF-8",
                dir.display()
            ),
            Self::UnsafePath { ref rel, control: true } => {
                write!(f, "unsafe path '{rel}': control characters")
            }
            Self::UnsafePath { ref rel, control: false } => write!(f, "unsafe path '{rel}'"),
            Self::List(ref source) => write!(f, "{source}"),
            Self::Stat { ref rel, ref source } => write!(f, "cannot stat {rel}: {source}"),
            Self::Executable { ref rel, what } => write!(
                f,
                "site contains '{rel}', {what}; cloudflare_pages_deploy publishes static files only"
            ),
            Self::Skipped { ref rel } => write!(
                f,
                "site contains '{rel}', which Wrangler would silently skip; remove it from the bundle"
            ),
            Self::BrokenSymlink { ref rel, ref source } => {
                write!(f, "site contains broken symlink '{rel}': {source}")
            }
            Self::SymlinkNotFile { ref rel } => write!(
                f,
                "site contains symlink '{rel}' to something other than a regular file"
            ),
            Self::TooLarge { ref rel, ref bytes } => write!(
                f,
                "'{rel}' is {bytes} bytes; Cloudflare Pages allows at most {MAX_FILE_BYTES} bytes per file"
            ),
            Self::Special { ref rel } => write!(f, "site contains special file '{rel}'"),
            Self::TooManyFiles => write!(
                f,
                "site holds more than {MAX_FILES} files; Cloudflare Pages allows at most {MAX_FILES}"
            ),
            Self::SiteMissing { ref root, ref source } => {
                write!(f, "site {} is missing: {source}", root.display())
            }
            Self::SiteNotDir { ref root } => write!(f, "site {} is not a directory", root.display()),
            Self::SiteEmpty { ref root } => write!(f, "site {} holds no files", root.display()),
            Self::NoIndex { ref root } => {
                write!(f, "site {} has no index.html at its root", root.display())
            }
            Self::Stage { ref rel, ref source } => write!(f, "cannot stage {rel}: {source}"),
            Self::MalformedOutput(ref source) => write!(
                f,
                "wrangler wrote malformed output; the deployment is unconfirmed: {source}"
            ),
            Self::NoRecord => f.write_str(
                "wrangler output holds no pages deployment record; the deployment is unconfirmed",
            ),
            Self::BadId => f.write_str("wrangler output has no valid deployment_id"),
            Self::BadUrl => f.write_str("wrangler output has no valid https url"),
            Self::WrongProject { ref reported, ref project } => write!(
                f,
                "wrangler deployed to project '{reported}', expected '{project}'"
            ),
            Self::WrongEnvironment {
                ref id,
                ref reported,
                ref expected,
            } => write!(
                f,
                "deployment {id} landed in {reported}, expected {expected}; check the project's production branch"
            ),
        }
    }
}

impl error::Error for PagesError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match *self {
            Self::List(ref source) => Some(source),
            Self::Stat { ref source, .. }
            | Self::BrokenSymlink { ref source, .. }
            | Self::SiteMissing { ref source, .. }
            | Self::Stage { ref source, .. } => Some(source),
            Self::MalformedOutput(ref source) => Some(source),
            Self::Identity(_)
            | Self::AccountMismatch
            | Self::NotUtf8 { .. }
            | Self::UnsafePath { .. }
            | Self::Executable { .. }
            | Self::Skipped { .. }
            | Self::SymlinkNotFile { .. }
            | Self::TooLarge { .. }
            | Self::Special { .. }
            | Self::TooManyFiles
            | Self::SiteNotDir { .. }
            | Self::SiteEmpty { .. }
            | Self::NoIndex { .. }
            | Self::NoRecord
            | Self::BadId
            | Self::BadUrl
            | Self::WrongProject { .. }
            | Self::WrongEnvironment { .. } => None,
        }
    }
}
