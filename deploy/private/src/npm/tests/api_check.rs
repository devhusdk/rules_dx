use crate::api_compat::{Baseline, Outcome, highest_below};
use crate::archive::archive_tree;
use crate::http;
use crate::npm::api_check::{api_breaking, npm_api_check, npm_published};
use crate::npm::error::{NpmApiCheck, NpmApiSettings};
use crate::npm::manifest_name;
use crate::npm::npm_deploy_main_checked;
use crate::npm::pack::{NpmPack, npm_create_pack};
use crate::stage::tempfile_stage_dir;
use crate::test_support::{closed_origin, fake_env, scratch_dir, static_registry, stub_tool};
use dx_process_core::capture;
use std::env;
use std::fs;
use std::path::Path;

fn types_package(version: &str, index: &str, dst: &Path) {
    let manifest =
        format!("{{\"name\":\"pkg\",\"version\":\"{version}\",\"types\":\"./index.d.ts\"}}");
    archive_tree(
        &[
            (
                &format!("package/{}", manifest_name()),
                manifest.as_bytes(),
                0o644,
            ),
            ("package/index.d.ts", index.as_bytes(), 0o644),
        ],
        dst,
    )
    .expect("package tarball");
}

#[test]
fn api_check_without_a_published_baseline_is_a_first_release() {
    let scratch = scratch_dir();
    let dir = scratch.path();
    let staged = dir.join("staged.tgz");
    types_package("1.0.0", "export declare function a(): void;\n", &staged);
    let unused = dir.join("api-extractor");
    let repo = dir.join("repo");
    fs::create_dir_all(&repo).expect("repo");
    drop(
        capture::run_checked(
            capture::git(&repo).args(["init", "-q"]),
            capture::DEFAULT_TIMEOUT,
        )
        .expect("git init"),
    );
    let repo_dir = repo.display().to_string();
    let closed = closed_origin();
    let check = NpmApiCheck {
        baseline: Baseline::Git,
        registry: &closed,
        api_extractor: &unused,
    };
    let env = fake_env(&[("BUILD_WORKSPACE_DIRECTORY", Some(&repo_dir))]);
    let outcome = npm_api_check(&env, &http::test_client(), &staged, "pkg", &check);
    assert!(
        matches!(outcome, Ok((ref ver, Outcome::Skipped(_))) if ver == "1.0.0"),
        "an unreachable registry skips: {outcome:?}"
    );
}

#[test]
fn npm_published_reads_versions_and_tarballs() {
    let body = r#"{"name":"pkg","versions":{
        "1.0.0":{"dist":{"tarball":"https://r/pkg/-/pkg-1.0.0.tgz"}},
        "1.1.0-beta.1":{"dist":{"tarball":"https://r/pkg/-/pkg-1.1.0-beta.1.tgz"}},
        "1.2.0":{"dist":{}}}}"#;
    let published = npm_published(body);
    assert_eq!(published.len(), 2);
    assert!(published.contains(&(
        "1.0.0".to_owned(),
        "https://r/pkg/-/pkg-1.0.0.tgz".to_owned()
    )));
    let previous = highest_below(published.iter().map(|pair| pair.0.as_str()), "2.0.0");
    assert_eq!(previous.as_deref(), Some("1.0.0"));
    assert_eq!(
        npm_published("not json"),
        <[(String, String); 0]>::default()
    );
}

#[test]
fn api_report_diff_counts_removed_and_changed_declarations() {
    let old = "## API Report\n\n```ts\n\n// @public\nexport function a(x: string): void;\n\n// @public\nexport function b(): void;\n\n```\n";
    let new = "```ts\n// @public\nexport function a(x: number): void;\n\n// @public\nexport function b(): void;\nexport function c(): void;\n```\n";
    assert_eq!(api_breaking(old, new).len(), 1);
    assert_eq!(api_breaking(new, old).len(), 2);
}

#[test]
fn breaking_api_change_stops_a_live_npm_publish_before_npm_runs() {
    let scratch = scratch_dir();
    let runfiles = scratch.path().join("runfiles");
    let bin = scratch.path().join("bin");
    for dir in [&runfiles, &bin] {
        fs::create_dir_all(dir).expect("dir");
    }
    drop(stub_tool(&bin, "npm"));
    let published = scratch.path().join("published.tgz");
    types_package("0.9.0", "export declare function a(): void;\n", &published);
    let tarball = fs::read(&published).expect("published");
    let registry = static_registry(|origin| {
        let packument = format!(
            "{{\"versions\":{{\"0.9.0\":{{\"dist\":{{\"tarball\":\"{origin}/npm-demo/-/npm-demo-0.9.0.tgz\"}}}}}}}}"
        );
        vec![
            ("/npm-demo".to_owned(), packument.into_bytes()),
            ("/npm-demo/-/npm-demo-0.9.0.tgz".to_owned(), tarball),
        ]
    });
    let manifest = runfiles.join(manifest_name());
    fs::write(
        &manifest,
        b"{\"name\": \"npm-demo\", \"version\": \"1.0.0\", \"types\": \"./index.d.ts\"}\n",
    )
    .expect("manifest");
    let index = runfiles.join("index.d.ts");
    fs::write(&index, b"export declare function b(): void;\n").expect("index");
    drop(
        npm_create_pack(&NpmPack {
            access: "public",
            feed_out: &runfiles.join("npm_demo.feed.json"),
            package: "npm-demo",
            provenance: "none",
            registry: &registry,
            srcs: &[manifest, index],
            tag: "latest",
            tgz_out: &runfiles.join("npm_demo.tgz"),
        })
        .expect("pack"),
    );
    let extractor_rloc = dx_path::host::host_filename("api-extractor");
    drop(stub_tool(&runfiles, "api-extractor"));
    let marker = runfiles.join("extractor-ran");
    let path = env::join_paths(
        std::iter::once(bin.clone())
            .chain(env::split_paths(&env::var_os("PATH").unwrap_or_default())),
    )
    .expect("path")
    .to_string_lossy()
    .into_owned();
    let outdir = tempfile_stage_dir("dx-deploy-npm-").expect("outdir");
    let argv = vec!["prog".to_owned(), outdir.to_string_lossy().into_owned()];
    let api = NpmApiSettings {
        api_compat: "fail",
        api_baseline: "registry",
        api_extractor_rloc: &extractor_rloc,
        node_rloc: "",
        npm_cli_rloc: "",
    };
    let env = fake_env(&[
        ("RUNFILES_DIR", Some(runfiles.to_string_lossy().as_ref())),
        ("PATH", Some(path.as_str())),
        ("DX_DEPLOY_LIVE", Some("1")),
        ("NPM_API_TOKEN", Some("fake")),
        ("NPM_PUBLISH_APPROVED", Some("1")),
    ]);
    let code = npm_deploy_main_checked(&env, &argv, "npm_demo.feed.json", "npm_demo.tgz", &api);
    assert_eq!(code, 1i32);
    assert!(marker.exists(), "the live run skipped the check");
    assert!(
        !bin.join("args.txt").exists(),
        "npm ran after a breaking change"
    );
    fs::remove_dir_all(&outdir).expect("cleanup");
}
