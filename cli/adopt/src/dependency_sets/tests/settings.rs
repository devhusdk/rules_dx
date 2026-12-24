use super::two_uv;
use crate::dependency_sets::{
    DependencySetsError, ResolvedSet, check_backend_settings, check_files,
};
use std::fs;

fn settings_workspace(
    name: &str,
    pyproject: &str,
    config: Option<&str>,
) -> dx_test_scratch::TempDir {
    let scratch = dx_test_scratch::tempdir(&format!("dx-dependency-sets-settings-{name}-"));
    let workspace = scratch.path().to_path_buf();
    fs::create_dir_all(workspace.join("apps/frontend")).expect("mkdir");
    fs::write(workspace.join("apps/frontend/pyproject.toml"), pyproject).expect("pyproject");
    if let Some(config_next) = config {
        fs::write(
            workspace.join(config_next),
            "exclude-newer = \"2020-01-01T00:00:00Z\"\n",
        )
        .expect("uv.toml");
    }
    scratch
}

#[test]
fn uv_settings_allow_project_metadata_only() {
    let registry = two_uv();
    let frontend = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    let metadata = "[project]\nname = \"frontend\"\nversion = \"0.1.0\"\n\n[tool.uv]\npackage = false\ndev-dependencies = []\n\n[tool.uv.sources]\nlocal = { path = \"../local\" }\n\n[tool.ruff]\nline-length = 100\n";
    let scratch = settings_workspace("ok", metadata, None);
    let workspace = scratch.path().to_path_buf();
    assert_eq!(check_backend_settings(&workspace, &frontend), Ok(()));
    let resolver = "[project]\nname = \"frontend\"\nversion = \"0.1.0\"\n\n[tool.uv]\nexclude-newer = \"2020-01-01T00:00:00Z\"\nindex-url = \"https://example.invalid/simple\"\n";
    let scratch_2 = settings_workspace("tool", resolver, None);
    let workspace_2 = scratch_2.path().to_path_buf();
    let error = check_backend_settings(&workspace_2, &frontend).expect_err("resolver settings");
    assert_eq!(
        error,
        DependencySetsError::UnsupportedSettings {
            detail: "apps/frontend/pyproject.toml sets [tool.uv] exclude-newer, index-url"
                .to_owned(),
            name: "frontend".to_owned(),
        }
    );
    let message = error.to_string();
    assert!(message.contains("\"frontend\""), "{message}");
    assert!(message.contains("does not apply"), "{message}");
}

#[test]
fn uv_package_settings_that_are_not_package_names_are_unsupported() {
    let registry = two_uv();
    let frontend = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    for (name, value, supported) in [
        ("names", "[\"grpcio\"]", true),
        ("text", "\"grpcio\"", false),
        ("number", "[1]", false),
    ] {
        let scratch = settings_workspace(
            name,
            &format!("[tool.uv]\nno-build-package = {value}\n"),
            None,
        );
        assert_eq!(
            check_backend_settings(scratch.path(), &frontend),
            if supported {
                Ok(())
            } else {
                Err(DependencySetsError::UnsupportedSettings {
                    detail: "apps/frontend/pyproject.toml sets [tool.uv] no-build-package to something other than package names".to_owned(),
                    name: "frontend".to_owned(),
                })
            },
            "{value}"
        );
    }
}

#[test]
fn uv_config_files_in_the_set_or_its_parents_are_unsupported() {
    let registry = two_uv();
    let frontend = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    let plain = "[project]\nname = \"frontend\"\nversion = \"0.1.0\"\n";
    for (config, shown) in [
        ("apps/frontend/uv.toml", "apps/frontend/uv.toml exists"),
        ("apps/uv.toml", "apps/uv.toml exists"),
        ("uv.toml", "uv.toml exists"),
    ] {
        let scratch = settings_workspace(&config.replace('/', "-"), plain, Some(config));
        let workspace = scratch.path().to_path_buf();
        assert_eq!(
            check_backend_settings(&workspace, &frontend),
            Err(DependencySetsError::UnsupportedSettings {
                detail: shown.to_owned(),
                name: "frontend".to_owned(),
            }),
            "{config}"
        );
    }
    let scratch = settings_workspace("missing", plain, None);
    let workspace = scratch.path().to_path_buf();
    fs::remove_file(workspace.join("apps/frontend/pyproject.toml")).expect("rm");
    assert!(matches!(
        check_backend_settings(&workspace, &frontend),
        Err(DependencySetsError::Read {
            detail: _detail,
            rel: _rel
        })
    ));
}

#[test]
fn parent_uv_workspaces_are_unsupported() {
    let registry = two_uv();
    let frontend = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    let plain = "[project]\nname = \"frontend\"\nversion = \"0.1.0\"\n";
    for (parent, shown) in [
        (
            "apps/pyproject.toml",
            "apps/pyproject.toml sets [tool.uv.workspace]",
        ),
        ("pyproject.toml", "pyproject.toml sets [tool.uv.workspace]"),
    ] {
        let scratch = settings_workspace(&parent.replace('/', "-"), plain, None);
        let workspace = scratch.path().to_path_buf();
        fs::write(
            workspace.join(parent),
            "[tool.uv.workspace]\nmembers = [\"frontend\"]\n",
        )
        .expect("parent pyproject");
        assert_eq!(
            check_backend_settings(&workspace, &frontend),
            Err(DependencySetsError::UnsupportedSettings {
                detail: shown.to_owned(),
                name: "frontend".to_owned(),
            }),
            "{parent}"
        );
    }
    let scratch = settings_workspace("plain-parent", plain, None);
    let workspace = scratch.path().to_path_buf();
    fs::write(workspace.join("pyproject.toml"), plain).expect("parent pyproject");
    assert_eq!(check_backend_settings(&workspace, &frontend), Ok(()));
}

#[test]
fn missing_files_fail_closed_with_paths() {
    let registry = two_uv();
    let scratch = dx_test_scratch::tempdir("dx-dependency-sets-missing-");
    let workspace = scratch.path().join("absent");
    let frontend = ResolvedSet::of(registry.find("frontend").expect("frontend"));
    assert!(matches!(
        check_files(&workspace, &frontend, true),
        Err(DependencySetsError::MissingFile {
            name: _name,
            path: _path,
            rel: _rel
        })
    ));
}
