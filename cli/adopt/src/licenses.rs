use alloc::collections::BTreeSet;
use std::env::consts::OS;
use std::sync::LazyLock;

use dx_atomic_fs::path_io::PathIoError;
use dx_module_bazel::{ModuleFile, respell_rules_dx};
use dx_process_core::host::host_arch;
use serde_json::Value;

use crate::families::file_extensions;
use crate::source_tree::SourceTree;
use crate::status::platform_key;
use crate::user_patches::string_list;

const LICENSE_EXTENSION_BZL: &str = "@rules_dx//core:extensions.bzl";

const LICENSE_EXTENSION: &str = "dx_licenses";

const LICENSE_TERMS: &str = include_str!("../../../core/licenses/pins.json");

static TERMS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(LICENSE_TERMS).unwrap_or_default());

#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd)]
pub struct NeededLicense {
    pub id: String,
    pub language: String,
    pub tools: bool,
}

#[must_use]
#[inline]
pub fn terms_sha256(id: &str) -> Option<&'static str> {
    TERMS.get(id)?.get("terms_sha256")?.as_str()
}

#[must_use]
#[inline]
pub fn terms_url(id: &str) -> Option<&'static str> {
    TERMS.get(id)?.get("url")?.as_str()
}

#[must_use]
#[inline]
pub fn known_license_ids() -> BTreeSet<String> {
    dx_families::licenses()
        .iter()
        .flat_map(|entry| entry.licenses.iter().map(|license| license.id.clone()))
        .collect()
}

#[must_use]
#[inline]
pub fn host_platform() -> Option<&'static str> {
    let arch = host_arch()?;
    platform_key(OS, arch.as_str())
}

#[inline]
pub fn needed_licenses(
    tree: &SourceTree,
    platform: &str,
) -> Result<BTreeSet<NeededLicense>, PathIoError> {
    let marks = file_extensions(tree)?;
    let on_platform: Vec<NeededLicense> = dx_families::licenses()
        .iter()
        .flat_map(|entry| {
            let marked = entry.marks.iter().any(|mark| marks.contains(mark));
            entry
                .licenses
                .iter()
                .filter(move |license| marked || license.tools)
                .filter(|license| {
                    license
                        .platforms
                        .iter()
                        .any(|candidate| candidate == platform)
                })
                .map(|license| NeededLicense {
                    id: license.id.clone(),
                    language: entry.language.clone(),
                    tools: license.tools,
                })
        })
        .collect();
    let by_tools: BTreeSet<String> = on_platform
        .iter()
        .filter(|needed| needed.tools)
        .map(|needed| needed.id.clone())
        .collect();
    Ok(on_platform
        .into_iter()
        .filter(|needed| needed.tools || !by_tools.contains(&needed.id))
        .collect())
}

fn license_bindings<'module>(
    module: &'module ModuleFile,
    repo: &str,
) -> Vec<(&'module str, usize)> {
    let local = format!("//{}", dx_families::repo_relative(LICENSE_EXTENSION_BZL));
    [respell_rules_dx(repo, LICENSE_EXTENSION_BZL), local]
        .iter()
        .flat_map(|bzl| module.extension_bindings(bzl, LICENSE_EXTENSION))
        .collect()
}

#[must_use]
#[inline]
pub fn license_extension_line(repo: &str) -> String {
    let bzl = respell_rules_dx(repo, LICENSE_EXTENSION_BZL);
    format!("{LICENSE_EXTENSION} = use_extension(\"{bzl}\", \"{LICENSE_EXTENSION}\")")
}

#[must_use]
#[inline]
pub fn accepted_license_ids(module: &ModuleFile, repo: &str) -> BTreeSet<String> {
    let accepts: Vec<String> = license_bindings(module, repo)
        .into_iter()
        .map(|(binding, _)| format!("{binding}.accept"))
        .collect();
    module
        .calls()
        .iter()
        .filter(|call| accepts.contains(&call.name))
        .flat_map(|call| call.str_list("ids"))
        .map(str::to_owned)
        .collect()
}

fn ends_with_a_tag_of(module: &ModuleFile, binding: &str) -> bool {
    module.calls().last().is_some_and(|call| {
        let tag = call
            .name
            .strip_prefix(binding)
            .is_some_and(|rest| rest.starts_with('.'));
        let below = module.source().get(call.span.end..).unwrap_or_default();
        (tag || call.binding.as_deref() == Some(binding))
            && below.lines().skip(1).all(|line| line.trim().is_empty())
    })
}

