//! Composes the consumer MODULE.bazel from the one `dx init` writes.
use alloc::collections::BTreeMap;
use std::path::Path;

use dx_adopt::user_patches::{MODULES, Module, Patch, apply, plan_with};
use std::fs;

const USER_PATCHES_INCLUDE: &str = "third_party/rules_dx/rules_dx.MODULE.bazel";

const LICENSE_EXTENSION: &str =
    "dx_licenses = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")";

const LICENSE_ACCEPT: &str = "dx_licenses.accept(";

const RULES_DX_PATCHES_INCLUDE: &str = "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")";

fn starlark_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Overrides `rules_dx` with the checkout at `rules_dx`.
#[must_use]
#[inline]
pub fn local_rules_dx(rules_dx: &Path) -> String {
    format!(
        "local_path_override(\n    module_name = \"rules_dx\",\n    path = {},\n)\n",
        starlark_string(&rules_dx.to_string_lossy()),
    )
}

/// The root tags that build every `rules_dx` prebuilt from source, for a root that names `rules_dx` as `repo`.
#[must_use]
#[inline]
pub fn rules_dx_from_source(repo: &str) -> String {
    [
        ("dx_prebuilt_source", "core", "dx_prebuilt"),
        ("dx_gazelle_source", "core", "dx_gazelle"),
        ("php_launcher_source", "php", "php"),
        ("qt_launcher_source", "qt", "qt"),
    ]
    .iter()
    .fold(String::new(), |mut out, &(proxy, package, extension)| {
        out.extend([format!(
            "{proxy} = use_extension(\"@{repo}//{package}:extensions.bzl\", \"{extension}\")\n{proxy}.from_source()\n"
        )]);
        out
    })
}

/// Overrides `rules_dx` with the checkout at `rules_dx`, every prebuilt built from source.
#[must_use]
#[inline]
pub fn rules_dx_override(rules_dx: &Path) -> String {
    format!(
        "{}{}",
        local_rules_dx(rules_dx),
        rules_dx_from_source("rules_dx")
    )
}

/// The workspace rules log contexts of the modules that `module` overrides with `local_path_override`.
#[must_use]
#[inline]
pub fn local_override_repos(module: &str) -> Vec<String> {
    module
        .split("local_path_override(")
        .skip(1)
        .filter_map(|call| {
            let args = call.split_once(')').map_or(call, |(head, _)| head);
            let (_, rest) = args.split_once("module_name")?;
            let quoted = rest
                .trim_start()
                .strip_prefix('=')?
                .trim_start()
                .strip_prefix('"')?;
            let (name, _) = quoted.split_once('"')?;
            Some(format!("repository @@{name}+"))
        })
        .collect()
}

/// Drops the `module()` line and any comment or blank lines before it.
fn without_module_line(snippet: &str) -> String {
    let mut lines = snippet.lines().peekable();
    while let Some(line) = lines.peek() {
        if line.starts_with("module(") {
            let _module_line = lines.next();
            let rest: Vec<&str> = lines.collect();
            let mut body = rest.join("\n").trim_start().to_owned();
            body.push('\n');
            return body;
        }
        if !line.starts_with('#') && !line.trim().is_empty() {
            break;
        }
        let _skipped = lines.next();
    }
    snippet.to_owned()
}

/// Builds the consumer MODULE.bazel from the `MODULE.bazel` a fresh `dx init` wrote.
///
/// Its `module()` line is replaced by one named `module`.
///
/// The fragment is appended.
///
/// # Errors
///
/// Returns `Err` when the operation fails.
#[inline]
pub fn compose_module(
    snippet: &str,
    module: &str,
    repo_name: &str,
    fragment: &str,
    rules_dx: &Path,
) -> Result<String, String> {
    let snippet_text = without_module_line(snippet);
    let stripped = snippet_text.as_str();
    let needle = "bazel_dep(name = \"rules_dx\", ";
    if stripped.matches(needle).count() != 1 {
        return Err(format!(
            "dx init snippet must declare rules_dx exactly once: {stripped}"
        ));
    }
    let setup = if repo_name == "rules_dx" {
        stripped.to_owned()
    } else {
        stripped
            .replacen(
                needle,
                &format!("{needle}repo_name = {}, ", starlark_string(repo_name)),
                1,
            )
            .replace("\"@rules_dx//", &format!("\"@{repo_name}//"))
    };
    let body = format!("{}\n{}", setup.trim_end(), fragment.trim_end());
    Ok(format!(
        "module(name = {})\n\n{}\n{}{}",
        starlark_string(module),
        body,
        local_rules_dx(rules_dx),
        rules_dx_from_source(repo_name),
    ))
}

