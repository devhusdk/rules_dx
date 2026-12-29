extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use dx_module_bazel::{ModuleFile, Value};
use dx_path::label::{Label, Repo};

const VERSIONS_TAG: &str = "versions";

#[derive(Debug, Default)]
pub struct HeaderRepos<'repo> {
    pub listed: Vec<&'repo str>,
    pub unlisted: Vec<&'repo str>,
}

#[derive(Debug)]
pub struct HeaderVersions {
    listed: BTreeMap<String, BTreeSet<String>>,
    tags: String,
}

impl HeaderVersions {
    #[inline]
    pub fn new(module: &str) -> Result<Self, String> {
        let file = ModuleFile::parse(module).map_err(|error| format!("MODULE.bazel: {error}"))?;
        let mut listed = BTreeMap::new();
        let mut tags = String::new();
        for extension in file.calls_named("use_extension") {
            let Some(binding) = extension.binding.as_deref() else {
                continue;
            };
            let tag_name = format!("{binding}.{VERSIONS_TAG}");
            let Some(tag) = file.calls_named(&tag_name).next() else {
                continue;
            };
            let prefix = repo_prefix(&extension.positional).ok_or_else(|| {
                format!("MODULE.bazel: {binding} names no extension of another module")
            })?;
            let versions = tag.str_list(VERSIONS_TAG);
            let _previous =
                listed.insert(prefix, versions.into_iter().map(str::to_owned).collect());
            let imports = file
                .calls_named("use_repo")
                .filter(|call| call.positional.first().and_then(Value::as_ident) == Some(binding));
            tags.extend([binding, " = "]);
            for call in [extension, tag].into_iter().chain(imports) {
                let text = file.source().get(call.span.clone()).unwrap_or_default();
                tags.extend([text, "\n"]);
            }
        }
        if listed.is_empty() {
            return Err("MODULE.bazel limits no header versions".to_owned());
        }
        Ok(Self { listed, tags })
    }

    #[inline]
    #[must_use]
    pub fn tags(&self) -> &str {
        &self.tags
    }

    #[inline]
    #[must_use]
    pub fn fetched<'repo>(&self, repos: &'repo BTreeSet<String>) -> HeaderRepos<'repo> {
        let mut found = HeaderRepos::default();
        for repo in repos {
            let versioned = self.listed.iter().find_map(|(prefix, versions)| {
                Some((versions, version_of(repo.strip_prefix(prefix)?)?))
            });
            if let Some((versions, version)) = versioned {
                if versions.iter().any(|listed| covers(listed, &version)) {
                    found.listed.push(repo);
                } else {
                    found.unlisted.push(repo);
                }
            }
        }
        found
    }
}

fn covers(listed: &str, version: &str) -> bool {
    version
        .strip_prefix(listed)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

fn repo_prefix(extension: &[Value]) -> Option<String> {
    let [file, name] = extension else {
        return None;
    };
    let Repo::Apparent(module) = Label::parse(&file.as_str_literal()?.value)?.repo else {
        return None;
    };
    Some(format!("{module}++{}+", name.as_str_literal()?.value))
}

fn version_of(repo: &str) -> Option<String> {
    let parts: Vec<&str> = repo
        .split(['.', '_'])
        .skip_while(|part| part.parse::<u32>().is_err())
        .collect();
    (!parts.is_empty()).then(|| parts.join("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODULE: &str = r#"bazel_dep(name = "llvm", version = "1")
other = use_extension("@llvm//extensions:llvm.bzl", "llvm")
other.configure(targets = ["AArch64"])
libc = use_extension("@llvm//libc:glibc.bzl", "glibc", dev_dependency = True)
libc.versions(versions = [
    "2.28",
    "2.34",
])
use_repo(libc, "glibc")
compiler = use_extension("@llvm//gcc:gcc.bzl", "gcc", dev_dependency = True)
compiler.versions(versions = ["11.5.0"])
kernel = use_extension("@llvm//kernel:kernel.bzl", "kernel_headers", dev_dependency = True)
kernel.versions(versions = ["4.19"])
"#;

    #[test]
    fn the_tags_are_the_extensions_that_limit_their_versions() {
        let limits = HeaderVersions::new(MODULE).expect("the module file parses");
        let copied = ModuleFile::parse(limits.tags()).expect("the tags parse");
        assert_eq!(
            copied.extensions(),
            [
                ("@llvm//libc:glibc.bzl", "glibc"),
                ("@llvm//gcc:gcc.bzl", "gcc"),
                ("@llvm//kernel:kernel.bzl", "kernel_headers"),
            ]
        );
        assert_eq!(
            HeaderVersions::new(limits.tags())
                .expect("the tags limit the versions")
                .tags(),
            limits.tags()
        );
        assert!(copied.defines_repo("glibc"), "{}", limits.tags());
    }

    #[test]
    fn a_header_repo_is_listed_by_the_version_in_its_name() {
        let limits = HeaderVersions::new(MODULE).expect("the module file parses");
        let repos = [
            "llvm++gcc+gcc_11_5_0",
            "llvm++gcc+gcc_14_3_0",
            "llvm++glibc+glibc",
            "llvm++glibc+glibc_headers_x86_64-linux-gnu.2.2",
            "llvm++glibc+glibc_headers_x86_64-linux-gnu.2.28",
            "llvm++kernel_headers+linux_kernel_headers_arm64.4.19.325",
            "llvm++kernel_headers+linux_kernel_headers_s390.3.4.19",
            "llvm++kernel_headers+linux_kernel_headers_x86.4.1.52",
            "llvm++llvm+sources_9.9",
            "rules_cc+",
        ]
        .map(str::to_owned)
        .into();
        let found = limits.fetched(&repos);
        assert_eq!(
            found.listed,
            [
                "llvm++gcc+gcc_11_5_0",
                "llvm++glibc+glibc_headers_x86_64-linux-gnu.2.28",
                "llvm++kernel_headers+linux_kernel_headers_arm64.4.19.325",
            ]
        );
        assert_eq!(
            found.unlisted,
            [
                "llvm++gcc+gcc_14_3_0",
                "llvm++glibc+glibc_headers_x86_64-linux-gnu.2.2",
                "llvm++kernel_headers+linux_kernel_headers_s390.3.4.19",
                "llvm++kernel_headers+linux_kernel_headers_x86.4.1.52",
            ]
        );
    }

    #[test]
    fn a_module_file_without_limits_is_an_error() {
        assert_eq!(
            HeaderVersions::new("module(name = \"m\")\n").expect_err("no limit"),
            "MODULE.bazel limits no header versions"
        );
    }
}
