#[cfg(test)]
mod tests {
    use std::env;

    use dx_import::{Imported, Request};
    use dx_lockfiles::pnpm;
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::http::{Reply, serve};
    use dx_testing::resolve_runfiles;
    use javascript_import::Tools;
    use serde_json::{Map, Value, json};

    const REGISTRY: [(&str, &[(&str, &str)]); 6] = [
        ("a", &[("1.0.0", "b"), ("1.2.0", "b"), ("2.0.0", "b")]),
        (
            "b",
            &[
                ("1.0.0", ""),
                ("1.5.0", ""),
                ("1.9.0", ""),
                ("2.0.0", ""),
                ("2.1.0", ""),
            ],
        ),
        ("plugin", &[("1.0.0", "peer:b")]),
        ("lib", &[("1.9.0", "")]),
        ("native", &[("1.0.0", ""), ("1.1.0", "")]),
        ("@s/c", &[("1.0.0", ""), ("1.1.0", "")]),
    ];

    const NPM: &str = r#"{"lockfileVersion": 3, "packages": {
      "": {}, "node_modules/lib": {"resolved": "packages/lib", "link": true},
      "node_modules/a": {"version": "1.0.0"}, "node_modules/b": {"version": "1.5.0"},
      "node_modules/native": {"version": "1.0.0", "hasInstallScript": true}}}"#;

    fn package(target: &str) -> Option<Reply> {
        let name = target.trim_start_matches('/').replace("%2F", "/");
        let (_, versions) = REGISTRY.iter().find(|(known, _)| *known == name)?;
        let listed: Map<String, Value> = versions
            .iter()
            .map(|&(version, needs)| {
                let (kind, needs, range) = match needs.strip_prefix("peer:") {
                    Some(peer) => ("peerDependencies", peer, "^1.0.0 || ^2.0.0"),
                    None => ("dependencies", needs, "^1.0.0"),
                };
                let needed: Map<String, Value> = (!needs.is_empty())
                    .then(|| (needs.to_owned(), json!(range)))
                    .into_iter()
                    .collect();
                let entry = json!({
                    "name": name, "version": version, kind: needed,
                    "dist": {
                        "integrity": format!("sha512-{}==", "A".repeat(86)),
                        "tarball": format!("https://registry.npmjs.org/{name}/-/x-{version}.tgz"),
                    },
                });
                (version.to_owned(), entry)
            })
            .collect();
        let latest = versions.last()?.0;
        let body = json!({"name": name, "dist-tags": {"latest": latest}, "versions": listed});
        Some(Reply {
            body: body.to_string().into_bytes(),
            content_type: "application/json",
        })
    }

    fn import(files: &[(&str, &str)], locks: &[&str]) -> Result<Imported, String> {
        let dir = tempdir("javascript-import-");
        let (url, _) = serve(package).unwrap();
        write_file(dir.path(), ".npmrc", &format!("registry={url}/\n"));
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        let tools = Tools {
            env: Vec::new(),
            node: resolve_runfiles(&env::var("NODE").unwrap()),
            pnpm: resolve_runfiles(&env::var("PNPM").unwrap()),
        };
        let request = Request {
            files: locks.iter().map(|&file| file.to_owned()).collect(),
            root: dir.path().to_path_buf(),
        };
        javascript_import::import(&tools, &request).map_err(|error| error.to_string())
    }

    fn locked(imported: &Imported) -> (Vec<String>, Vec<String>) {
        let lock = pnpm::lock(&imported.extra["pnpm-lock.yaml"])
            .unwrap()
            .unwrap();
        (
            lock.packages
                .iter()
                .map(|package| format!("{}@{}", package.name, package.reference))
                .collect(),
            lock.links
                .iter()
                .map(|link| format!("{} {} {}", link.importer, link.name, link.path))
                .collect(),
        )
    }

    fn unmoved(imported: &Imported) -> Vec<String> {
        imported.unmoved.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn an_npm_workspace_keeps_its_versions_and_its_own_packages() {
        let imported = import(
            &[
                (
                    "package.json",
                    r#"{"workspaces": ["packages/*"], "dependencies": {"a": "^1.0.0", "lib": "^1.0.0"}}"#,
                ),
                (
                    "packages/lib/package.json",
                    r#"{"name": "lib", "version": "1.0.0", "dependencies": {"native": "^1.0.0", "vendored": "file:../../vendored"}}"#,
                ),
                (
                    "vendored/package.json",
                    r#"{"name": "vendored", "version": "1.0.0", "dependencies": {"@s/c": "1.0.0"}}"#,
                ),
                ("package-lock.json", NPM),
            ],
            &["package-lock.json"],
        )
        .unwrap();
        let (packages, links) = locked(&imported);
        assert_eq!(
            packages,
            [
                "@s/c@1.0.0",
                "a@1.0.0",
                "b@1.5.0",
                "native@1.0.0",
                "vendored@file:vendored"
            ]
        );
        assert_eq!(links, [". lib packages/lib"]);
        assert_eq!(
            unmoved(&imported),
            [
                "package-lock.json: install scripts of native@1.0.0; list the ones you need under allowBuilds in pnpm-workspace.yaml"
            ]
        );
        assert!(!imported.manifest.contains("workspaces"));
    }

    #[test]
    fn a_peer_npm_installed_keeps_its_version_beside_another_major() {
        let imported = import(
            &[
                (
                    "package.json",
                    r#"{"workspaces": ["packages/*"], "dependencies": {"plugin": "^1.0.0"}}"#,
                ),
                (
                    "packages/old/package.json",
                    r#"{"name": "old", "version": "1.0.0", "dependencies": {"b": "~1.5.0"}}"#,
                ),
                (
                    "package-lock.json",
                    r#"{"lockfileVersion": 3, "packages": {
                      "": {}, "node_modules/old": {"resolved": "packages/old", "link": true},
                      "node_modules/plugin": {"version": "1.0.0"},
                      "node_modules/b": {"version": "2.0.0", "peer": true},
                      "packages/old/node_modules/b": {"version": "1.5.0"}}}"#,
                ),
            ],
            &["package-lock.json"],
        )
        .unwrap();
        assert_eq!(locked(&imported).0, ["b@1.5.0", "b@2.0.0", "plugin@1.0.0"]);
        assert_eq!(unmoved(&imported), Vec::<String>::new());
        assert!(!imported.manifest.contains("devDependencies"));
    }

    #[test]
    fn yarn_projects_of_both_kinds_share_one_lock_and_name_what_changed() {
        let imported = import(
            &[
                (
                    "old/package.json",
                    r#"{"packageManager": "yarn@1.22.22", "dependencies": {"a": "^1.0.0"}, "resolutions": {"**/b": "1.0.0"}}"#,
                ),
                (
                    "old/yarn.lock",
                    "# yarn lockfile v1\n\n\na@^1.0.0:\n  version \"1.0.0\"\n\nb@^1.0.0:\n  version \"1.0.0\"\n",
                ),
                (
                    "new/package.json",
                    r#"{"name": "new", "dependencies": {"a": "^1.0.0", "@s/c": "^1.0.0"}}"#,
                ),
                (
                    "new/yarn.lock",
                    "__metadata:\n  version: 8\n\n\"a@npm:^1.0.0\":\n  version: 1.2.0\n  resolution: \"a@npm:1.2.0\"\n\n\"@s/c@npm:^1.0.0\":\n  version: 1.0.0\n  resolution: \"@s/c@npm:1.0.0\"\n",
                ),
            ],
            &["new/yarn.lock", "old/yarn.lock"],
        )
        .unwrap();
        assert_eq!(locked(&imported).0, ["@s/c@1.0.0", "a@1.2.0", "b@1.0.0"]);
        assert_eq!(
            unmoved(&imported),
            [
                "old/yarn.lock: locked a@1.0.0; pnpm-lock.yaml has other versions, so test your project with them"
            ]
        );
    }

    #[test]
    fn a_bun_workspace_keeps_its_versions_catalog_patches_and_trust() {
        let imported = import(
            &[
                (
                    "package.json",
                    r#"{"workspaces": {"packages": ["packages/*"], "catalog": {"a": "^1.0.0"}},
                      "dependencies": {"a": "catalog:", "lib": "workspace:*"},
                      "patchedDependencies": {"b@1.5.0": "patches/b.patch"},
                      "trustedDependencies": ["native"]}"#,
                ),
                (
                    "packages/lib/package.json",
                    r#"{"name": "lib", "version": "1.0.0", "dependencies": {"native": "^1.0.0"}}"#,
                ),
                (
                    "patches/b.patch",
                    "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-1\n+2\n",
                ),
                (
                    "bun.lock",
                    r#"{"lockfileVersion": 1, "packages": {
                      "a": ["a@1.0.0", "", {"dependencies": {"b": "^1.0.0"}}, "sha512-x"],
                      "b": ["b@1.5.0", "", {}, "sha512-x"],
                      "lib": ["lib@workspace:packages/lib"],
                      "native": ["native@1.0.0", "", {}, "sha512-x"],
                    }}"#,
                ),
            ],
            &["bun.lock"],
        )
        .unwrap();
        let (packages, links) = locked(&imported);
        assert_eq!(packages, ["a@1.0.0", "b@1.5.0", "native@1.0.0"]);
        assert_eq!(links, [". lib packages/lib"]);
        assert_eq!(unmoved(&imported), Vec::<String>::new());
        for moved in ["native: true", "a: ^1.0.0", "b@1.5.0: patches/b.patch"] {
            assert!(
                imported.extra["pnpm-workspace.yaml"].contains(moved),
                "{moved}"
            );
        }
    }

    #[test]
    fn a_workspace_without_a_lock_gets_the_newest_versions_that_fit() {
        let imported = import(
            &[
                (
                    "package.json",
                    r#"{"workspaces": ["packages/*"], "dependencies": {"a": "^1.0.0"}, "overrides": {"b": "1.5.0"}}"#,
                ),
                (
                    "packages/lib/package.json",
                    r#"{"name": "lib", "version": "1.0.0", "dependencies": {"native": "^1.0.0"}}"#,
                ),
            ],
            &["package.json"],
        )
        .unwrap();
        assert_eq!(locked(&imported).0, ["a@1.2.0", "b@1.5.0", "native@1.1.0"]);
        assert_eq!(unmoved(&imported), Vec::<String>::new());
    }

    #[test]
    fn a_binary_bun_lock_is_an_error_that_says_how_to_make_the_text_one() {
        for (file, place) in [("bun.lockb", "the root"), ("web/bun.lockb", "web")] {
            let error = import(&[], &[file]).unwrap_err();
            assert_eq!(
                error,
                format!(
                    "{file} is a binary lock; run `bun install --save-text-lockfile --frozen-lockfile --lockfile-only` in {place}, which writes bun.lock, then delete {file}"
                )
            );
        }
    }

    #[test]
    fn a_project_that_pnpm_cannot_hold_is_an_error_that_says_what_to_write() {
        let lock = "# yarn lockfile v1\n";
        for (range, reason) in [
            (
                "npm:^1.0.0",
                "web/package.json: pnpm can't read a npm:^1.0.0; write ^1.0.0 or npm:a@^1.0.0",
            ),
            (
                "portal:../a",
                "web/package.json: pnpm can't read a portal:../a; write link:../a",
            ),
            (
                "file:gone",
                "web/package.json needs web/gone, which does not exist",
            ),
            ("^7.0.0", "ERR_PNPM_NO_MATCHING_VERSION"),
        ] {
            let manifest = json!({"dependencies": {"a": range}}).to_string();
            let error = import(
                &[
                    ("web/package.json", manifest.as_str()),
                    ("web/yarn.lock", lock),
                ],
                &["web/yarn.lock"],
            )
            .unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
    }
}
