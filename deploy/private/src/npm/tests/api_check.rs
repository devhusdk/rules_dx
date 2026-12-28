use crate::api_compat::{Baseline, Outcome, highest_below};
use crate::archive::archive_tree;
use crate::http;
use crate::npm::api_check::{api_breaking, npm_api_check, npm_published};
use crate::npm::error::NpmApiCheck;
use crate::npm::manifest_name;
use crate::test_support::{closed_origin, fake_env, scratch_dir};
#[cfg(unix)]
use crate::{
    npm::error::NpmApiSettings,
    npm::npm_deploy_main_checked,
    npm::pack::{NpmPack, npm_create_pack},
    stage::resolve_runfile,
    test_support::{
        live_env, logging_script, runfiles_env, script_calls, static_registry, stub_tool,
    },
};
#[cfg(unix)]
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

#[cfg(unix)]
fn published_registry(name: &str, tarball: Vec<u8>) -> String {
    static_registry(|origin| {
        let path = format!("/{name}/-/{name}-1.0.0.tgz");
        let packument = format!(
            "{{\"versions\":{{\"1.0.0\":{{\"dist\":{{\"tarball\":\"{origin}{path}\"}}}}}}}}"
        );
        vec![
            (format!("/{name}"), packument.into_bytes()),
            (path, tarball),
        ]
    })
}

#[cfg(unix)]
#[test]
fn api_check_with_the_pinned_api_extractor() {
    let env = runfiles_env(&[("PATH", env::var("PATH").ok().as_deref())]);
    let tool = resolve_runfile(&env, &env::var("DX_API_EXTRACTOR").expect("api-extractor"))
        .expect("pinned tool");
    let scratch = scratch_dir();
    let dir = scratch.path();
    let library = "export declare function a(): void;\nexport declare function b(): void;\n";
    let published = dir.join("published.tgz");
    types_package("1.0.0", library, &published);
    let registry = published_registry("pkg", fs::read(&published).expect("published"));
    let check = NpmApiCheck {
        baseline: Baseline::Registry,
        registry: &registry,
        api_extractor: &tool,
    };
    let staged = dir.join("staged.tgz");
    let run = || {
        let (version, outcome) =
            npm_api_check(&env, &http::test_client(), &staged, "pkg", &check).expect("ran");
        assert_eq!(version, "1.1.0");
        outcome
    };
    for (index, changes) in [
        (library, vec![]),
        (
            "export declare function a(): void;\n",
            vec!["export function b(): void;".to_owned()],
        ),
    ] {
        types_package("1.1.0", index, &staged);
        assert_eq!(
            run(),
            Outcome::Compared {
                previous: "1.0.0".to_owned(),
                changes,
            }
        );
    }
    let manifest = br#"{"name":"pkg","version":"1.1.0","types":"./missing.d.ts"}"#;
    let member = format!("package/{}", manifest_name());
    archive_tree(&[(&member, manifest, 0o644)], &staged).expect("package tarball");
    let failed = run();
    assert!(
        matches!(failed, Outcome::ToolFailed { ref lines, .. } if lines.iter().any(|line| line.contains("missing.d.ts"))),
        "{failed:?}"
    );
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
    dx_test_git::init_main(&repo, &repo);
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

#[cfg(unix)]
#[test]
fn a_breaking_api_change_stops_an_approved_npm_publish_below_a_major_bump() {
    for (mode, version, code) in [
        ("fail", "1.1.0", 1),
        ("fail", "2.0.0", 0),
        ("warn", "1.1.0", 0),
    ] {
        let scratch = scratch_dir();
        let runfiles = scratch.path().join("runfiles");
        fs::create_dir_all(&runfiles).expect("runfiles");
        let published = scratch.path().join("published.tgz");
        types_package("1.0.0", "export declare function a(): void;\n", &published);
        let tarball = fs::read(&published).expect("published");
        let registry = published_registry("npm-demo", tarball);
        let manifest = dx_testing::write_at(
            &runfiles,
            manifest_name(),
            format!(
                "{{\"name\": \"npm-demo\", \"version\": \"{version}\", \"types\": \"./index.d.ts\"}}\n"
            ),
        );
        let index = dx_testing::write_at(
            &runfiles,
            "index.d.ts",
            "export declare function b(): void;\n",
        );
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
        drop(stub_tool(&runfiles, "api-extractor"));
        drop(dx_testing::write_at(&runfiles, "npm-cli.js", ""));
        let node = runfiles.join("node");
        logging_script(&node, "exit 0");
        let env = live_env(
            &runfiles,
            &runfiles,
            &[("NPM_API_TOKEN", "fake"), ("NPM_PUBLISH_APPROVED", "1")],
        );
        let api = NpmApiSettings {
            api_compat: mode,
            api_baseline: "registry",
            api_extractor_rloc: "api-extractor",
            node_rloc: "node",
            npm_cli_rloc: "npm-cli.js",
        };
        let out = dx_testing::path_text(&scratch.path().join("out"));
        let argv = ["prog".to_owned(), out];
        assert_eq!(
            npm_deploy_main_checked(&env, &argv, "npm_demo.feed.json", "npm_demo.tgz", &api),
            code,
            "{mode} {version}"
        );
        assert_eq!(
            script_calls(&node).is_empty(),
            code == 1,
            "{mode} {version}"
        );
    }
}
