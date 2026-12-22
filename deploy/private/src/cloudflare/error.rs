use super::scan::{MAX_FILE_BYTES, MAX_FILES};
use dx_atomic_fs::path_io::PathIoError;
use std::io::Error;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub(crate) enum PagesError {
    #[error(
        "CLOUDFLARE_ACCOUNT_ID does not match the account_id of this target; publishing nothing"
    )]
    AccountMismatch,
    #[error("wrangler output has no valid deployment_id")]
    BadId,
    #[error("wrangler output has no valid https url")]
    BadUrl,
    #[error("site contains broken symlink '{rel}': {source}")]
    BrokenSymlink { rel: String, source: Error },
    #[error("site contains '{rel}', {what}; cloudflare_pages_deploy publishes static files only")]
    Executable { rel: String, what: &'static str },
    #[error("{0}")]
    Identity(String),
    #[error("{0}")]
    List(#[source] PathIoError),
    #[error("wrangler wrote malformed output; the deployment is unconfirmed: {0}")]
    MalformedOutput(#[source] serde_json::Error),
    #[error("site {} has no index.html at its root", .root.display())]
    NoIndex { root: PathBuf },
    #[error("wrangler output holds no pages deployment record; the deployment is unconfirmed")]
    NoRecord,
    #[error("unsafe path under {}: {name} is not UTF-8", .dir.display())]
    NotUtf8 { dir: PathBuf, name: String },
    #[error("site {} holds no files", .root.display())]
    SiteEmpty { root: PathBuf },
    #[error("site {} is missing: {source}", .root.display())]
    SiteMissing { root: PathBuf, source: Error },
    #[error("site {} is not a directory", .root.display())]
    SiteNotDir { root: PathBuf },
    #[error("site contains '{rel}', which Wrangler would silently skip; remove it from the bundle")]
    Skipped { rel: String },
    #[error("site contains special file '{rel}'")]
    Special { rel: String },
    #[error("cannot stage {rel}: {source}")]
    Stage { rel: String, source: Error },
    #[error("cannot stat {rel}: {source}")]
    Stat { rel: String, source: Error },
    #[error("site contains symlink '{rel}' to something other than a regular file")]
    SymlinkNotFile { rel: String },
    #[error(
        "'{rel}' is {bytes} bytes; Cloudflare Pages allows at most {MAX_FILE_BYTES} bytes per file"
    )]
    TooLarge { rel: String, bytes: u64 },
    #[error("site holds more than {MAX_FILES} files; Cloudflare Pages allows at most {MAX_FILES}")]
    TooManyFiles,
    #[error("unsafe path '{rel}'{}", control_note(*.control))]
    UnsafePath { rel: String, control: bool },
    #[error(
        "deployment {id} landed in {reported}, expected {expected}; check the project's production branch"
    )]
    WrongEnvironment {
        id: String,
        reported: String,
        expected: String,
    },
    #[error("wrangler deployed to project '{reported}', expected '{project}'")]
    WrongProject { reported: String, project: String },
}

const fn control_note(control: bool) -> &'static str {
    if control { ": control characters" } else { "" }
}