/// Gives `workspace` the `rules_dx` patches as `dx generate` does, without each `(module, file)` of `skip`.
///
/// Returns the text of the include file it wrote.
///
/// # Errors
///
/// Returns `Err` when `skip` names a patch `rules_dx` does not give, the workspace MODULE.bazel has
/// no `rules_dx` dependency, or a file cannot be written.
#[inline]
pub fn write_user_patches(workspace: &Path, skip: &[(&str, &str)]) -> Result<String, String> {
    for &(module, file) in skip {
        if !MODULES.iter().any(|known| {
            known.name == module && known.patches.iter().any(|patch| patch.file == file)
        }) {
            return Err(format!("rules_dx gives no {module} patch {file}"));
        }
    }
    let modules = MODULES.iter().map(|module| {
        if !skip.iter().any(|&(name, _)| name == module.name) {
            return module;
        }
        let patches: Vec<Patch> = module
            .patches
            .iter()
            .filter(|patch| !skip.contains(&(module.name, patch.file)))
            .map(|patch| Patch {
                file: patch.file,
                text: patch.text,
            })
            .collect();
        &*Box::leak(Box::new(Module {
            name: module.name,
            version: module.version,
            patch_strip: module.patch_strip,
            opt_in: module.opt_in,
            patches: Vec::leak(patches),
        }))
    });
    let plan = plan_with(workspace, modules).map_err(|error| error.to_string())?;
    drop(apply(workspace, &plan).map_err(|error| error.to_string())?);
    let include = workspace.join(USER_PATCHES_INCLUDE);
    fs::read_to_string(&include).map_err(|error| {
        format!(
            "dx generate wrote no {}: {error}; {}",
            include.display(),
            plan.notes.join("; ")
        )
    })
}

/// The files of `<lang>/tests/consumer/` in a consumer.json snapshot, keyed by their path under it.
///
/// # Errors
///
/// Returns `Err` when the snapshot is not a JSON object of path to text.
#[inline]
pub fn consumer_fixture(snapshot: &str, lang: &str) -> Result<BTreeMap<String, String>, String> {
    let prefix = format!("{lang}/tests/consumer/");
    let files: BTreeMap<String, String> =
        serde_json::from_str(snapshot).map_err(|error| format!("consumer snapshot: {error}"))?;
    Ok(files
        .into_iter()
        .filter_map(|(path, text)| Some((path.strip_prefix(&prefix)?.to_owned(), text)))
        .collect())
}

/// The files of the `langs` consumer fixtures in a consumer.json snapshot, keyed by workspace path.
///
/// The first language sits at the workspace root as `consumer_fixture` keeps it; each later
/// language sits under `<lang>/` without its `consumer.MODULE.bazel`.
///
/// # Errors
///
/// Returns `Err` when the snapshot is not a JSON object of path to text, a language has no
/// fixture files, or a later language's module has lines other than its license accepts.
#[inline]
pub fn consumer_fixtures(
    snapshot: &str,
    langs: &[&str],
) -> Result<BTreeMap<String, String>, String> {
    let mut files = BTreeMap::new();
    for (index, lang) in langs.iter().enumerate() {
        let fixture = consumer_fixture(snapshot, lang)?;
        if fixture.is_empty() {
            return Err(format!("{lang}/tests/consumer/ has no files"));
        }
        if index == 0 {
            files.extend(fixture);
            continue;
        }
        for (rel, text) in fixture {
            if rel == "consumer.MODULE.bazel" {
                let body = module_body(&text);
                let (accepts, rest): (Vec<&str>, Vec<&str>) = body
                    .lines()
                    .filter(|line| *line != LICENSE_EXTENSION && *line != RULES_DX_PATCHES_INCLUDE)
                    .partition(|line| line.starts_with(LICENSE_ACCEPT));
                if rest.iter().any(|line| !line.trim().is_empty()) {
                    return Err(format!(
                        "{lang}/tests/consumer/consumer.MODULE.bazel has module lines; only the first language may"
                    ));
                }
                if !accepts.is_empty() {
                    let module = files.entry("consumer.MODULE.bazel".to_owned()).or_default();
                    if !module.lines().any(|line| line == LICENSE_EXTENSION) {
                        module.push_str(LICENSE_EXTENSION);
                        module.push('\n');
                    }
                    for accept in accepts {
                        module.push_str(accept);
                        module.push('\n');
                    }
                }
                continue;
            }
            files.extend([(format!("{lang}/{rel}"), text)]);
        }
    }
    Ok(files)
}

