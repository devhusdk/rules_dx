use super::unfetched::quoted_after;
use alloc::collections::{BTreeMap, BTreeSet};
use dx_path::label::{Label, Repo};
use dx_path::posix;
use dx_tool_sys::text::plain_stderr;
use std::path::Path;

fn roots(workspace: &Path) -> Vec<String> {
    [Some(workspace.to_path_buf()), workspace.canonicalize().ok()]
        .into_iter()
        .flatten()
        .map(|root| posix(&root))
        .collect()
}

pub(crate) fn names_main_package(workspace: &Path, line: &str) -> bool {
    matches!(
        error_package(line, &roots(workspace)),
        Some(ErrorPackage::Main(_))
    )
}

#[derive(Default)]
pub(crate) struct BrokenPackages {
    pub(crate) has_external: bool,
    pub(crate) main: BTreeSet<String>,
}

pub(crate) fn broken_packages(workspace: &Path, stderr: &[u8]) -> BrokenPackages {
    let roots = roots(workspace);
    let text = plain_stderr(stderr);
    let mut broken = BrokenPackages::default();
    for line in text.lines().filter_map(|line| line.strip_prefix("ERROR: ")) {
        match error_package(line, &roots) {
            Some(ErrorPackage::Main(package)) => {
                let _inserted = broken.main.insert(package);
            }
            Some(ErrorPackage::External) => broken.has_external = true,
            None => {}
        }
    }
    broken
}

#[derive(Debug, Default)]
pub(super) struct LoadErrors {
    absent_packages: BTreeSet<String>,
    absent_targets: BTreeSet<String>,
    pub(super) broken: BTreeMap<String, BTreeSet<String>>,
    pub(super) is_unexplained: bool,
    pub(super) scope_downloads: BTreeSet<String>,
    pub(super) user_downloads: BTreeMap<String, BTreeSet<String>>,
}

impl LoadErrors {
    pub(super) fn read(workspace: &Path, stderr: &[u8]) -> Self {
        let roots = roots(workspace);
        let entries = error_entries(&plain_stderr(stderr));
        let mut errors = Self {
            is_unexplained: entries.is_empty(),
            ..Self::default()
        };
        for entry in &entries {
            errors.add(entry, &roots);
        }
        errors
    }

    pub(super) fn proves_absent(&self, label: &Label<'_>, text: &str) -> bool {
        self.absent_targets.contains(text) || self.absent_packages.contains(label.package)
    }

    fn add(&mut self, entry: &str, roots: &[String]) {
        if entry.starts_with("Evaluation of query ")
            || entry.contains("An error occurred during the fetch of repository")
            || entry.contains("no targets found beneath")
        {
            return;
        }
        if entry.starts_with("Traceback ") {
            let file = quoted_after(entry, "File \"", "\"").unwrap_or_default();
            if let Some(ErrorPackage::Main(package)) =
                build_file_package(&format!("{file}:"), roots)
            {
                self.add_broken(package, None);
            }
            return;
        }
        let download = quoted_after(entry, "no such package '@@", "//")
            .filter(|_| entry.contains("download is disabled"));
        let user = quoted_after(entry, "referenced by '", "'");
        let skipped = quoted_after(entry, "Skipping '", "'")
            .and_then(Label::parse)
            .filter(|label| label.repo == Repo::Local);
        if let (Some(label), Some(_)) = (skipped, download) {
            self.add_broken(label.package.to_owned(), download);
        } else if let Some(package) = failed_package(entry) {
            if let ErrorPackage::Main(package) = package {
                self.add_broken(package, download);
            }
        } else if let Some(target) = quoted_after(entry, "no such target '", "'") {
            let _new = self.absent_targets.insert(target.to_owned());
        } else if let Some(package) = quoted_after(entry, "no such package '", "'") {
            self.add_missing_package(entry, package, download, user);
        } else {
            self.add_located(entry, user, roots);
        }
    }

    fn add_broken(&mut self, package: String, download: Option<&str>) {
        self.broken
            .entry(package)
            .or_default()
            .extend(download.map(str::to_owned));
    }

