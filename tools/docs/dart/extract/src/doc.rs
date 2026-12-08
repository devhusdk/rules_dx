use core::fmt;
use core::time::Duration;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use documentation_ir::tool::{FlagError, PathIoError, path_io};
use dx_ecosystems::Ecosystem;
use dx_process_core::capture::{RunError, run_captured};

const DART_DOC_TIMEOUT: Duration = Duration::from_secs(3600);

/// A failure running or staging dart doc.
#[derive(Debug)]
pub enum DartDocError {
    /// The working directory could not be read.
    Cwd(io::Error),
    /// Dart doc exited with a failure.
    DartDocFailed {
        /// Output of dart doc.
        output: String,
    },
    /// A file operation failed.
    Io(PathIoError),
    /// A row of the package or source list is malformed.
    MalformedRow {
        /// Row that is malformed.
        line: String,
        /// Path concerned.
        path: String,
    },
    /// A staged path could not be removed.
    Remove {
        /// Path concerned.
        path: PathBuf,
        /// Underlying error.
        source: io::Error,
    },
    /// A process could not be run.
    Run(RunError),
    /// A source file could not be staged.
    Stage {
        /// Location that was written.
        at: PathBuf,
        /// Underlying error.
        source: io::Error,
        /// Path of the source file.
        source_path: String,
    },
    /// Two sources stage to the same path.
    StageClash {
        /// Label of the target.
        label: String,
        /// Source that staged the path first.
        first: String,
        /// Path concerned.
        path: String,
        /// Path that both sources stage to.
        staged: String,
    },
}

impl fmt::Display for DartDocError {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Io(ref error) => error.fmt(f),
            Self::Remove {
                ref path,
                ref source,
            } => {
                write!(f, "cannot remove {}: {source}", path.display())
            }
            Self::Cwd(ref error) => write!(f, "cannot read the cwd: {error}"),
            Self::Stage {
                ref source_path,
                ref at,
                ref source,
            } => write!(
                f,
                "cannot stage {source_path} at {}: {source}",
                at.display()
            ),
            Self::MalformedRow { ref line, ref path } => {
                write!(f, "malformed line '{line}' in {path}")
            }
            Self::StageClash {
                ref label,
                ref first,
                ref path,
                ref staged,
            } => write!(
                f,
                "dart_doc_shard {label}: {first} and {path} both stage as {staged}"
            ),
            Self::Run(ref error) => error.fmt(f),
            Self::DartDocFailed { ref output } => write!(f, "dart doc failed:\n{output}"),
        }
    }
}

impl core::error::Error for DartDocError {
    #[inline]
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match *self {
            Self::Io(ref error) => Some(error),
            Self::Remove { ref source, .. }
            | Self::Cwd(ref source)
            | Self::Stage { ref source, .. } => Some(source),
            Self::Run(ref error) => Some(error),
            Self::MalformedRow { .. } | Self::StageClash { .. } | Self::DartDocFailed { .. } => {
                None
            }
        }
    }
}

/// Options of one dart doc run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocOptions {
    /// Path of the dart binary.
    pub dart: String,
    /// Directory that receives the HTML.
    pub html: String,
    /// Label of the target.
    pub label: String,
    /// Name of the package that is documented.
    pub own: String,
    /// File that lists the packages.
    pub packages: String,
    /// Scratch directory.
    pub scratch: String,
    /// File that lists the sources.
    pub srcs: String,
}

/// The files to stage and the links to create.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Pairs of source and destination paths to stage.
    pub files: Vec<(String, String)>,
    /// Pairs of target and link paths to create.
    pub links: Vec<(String, String)>,
}

/// Runs the tool with the process arguments and returns the exit code.
#[must_use]
#[inline]
pub fn run_process(args: &[String]) -> i32 {
    documentation_ir::tool::run_process("dart_doc", usage(), parse, run, args)
}

/// Returns the usage text.
#[must_use]
#[inline]
pub const fn usage() -> &'static str {
    "usage: dart_doc --dart FILE --packages FILE --srcs FILE --own NAME --label LABEL --scratch DIR --html DIR"
}

/// Parses the command line flags.
#[inline]
pub fn parse(args: &[String]) -> Result<DocOptions, FlagError> {
    let mut flags = documentation_ir::tool::flags(
        args,
        &[
            "--dart",
            "--packages",
            "--srcs",
            "--own",
            "--label",
            "--scratch",
            "--html",
        ],
    )?;
    let dart = flags.one("--dart")?;
    let packages = flags.one("--packages")?;
    let srcs = flags.one("--srcs")?;
    let own = flags.one("--own")?;
    let label = flags.one("--label")?;
    let scratch = flags.one("--scratch")?;
    let html = flags.one("--html")?;
    Ok(DocOptions {
        dart,
        html,
        label,
        own,
        packages,
        scratch,
        srcs,
    })
}

/// Runs dart doc and writes the HTML.
#[inline]
pub fn run(options: &DocOptions) -> Result<(), DartDocError> {
    let packages = rows(&options.packages)?;
    let srcs = rows(&options.srcs)?;
    let plan = plan(&packages, &srcs, &options.own, &options.label)?;
    let scratch = Path::new(&options.scratch);
    let stage = scratch.join("stage");
    let result = stage_tree(&plan, &stage).and_then(|()| dart_doc(options, scratch, &stage));
    let cleaned = empty_dir(scratch);
    result.and(cleaned)
}

fn empty_dir(dir: &Path) -> Result<(), DartDocError> {
    let unread = |source| {
        DartDocError::Io(PathIoError::Read {
            path: dir.to_path_buf(),
            source,
        })
    };
    for entry in fs::read_dir(dir).map_err(unread)? {
        let path = entry.map_err(unread)?.path();
        let removed = if path.is_dir() && !path.is_symlink() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        removed.map_err(|source| DartDocError::Remove { path, source })?;
    }
    Ok(())
}

