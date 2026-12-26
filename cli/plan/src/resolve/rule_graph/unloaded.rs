use alloc::collections::BTreeSet;
use dx_path::posix;
use dx_tool_sys::text::strip_ansi;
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

pub(crate) fn plain_stderr(stderr: &[u8]) -> String {
    strip_ansi(&String::from_utf8_lossy(stderr)).replace('\r', "\n")
}

pub(crate) fn broken_packages(workspace: &Path, stderr: &[u8]) -> Option<BTreeSet<String>> {
    let roots = roots(workspace);
    let text = plain_stderr(stderr);
    let mut found = false;
    let mut packages = BTreeSet::new();
    for line in text.lines().filter_map(|line| line.strip_prefix("ERROR: ")) {
        let Some(package) = error_package(line, &roots) else {
            continue;
        };
        found = true;
        if let ErrorPackage::Main(package) = package {
            let _inserted = packages.insert(package);
        }
    }
    found.then_some(packages)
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
