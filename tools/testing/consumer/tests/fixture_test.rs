extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use dx_adopt::render_license_accept;
use dx_module_bazel::{ModuleFile, RULES_DX};

const STORED_MODULE: &str = "consumer.MODULE.bazel";

const CORE_LOAD: &str = "load(\"@rules_dx//core:defs.bzl\"";

const VERSION_SLOT: &str = "{version}";

const WORKSPACE: &str = "consumer";

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn written(rel: &str) -> bool {
    rel == STORED_MODULE || base(rel) == "BUILD.bazel"
}

fn workspace_path(rel: &str) -> &str {
    if rel == STORED_MODULE {
        "MODULE.bazel"
    } else {
        rel
    }
}

fn fixture(lang: &str) -> Result<BTreeMap<String, String>, String> {
    let snapshot = dx_testing::rlocation(dx_testing::env_text("DX_CONSUMER_JSON").trim())
        .map_err(|error| format!("DX_CONSUMER_JSON: {error}"))?;
    let files: BTreeMap<String, String> = serde_json::from_str(&dx_testing::read(&snapshot))
        .map_err(|error| format!("{}: {error}", snapshot.display()))?;
    let prefix = format!("{lang}/tests/consumer/");
    Ok(files
        .into_iter()
        .filter_map(|(path, text)| Some((path.strip_prefix(&prefix)?.to_owned(), text)))
        .collect())
}

fn workspace(files: &BTreeMap<String, String>) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir(WORKSPACE);
    let root = scratch.path().join(WORKSPACE);
    for (rel, text) in files {
        if !written(rel) {
            dx_testing::write(&root.join(rel), text);
        }
    }
    scratch
}

fn accepted_ids(files: &BTreeMap<String, String>) -> Vec<String> {
    let module = files.get(STORED_MODULE).map_or("", String::as_str);
    module
        .split("ids = [")
        .skip(1)
        .filter_map(|tail| tail.split_once(']').map(|(ids, _)| ids))
        .flat_map(|ids| ids.split('"').skip(1).step_by(2))
        .map(str::to_owned)
        .collect()
}

fn run_dx(root: &Path, args: &[&str]) -> Result<dx_testing::Run, String> {
    let home_dir = root.with_file_name("home");
    fs::create_dir_all(&home_dir).map_err(|error| format!("{}: {error}", home_dir.display()))?;
    let dx = dx_testing::dx_binary();
    let bin_dir = root.with_file_name("bin");
    drop(dx_testing::fake_generate_bazel_path(
        &bin_dir,
        &dx_testing::env_file("DX_FAKE_GENERATE"),
    ));
    let bin = dx_test_git::path_with_git([bin_dir])
        .into_string()
        .map_err(|path| format!("PATH is not UTF-8: {}", path.display()))?;
    let gazelle_bin = dx_testing::resolve_runfiles(&dx_testing::env_text("DX_GAZELLE_BIN"));
    let gazelle = dx_testing::path_text(&gazelle_bin);
    let gazelle_args = dx_testing::env_text("DX_FAKE_GAZELLE_ARGS");
    let releases = dx_testing::http::unpublished_release_base();
    let envs = [
        ("DX_RELEASE_BASE_URL", releases.as_str()),
        ("DX_FAKE_GAZELLE", gazelle.as_str()),
        ("DX_FAKE_GAZELLE_ARGS", gazelle_args.as_str()),
        ("PATH", bin.as_str()),
    ];
    let mut command = dx_testing::command_for(&dx, &envs)
        .map_err(|error| format!("{}: {error}", dx.display()))?;
    let _unused = dx_testing::hermetic_env(&mut command, &home_dir)
        .current_dir(root)
        .args(args);
    dx_testing::run_command(&mut command).map_err(|error| format!("dx {}: {error}", args.join(" ")))
}

