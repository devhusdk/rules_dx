pub use dx_nested_core::*;

pub mod compose {
    pub use dx_nested_core::compose::*;

    use dx_adopt::user_patches::{MODULES, Module, Patch, apply, plan_with};
    use dx_nested_core::compose::{Composed, consumer_fixtures, module_body};
    use std::fs;
    use std::path::Path;

    const USER_PATCHES_DIR: &str = "third_party/rules_dx";

    const USER_PATCHES_INCLUDE: &str = "third_party/rules_dx/rules_dx.MODULE.bazel";

    const CONSUMER_HEAD: &str =
        "module(name = \"consumer\")\n\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")";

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

    #[inline]
    pub fn compose_consumer(
        snapshot: &str,
        langs: &[&str],
        scratch: &Path,
    ) -> Result<Composed, String> {
        let first = langs.first().ok_or("a consumer needs a language")?;
        let mut files = consumer_fixtures(snapshot, langs)?;
        let fixture_module = files
            .remove("consumer.MODULE.bazel")
            .ok_or_else(|| format!("{first}/tests/consumer/consumer.MODULE.bazel is missing"))?;
        let module_path = scratch.join("MODULE.bazel");
        fs::write(
            &module_path,
            format!("{CONSUMER_HEAD}\n{}", module_body(&fixture_module)),
        )
        .map_err(|error| format!("{}: {error}", module_path.display()))?;
        drop(write_user_patches(scratch, &[])?);
        let patched = fs::read_to_string(&module_path)
            .map_err(|error| format!("{}: {error}", module_path.display()))?;
        let body = patched
            .strip_prefix(CONSUMER_HEAD)
            .and_then(|rest| rest.strip_prefix('\n'))
            .ok_or_else(|| format!("dx generate rewrote the rules_dx bazel_dep: {patched}"))?
            .to_owned();
        let dir = scratch.join(USER_PATCHES_DIR);
        if dir.is_dir() {
            let entries =
                fs::read_dir(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
            for entry in entries {
                let path = entry
                    .map_err(|error| format!("{}: {error}", dir.display()))?
                    .path();
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .ok_or_else(|| format!("{}: not a UTF-8 name", path.display()))?;
                let text = fs::read_to_string(&path)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                files
                    .entry(format!("{USER_PATCHES_DIR}/{name}"))
                    .or_insert(text);
            }
        }
        let mut preset = String::new();
        if dx_families::rust_settings_off(langs.iter().copied()) {
            preset.push_str(&dx_preset::render_rust_off());
        }
        if dx_families::cc_toolchains_off(langs.iter().copied()) {
            preset.push_str(&dx_preset::render_cc_off(dx_preset::DEFAULT_REPO));
        }
        Ok(Composed {
            files,
            module_body: body,
            preset,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const CONSUMER: &str =
            "module(name = \"m\")\n\nbazel_dep(name = \"rules_dx\", version = \"0.0.0\")\n";

        const GO_SNAPSHOT: &str = r#"{
            "go/tests/consumer/BUILD.bazel": "go_library()",
            "go/tests/consumer/consumer.MODULE.bazel": "module(name = \"m\")\nbazel_dep(name = \"rules_dx\", version = \"0\")\ngo = use_extension(\"x\", \"go\")\n"
        }"#;

        #[test]
        fn compose_consumer_puts_the_patch_include_first_and_carries_the_patches() {
            let dir = dx_test_scratch::tempdir("dx-tools-testing-compose-");
            let composed = compose_consumer(GO_SNAPSHOT, &["go"], dir.path()).unwrap();
            assert_eq!(
                composed.module_body,
                format!("{RULES_DX_PATCHES_INCLUDE}\ngo = use_extension(\"x\", \"go\")\n")
            );
            assert_eq!(composed.files["BUILD.bazel"], "go_library()");
            assert!(!composed.files.contains_key("consumer.MODULE.bazel"));
            let include = &composed.files["third_party/rules_dx/rules_dx.MODULE.bazel"];
            assert_eq!(
                Some(include),
                fs::read_to_string(dir.path().join(USER_PATCHES_INCLUDE))
                    .ok()
                    .as_ref()
            );
            assert!(
                composed
                    .files
                    .contains_key("third_party/rules_dx/BUILD.bazel")
            );
            assert!(composed.preset.contains(&dx_preset::render_rust_off()));
        }

        #[test]
        fn compose_consumer_keeps_an_include_the_fixture_has() {
            let module = format!("module(name = \"m\")\n{RULES_DX_PATCHES_INCLUDE}\n");
            let snapshot = format!("{{\"go/tests/consumer/consumer.MODULE.bazel\": {module:?}}}");
            let dir = dx_test_scratch::tempdir("dx-tools-testing-compose-");
            let composed = compose_consumer(&snapshot, &["go"], dir.path()).unwrap();
            assert_eq!(
                composed.module_body,
                format!("{RULES_DX_PATCHES_INCLUDE}\n")
            );
        }

        #[test]
        fn compose_consumer_needs_the_first_language_module() {
            let dir = dx_test_scratch::tempdir("dx-tools-testing-compose-");
            let snapshot = r#"{"go/tests/consumer/BUILD.bazel": "g"}"#;
            let error = compose_consumer(snapshot, &["go"], dir.path()).unwrap_err();
            assert!(
                error.contains("go/tests/consumer/consumer.MODULE.bazel"),
                "{error}"
            );
        }

        #[test]
        fn user_patches_are_the_ones_dx_generate_gives_without_the_skipped_files() {
            let dir = dx_test_scratch::tempdir("dx-tools-testing-compose-");
            fs::write(dir.path().join("MODULE.bazel"), CONSUMER).unwrap();
            let include =
                write_user_patches(dir.path(), &[("apple_support", "toolchains_gate.patch")])
                    .unwrap();
            assert!(
                include.contains("module_name = \"apple_support\""),
                "{include}"
            );
            let patches = dir.path().join("third_party/rules_dx");
            assert!(
                patches
                    .join("apple_support.registered_toolchains_lazy.patch")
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
            let dir = dx_test_scratch::tempdir("dx-tools-testing-compose-");
            fs::write(
                dir.path().join("MODULE.bazel"),
                format!("module(name = \"m\")\n{RULES_DX_PATCHES_INCLUDE}\n"),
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
            let dir = dx_test_scratch::tempdir("dx-tools-testing-compose-");
            fs::write(dir.path().join("MODULE.bazel"), CONSUMER).unwrap();
            let error =
                write_user_patches(dir.path(), &[("apple_support", "gone.patch")]).unwrap_err();
            assert!(error.contains("gone.patch"), "{error}");
            fs::write(dir.path().join("MODULE.bazel"), "module(name = \"m\")\n").unwrap();
            let _failure = write_user_patches(dir.path(), &[]).unwrap_err();
        }
    }
}