#[must_use]
#[inline]
pub fn render_license_accept(module: &ModuleFile, repo: &str, ids: &BTreeSet<String>) -> String {
    if ids.is_empty() {
        return String::new();
    }
    let bound = license_bindings(module, repo)
        .into_iter()
        .min_by_key(|&(_, line)| line)
        .map(|(binding, _)| binding);
    let list: Vec<&str> = ids.iter().map(String::as_str).collect();
    let pins: Vec<String> = ids
        .iter()
        .filter_map(|id| terms_sha256(id).map(|hash| format!("\"{id}\": \"{hash}\"")))
        .collect();
    let name = bound.unwrap_or(LICENSE_EXTENSION);
    let accept = if pins.is_empty() {
        format!("{name}.accept(ids = {})\n", string_list(&list, 0))
    } else {
        let hashes = match pins.as_slice() {
            [one] => format!("{{{one}}}"),
            many => format!("{{\n        {},\n    }}", many.join(",\n        ")),
        };
        format!(
            "{name}.accept(\n    ids = {},\n    terms_sha256 = {hashes},\n)\n",
            string_list(&list, 4)
        )
    };
    let spaced = module
        .source()
        .lines()
        .next_back()
        .is_none_or(|line| line.trim().is_empty());
    let gap = if spaced || bound.is_some_and(|binding| ends_with_a_tag_of(module, binding)) {
        ""
    } else {
        "\n"
    };
    match bound {
        Some(_) => format!("{gap}{accept}"),
        None => format!("{gap}{}\n{accept}", license_extension_line(repo)),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use dx_module_bazel::RULES_DX;

    fn set(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    fn parsed(module: &str) -> ModuleFile {
        ModuleFile::parse(module).expect("MODULE.bazel parses")
    }

    #[test]
    fn accepted_ids_read_every_tag_of_the_bound_name() {
        let module = "dx_licenses_dev = use_extension(\n    \"//core:extensions.bzl\",\n    \"dx_licenses\",\n    dev_dependency = True,\n)\ndx_licenses_dev.accept(ids = [\n    \"cuda-eula\",  # gpu\n])\ndx_licenses_dev.accept(ids = [\"android-sdk-license\"])\n# dx_licenses_dev.accept(ids = [\"windows-sdk-buildtools\"])\nother.accept(ids = [\"apple-xcode-license\"])\n";
        assert_eq!(
            accepted_license_ids(&parsed(module), RULES_DX),
            set(&["android-sdk-license", "cuda-eula"])
        );
    }

    #[test]
    fn single_quoted_strings_bind_and_accept() {
        let module = "lic = use_extension('@rules_dx//core:extensions.bzl', 'dx_licenses')\nlic.accept(ids = ['cuda-eula'])  # it's \"gpu\"\n# lic.accept(ids = ['android-sdk-license'])\n";
        assert_eq!(
            accepted_license_ids(&parsed(module), RULES_DX),
            set(&["cuda-eula"])
        );
        assert_eq!(
            render_license_accept(&parsed(module), RULES_DX, &set(&["a"])),
            "\nlic.accept(ids = [\"a\"])\n"
        );
    }

    #[test]
    fn accepted_ids_ignore_a_dx_licenses_extension_of_another_module() {
        let module = "lic = use_extension(\"@other//core:extensions.bzl\", \"dx_licenses\")\nlic.accept(ids = [\"cuda-eula\"])\n";
        assert_eq!(accepted_license_ids(&parsed(module), RULES_DX), set(&[]));
    }

    #[test]
    fn every_known_id_has_a_terms_hash() {
        for id in known_license_ids() {
            assert!(
                terms_sha256(&id).is_some_and(dx_digest::is_sha256_hex_any_case),
                "{id}"
            );
        }
        assert_eq!(terms_sha256("nope"), None);
        let pinned: BTreeSet<String> = TERMS
            .as_object()
            .expect("core/licenses/pins.json is an object")
            .keys()
            .cloned()
            .collect();
        assert_eq!(pinned, known_license_ids());
    }

    #[test]
    fn accepted_ids_skip_the_terms_hashes() {
        let hash = "a".repeat(64);
        let line = license_extension_line(RULES_DX);
        let module = format!(
            "{line}\ndx_licenses.accept(ids = [\"cuda-eula\"], terms_sha256 = {{\"cuda-eula\": \"{hash}\"}})\n"
        );
        assert_eq!(
            accepted_license_ids(&parsed(&module), RULES_DX),
            set(&["cuda-eula"])
        );
    }

    #[test]
    fn render_adds_the_extension_only_when_unbound() {
        let line = license_extension_line(RULES_DX);
        assert_eq!(
            render_license_accept(
                &parsed("module(name = \"m\")\n"),
                RULES_DX,
                &set(&["cuda-eula"])
            ),
            format!(
                "\n{line}\ndx_licenses.accept(\n    ids = [\"cuda-eula\"],\n    terms_sha256 = {{\"cuda-eula\": \"{}\"}},\n)\n",
                terms_sha256("cuda-eula").expect("cuda-eula terms")
            )
        );
        assert_eq!(
            render_license_accept(
                &parsed(
                    "lic = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\n"
                ),
                RULES_DX,
                &set(&["a", "b"])
            ),
            "lic.accept(ids = [\n    \"a\",\n    \"b\",\n])\n"
        );
        assert_eq!(
            render_license_accept(&parsed(""), RULES_DX, &BTreeSet::new()),
            ""
        );
    }

    #[test]
    fn a_renamed_rules_dx_is_written_and_read_back_under_its_name() {
        let module = "module(name = \"m\")\ninclude(\"//:deps.MODULE.bazel\")\n";
        let ids = set(&["cuda-eula"]);
        let accept = render_license_accept(&parsed(module), "dx", &ids);
        let text = format!("{module}{accept}");
        let written = parsed(&text);
        assert_eq!(
            written.extensions(),
            [("@dx//core:extensions.bzl", "dx_licenses")]
        );
        assert_eq!(accepted_license_ids(&written, "dx"), ids);
        assert_eq!(accepted_license_ids(&written, RULES_DX), set(&[]));
    }

    #[test]
    fn render_lists_two_licenses_one_per_line() {
        let line = license_extension_line(RULES_DX);
        let hash = |id| terms_sha256(id).expect("known terms");
        assert_eq!(
            render_license_accept(
                &parsed(""),
                RULES_DX,
                &set(&["cuda-eula", "visual-studio-build-tools"])
            ),
            format!(
                "{line}\ndx_licenses.accept(\n    ids = [\n        \"cuda-eula\",\n        \"visual-studio-build-tools\",\n    ],\n    terms_sha256 = {{\n        \"cuda-eula\": \"{}\",\n        \"visual-studio-build-tools\": \"{}\",\n    }},\n)\n",
                hash("cuda-eula"),
                hash("visual-studio-build-tools")
            )
        );
    }

    #[test]
    fn render_leaves_a_blank_line_unless_a_tag_of_the_extension_is_last() {
        for (last, gap) in [
            ("lic.accept(ids = [\"b\"])  # gpu\n", ""),
            ("\nuse_repo(x, \"y\")\n", "\n"),
            ("\nuse_repo(x, \"y\")\n\n", ""),
            ("lic.accept(ids = [\"b\"])\n# note\n", "\n"),
            ("\nlicense.accept(ids = [\"b\"])\n", "\n"),
        ] {
            let module = format!(
                "lic = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\n{last}"
            );
            assert_eq!(
                render_license_accept(&parsed(&module), RULES_DX, &set(&["a"])),
                format!("{gap}lic.accept(ids = [\"a\"])\n"),
                "{module}"
            );
        }
    }

    #[test]
    fn needed_licenses_follow_the_files_and_the_platform() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-licenses-");
        let root = scratch.path();
        fs::write(root.join("main.cc"), "int main() {}\n").expect("write");
        let needed = needed_licenses(&SourceTree::changing(root), "windows_x86_64").expect("scan");
        assert!(
            needed.contains(&NeededLicense {
                id: "visual-studio-build-tools".to_owned(),
                language: "cc".to_owned(),
                tools: true,
            }),
            "{needed:?}"
        );
        assert!(
            needed_licenses(&SourceTree::changing(root), "linux_x86_64")
                .expect("scan")
                .is_empty()
        );
        assert!(known_license_ids().contains("visual-studio-build-tools"));
    }

    #[test]
    fn check_tool_licenses_need_no_source_file() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-tool-licenses-");
        fs::write(scratch.path().join("main.py"), "print(1)\n").expect("write");
        let tree = SourceTree::changing(scratch.path());
        for platform in ["windows_arm64", "windows_x86_64"] {
            assert_eq!(
                needed_licenses(&tree, platform).expect("scan"),
                BTreeSet::from([NeededLicense {
                    id: "visual-studio-build-tools".to_owned(),
                    language: "cc".to_owned(),
                    tools: true,
                }])
            );
        }
        for platform in ["linux_arm64", "linux_x86_64", "macos_arm64"] {
            assert!(needed_licenses(&tree, platform).expect("scan").is_empty());
        }
    }

    #[test]
    fn cuda_sources_need_no_license_on_linux() {
        let scratch = dx_test_scratch::tempdir("dx-adopt-cuda-licenses-");
        fs::write(scratch.path().join("kernel.cu"), "__global__ void k() {}\n").expect("write");
        assert!(
            needed_licenses(&SourceTree::changing(scratch.path()), "linux_x86_64")
                .expect("scan")
                .is_empty()
        );
    }
}
