use crate::npm::NPM_GATE;
use crate::npm::manifest_name;
use crate::npm::npm_deploy_main;
use crate::npm::pack::{NpmPack, npm_create_pack, npm_tar_members};
use crate::stage::tempfile_stage_dir;
use crate::test_support::{
    assert_needs_approval, assert_refuses_placeholder, fake_env, scratch_dir,
};
use std::fs;
use std::path::Path;
use std::path::PathBuf;

#[test]
fn npm_deploy_rejects_former_dry_run_request() {
    let env = fake_env(&[("NPM_PUBLISH_DRY_RUN", Some("1"))]);
    assert_eq!(
        npm_deploy_main(&env, &["prog".to_owned()], "a.feed.json", "a.tgz"),
        1i32
    );
}

fn stage_npm_demo(root: &Path, version: &str, provenance: &str) -> PathBuf {
    let runfiles = root.join("runfiles");
    fs::create_dir_all(&runfiles).expect("runfiles");
    let src = runfiles.join(manifest_name());
    let manifest = format!("{{\"name\": \"npm-demo\", \"version\": \"{version}\"}}\n");
    fs::write(&src, manifest).expect("write src");
    let bracketed = runfiles.join("[id].js");
    fs::write(&bracketed, b"module.exports = 1;\n").expect("write bracketed");
    drop(
        npm_create_pack(&NpmPack {
            access: "public",
            feed_out: &runfiles.join("npm_demo.feed.json"),
            package: "npm-demo",
            provenance,
            registry: "https://registry.npmjs.org",
            srcs: &[src, bracketed],
            tag: "latest",
            tgz_out: &runfiles.join("npm_demo.tgz"),
        })
        .expect("pack"),
    );
    runfiles
}

#[test]
fn npm_deploy_main_stages_the_pack_and_live_run_needs_approval() {
    let scratch = scratch_dir();
    let runfiles = stage_npm_demo(scratch.path(), "1.0.0", "required");
    let outdir = tempfile_stage_dir("dx-deploy-npm-").expect("outdir");
    let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
    let env = fake_env(&[
        ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
        ("DX_BUILD_MODE", Some("dx_build_dev")),
    ]);
    assert_eq!(
        npm_deploy_main(&env, &argv, "npm_demo.feed.json", "npm_demo.tgz"),
        0i32
    );
    assert!(outdir.join("npm_demo.tgz").is_file());
    assert!(
        outdir
            .join("npm_demo-feed")
            .join("npm_demo.feed.json")
            .is_file()
    );
    assert!(
        npm_tar_members(&outdir.join("npm_demo.tgz"))
            .expect("members")
            .contains(&"package/[id].js".to_owned())
    );
    assert_needs_approval(
        "npm::tests::deploy::npm_deploy_main_stages_the_pack_and_live_run_needs_approval",
        &NPM_GATE,
        &runfiles,
        |unapproved| npm_deploy_main(unapproved, &argv, "npm_demo.feed.json", "npm_demo.tgz"),
    );
    fs::remove_dir_all(&outdir).expect("cleanup");
}

#[test]
fn a_live_run_of_a_placeholder_version_is_refused() {
    let scratch = scratch_dir();
    let runfiles = stage_npm_demo(scratch.path(), "0.0.0", "none");
    let argv = [
        "prog".to_owned(),
        dx_testing::path_text(&scratch.path().join("out")),
    ];
    assert_refuses_placeholder(
        "npm::tests::deploy::a_live_run_of_a_placeholder_version_is_refused",
        &NPM_GATE,
        "0.0.0",
        &runfiles,
        |env| npm_deploy_main(env, &argv, "npm_demo.feed.json", "npm_demo.tgz"),
    );
}

#[cfg(unix)]
mod live {
    use super::stage_npm_demo;
    use crate::npm::error::NpmApiSettings;
    use crate::npm::npm_deploy_main_checked;
    use crate::test_support::{live_env, logging_script, scratch_dir, script_calls};
    use std::fs;
    use std::path::Path;

