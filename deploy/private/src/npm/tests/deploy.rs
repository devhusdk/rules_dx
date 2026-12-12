use crate::npm::error::NpmApiSettings;
use crate::npm::manifest_name;
use crate::npm::npm_deploy_main;
use crate::npm::npm_deploy_main_checked;
use crate::npm::pack::{NpmPack, npm_create_pack, npm_tar_members};
use crate::stage::tempfile_stage_dir;
use crate::test_support::{fake_env, scratch_dir, stub_tool};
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

fn stage_npm_demo(root: &Path, provenance: &str) -> PathBuf {
    let runfiles = root.join("runfiles");
    fs::create_dir_all(&runfiles).expect("runfiles");
    let src = runfiles.join(manifest_name());
    fs::write(&src, b"{\"name\": \"npm-demo\", \"version\": \"1.0.0\"}\n").expect("write src");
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
fn npm_deploy_main_releases_a_staged_pack() {
    let scratch = scratch_dir();
    let runfiles = stage_npm_demo(scratch.path(), "required");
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
    fs::remove_dir_all(&outdir).expect("cleanup");
}

#[test]
fn npm_deploy_main_requires_owner_approval_for_live_publish() {
    let scratch = scratch_dir();
    let runfiles = stage_npm_demo(scratch.path(), "none");
    drop(stub_tool(&runfiles, "npm"));
    fs::write(runfiles.join("npm-cli.js"), b"").expect("npm-cli");
    let args_file = runfiles.join("args.txt");
    let npm_rloc = dx_path::host::host_filename("npm");
    let pinned = NpmApiSettings {
        api_compat: "off",
        api_baseline: "registry",
        api_extractor_rloc: "",
        node_rloc: &npm_rloc,
        npm_cli_rloc: "npm-cli.js",
    };
    for (approved, want) in [
        (None, 1i32),
        (Some("0"), 1i32),
        (Some("true"), 1i32),
        (Some("1"), 0i32),
    ] {
        let outdir = tempfile_stage_dir("dx-deploy-npm-").expect("outdir");
        let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
        let env = fake_env(&[
            ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
            ("DX_DEPLOY_LIVE", Some("1")),
            ("NPM_API_TOKEN", Some("sekret")),
            ("NPM_PUBLISH_APPROVED", approved),
        ]);
        assert_eq!(
            npm_deploy_main_checked(&env, &argv, "npm_demo.feed.json", "npm_demo.tgz", &pinned,),
            want,
            "approval {approved:?}"
        );
        fs::remove_dir_all(&outdir).expect("cleanup");
        if want == 1i32 {
            assert!(!args_file.exists(), "npm ran with approval {approved:?}");
        }
    }
    let seen = fs::read_to_string(&args_file).expect("npm ran once approved");
    assert!(seen.contains("publish"));
    assert!(!seen.contains("sekret"));
}

#[test]
fn npm_deploy_main_refuses_required_provenance_without_identity() {
    let scratch = scratch_dir();
    let runfiles = stage_npm_demo(scratch.path(), "required");
    let outdir = tempfile_stage_dir("dx-deploy-npm-").expect("outdir");
    let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
    let env = fake_env(&[
        ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
        ("DX_DEPLOY_LIVE", Some("1")),
        ("NPM_API_TOKEN", Some("tok")),
        ("NPM_PUBLISH_APPROVED", Some("1")),
    ]);
    assert_eq!(
        npm_deploy_main(&env, &argv, "npm_demo.feed.json", "npm_demo.tgz"),
        1i32
    );
    fs::remove_dir_all(&outdir).expect("cleanup");
}
