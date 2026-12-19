use super::{expand, plan};
use crate::lock_hubs::LockHubs;

#[test]
fn a_nested_exclude_resolves_from_its_package() {
    let hubs = plan(&[
        (
            "a/BUILD.bazel",
            "# gazelle:exclude web\n# gazelle:exclude *\n",
        ),
        (expand("a/web/<npm:lock>"), ""),
        (
            expand("a/web/<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
    ]);
    assert_eq!(hubs, LockHubs::default());
}

#[test]
fn an_exclude_is_cleaned_like_gazelle_cleans_it() {
    for exclude in ["web/", "./web", "./web/"] {
        let hubs = plan(&[
            ("BUILD.bazel", &format!("# gazelle:exclude {exclude}\n")),
            (expand("web/<npm:lock>"), ""),
            (
                expand("web/<npm:manifest>"),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
        ]);
        assert_eq!(hubs, LockHubs::default(), "{exclude}");
    }
}

#[test]
fn an_excluded_folder_is_not_planned() {
    let hubs = plan(&[
        ("BUILD.bazel", "# gazelle:exclude web\n"),
        (expand("web/<npm:lock>"), ""),
        (
            expand("web/<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
    ]);
    assert_eq!(hubs, LockHubs::default());
}

#[test]
fn a_bazelignored_folder_is_not_planned() {
    let hubs = plan(&[
        (".bazelignore", "web\n"),
        (expand("web/<npm:lock>"), ""),
        (
            expand("web/<npm:manifest>"),
            "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
        ),
    ]);
    assert_eq!(hubs, LockHubs::default());
}
