use super::{MODULE, new_text, plan};
use crate::lock_hubs::MODULE_FILE;
use dx_module_bazel::ModuleFile;

const UV: &str = "uv = use_extension(\"@rules_dx//python:extensions.bzl\", \"uv\")\nuv.project(hub_name = \"pypi\", lock = \"//:uv.lock\", pyproject = \"//:pyproject.toml\")\nuse_repo(uv, \"pypi\")\n";

fn lock(members: &[(&str, &str)]) -> String {
    let mut text = "version = 1\n".to_owned();
    for (name, source) in members {
        for line in [
            "\n[[package]]\nname = \"",
            name,
            "\"\nversion = \"0.1.0\"\nsource = { ",
            source,
            " }\n",
        ] {
            text.push_str(line);
        }
    }
    text
}

fn overrides(text: &str) -> Vec<(String, String, String)> {
    ModuleFile::parse(text)
        .expect("MODULE.bazel parses")
        .calls_named("uv.override_package")
        .map(|call| {
            let field = |key: &str| call.str(key).unwrap_or_default().to_owned();
            (field("name"), field("lock"), field("target"))
        })
        .collect()
}

#[test]
fn an_editable_member_gets_an_override_naming_its_package() {
    let locked = lock(&[
        ("mono", "editable = \".\""),
        ("my-greet", "editable = \"libs/greet\""),
        ("flat", "editable = \"libs/flat\""),
        ("renamed", "editable = \"libs/other\""),
        ("app", "virtual = \"libs/app\""),
    ]);
    let module = format!("{MODULE}{UV}");
    let hubs = plan(&[
        (MODULE_FILE, module.as_str()),
        ("pyproject.toml", "[project]\nname = \"mono\"\n"),
        ("uv.lock", locked.as_str()),
        ("libs/greet/src/my_greet/__init__.py", ""),
        ("libs/flat/flat/__init__.py", ""),
        ("libs/other/src/acme/__init__.py", ""),
    ]);
    let expected = [
        ("my-greet", "//libs/greet/src/my_greet"),
        ("flat", "//libs/flat/flat"),
        ("renamed", "//libs/other/src/acme"),
    ]
    .map(|(name, target)| (name.to_owned(), "//:uv.lock".to_owned(), target.to_owned()));
    assert_eq!(overrides(new_text(&hubs)), expected);
}

#[test]
fn an_override_already_there_is_kept_and_a_member_without_a_package_is_reported() {
    let locked = lock(&[
        ("greet", "editable = \"libs/greet\""),
        ("empty", "editable = \"libs/empty\""),
    ]);
    let module = format!(
        "{MODULE}{UV}uv.override_package(name = \"greet\", lock = \"//:uv.lock\", target = \"//mine\")\n"
    );
    let hubs = plan(&[
        (MODULE_FILE, module.as_str()),
        ("uv.lock", locked.as_str()),
        ("libs/greet/src/greet/__init__.py", ""),
        ("libs/empty/README.md", ""),
    ]);
    assert_eq!(hubs.edit, None);
    assert_eq!(hubs.notes.len(), 1, "{:?}", hubs.notes);
    assert!(hubs.notes[0].contains("empty"), "{:?}", hubs.notes);
}
