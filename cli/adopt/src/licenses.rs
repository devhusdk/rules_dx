use alloc::collections::BTreeSet;
use std::env::consts::{ARCH, OS};
use std::path::Path;
use std::sync::LazyLock;

use serde_json::Value;

use crate::families::file_extensions;
use crate::status::host_name;

/// License extension line.
pub const LICENSE_EXTENSION_LINE: &str =
    "dx_licenses = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")";

const LICENSE_TERMS: &str = include_str!("../../../core/licenses/pins.json");

static TERMS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(LICENSE_TERMS).unwrap_or_default());

/// Needed license.
#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd)]
pub struct NeededLicense {
    /// Id.
    pub id: String,
    /// Language.
    pub language: String,
}

#[derive(Clone, Copy, Default)]
struct Strings {
    escaped: bool,
    open: Option<char>,
}

impl Strings {
    const fn code(&mut self, ch: char) -> bool {
        match self.open {
            Some(_) if self.escaped => self.escaped = false,
            Some(_) if ch == '\\' => self.escaped = true,
            Some(quote) if ch == quote => self.open = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => self.open = Some(ch),
            None => return true,
        }
        false
    }
}

/// Terms sha256.
#[must_use]
#[inline]
pub fn terms_sha256(id: &str) -> Option<&'static str> {
    TERMS.get(id)?.get("terms_sha256")?.as_str()
}

fn is_sha256(word: &str) -> bool {
    word.len() == 64 && word.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Known license ids.
#[must_use]
#[inline]
pub fn known_license_ids() -> BTreeSet<String> {
    dx_families::licenses()
        .iter()
        .flat_map(|entry| entry.licenses.iter().map(|license| license.id.clone()))
        .collect()
}

/// Host platform.
#[must_use]
#[inline]
pub fn host_platform() -> Option<&'static str> {
    host_name(OS, ARCH)
}

/// Needed licenses.
#[must_use]
#[inline]
pub fn needed_licenses(root: &Path, platform: &str) -> BTreeSet<NeededLicense> {
    let marks = file_extensions(root);
    dx_families::licenses()
        .iter()
        .filter(|entry| entry.marks.iter().any(|mark| marks.contains(mark)))
        .flat_map(|entry| {
            entry
                .licenses
                .iter()
                .filter(|license| {
                    license
                        .platforms
                        .iter()
                        .any(|candidate| candidate == platform)
                })
                .map(|license| NeededLicense {
                    id: license.id.clone(),
                    language: entry.language.clone(),
                })
        })
        .collect()
}

fn strip_comment(line: &str) -> &str {
    let mut strings = Strings::default();
    for (index, ch) in line.char_indices() {
        if strings.code(ch) && ch == '#' {
            return line.get(..index).unwrap_or(line);
        }
    }
    line
}

fn call_body(text: &str) -> &str {
    let mut depth = 1usize;
    for (index, ch) in text.char_indices() {
        match ch {
            '(' => depth = depth.saturating_add(1),
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return text.get(..index).unwrap_or_default();
                }
            }
            _ => {}
        }
    }
    text
}

fn quoted(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut strings = Strings::default();
    let mut current: Option<String> = None;
    for ch in text.chars() {
        let was_open = strings.open.is_some();
        let escaping = strings.escaped;
        let _is_code = strings.code(ch);
        match (was_open, strings.open.is_some()) {
            (false, true) => current = Some(String::new()),
            (true, false) => found.extend(current.take()),
            (true, true) if escaping || ch != '\\' => {
                if let Some(value) = current.as_mut() {
                    value.push(ch);
                }
            }
            _ => {}
        }
    }
    found
}

fn extension_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("use_extension(") {
        let body = call_body(after);
        let start = before.rfind('\n').map_or(0, |line| line.saturating_add(1));
        if let Some((name, _)) = before.get(start..).unwrap_or_default().split_once('=')
            && quoted(body).iter().any(|word| word == "dx_licenses")
        {
            names.push(name.trim().to_owned());
        }
        rest = after;
    }
    names
}

/// Accepted license ids.
#[inline]
pub fn accepted_license_ids(module: &str) -> BTreeSet<String> {
    let text: String = module
        .lines()
        .map(strip_comment)
        .collect::<Vec<_>>()
        .join("\n");
    let mut ids = BTreeSet::new();
    for name in extension_names(&text) {
        let call = format!("{name}.accept(");
        let mut rest = text.as_str();
        while let Some((before, after)) = rest.split_once(call.as_str()) {
            let boundary = before
                .chars()
                .next_back()
                .is_none_or(|ch| !(ch.is_alphanumeric() || ch == '_' || ch == '.'));
            if boundary {
                ids.extend(
                    quoted(call_body(after))
                        .into_iter()
                        .filter(|word| !is_sha256(word)),
                );
            }
            rest = after;
        }
    }
    ids
}

