use alloc::collections::BTreeSet;
use dx_path::posix;
use std::path::Path;

pub(crate) fn broken_packages(workspace: &Path, stderr: &[u8]) -> Option<BTreeSet<String>> {
    Some(
        package_errors(workspace, stderr)?
            .into_iter()
            .map(|(package, _)| package)
            .collect(),
    )
}

pub(crate) fn package_errors(workspace: &Path, stderr: &[u8]) -> Option<Vec<(String, String)>> {
    let roots = roots_of(workspace);
    let text = String::from_utf8_lossy(stderr);
    let mut found = false;
    let mut errors = Vec::new();
    for line in text.lines().filter_map(|line| line.strip_prefix("ERROR: ")) {
        let Some(package) = error_package(line, &roots) else {
            continue;
        };
        found = true;
        if let ErrorPackage::Main(package) = package {
            errors.push((package, line.to_owned()));
        }
    }
    found.then_some(errors)
}

pub(crate) fn only_external_errors(workspace: &Path, stderr: &[u8]) -> bool {
    let roots = roots_of(workspace);
    let text = String::from_utf8_lossy(stderr);
    let mut errors = text
        .lines()
        .filter_map(|line| line.strip_prefix("ERROR: "))
        .peekable();
    errors.peek().is_some()
        && errors.all(|line| matches!(error_package(line, &roots), Some(ErrorPackage::External)))
}

fn roots_of(workspace: &Path) -> Vec<String> {
    [Some(workspace.to_path_buf()), workspace.canonicalize().ok()]
        .into_iter()
        .flatten()
        .map(|root| posix(&root))
        .collect()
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
