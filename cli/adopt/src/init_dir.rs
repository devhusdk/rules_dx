use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use dx_module_bazel::ModuleFile;
use dx_path::state::{CACHE_DIR, DX_DIR};
use dx_portable_name::is_reserved_device;

use super::{AdoptError, DX_VERSION};
use crate::Ownership;
use crate::scaffold::{FileKind, ScaffoldFile, with_header};

pub const DEFAULT_INIT_MODULE: &str = "my_project";

fn segment_reason(segment: &str) -> Option<String> {
    if segment.is_empty() || segment == "." || segment == ".." {
        return Some(
            "directories stay inside the current directory (no empty, '.' or '..' segments)"
                .to_owned(),
        );
    }
    if segment.chars().any(char::is_control) {
        return Some("directories never contain control characters".to_owned());
    }
    if segment.contains(['<', '>', ':', '"', '|', '?', '*']) {
        return Some("directories never contain '<', '>', ':', '\"', '|', '?' or '*'".to_owned());
    }
    if segment.contains(['%', '$', '`']) {
        return Some(
            "directories never contain '%', '$' or '`' (a shell expands them in a pasted command); rename it, or run `dx init` inside it"
                .to_owned(),
        );
    }
    if segment.ends_with(' ') || segment.ends_with('.') {
        return Some("directory segments never end with a space or '.'".to_owned());
    }
    if is_reserved_device(segment) {
        return Some(format!(
            "directory segment {segment:?} is a reserved device name"
        ));
    }
    None
}

#[inline]
pub fn validate_init_dir(dir: &str) -> Result<String, AdoptError> {
    if dir.is_empty() || dir == "." {
        return Ok(String::new());
    }
    let refused = |reason: &str| AdoptError::InitInvalidDir {
        dir: dir.to_owned(),
        reason: reason.to_owned(),
    };
    if dir.contains('\\') {
        return Err(refused(
            "directories never contain '\\' (use '/' for nesting)",
        ));
    }
    let bytes = dir.as_bytes();
    if dir.starts_with('/') || matches!(bytes, &[first, b':', ..] if first.is_ascii_alphabetic()) {
        return Err(refused(
            "directories stay inside the current directory (no absolute paths)",
        ));
    }
    let unprefixed = dir.strip_prefix("./").unwrap_or(dir);
    let trimmed = unprefixed.strip_suffix('/').unwrap_or(unprefixed);
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    for segment in trimmed.split('/') {
        if let Some(reason) = segment_reason(segment) {
            return Err(refused(&reason));
        }
    }
    Ok(trimmed.to_owned())
}

#[must_use]
#[inline]
pub fn init_dir_module(dir: &str) -> String {
    let Some(stem) = dir.rsplit('/').next().filter(|stem| !stem.is_empty()) else {
        return DEFAULT_INIT_MODULE.to_owned();
    };
    let mut folded = String::with_capacity(stem.len());
    let mut gap = true;
    for ch in stem.to_lowercase().chars() {
        let keep = ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_';
        match (keep, gap) {
            (true, _) => {
                folded.push(ch);
                gap = true;
            }
            (false, true) => {
                folded.push('_');
                gap = false;
            }
            (false, false) => {}
        }
    }
    folded
        .trim_start_matches(|ch: char| !ch.is_ascii_lowercase())
        .trim_end_matches(['-', '_', '.'])
        .to_owned()
}

#[must_use]
#[inline]
pub fn is_fresh_dir(root: &Path) -> bool {
    fresh_blocker(root).is_none()
}

#[must_use]
#[inline]
pub fn fresh_blocker(root: &Path) -> Option<String> {
    match fs::read_dir(root) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let blocks = match name.as_str() {
                    ".git" | ".bazelversion" | CACHE_DIR | DX_DIR => false,
                    "MODULE.bazel" => !is_fresh_module(&entry.path()),
                    _ => !is_repo_file(&name),
                };
                blocks.then(|| {
                    if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                        format!("{name}/")
                    } else {
                        name
                    }
                })
            })
            .min(),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(_) => Some(".".to_owned()),
    }
}

fn is_repo_file(name: &str) -> bool {
    name.starts_with("README")
        || name.starts_with("LICENSE")
        || matches!(
            name,
            ".gitignore" | ".gitattributes" | ".editorconfig" | ".github" | ".gitlab-ci.yml"
        )
}

fn is_fresh_module(path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    let header = with_header(Ownership::Lines, "MODULE.bazel", "");
    let Some(module) = text
        .strip_prefix(header.as_str())
        .unwrap_or(&text)
        .strip_prefix("module(name = \"")
        .and_then(|rest| rest.split_once('"'))
        .map(|(name, _)| name)
    else {
        return false;
    };
    let Some(rest) = text.strip_prefix(&fresh_module_file(module).content) else {
        return false;
    };
    rest.trim().is_empty()
        || ModuleFile::parse(rest)
            .is_ok_and(|added| added.is_only_release_override(DX_VERSION, None))
}