fn init(root: &Path, licenses: &[String]) -> Result<dx_testing::Run, String> {
    let workspace = dx_testing::path_text(root);
    let accepts = licenses
        .iter()
        .flat_map(|id| ["--accept-license", id.as_str()]);
    let args: Vec<&str> = ["init", "--apply", "--workspace", &workspace]
        .into_iter()
        .chain(accepts)
        .chain(dx_testing::cli::host_license_args())
        .collect();
    run_dx(root, &args)
}

fn without_licenses(module: &str, added: &[&str], stored: &[String]) -> String {
    let (before, block) = module
        .split_once("\ndx_licenses = ")
        .unwrap_or_else(|| panic!("dx init writes no license block\n{module}"));
    let (block, after) = block
        .split_once("\n)\n")
        .unwrap_or_else(|| panic!("the license block does not end\n{module}"));
    for id in added {
        assert!(block.contains(id), "{id} is not accepted\n{module}");
    }
    let parsed = ModuleFile::parse(before)
        .unwrap_or_else(|error| panic!("MODULE.bazel does not parse: {error}\n{module}"));
    let ids = stored.iter().cloned().collect();
    let kept = render_license_accept(&parsed, RULES_DX, &ids);
    format!("{before}{kept}{after}")
}

fn drop_host_licenses(root: &Path, stored: &[String]) {
    let added: Vec<&str> = dx_testing::cli::HOST_LICENSES
        .iter()
        .copied()
        .filter(|id| !stored.iter().any(|have| have == id))
        .collect();
    if added.is_empty() {
        return;
    }
    let path = root.join("MODULE.bazel");
    let module = dx_testing::read(&path);
    dx_testing::write(&path, without_licenses(&module, &added, stored));
}

struct ModuleTemplate {
    path: String,
    text: String,
}

impl ModuleTemplate {
    fn read() -> Self {
        let path = dx_testing::env_text("DX_CONSUMER_MODULE");
        let file = dx_testing::rlocation(&dx_testing::env_text("DX_CONSUMER_MODULE_RUNFILE"))
            .unwrap_or_else(|error| panic!("{path}: {error}"));
        Self {
            path,
            text: dx_testing::read(&file),
        }
    }

    fn version<'module>(&self, module: &'module str) -> Option<&'module str> {
        let (before, after) = self.text.split_once(VERSION_SLOT)?;
        module.strip_prefix(before)?.strip_suffix(after)
    }

    fn source(&self, lang: &str, rel: &str, stored: &str) -> String {
        if rel == STORED_MODULE && self.version(stored).is_some() {
            self.path.clone()
        } else {
            format!("{lang}/tests/consumer/{rel}")
        }
    }

    fn refreshed(&self, rel: &str, stored: &str, have: &str) -> String {
        match self.version(stored).filter(|_| rel == STORED_MODULE) {
            Some(version) => have.replace(version, VERSION_SLOT),
            None => have.to_owned(),
        }
    }
}

fn files_under(dir: &Path, prefix: &str) -> Vec<String> {
    dx_testing::must(fs::read_dir(dir), "read a directory")
        .flat_map(|entry| {
            let entry = dx_testing::must(entry, "read an entry");
            let rel = format!("{prefix}{}", entry.file_name().to_string_lossy());
            let kind = dx_testing::must(entry.file_type(), "read a file type");
            if kind.is_dir() {
                files_under(&entry.path(), &format!("{rel}/"))
            } else {
                Vec::from([rel])
            }
        })
        .collect()
}

fn init_files(root: &Path, fixture: &BTreeMap<String, String>) -> BTreeSet<String> {
    files_under(root, "")
        .into_iter()
        .filter(|rel| base(rel) == "BUILD.bazel" || !fixture.contains_key(rel))
        .collect()
}

fn takes_only(block: &str, package: &str, files: &BTreeSet<String>) -> bool {
    block
        .split_once("srcs = [")
        .and_then(|(_, tail)| tail.split_once(']'))
        .is_some_and(|(srcs, _)| {
            srcs.split('"')
                .skip(1)
                .step_by(2)
                .all(|src| files.contains(&format!("{package}{src}")))
        })
}