fn rows(path: &str) -> Result<Vec<(String, String)>, DartDocError> {
    let text = path_io::read_to_string(Path::new(path)).map_err(DartDocError::Io)?;
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            line.split_once('\t')
                .map(|(item, right)| (item.to_owned(), right.to_owned()))
                .ok_or_else(|| DartDocError::MalformedRow {
                    line: line.to_owned(),
                    path: path.to_owned(),
                })
        })
        .collect()
}

fn repo_relative(short_path: &str) -> &str {
    match short_path.strip_prefix("../") {
        Some(rest) => rest.split_once('/').map_or("", |(_, inner)| inner),
        None => short_path,
    }
}

fn within<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    if root.is_empty() {
        return Some(path);
    }
    path.strip_prefix(root)?.strip_prefix('/')
}

/// Plans which files are staged and which links are created.
#[inline]
pub fn plan(
    packages: &[(String, String)],
    srcs: &[(String, String)],
    own: &str,
    label: &str,
) -> Result<Plan, DartDocError> {
    use core::cmp;
    let mut ordered: Vec<(String, String)> = Vec::new();
    for package in packages {
        let (name, root) = (&package.0, &package.1);
        match ordered.iter_mut().find(|entry| entry.0 == *name) {
            Some(entry) => entry.1.clone_from(root),
            None => ordered.push((name.clone(), root.clone())),
        }
    }
    let mut roots = ordered.clone();
    roots.sort_by_key(|pair| cmp::Reverse(pair.1.len()));
    let mut files: Vec<&(String, String)> = srcs.iter().collect();
    files.sort_by(|item, right| item.0.cmp(&right.0));
    let mut links: Vec<(String, String)> = Vec::new();
    for file in files {
        let (path, short_path) = (&file.0, &file.1);
        let rel = repo_relative(short_path);
        for held in &roots {
            let (name, root) = (&held.0, &held.1);
            let Some(inner) = within(short_path, root).or_else(|| within(rel, root)) else {
                continue;
            };
            if !root.is_empty() && !inner.starts_with("lib/") {
                continue;
            }
            let staged = format!("{name}/{inner}");
            if let Some(first) = links
                .iter()
                .find(|entry| entry.0 == staged)
                .map(|found| &found.1)
            {
                return Err(DartDocError::StageClash {
                    label: label.to_owned(),
                    first: first.clone(),
                    path: path.clone(),
                    staged,
                });
            }
            links.push((staged, path.clone()));
            break;
        }
    }
    let mut names: Vec<&str> = ordered
        .iter()
        .map(|entry| {
            let name = &entry.0;
            name.as_str()
        })
        .collect();
    names.sort_unstable();
    let mut staged_files: Vec<(String, String)> = names
        .iter()
        .map(|name| {
            (
                format!("{name}/{}", Ecosystem::Pub.manifest_name()),
                format!("name: {name}\nenvironment:\n  sdk: ^3.0.0\n"),
            )
        })
        .collect();
    let entries: Vec<String> = names
        .iter()
        .map(|name| {
            let root = if *name == own {
                "../".to_owned()
            } else {
                format!("../../{name}/")
            };
            format!(
                r#"{{"name":"{name}","rootUri":"{root}","packageUri":"lib/","languageVersion":"3.0"}}"#
            )
        })
        .collect();
    staged_files.push((
        format!("{own}/.dart_tool/package_config.json"),
        format!(
            "{{\"configVersion\":2,\"packages\":[{}]}}\n",
            entries.join(",")
        ),
    ));
    Ok(Plan {
        files: staged_files,
        links,
    })
}

fn stage_tree(plan: &Plan, stage: &Path) -> Result<(), DartDocError> {
    use std::env;
    let cwd = env::current_dir().map_err(DartDocError::Cwd)?;
    for entry in &plan.links {
        let (staged, source_path) = (&entry.0, &entry.1);
        let at = parent_made(&stage.join(staged))?;
        if let Err(source) = link(&cwd.join(source_path), &at) {
            return Err(DartDocError::Stage {
                at,
                source,
                source_path: source_path.clone(),
            });
        }
    }
    for entry in &plan.files {
        let (staged, text) = (&entry.0, &entry.1);
        let at = parent_made(&stage.join(staged))?;
        fs::write(&at, text)
            .map_err(|source| DartDocError::Io(PathIoError::Write { path: at, source }))?;
    }
    Ok(())
}

fn parent_made(path: &Path) -> Result<PathBuf, DartDocError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| {
            DartDocError::Io(PathIoError::Create {
                path: parent.to_path_buf(),
                source,
            })
        })?;
    }
    Ok(path.to_path_buf())
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

#[cfg(not(unix))]
fn link(target: &Path, at: &Path) -> io::Result<()> {
    fs::copy(target, at).map(|_| ())
}

fn dart_doc(options: &DocOptions, home: &Path, stage: &Path) -> Result<(), DartDocError> {
    let mut command = Command::new(&options.dart);
    let _unused = command
        .env("HOME", home)
        .env("PUB_CACHE", home.join("pub"))
        .arg("doc")
        .arg("--output")
        .arg(&options.html)
        .arg(stage.join(&options.own));
    let captured = run_captured(&mut command, DART_DOC_TIMEOUT).map_err(DartDocError::Run)?;
    if captured.success() {
        Ok(())
    } else {
        Err(DartDocError::DartDocFailed {
            output: format!("{}{}", captured.stdout_text(), captured.stderr_text()),
        })
    }
}

#[cfg(test)]
#[path = "doc_tests.rs"]
mod doc_tests;