#[must_use]
#[inline]
pub fn fresh_module_file(module: &str) -> ScaffoldFile {
    ScaffoldFile {
        content: with_header(
            Ownership::Lines,
            "MODULE.bazel",
            &format!(
                "module(name = \"{module}\")\n\nbazel_dep(name = \"rules_dx\", version = \"{DX_VERSION}\")\n"
            ),
        ),
        kind: FileKind::WriteOnce,
        path: "MODULE.bazel".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_directory_spellings_mean_no_subdirectory() {
        for dir in ["", ".", "./"] {
            assert_eq!(validate_init_dir(dir).expect(dir), "");
        }
        assert_eq!(init_dir_module(""), DEFAULT_INIT_MODULE);
    }

    #[test]
    fn nested_directories_keep_their_segments() {
        assert_eq!(
            validate_init_dir("teams/demo").expect("nested"),
            "teams/demo"
        );
        assert_eq!(validate_init_dir("./demo/").expect("trimmed"), "demo");
    }

    #[test]
    fn directories_reject_escape_and_hostile_shapes() {
        for hostile in [
            "../evil",
            "a/../../evil",
            "/tmp/absolute",
            "C:/absolute",
            "C:\\absolute",
            "a\\b",
            "a//b",
            "..",
            "a/.",
            "with\nnewline",
            "with\"quote",
            "with*star",
            "with:colon",
            "endswith ",
            "endswith.",
            "nul",
            "teams/COM1.txt",
        ] {
            let error = validate_init_dir(hostile).expect_err(hostile);
            assert!(
                error
                    .to_string()
                    .starts_with("invalid directory for dx init: "),
                "{error}"
            );
        }
    }

    #[test]
    fn directories_refuse_what_a_shell_expands() {
        for name in ["%NAME%", "$x", "teams/$(cmd)", "`cmd`"] {
            assert_eq!(
                validate_init_dir(name).expect_err(name).to_string(),
                format!(
                    "invalid directory for dx init: {name:?}: directories never contain '%', '$' or '`' (a shell expands them in a pasted command); rename it, or run `dx init` inside it"
                )
            );
        }
    }

    #[test]
    fn reserved_device_segments_match_the_host_list() {
        for reserved in ["com\u{b9}", "teams/LPT\u{b3}.log", "nul .x", "Con"] {
            let error = validate_init_dir(reserved).expect_err(reserved);
            assert!(
                error.to_string().contains("is a reserved device name"),
                "{error}"
            );
        }
        assert_eq!(
            validate_init_dir("console").expect("not a device"),
            "console"
        );
    }

    #[test]
    fn module_name_folds_the_last_segment() {
        assert_eq!(init_dir_module("demo"), "demo");
        assert_eq!(init_dir_module("teams/My App"), "my_app");
        assert_eq!(init_dir_module("_hidden_"), "hidden");
        assert_eq!(init_dir_module("+++"), "");
    }

    #[test]
    fn module_name_starts_with_a_letter() {
        assert_eq!(init_dir_module("2024-app"), "app");
        assert_eq!(init_dir_module("teams/1st.try"), "st.try");
        assert_eq!(init_dir_module("123"), "");
    }

    #[test]
    fn fresh_means_missing_or_only_git() {
        let scratch = dx_test_scratch::tempdir("dx-init-fresh-");
        let root = scratch.path().join("ws");
        assert!(is_fresh_dir(&root));
        fs::create_dir_all(root.join(".git")).expect("git");
        assert!(is_fresh_dir(&root));
        fs::create_dir_all(root.join("src")).expect("src");
        assert!(!is_fresh_dir(&root));
        assert_eq!(fresh_blocker(&root).as_deref(), Some("src/"));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn repository_files_do_not_make_a_directory_an_adopt() {
        let scratch = dx_test_scratch::tempdir("dx-init-repo-files-");
        let root = scratch.path();
        for name in [
            "README.md",
            "LICENSE",
            ".gitignore",
            ".gitattributes",
            ".editorconfig",
        ] {
            fs::write(root.join(name), "x\n").expect(name);
        }
        fs::create_dir_all(root.join(".github")).expect("github");
        assert!(is_fresh_dir(root));
        fs::write(root.join("notes.txt"), "mine\n").expect("notes");
        assert!(!is_fresh_dir(root));
        assert_eq!(fresh_blocker(root).as_deref(), Some("notes.txt"));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn fresh_survives_an_interrupted_init_but_not_an_edited_module() {
        let scratch = dx_test_scratch::tempdir("dx-init-interrupted-");
        let root = scratch.path();
        let module = fresh_module_file("demo").content;
        fs::write(root.join("MODULE.bazel"), &module).expect("module");
        assert!(is_fresh_dir(root));
        fs::write(root.join(".bazelversion"), "9.0.0\n").expect("version");
        assert!(is_fresh_dir(root));
        fs::write(root.join("MODULE.bazel"), format!("{module}# mine\n")).expect("edit");
        assert!(!is_fresh_dir(root));
        scratch.close().expect("cleanup");
    }

    #[test]
    fn fresh_module_depends_on_rules_dx() {
        let module = fresh_module_file("demo");
        assert_eq!(module.path, "MODULE.bazel");
        assert!(!module.content.contains("include("));
        assert!(module.content.contains(&format!(
            "bazel_dep(name = \"rules_dx\", version = \"{DX_VERSION}\")"
        )));
        assert!(
            module
                .content
                .starts_with("# dx: yours; dx adds its missing lines\nmodule(name = \"demo\")\n")
        );
    }
}
