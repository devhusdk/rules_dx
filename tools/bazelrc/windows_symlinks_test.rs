#![cfg(windows)]

#[cfg(test)]
mod tests {
    use dx_nested::{Case, Config, compose};
    use std::fs;
    use std::os::windows::fs::symlink_file;
    use std::path::PathBuf;

    const BUILD: &str = r#"load(":link.bzl", "link")

link(
    name = "link",
    target = "target.txt",
)
"#;

    const LINK: &str = r#"def _link_impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.symlink(output = out, target_file = ctx.file.target)
    return DefaultInfo(files = depset([out]))

link = rule(
    implementation = _link_impl,
    attrs = {"target": attr.label(allow_single_file = True)},
)
"#;

    const OPT_IN: &str = "startup:windows --windows_enable_symlinks\n";

    const OPT_OUT: &str = "startup:windows --nowindows_enable_symlinks\n";

    const USER_PATCHES: &str = "include(\"//third_party/rules_dx:rules_dx.MODULE.bazel\")\n";

    #[derive(Debug)]
    struct Switch {
        symlinks: bool,
        team: &'static str,
        user: &'static str,
    }

    const SWITCHES: [Switch; 4] = [
        Switch {
            symlinks: false,
            team: "",
            user: "",
        },
        Switch {
            symlinks: true,
            team: OPT_IN,
            user: "",
        },
        Switch {
            symlinks: false,
            team: OPT_IN,
            user: OPT_OUT,
        },
        Switch {
            symlinks: true,
            team: "",
            user: OPT_IN,
        },
    ];

    fn output_is_symlink(case: &Case, switch: &Switch, text: &str) -> Result<bool, String> {
        case.write(".bazelrc", &dx_preset::prepend_import(switch.team));
        case.write("user.bazelrc", switch.user);
        case.write("target.txt", text);
        let build = case.bazel(&["build", "//:link"]);
        if !build.status.success() {
            return Err(build.combined());
        }
        let info = case.bazel(&["info", "bazel-bin"]);
        assert!(info.status.success(), "{}", info.combined());
        let output = PathBuf::from(info.stdout.trim()).join("link.txt");
        assert_eq!(dx_testing::read(&output), text, "{switch:?}");
        let metadata = dx_testing::must(fs::symlink_metadata(&output), "stat the output");
        Ok(metadata.is_symlink())
    }

    fn may_create_symlinks() -> bool {
        let scratch = dx_test_scratch::tempdir("symlink-right-");
        let target = scratch.path().join("target");
        fs::write(&target, "").expect("write the target");
        symlink_file(&target, scratch.path().join("link")).is_ok()
    }

    #[test]
    fn one_checkout_switches_symlinks_on_and_off_without_cleanup() {
        let mut config = dx_testing::must(Config::from_env(), "read the nested config");
        config.windows_symlinks = None;
        dx_nested::configure(config);
        let case = dx_testing::must(
            Case::consumer("windows_symlinks", USER_PATCHES),
            "create the consumer",
        );
        let _include = dx_testing::must(
            compose::write_user_patches(case.root()),
            "write the rules_dx patches",
        );
        case.write("BUILD.bazel", BUILD);
        case.write("link.bzl", LINK);
        let allowed = may_create_symlinks();
        for (step, switch) in SWITCHES.iter().enumerate() {
            match output_is_symlink(&case, switch, &format!("text {step}")) {
                Ok(symlink) => assert_eq!(symlink, switch.symlinks, "{switch:?}"),
                Err(log) => assert!(
                    switch.symlinks && !allowed && log.contains("failed to create symbolic link"),
                    "{switch:?}: {log}"
                ),
            }
        }
    }
}
