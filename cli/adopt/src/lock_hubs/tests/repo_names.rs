use super::{MODULE, expand, plan};
use crate::lock_hubs::MODULE_FILE;
use crate::lock_hubs::lookup::hub_of;

#[test]
fn a_hub_never_reuses_a_repository_name_the_workspace_has() {
    for ecosystem in [
        "cargo", "composer", "dub", "luarocks", "maven", "npm", "pub", "uv",
    ] {
        let hub = &hub_of(ecosystem).expect("hub").hub;
        let owner = format!(
            "other = use_extension(\"@other//:extensions.bzl\", \"other\")\nuse_repo(other, \"{hub}\")\n"
        );
        let files = [
            (expand(&format!("<{ecosystem}:lock>")), ""),
            (
                expand(&format!("<{ecosystem}:manifest>")),
                "{\"dependencies\": {\"left-pad\": \"1.3.0\"}}",
            ),
            ("other.MODULE.bazel", owner.as_str()),
        ];
        assert!(plan(&files).edit.is_some(), "{ecosystem}");
        for module in [
            format!("{MODULE}{owner}"),
            format!("{MODULE}include(\"//:other.MODULE.bazel\")\n"),
        ] {
            let mut files = files.to_vec();
            files.push((MODULE_FILE, module.as_str()));
            let hubs = plan(&files);
            assert_eq!(hubs.edit, None, "{ecosystem}");
            assert_eq!(hubs.notes.len(), 1, "{ecosystem}: {:?}", hubs.notes);
        }
    }
}