/// The fixture module without its comments, `module` and `bazel_dep` lines, which the nested
/// consumer writes.
#[must_use]
#[inline]
pub fn module_body(module: &str) -> String {
    module
        .lines()
        .filter(|line| {
            let trimmed = line.trim_start();
            !trimmed.starts_with('#')
                && !trimmed.starts_with("module(")
                && !trimmed.starts_with("bazel_dep(")
        })
        .fold(String::new(), |mut out, line| {
            out.extend([format!("{line}\n")]);
            out
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SNIPPET: &str = "bazel_dep(name = \"rules_dx\", version = \"0.0.0\")\nbazel_dep(name = \"rules_cc\", version = \"0.2.22\")\nregister_toolchains(\"@llvm//toolchain:all\")\n";

    const CONSUMER: &str =
        "module(name = \"m\")\n\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";

    #[test]
    fn compose_module_points_snippet_labels_at_the_repo_name() {
        let snippet = format!(
            "{SNIPPET}dx_licenses = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\n"
        );
        let module =
            compose_module(&snippet, "m", "my_dx", "", Path::new("/src")).expect("composes");
        assert!(module.contains("use_extension(\"@my_dx//core:extensions.bzl\""));
        assert!(!module.contains("\"@rules_dx//"));
    }

    #[test]
    fn local_override_repos_names_one_override() {
        let module = format!(
            "bazel_dep(name = \"rules_dx\")\n{}",
            rules_dx_override(Path::new("/src"))
        );
        assert_eq!(local_override_repos(&module), ["repository @@rules_dx+"]);
    }

    #[test]
    fn local_override_repos_names_each_override() {
        let module = "local_path_override(module_name = \"a\", path = \"/a\")\nlocal_path_override(\n    path = \"/b\",\n    module_name=\"b\",\n)\n";
        assert_eq!(
            local_override_repos(module),
            ["repository @@a+", "repository @@b+"]
        );
    }

    #[test]
    fn local_override_repos_is_empty_without_overrides() {
        assert_eq!(local_override_repos(SNIPPET), Vec::<String>::new());
    }

    #[test]
    fn local_override_repos_ignores_archive_overrides() {
        let module = "archive_override(\n    module_name = \"rules_flutter\",\n    urls = [\"https://x\"],\n)\n";
        assert_eq!(local_override_repos(module), Vec::<String>::new());
    }

    #[test]
    fn rules_dx_override_builds_every_prebuilt_from_source() {
        let module = rules_dx_override(Path::new("/src"));
        for extension in [
            "dx_prebuilt_source = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_prebuilt\")\ndx_prebuilt_source.from_source()\n",
            "dx_gazelle_source = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_gazelle\")\ndx_gazelle_source.from_source()\n",
            "php_launcher_source = use_extension(\"@rules_dx//php:extensions.bzl\", \"php\")\nphp_launcher_source.from_source()\n",
            "qt_launcher_source = use_extension(\"@rules_dx//qt:extensions.bzl\", \"qt\")\nqt_launcher_source.from_source()\n",
        ] {
            assert!(module.contains(extension), "{module}");
        }
    }

    #[test]
    fn module_renames_rules_dx_and_overrides_it_locally() {
        let module = compose_module(
            SNIPPET,
            "hermetic_consumer",
            "my_dx",
            "bazel_dep(name = \"googletest\", version = \"1.18.0\")\n",
            Path::new("/src/rules dx"),
        )
        .unwrap();
        assert_eq!(
            module,
            format!(
                "module(name = \"hermetic_consumer\")\n\nbazel_dep(name = \"rules_dx\", repo_name = \"my_dx\", version = \"0.0.0\")\nbazel_dep(name = \"rules_cc\", version = \"0.2.22\")\nregister_toolchains(\"@llvm//toolchain:all\")\nbazel_dep(name = \"googletest\", version = \"1.18.0\")\nlocal_path_override(\n    module_name = \"rules_dx\",\n    path = \"/src/rules dx\",\n)\n{}",
                rules_dx_from_source("my_dx"),
            )
        );
    }

    #[test]
    fn user_patches_are_the_ones_dx_generate_gives_without_the_skipped_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("MODULE.bazel"), CONSUMER).unwrap();
        let include =
            write_user_patches(dir.path(), &[("apple_support", "toolchains_gate.patch")]).unwrap();
        assert!(
            include.contains("module_name = \"apple_support\""),
            "{include}"
        );
        let patches = dir.path().join("third_party/rules_dx");
        assert!(
            patches
                .join("apple_support.macos_x86_64_adhoc_codesign.patch")
                .is_file()
        );
        assert!(!patches.join("apple_support.toolchains_gate.patch").exists());
        assert!(!patches.join("rules_flutter.lock_extension.patch").exists());
        assert!(!patches.join("windows_support.pins.patch").exists());
        let _include = write_user_patches(dir.path(), &[]).unwrap();
        assert!(
            patches
                .join("apple_support.toolchains_gate.patch")
                .is_file()
        );
        let module = fs::read_to_string(dir.path().join("MODULE.bazel")).unwrap();
        assert_eq!(
            module.matches(RULES_DX_PATCHES_INCLUDE).count(),
            1,
            "{module}"
        );
    }

    #[test]
    fn user_patches_keep_the_include_a_fixture_has() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("MODULE.bazel"),
            format!("{CONSUMER}{RULES_DX_PATCHES_INCLUDE}\n"),
        )
        .unwrap();
        let _include = write_user_patches(dir.path(), &[]).unwrap();
        let module = fs::read_to_string(dir.path().join("MODULE.bazel")).unwrap();
        assert_eq!(
            module.matches(RULES_DX_PATCHES_INCLUDE).count(),
            1,
            "{module}"
        );
    }

    #[test]
    fn user_patches_refuse_an_unknown_skip_and_a_module_without_rules_dx() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("MODULE.bazel"), CONSUMER).unwrap();
        let error = write_user_patches(dir.path(), &[("apple_support", "gone.patch")]).unwrap_err();
        assert!(error.contains("gone.patch"), "{error}");
        fs::write(dir.path().join("MODULE.bazel"), "module(name = \"m\")\n").unwrap();
        let _failure = write_user_patches(dir.path(), &[]).unwrap_err();
    }

    #[test]
    fn module_replaces_the_init_module_line() {
        let written = format!("module(name = \"my_project\")\n\n{SNIPPET}");
        let module = compose_module(&written, "m", "rules_dx", "", Path::new("/s")).unwrap();
        assert!(
            module.starts_with("module(name = \"m\")\n\nbazel_dep("),
            "{module}"
        );
        assert_eq!(module.matches("module(name").count(), 1);
    }

    #[test]
    fn module_replaces_the_init_module_line_after_a_comment_header() {
        let written = format!(
            "# dx: yours; dx adds its missing lines\nmodule(name = \"my_project\")\n\n{SNIPPET}"
        );
        let module = compose_module(&written, "m", "rules_dx", "", Path::new("/s")).unwrap();
        assert!(
            module.starts_with("module(name = \"m\")\n\nbazel_dep("),
            "{module}"
        );
        assert_eq!(module.matches("module(name").count(), 1);
    }

    #[test]
    fn module_keeps_the_default_name_unrenamed() {
        let module = compose_module(SNIPPET, "m", "rules_dx", "", Path::new("/src")).unwrap();
        assert!(module.contains("bazel_dep(name = \"rules_dx\", version = \"0.0.0\")"));
        assert!(!module.contains("repo_name"));
    }

    #[test]
    fn module_escapes_quotes_in_the_override_path() {
        let module = compose_module(SNIPPET, "m", "my_dx", "", Path::new("/a\"b\\c")).unwrap();
        assert!(module.contains("path = \"/a\\\"b\\\\c\","), "{module}");
    }

    #[test]
    fn module_rejects_a_snippet_without_exactly_one_rules_dx() {
        let missing = compose_module(
            "bazel_dep(name = \"rules_cc\")\n",
            "m",
            "x",
            "",
            Path::new("/"),
        );
        assert!(missing.unwrap_err().contains("exactly once"));
        let twice = format!("{SNIPPET}{SNIPPET}");
        let _failure = compose_module(&twice, "m", "x", "", Path::new("/")).unwrap_err();
    }

    #[test]
    fn module_appends_the_fragment_after_the_snippet() {
        let fragment = "register_toolchains(\"@x//:all\")\n";
        let module = compose_module(SNIPPET, "m", "my_dx", fragment, Path::new("/src")).unwrap();
        assert!(
            module.find("@llvm//toolchain:all").unwrap() < module.find("@x").unwrap(),
            "{module}"
        );
    }

    #[test]
    fn consumer_fixture_keeps_one_language_under_its_relative_path() {
        let snapshot =
            r#"{"go/tests/consumer/BUILD.bazel": "a", "rust/tests/consumer/BUILD.bazel": "b"}"#;
        let files = consumer_fixture(snapshot, "go").expect("parses");
        assert_eq!(
            files,
            BTreeMap::from([("BUILD.bazel".to_owned(), "a".to_owned())])
        );
        let _failure = consumer_fixture("[]", "go").unwrap_err();
    }

    #[test]
    fn consumer_fixtures_put_later_languages_under_their_name() {
        let snapshot = r##"{
            "java/tests/consumer/BUILD.bazel": "j",
            "java/tests/consumer/consumer.MODULE.bazel": "module(name = \"m\")\n",
            "kotlin/tests/consumer/BUILD.bazel": "k",
            "kotlin/tests/consumer/consumer.MODULE.bazel": "# yours\nmodule(name = \"m\")\n\nbazel_dep(name = \"rules_dx\", version = \"0\")\ninclude(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n"
        }"##;
        let files = consumer_fixtures(snapshot, &["java", "kotlin"]).expect("composes");
        assert_eq!(
            files.keys().map(String::as_str).collect::<Vec<_>>(),
            ["BUILD.bazel", "consumer.MODULE.bazel", "kotlin/BUILD.bazel"]
        );
        assert_eq!(files["kotlin/BUILD.bazel"], "k");
    }

    #[test]
    fn consumer_fixtures_refuse_module_lines_of_a_later_language() {
        let snapshot = r#"{
            "java/tests/consumer/BUILD.bazel": "j",
            "go/tests/consumer/BUILD.bazel": "g",
            "go/tests/consumer/consumer.MODULE.bazel": "go = use_extension(\"x\", \"go\")\n"
        }"#;
        let error = consumer_fixtures(snapshot, &["java", "go"]).expect_err("module lines");
        assert!(
            error.contains("go/tests/consumer/consumer.MODULE.bazel"),
            "{error}"
        );
        let _files = consumer_fixtures(snapshot, &["go", "java"]).unwrap();
    }

    #[test]
    fn consumer_fixtures_carry_the_license_accepts_of_a_later_language() {
        let snapshot = r#"{
            "go/tests/consumer/BUILD.bazel": "g",
            "go/tests/consumer/consumer.MODULE.bazel": "module(name = \"m\")\n",
            "cc/tests/consumer/BUILD.bazel": "c",
            "cc/tests/consumer/consumer.MODULE.bazel": "module(name = \"m\")\ndx_licenses = use_extension(\"@rules_dx//core:extensions.bzl\", \"dx_licenses\")\ndx_licenses.accept(ids = [\"vs\"])\n"
        }"#;
        let files = consumer_fixtures(snapshot, &["go", "cc"]).expect("composes");
        assert_eq!(
            module_body(&files["consumer.MODULE.bazel"]),
            format!("{LICENSE_EXTENSION}\ndx_licenses.accept(ids = [\"vs\"])\n")
        );
    }

    #[test]
    fn consumer_fixtures_refuse_a_missing_language() {
        let snapshot = r#"{"java/tests/consumer/BUILD.bazel": "j"}"#;
        let error = consumer_fixtures(snapshot, &["java", "scala"]).expect_err("no scala");
        assert!(error.contains("scala/tests/consumer/"), "{error}");
    }

    #[test]
    fn module_body_drops_the_lines_the_consumer_writes() {
        let module = "# yours\nmodule(name = \"m\")\nbazel_dep(name = \"rules_dx\", version = \"0\")\ninclude(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\ngo = use_extension(\"x\", \"go\")\n";
        assert_eq!(
            module_body(module),
            "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\ngo = use_extension(\"x\", \"go\")\n"
        );
    }
}