    fn add_missing_package(
        &mut self,
        entry: &str,
        package: &str,
        download: Option<&str>,
        user: Option<&str>,
    ) {
        match main_package(package) {
            ErrorPackage::Main(package) if entry.contains("BUILD file not found") => {
                let _new = self.absent_packages.insert(package);
            }
            ErrorPackage::Main(package) => self.add_broken(package, None),
            ErrorPackage::External => match (user, download) {
                (Some(user), _) => self
                    .user_downloads
                    .entry(user.to_owned())
                    .or_default()
                    .extend(download.map(str::to_owned)),
                (None, Some(repository)) => {
                    let _new = self.scope_downloads.insert(repository.to_owned());
                }
                (None, None) => self.is_unexplained = true,
            },
        }
    }

    fn add_located(&mut self, entry: &str, user: Option<&str>, roots: &[String]) {
        if user.is_some() {
            return;
        }
        match build_file_package(entry, roots) {
            Some(ErrorPackage::Main(package)) => self.add_broken(package, None),
            Some(ErrorPackage::External) => {}
            None => {
                let location = entry.split(": ").next().unwrap_or_default();
                self.is_unexplained |= !location.contains(".bzl:");
            }
        }
    }
}

fn error_entries(text: &str) -> Vec<String> {
    let mut entries: Vec<String> = Vec::new();
    let mut is_open = false;
    for line in text.lines() {
        if let Some(first) = line.strip_prefix("ERROR: ") {
            entries.push(first.to_owned());
            is_open = true;
        } else if ["DEBUG: ", "INFO: ", "WARNING: "]
            .iter()
            .any(|level| line.starts_with(level))
        {
            is_open = false;
        } else if is_open && let Some(entry) = entries.last_mut() {
            entry.push('\n');
            entry.push_str(line);
        }
    }
    entries
}

fn failed_package(entry: &str) -> Option<ErrorPackage> {
    if let Some(package) = quoted_after(entry, "error loading package '", "'") {
        return Some(main_package(package));
    }
    if let Some(rest) = entry.strip_prefix("package contains errors: ") {
        let package = rest.lines().next()?.split(": ").next()?;
        return Some(main_package(package));
    }
    if entry.contains("contains an error and its package is in error") {
        let label = Label::parse(quoted_after(entry, "Target '", "'")?)?;
        return Some(match label.repo {
            Repo::Local => ErrorPackage::Main(label.package.to_owned()),
            Repo::Apparent(_) | Repo::Canonical(_) => ErrorPackage::External,
        });
    }
    None
}

enum ErrorPackage {
    Main(String),
    External,
}

fn error_package(line: &str, roots: &[String]) -> Option<ErrorPackage> {
    named_package(line).or_else(|| build_file_package(line, roots))
}

fn build_file_package(line: &str, roots: &[String]) -> Option<ErrorPackage> {
    let line = line.replace('\\', "/");
    let path = line.split(": ").next()?;
    let dir = ["/BUILD.bazel:", "/BUILD:"]
        .into_iter()
        .find_map(|marker| path.find(marker))
        .and_then(|end| path.get(..end))?;
    let package = roots.iter().find_map(|root| {
        if dir == root {
            return Some(String::new());
        }
        dir.strip_prefix(root.as_str())?
            .strip_prefix('/')
            .map(str::to_owned)
    });
    Some(package.map_or(ErrorPackage::External, ErrorPackage::Main))
}

fn named_package(line: &str) -> Option<ErrorPackage> {
    let quoted = ["error loading package '", "no such package '"]
        .into_iter()
        .find_map(|marker| line.split_once(marker))
        .and_then(|(_, tail)| tail.split('\'').next());
    let package = quoted.or_else(|| {
        line.strip_prefix("package contains errors: ")?
            .split(": ")
            .next()
    })?;
    Some(main_package(package))
}

fn main_package(package: &str) -> ErrorPackage {
    if package.starts_with('@') {
        return ErrorPackage::External;
    }
    ErrorPackage::Main(package.strip_prefix("//").unwrap_or(package).to_owned())
}