/// Render license accept.
#[inline]
pub fn render_license_accept(module: &str, ids: &BTreeSet<String>) -> String {
    if ids.is_empty() {
        return String::new();
    }
    let text: String = module
        .lines()
        .map(strip_comment)
        .collect::<Vec<_>>()
        .join("\n");
    let mut lines = String::new();
    let name = extension_names(&text)
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            lines.push_str(LICENSE_EXTENSION_LINE);
            lines.push('\n');
            "dx_licenses".to_owned()
        });
    let list: Vec<String> = ids.iter().map(|id| format!("\"{id}\"")).collect();
    let pins: Vec<String> = ids
        .iter()
        .filter_map(|id| terms_sha256(id).map(|hash| format!("\"{id}\": \"{hash}\"")))
        .collect();
    if pins.is_empty() {
        lines = format!("{lines}{name}.accept(ids = [{}])\n", list.join(", "));
    } else {
        lines = format!(
            "{lines}{name}.accept(ids = [{}], terms_sha256 = {{{}}})\n",
            list.join(", "),
            pins.join(", ")
        );
    }
    lines
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn set(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn accepted_ids_read_every_tag_of_the_bound_name() {
        let module = "dx_licenses_dev = use_extension(\n    \"//core:extensions.bzl\",\n    \"dx_licenses\",\n    dev_dependency = True,\n)\ndx_licenses_dev.accept(ids = [\n    \"cuda-eula\",  # gpu\n])\ndx_licenses_dev.accept(ids = [\"android-sdk-license\"])\n# dx_licenses_dev.accept(ids = [\"windows-sdk-buildtools\"])\nother.accept(ids = [\"apple-xcode-license\"])\n";
        assert_eq!(
            accepted_license_ids(module),
            set(&["android-sdk-license", "cuda-eula"])
        );
    }

    #[test]
    fn single_quoted_strings_bind_and_accept() {
        let module = "lic = use_extension('@rules_dx//core:extensions.bzl', 'dx_licenses')\nlic.accept(ids = ['cuda-eula'])  # it's \"gpu\"\n# lic.accept(ids = ['android-sdk-license'])\n";
        assert_eq!(accepted_license_ids(module), set(&["cuda-eula"]));
        assert_eq!(
            render_license_accept(module, &set(&["a"])),
            "lic.accept(ids = [\"a\"])\n"
        );
    }

    #[test]
    fn quoted_reads_escapes_and_the_other_quote() {
        assert_eq!(
            quoted(r#"'a"b', "c'd", 'e\'f', "g\\""#),
            ["a\"b", "c'd", "e'f", "g\\"]
        );
        assert_eq!(strip_comment("x = 'a#b' # c"), "x = 'a#b' ");
    }

    #[test]
    fn every_known_id_has_a_terms_hash() {
        for id in known_license_ids() {
            assert!(terms_sha256(&id).is_some_and(is_sha256), "{id}");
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
        let module = format!(
            "{LICENSE_EXTENSION_LINE}\ndx_licenses.accept(ids = [\"cuda-eula\"], terms_sha256 = {{\"cuda-eula\": \"{hash}\"}})\n"
        );
        assert_eq!(accepted_license_ids(&module), set(&["cuda-eula"]));
    }

    #[test]
    fn render_adds_the_extension_only_when_unbound() {
        assert_eq!(
            render_license_accept("module(name = \"m\")\n", &set(&["cuda-eula"])),
            format!(
                "{LICENSE_EXTENSION_LINE}\ndx_licenses.accept(ids = [\"cuda-eula\"], terms_sha256 = {{\"cuda-eula\": \"{}\"}})\n",
                terms_sha256("cuda-eula").expect("cuda-eula terms")
            )
        );
        assert_eq!(
            render_license_accept(
                "lic = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\n",
                &set(&["a", "b"])
            ),
            "lic.accept(ids = [\"a\", \"b\"])\n"
        );
        assert_eq!(render_license_accept("", &BTreeSet::new()), "");
    }

    #[test]
    fn needed_licenses_follow_the_files_and_the_platform() {
        let scratch = dx_test_scratch::scratch("dx-adopt-licenses-").unwrap();
        let root = scratch.path();
        fs::write(root.join("main.cc"), "int main() {}\n").expect("write");
        let needed = needed_licenses(root, "windows_x86_64");
        assert!(
            needed.contains(&NeededLicense {
                id: "visual-studio-build-tools".to_owned(),
                language: "cc".to_owned(),
            }),
            "{needed:?}"
        );
        assert!(needed_licenses(root, "linux_x86_64").is_empty());
        assert!(known_license_ids().contains("visual-studio-build-tools"));
    }

    #[test]
    fn cuda_sources_need_no_license_on_linux() {
        let scratch = dx_test_scratch::scratch("dx-adopt-cuda-licenses-").unwrap();
        fs::write(scratch.path().join("kernel.cu"), "__global__ void k() {}\n").expect("write");
        assert!(needed_licenses(scratch.path(), "linux_x86_64").is_empty());
    }
}