fn language_part(rel: &str, build: &str, init_files: &BTreeSet<String>) -> String {
    let package = rel.strip_suffix(base(rel)).unwrap_or_default();
    build
        .trim_end()
        .split("\n\n")
        .filter(|block| !takes_only(block, package, init_files))
        .map(|block| {
            let lines: Vec<&str> = block
                .lines()
                .filter(|line| !line.starts_with(CORE_LOAD))
                .collect();
            lines.join("\n")
        })
        .filter(|block| !block.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn differences(
    lang: &str,
    template: &ModuleTemplate,
    files: &BTreeMap<String, String>,
    root: &Path,
) -> Vec<String> {
    let init_files = init_files(root, files);
    let compared = |rel: &str, text: &str| {
        if base(rel) == "BUILD.bazel" {
            language_part(rel, text, &init_files)
        } else {
            text.to_owned()
        }
    };
    let mut out = Vec::new();
    for (rel, want) in files {
        let source = template.source(lang, rel, want);
        match fs::read_to_string(root.join(workspace_path(rel))) {
            Ok(have) if compared(rel, &have) == compared(rel, want) => {}
            Ok(have) => out.push(format!(
                "{source}: differs\n--- checked in\n{want}--- written\n{have}"
            )),
            Err(error) => out.push(format!("{source}: not written: {error}")),
        }
    }
    out
}

fn stage_written(
    lang: &str,
    template: &ModuleTemplate,
    files: &BTreeMap<String, String>,
    root: &Path,
) -> String {
    let outputs = PathBuf::from(dx_testing::env_text("TEST_UNDECLARED_OUTPUTS_DIR"));
    let mut hint = format!(
        "UPDATE_EXPECT: copy these files from bazel-testlogs/tools/testing/consumer/{lang}_consumer_test/test.outputs to the checkout, then review the diff"
    );
    for (rel, want) in files.iter().filter(|entry| written(entry.0)) {
        let path = root.join(workspace_path(rel));
        if path.exists() {
            let have = dx_testing::read(&path);
            if have != *want {
                let source = template.source(lang, rel, want);
                let text = template.refreshed(rel, want, &have);
                dx_testing::write(&outputs.join(&source), text);
                hint.push('\n');
                hint.push_str(&source);
            }
        }
    }
    hint
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "conformance case"]
    fn conformance_case() {
        let lang = dx_testing::env_text("DX_CONSUMER_LANG");
        let files = fixture(&lang).expect("consumer fixture");
        for required in ["BUILD.bazel", STORED_MODULE] {
            assert!(
                files.contains_key(required),
                "{lang}/tests/consumer/{required} is missing"
            );
        }
        assert!(
            files.keys().any(|rel| !written(rel)),
            "{lang}/tests/consumer holds no source file"
        );
        let scratch = workspace(&files);
        let root = scratch.path().join(WORKSPACE);
        let stored = accepted_ids(&files);
        let run = init(&root, &stored).expect("consumer init");
        assert!(
            run.status.success(),
            "dx init --apply failed in a copy of {lang}/tests/consumer\n{}",
            run.combined()
        );
        drop_host_licenses(&root, &stored);
        let template = ModuleTemplate::read();
        let differences = differences(&lang, &template, &files, &root);
        let refresh = if differences.is_empty() {
            String::new()
        } else if dx_testing::update_expect() {
            stage_written(&lang, &template, &files, &root)
        } else {
            "re-run with --test_env=UPDATE_EXPECT=1 to stage the written files".to_owned()
        };
        assert!(
            differences.is_empty(),
            "dx init --apply does not write {lang}/tests/consumer as checked in\n{}\n{refresh}",
            differences.join("\n")
        );
        let again = run_dx(&root, &["generate", "--diff", "--output=text"]).expect("generate");
        assert!(
            again.status.success(),
            "dx generate changes what dx init --apply wrote for {lang}\n{}",
            again.combined()
        );
    }

    #[test]
    fn a_drifted_module_names_the_file_that_holds_it() {
        let template = ModuleTemplate {
            path: "shared.tmpl".to_owned(),
            text: "module()\nversion = \"{version}\"\n".to_owned(),
        };
        let shared = "module()\nversion = \"1.2.3\"\n";
        let own = "module()\nversion = \"1.2.3\"\nextra()\n";
        let stored = "cc/tests/consumer/consumer.MODULE.bazel";
        assert_eq!(template.source("go", STORED_MODULE, shared), "shared.tmpl");
        assert_eq!(template.source("cc", STORED_MODULE, own), stored);
        assert_eq!(
            template.source("go", "BUILD.bazel", shared),
            "go/tests/consumer/BUILD.bazel"
        );
        let have = "module()\nversion = \"1.2.3\"\nmore()\n";
        assert_eq!(
            template.refreshed(STORED_MODULE, shared, have),
            "module()\nversion = \"{version}\"\nmore()\n"
        );
        assert_eq!(template.refreshed(STORED_MODULE, own, have), have);
    }

    #[test]
    fn only_the_licenses_of_the_host_are_dropped() {
        let host = "visual-studio-build-tools";
        let apple = "apple-xcode-license".to_owned();
        let before = "module(name = \"m\")\n";
        let after = "\npub = use_extension(\"@rules_dx//flutter:extensions.bzl\", \"pub\")\nuse_repo(\n    pub,\n    \"deps\",\n)\n";
        let module = ModuleFile::parse(before).expect("the module parses");
        for stored in [vec![], vec![apple]] {
            let accept = |ids: &[String]| {
                let block =
                    render_license_accept(&module, RULES_DX, &ids.iter().cloned().collect());
                format!("{before}{block}{after}")
            };
            let mut all = stored.clone();
            all.push(host.to_owned());
            assert_eq!(
                without_licenses(&accept(&all), &[host], &stored),
                accept(&stored)
            );
        }
    }

    #[test]
    fn only_the_targets_of_the_language_count() {
        let init_files = ["djlint.toml", "pkg/BUILD.bazel", "BUILD.bazel"]
            .map(str::to_owned)
            .into();
        let build = |load: &str, targets: &str| {
            format!(
                "# dx\n\nload(\"@rules_dx//core:defs.bzl\", {load})\nload(\"@rules_dx//go:defs.bzl\", \"go_library\")\n\n{targets}"
            )
        };
        let library = "go_library(\n    name = \"a\",\n    srcs = [\"a.go\"],\n)\n";
        let shared =
            "\ntoml_library(\n    name = \"toml_files\",\n    srcs = [\"djlint.toml\"],\n)\n";
        let mixed = shared.replace("[\"", "[\"Project.toml\", \"");
        let part = |targets: &str| language_part("BUILD.bazel", targets, &init_files);
        let alone = part(&build("\"yaml_library\"", library));
        assert!(alone.ends_with(library.trim_end()), "{alone}");
        assert_eq!(
            part(&build("\"toml_library\"", &format!("{library}{shared}"))),
            alone
        );
        assert_ne!(
            part(&build("\"toml_library\"", &format!("{library}{mixed}"))),
            alone
        );
        assert_ne!(part(&build("\"yaml_library\"", shared)), alone);
        let nested = "starlark_library(\n    srcs = [\"BUILD.bazel\"],\n)";
        assert_eq!(language_part("pkg/BUILD.bazel", nested, &init_files), "");
        assert_eq!(
            language_part("other/BUILD.bazel", nested, &init_files),
            nested
        );
    }

    #[test]
    fn case_filter_names_conformance_case() {
        let filter = dx_testing::env_text("DX_CONFORMANCE_CASE_FILTER");
        let crate_name = module_path!().split("::").next().unwrap_or_default();
        let path = core::any::type_name_of_val(&conformance_case);
        assert_eq!(
            path.strip_prefix(crate_name)
                .and_then(|rest| rest.strip_prefix("::")),
            Some(filter.as_str())
        );
    }
}
