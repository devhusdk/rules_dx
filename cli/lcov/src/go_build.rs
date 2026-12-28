#[cfg(test)]
#[path = "go_build_tests.rs"]
mod go_build_tests;

use crate::rust_cfg::{Platform, decide};

const ARCHES: &[&str] = &[
    "386",
    "amd64",
    "amd64p32",
    "arm",
    "arm64",
    "arm64be",
    "armbe",
    "loong64",
    "mips",
    "mips64",
    "mips64le",
    "mips64p32",
    "mips64p32le",
    "mipsle",
    "ppc",
    "ppc64",
    "ppc64le",
    "riscv",
    "riscv64",
    "s390",
    "s390x",
    "sparc",
    "sparc64",
    "wasm",
];
const OSES: &[&str] = &[
    "aix",
    "android",
    "darwin",
    "dragonfly",
    "freebsd",
    "hurd",
    "illumos",
    "ios",
    "js",
    "linux",
    "nacl",
    "netbsd",
    "openbsd",
    "plan9",
    "solaris",
    "wasip1",
    "windows",
    "zos",
];

struct Constraint<'text> {
    platform: &'text Platform<'text>,
    rest: &'text str,
}

impl Constraint<'_> {
    fn all(&mut self) -> Option<bool> {
        let mut values = vec![self.term()];
        while self.take("&&") {
            values.push(self.term());
        }
        decide(values.into_iter(), false)
    }

    fn any(&mut self) -> Option<bool> {
        let mut values = vec![self.all()];
        while self.take("||") {
            values.push(self.all());
        }
        decide(values.into_iter(), true)
    }

    fn take(&mut self, token: &str) -> bool {
        let rest = self.rest.trim_start().strip_prefix(token);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    fn term(&mut self) -> Option<bool> {
        if self.take("!") {
            return self.term().map(|value| !value);
        }
        if self.take("(") {
            let value = self.any();
            return if self.take(")") { value } else { None };
        }
        let text = self.rest.trim_start();
        let end = text
            .find(|found: char| !(found.is_alphanumeric() || matches!(found, '_' | '.')))
            .unwrap_or(text.len());
        let (tag, rest) = text.split_at(end);
        self.rest = rest;
        if tag == "unix" {
            Some(self.platform.os != "windows")
        } else {
            platform_tag(self.platform, tag)
        }
    }
}

fn platform_tag(platform: &Platform<'_>, tag: &str) -> Option<bool> {
    if OSES.contains(&tag) {
        let os = match platform.os {
            "macos" => "darwin",
            os => os,
        };
        Some(tag == os)
    } else if ARCHES.contains(&tag) {
        let arch = match platform.arch {
            "aarch64" => "arm64",
            "x86_64" => "amd64",
            arch => arch,
        };
        Some(tag == arch)
    } else {
        None
    }
}

fn build_line(source: &str) -> Option<&str> {
    let mut rest = source.trim_start();
    loop {
        if let Some(comment) = rest.strip_prefix("/*") {
            rest = comment.split_once("*/")?.1.trim_start();
            continue;
        }
        if !rest.starts_with("//") {
            return None;
        }
        let (line, next) = rest.split_once('\n')?;
        if let Some(expression) = line.strip_prefix("//go:build")
            && expression.starts_with([' ', '\t'])
        {
            return Some(expression.trim());
        }
        rest = next.trim_start();
    }
}

fn name_excludes(platform: &Platform<'_>, path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.split('.').next().unwrap_or(name);
    let parts = stem.split('_').skip(1).collect::<Vec<_>>();
    let ending = parts.strip_suffix(&["test"]).unwrap_or(&parts);
    let excludes = |tag: &str| platform_tag(platform, tag) == Some(false);
    match *ending {
        [.., os, arch] if OSES.contains(&os) && ARCHES.contains(&arch) => {
            excludes(os) || excludes(arch)
        }
        [.., last] => excludes(last),
        [] => false,
    }
}

pub(crate) fn built_elsewhere(cell: &str, path: &str, source: &str) -> bool {
    let Some(platform) = Platform::of_cell(cell) else {
        return false;
    };
    name_excludes(&platform, path)
        || build_line(source).is_some_and(|rest| {
            let mut constraint = Constraint {
                platform: &platform,
                rest,
            };
            constraint.any() == Some(false) && constraint.rest.trim().is_empty()
        })
}