    const APPROVED: &[(&str, &str)] = &[("NPM_API_TOKEN", "sekret"), ("NPM_PUBLISH_APPROVED", "1")];

    fn publish(runfiles: &Path, out: &Path, vars: &[(&str, &str)], pinned: bool) -> i32 {
        fs::write(runfiles.join("npm-cli.js"), b"").expect("npm-cli");
        logging_script(
            &runfiles.join("node"),
            "cp \"$4\" \"$0.published\"\nfor last; do :; done\ncp \"$last\" \"$0.npmrc\"",
        );
        npm_deploy_main_checked(
            &live_env(runfiles, runfiles, vars),
            &["prog".to_owned(), dx_testing::path_text(out)],
            "npm_demo.feed.json",
            "npm_demo.tgz",
            &NpmApiSettings {
                api_compat: "off",
                api_baseline: "registry",
                api_extractor_rloc: "",
                node_rloc: if pinned { "node" } else { "" },
                npm_cli_rloc: if pinned { "npm-cli.js" } else { "" },
            },
        )
    }

    #[test]
    fn a_refused_live_publish_never_runs_npm() {
        let approval = |value| [("NPM_API_TOKEN", "sekret"), ("NPM_PUBLISH_APPROVED", value)];
        for (case, vars, provenance, pinned) in [
            ("no approval", &APPROVED[..1], "none", true),
            ("approval 0", &approval("0"), "none", true),
            ("approval true", &approval("true"), "none", true),
            ("no token", &APPROVED[1..], "none", true),
            ("provenance without an identity", APPROVED, "required", true),
            ("no pinned npm", APPROVED, "none", false),
        ] {
            let scratch = scratch_dir();
            let runfiles = stage_npm_demo(scratch.path(), "1.0.0", provenance);
            let code = publish(&runfiles, &scratch.path().join("out"), vars, pinned);
            assert_eq!(code, 1i32, "{case}");
            assert_eq!(
                script_calls(&runfiles.join("node")),
                Vec::<String>::new(),
                "{case}"
            );
        }
    }

    #[test]
    fn a_tarball_that_differs_from_its_feed_is_not_published() {
        let scratch = scratch_dir();
        let runfiles = stage_npm_demo(scratch.path(), "1.0.0", "none");
        let tarball = runfiles.join("npm_demo.tgz");
        let mut bytes = fs::read(&tarball).expect("tarball");
        bytes.push(0);
        fs::write(&tarball, bytes).expect("tarball");
        let code = publish(&runfiles, &scratch.path().join("out"), APPROVED, true);
        assert_eq!(code, 1i32);
        assert_eq!(script_calls(&runfiles.join("node")), Vec::<String>::new());
    }

    #[test]
    fn an_approved_live_publish_hands_npm_the_pinned_tarball_once() {
        let scratch = scratch_dir();
        let runfiles = stage_npm_demo(scratch.path(), "1.0.0", "none");
        let out = scratch.path().join("out");
        assert_eq!(publish(&runfiles, &out, APPROVED, true), 0i32);
        let node = runfiles.join("node");
        let calls = script_calls(&node);
        let [call] = calls.as_slice() else {
            panic!("one npm call: {calls:?}");
        };
        let (command, npmrc) = call.split_once(" --userconfig ").expect("userconfig");
        assert_eq!(
            command,
            format!(
                "--use-system-ca {} publish {} --tag latest --access public --provenance=false \
                 --registry https://registry.npmjs.org",
                runfiles.join("npm-cli.js").display(),
                out.join("npm_demo.tgz").display()
            )
        );
        assert_eq!(
            fs::read(node.with_extension("published")).expect("published"),
            fs::read(runfiles.join("npm_demo.tgz")).expect("pinned")
        );
        assert_eq!(
            fs::read_to_string(node.with_extension("npmrc")).expect("npmrc"),
            "//registry.npmjs.org/:_authToken=sekret\n"
        );
        let npmrc_dir = Path::new(npmrc).parent().expect("npmrc dir");
        assert!(!npmrc_dir.exists(), "the token file was left behind");
    }
}
