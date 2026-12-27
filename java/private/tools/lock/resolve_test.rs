#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use dx_lock::{Download, Error};
    use java_lock::{
        MARKER, Outcome, Request, Tools, config, lock, run_process, with_junit_runner,
    };
    use serde_json::{Value, from_str, json};
    use toml as _;

    const MANIFEST: &str = "[versions]\nlib = \"2.0\"\n\n[libraries]\napp = \"com.example:app:1.0\"\nlib = { module = \"com.example:lib\", version.ref = \"lib\" }\n";

    const CANONICAL: &str = "https://repo.example/maven2/";

    const EMPTY_JAR: [u8; 22] = [
        b'P', b'K', 5, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];

    struct Files;

    impl Download for Files {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            let path = url.strip_prefix("file:").expect("a file URL");
            fs::read(path).map_err(|_error| Error::missing("no such file"))
        }
    }

    fn repository() -> String {
        let marker = dx_testing::env_file("REPO");
        let root = marker
            .ancestors()
            .find(|path| path.ends_with("maven"))
            .expect("repository root");
        let root = dx_path::posix(&dx_path::without_verbatim(root));
        format!("file:/{}/", root.trim_start_matches('/'))
    }

    fn set_request(dir: &Path, check: bool) -> Request {
        let hub = dx_families::hub("maven").expect("maven is registered");
        Request {
            check,
            dir: dir.to_owned(),
            lock: hub.lock.clone().expect("lock"),
            manifest: hub.manifest.clone(),
            repositories: vec![repository()],
        }
    }

    fn manifest_dir() -> dx_lock_testing::TempDir {
        let hub = dx_families::hub("maven").expect("maven is registered");
        dx_lock_testing::dir_with(&[(&hub.manifest, MANIFEST)])
    }

    #[test]
    fn runfiles_repository_writes_the_golden_lock() {
        let dir = manifest_dir();
        let request = set_request(dir.path(), false);
        let tools = Tools {
            jar: dx_testing::env_file("DX_MAVEN_RESOLVER"),
            java: dx_testing::env_file("DX_MAVEN_JAVA"),
        };
        assert_eq!(lock(&tools, &request, &Files), Ok(Outcome::Written));
        let lock_path = dir.path().join(&request.lock);
        let written = fs::read_to_string(&lock_path).expect("lock");
        let canonical = dir.path().join("canonical.json");
        fs::write(&canonical, written.replace(&repository(), CANONICAL)).expect("canonical lock");
        dx_lock_testing::assert_golden(
            "GOLDEN",
            &canonical,
            "java/tests/fixtures/maven_lock/golden.lock.json",
        );
        assert_eq!(
            lock(&tools, &set_request(dir.path(), true), &Files),
            Ok(Outcome::Fresh)
        );
    }

    #[test]
    fn artifacts_that_depend_on_each_other_get_a_lock_without_a_cycle() {
        let jar = dx_testing::env_file("REPO").with_extension("jar");
        for (requested, want) in [
            (
                &["a"][..],
                json!({"com.example:a": ["com.example:b"], "com.example:b": ["com.example:c"]}),
            ),
            (
                &["c"][..],
                json!({"com.example:a": ["com.example:b"], "com.example:c": ["com.example:a"]}),
            ),
            (
                &["c", "a"][..],
                json!({"com.example:a": ["com.example:b"], "com.example:b": ["com.example:c"]}),
            ),
        ] {
            let hub = dx_families::hub("maven").expect("maven is registered");
            let libraries = requested
                .iter()
                .map(|name| format!("{name} = \"com.example:{name}:1.0\""))
                .collect::<Vec<_>>()
                .join("\n");
            let dir = dx_lock_testing::dir_with(&[(
                &hub.manifest,
                &format!("[libraries]\n{libraries}\n"),
            )]);
            let root = dir.path().join("maven");
            for (name, needs) in [("a", "b"), ("b", "c"), ("c", "a")] {
                let version = root.join(format!("com/example/{name}/1.0"));
                fs::create_dir_all(&version).expect("version directory");
                let copied = fs::copy(&jar, version.join(format!("{name}-1.0.jar"))).expect("jar");
                assert!(copied > 0, "{name}");
                fs::write(
                    version.join(format!("{name}-1.0.pom")),
                    format!("<project><modelVersion>4.0.0</modelVersion><groupId>com.example</groupId><artifactId>{name}</artifactId><version>1.0</version><dependencies><dependency><groupId>com.example</groupId><artifactId>{needs}</artifactId><version>1.0</version></dependency></dependencies></project>"),
                )
                .expect("pom");
            }
            let url = dx_path::posix(&root);
            let request = Request {
                repositories: vec![format!("file:/{}/", url.trim_start_matches('/'))],
                ..set_request(dir.path(), false)
            };
            let tools = Tools {
                jar: dx_testing::env_file("DX_MAVEN_RESOLVER"),
                java: dx_testing::env_file("DX_MAVEN_JAVA"),
            };
            assert_eq!(
                lock(&tools, &request, &Files),
                Ok(Outcome::Written),
                "{requested:?}"
            );
            let written = fs::read_to_string(dir.path().join(&request.lock)).expect("lock");
            let parsed: Value = from_str(&written).expect("json");
            assert_eq!(parsed["dependencies"], want, "{requested:?}");
        }
    }

    #[test]
    fn a_multiplatform_library_brings_the_jar_for_the_jvm() {
        let variant = |platform: &str, module: &str| {
            json!({
                "attributes": {"org.jetbrains.kotlin.platform.type": platform},
                "available-at": {"group": "com.example", "module": module, "version": "1.0"},
            })
        };
        let both = json!([
            variant("js", "lib-js"),
            variant("jvm", "lib-jvm"),
            variant("jvm", "lib-jvm")
        ]);
        for (name, metadata, jvm_needs, want) in [
            (
                "the metadata names the jvm module",
                Some(json!({"variants": both})),
                "",
                Some(json!({"com.example:lib": ["com.example:lib-jvm"]})),
            ),
            (
                "the jvm module needs the library",
                Some(json!({"variants": both})),
                "lib",
                Some(json!({"com.example:lib-jvm": ["com.example:lib"]})),
            ),
            (
                "two jvm modules",
                Some(json!({"variants": [variant("jvm", "lib-jvm"), variant("jvm", "lib-other")]})),
                "",
                None,
            ),
            (
                "android only",
                Some(json!({"variants": [variant("androidJvm", "lib-jvm")]})),
                "",
                None,
            ),
            ("no metadata", None, "", None),
        ] {
            let hub = dx_families::hub("maven").expect("maven is registered");
            let dir = dx_lock_testing::dir_with(&[(
                &hub.manifest,
                "[libraries]\nlib = \"com.example:lib:1.0\"\n",
            )]);
            let root = dir.path().join("maven");
            let classes =
                fs::read(dx_testing::env_file("REPO").with_extension("jar")).expect("jar");
            for (artifact, jar, needs) in [
                ("lib", EMPTY_JAR.as_slice(), ""),
                ("lib-jvm", classes.as_slice(), jvm_needs),
            ] {
                let version = root.join(format!("com/example/{artifact}/1.0"));
                fs::create_dir_all(&version).expect("version directory");
                fs::write(version.join(format!("{artifact}-1.0.jar")), jar).expect("jar");
                let dependency = if needs.is_empty() {
                    String::new()
                } else {
                    format!(
                        "<dependencies><dependency><groupId>com.example</groupId><artifactId>{needs}</artifactId><version>1.0</version></dependency></dependencies>"
                    )
                };
                fs::write(
                    version.join(format!("{artifact}-1.0.pom")),
                    format!("<project><modelVersion>4.0.0</modelVersion><groupId>com.example</groupId><artifactId>{artifact}</artifactId><version>1.0</version>{dependency}</project>"),
                )
                .expect("pom");
            }
            if let Some(metadata) = metadata {
                fs::write(
                    root.join("com/example/lib/1.0/lib-1.0.module"),
                    metadata.to_string(),
                )
                .expect("module metadata");
            }
            let url = dx_path::posix(&root);
            let request = Request {
                repositories: vec![format!("file:/{}/", url.trim_start_matches('/'))],
                ..set_request(dir.path(), false)
            };
            let tools = Tools {
                jar: dx_testing::env_file("DX_MAVEN_RESOLVER"),
                java: dx_testing::env_file("DX_MAVEN_JAVA"),
            };
            assert_eq!(
                lock(&tools, &request, &Files),
                Ok(Outcome::Written),
                "{name}"
            );
            let written = fs::read_to_string(dir.path().join(&request.lock)).expect("lock");
            let parsed: Value = from_str(&written).expect("json");
            assert_eq!(
                parsed["packages"].get("com.example:lib-jvm"),
                want.is_some().then_some(&json!(["com.example.lib"])),
                "{name}"
            );
            assert_eq!(
                parsed["dependencies"],
                want.unwrap_or_else(|| json!({})),
                "{name}"
            );
        }
    }

    #[test]
    fn run_process_without_java_exits_2() {
        let dir = dx_lock_testing::dir_with(&[]);
        let args = [
            format!(
                "--resolver-jar={}",
                dx_testing::env_file("DX_MAVEN_RESOLVER").display()
            ),
            format!("--dir={}", dir.path().display()),
        ];
        assert_eq!(run_process(&args), 2i32);
    }

    #[test]
    fn version_refs_and_strings_become_artifacts() {
        let rendered = config(MANIFEST, &[]).expect("config");
        let parsed: Value = from_str(&rendered).expect("json");
        assert_eq!(
            parsed["artifacts"],
            json!([
                {"group": "com.example", "artifact": "app", "version": "1.0"},
                {"group": "com.example", "artifact": "lib", "version": "2.0"},
            ])
        );
    }

    #[test]
    fn every_way_to_write_a_library_names_its_artifact() {
        for (library, want) in [
            (
                "{ group = \"a\", name = \"b\", version = \"1\" }",
                json!({"group": "a", "artifact": "b", "version": "1"}),
            ),
            (
                "{ module = \"a:b\", version = \"1\", package = \"aar\" }",
                json!({"group": "a", "artifact": "b", "version": "1", "packaging": "aar"}),
            ),
            (
                "{ module = \"a:b\", version = \"1\", packaging = \"pom\" }",
                json!({"group": "a", "artifact": "b", "version": "1", "packaging": "pom"}),
            ),
            (
                "{ module = \"a:b\", version = \"1\", classifier = \"c\", force_version = \"true\" }",
                json!({"group": "a", "artifact": "b", "version": "1", "classifier": "c", "force_version": true}),
            ),
            (
                "{ module = \"a:b\", version = \"1\", exclusions = \"['x:y', 'z:*']\" }",
                json!({"group": "a", "artifact": "b", "version": "1", "exclusions": ["x:y", "z:*"]}),
            ),
            (
                "{ module = \"a:b\", version = \"1\", package = \"jar\" }",
                json!({"group": "a", "artifact": "b", "version": "1"}),
            ),
        ] {
            let rendered = config(&format!("[libraries]\nx = {library}\n"), &[]).expect(library);
            let parsed: Value = from_str(&rendered).expect("json");
            assert_eq!(parsed["artifacts"], json!([want]), "{library}");
            assert_eq!(parsed["boms"], json!([]), "{library}");
        }
    }

    #[test]
    fn a_bom_is_no_artifact_and_gives_versions() {
        for flag in ["true", "\"true\"", "\"True\""] {
            let manifest = format!(
                "[libraries]\nall = {{ module = \"a:bom\", version = \"1\", is_bom = {flag} }}\nlib = {{ module = \"a:lib\" }}\n"
            );
            let parsed: Value = from_str(&config(&manifest, &[]).expect("config")).expect("json");
            assert_eq!(
                parsed["boms"],
                json!([{"group": "a", "artifact": "bom", "version": "1"}]),
                "{flag}"
            );
            assert_eq!(
                parsed["artifacts"],
                json!([{"group": "a", "artifact": "lib"}]),
                "{flag}"
            );
        }
    }

    #[test]
    fn a_catalog_that_cannot_be_locked_says_why() {
        for (manifest, want) in [
            (
                "[libraries]\nx = { module = \"a:b\" }\n",
                "library x has no version, and no library has is_bom = \"true\": give x a version, or add the BOM that holds it",
            ),
            (
                "[libraries]\nx = { module = \"a:b\", is_bom = \"true\" }\n",
                "library x is a BOM and has no version",
            ),
            (
                "[libraries]\nx = { module = \"a:b\", version = 1 }\n",
                "library x: version is not a string",
            ),
            (
                "[libraries]\nx = { module = \"a:b\", version = { strictly = \"1\" } }\n",
                "library x: version has no ref",
            ),
            (
                "[libraries]\nx = { module = \"a:b\", version.ref = \"lib\" }\n",
                "library x: no version lib",
            ),
            (
                "[libraries]\nx = \"a:b\"\n",
                "library x: a:b is not group:artifact:version",
            ),
            (
                "[libraries]\nx = \"a:b:1:sources\"\n",
                "library x: a:b:1:sources is not group:artifact:version",
            ),
            (
                "[libraries]\nx = { module = \"b\", version = \"1\" }\n",
                "library x: module b is not group:artifact",
            ),
            (
                "[libraries]\nx = { group = \"a\", version = \"1\" }\n",
                "library x needs module, or group and name",
            ),
            (
                "[libraries]\nx = 1\n",
                "library x is neither a string nor a table",
            ),
            (
                "excluded_artifacts = [1]\n",
                "excluded_artifacts holds only group:artifact strings",
            ),
        ] {
            assert_eq!(config(manifest, &[]), Err(want.to_owned()), "{manifest}");
        }
        let error = config("[libraries\n", &[]).expect_err("no catalog");
        assert!(error.starts_with("version catalog: "), "{error}");
    }

    #[test]
    fn a_failed_resolver_leaves_the_old_lock() {
        let dir = manifest_dir();
        let request = Request {
            check: false,
            dir: dir.path().to_owned(),
            lock: "maven.lock.json".to_owned(),
            manifest: dx_families::hub("maven").expect("maven").manifest.clone(),
            repositories: Vec::new(),
        };
        let lock_path = dir.path().join(&request.lock);
        fs::write(&lock_path, "{\n  \"artifacts\": {}\n}\n").expect("lock");
        let tools = Tools {
            jar: dir.path().join("resolver.jar"),
            java: dir.path().join("java"),
        };
        let error = lock(&tools, &request, &Files).expect_err("no java");
        assert!(error.starts_with("the maven resolver failed: "), "{error}");
        assert_eq!(
            fs::read_to_string(&lock_path).expect("lock"),
            "{\n  \"artifacts\": {}\n}\n"
        );
    }

    #[test]
    fn excluded_artifacts_become_global_exclusions() {
        let manifest = format!("excluded_artifacts = [\"org.example:skip\"]\n\n{MANIFEST}");
        let rendered = config(&manifest, &[]).expect("config");
        let parsed: Value = from_str(&rendered).expect("json");
        assert_eq!(parsed["globalExclusions"], json!(["org.example:skip"]));
    }

    #[test]
    fn a_repository_beside_central_is_asked_only_for_its_own_libraries() {
        const GOOGLE: &str = "https://maven.google.com/";
        const PLUGINS: &str = "https://plugins.gradle.org/m2/";
        for (library, asked) in [
            ("androidx.test:runner:1.7.0", vec![GOOGLE]),
            (
                "com.android.tools.build:gradle:9.5.3",
                vec![GOOGLE, PLUGINS],
            ),
            ("com.google.firebase:firebase-common:22.0.0", vec![GOOGLE]),
            ("com.google.guava:guava:33.4.0-jre", vec![]),
            ("androidxtra:lib:1.0", vec![]),
            ("me.champeau.jmh:jmh-gradle-plugin:0.7.4", vec![PLUGINS]),
            ("org.example:org.example.gradle.plugin:1.0", vec![PLUGINS]),
            ("org.gradle:upgradle:1.0", vec![]),
        ] {
            let manifest = format!("{MANIFEST}own = \"{library}\"\n");
            let rendered = config(&manifest, &[]).expect("config");
            let parsed: Value = from_str(&rendered).expect("json");
            let urls = parsed["repositories"].as_array().expect("repositories");
            assert_eq!(
                urls.get(2..),
                Some(json!(asked).as_array().expect("list").as_slice()),
                "{library}"
            );
        }
    }

    #[test]
    fn jupiter_tests_get_their_engine_and_launcher() {
        let api = json!({"version": "5.14.4"});
        let commons = json!({"version": "1.14.4"});
        let engine = json!({"group": "org.junit.jupiter", "artifact": "junit-jupiter-engine", "version": "5.14.4"});
        let launcher = json!({"group": "org.junit.platform", "artifact": "junit-platform-launcher", "version": "1.14.4"});
        for (artifacts, want) in [
            (
                json!({"org.junit.jupiter:junit-jupiter-api": api, "org.junit.platform:junit-platform-commons": commons}),
                Some(json!([{"group": "a"}, engine, launcher])),
            ),
            (
                json!({"org.junit.jupiter:junit-jupiter-api": api, "org.junit.jupiter:junit-jupiter-engine": api, "org.junit.platform:junit-platform-commons": commons}),
                Some(json!([{"group": "a"}, launcher])),
            ),
            (
                json!({"org.junit.jupiter:junit-jupiter-api": api, "org.junit.jupiter:junit-jupiter-engine": api, "org.junit.platform:junit-platform-commons": commons, "org.junit.platform:junit-platform-launcher": commons}),
                None,
            ),
            (
                json!({"org.junit.platform:junit-platform-commons": commons}),
                None,
            ),
            (json!({"junit:junit": {"version": "4.13.2"}}), None),
        ] {
            let resolved = json!({"artifacts": artifacts}).to_string();
            let added =
                with_junit_runner("{\"artifacts\": [{\"group\": \"a\"}]}", resolved.as_bytes())
                    .expect(&resolved)
                    .map(|config| from_str::<Value>(&config).expect("json")["artifacts"].clone());
            assert_eq!(added, want, "{resolved}");
        }
        assert_eq!(with_junit_runner("{}", b"").map_err(drop), Err(()));
    }

    #[test]
    fn kotlin_test_gets_the_junit_of_the_lock() {
        let kotlin = json!({"version": "2.2.0"});
        let jupiter = json!({"org.junit.jupiter:junit-jupiter-api": {"version": "5.14.4"}, "org.junit.jupiter:junit-jupiter-engine": {"version": "5.14.4"}});
        for (listed, others, want) in [
            ("kotlin-test", json!({}), Some("kotlin-test-junit5")),
            ("kotlin-test", jupiter, Some("kotlin-test-junit5")),
            (
                "kotlin-test",
                json!({"junit:junit": {"version": "4.13.2"}}),
                Some("kotlin-test-junit"),
            ),
            (
                "kotlin-test",
                json!({"org.jetbrains.kotlin:kotlin-test-testing": kotlin}),
                None,
            ),
            ("kotlin-stdlib", json!({}), None),
        ] {
            let mut resolved = json!({"artifacts": others});
            resolved["artifacts"]["org.jetbrains.kotlin:kotlin-test"] = kotlin.clone();
            let library = json!({"group": "org.jetbrains.kotlin", "artifact": listed});
            let config = json!({"artifacts": [library]}).to_string();
            let added = with_junit_runner(&config, resolved.to_string().as_bytes())
                .expect(listed)
                .map(|config| from_str::<Value>(&config).expect("json")["artifacts"][1].clone());
            let want = want.map(
                |artifact| json!({"group": "org.jetbrains.kotlin", "artifact": artifact, "version": "2.2.0"}),
            );
            assert_eq!(added, want, "{listed} {resolved}");
        }
    }

    #[test]
    fn check_reads_only_the_marker_without_running_java() {
        let dir = manifest_dir();
        let request = set_request(dir.path(), true);
        let tools = Tools {
            jar: "/nonexistent/resolver.jar".into(),
            java: "/nonexistent/java".into(),
        };
        assert_eq!(lock(&tools, &request, &Files), Ok(Outcome::Stale));
        let lock_path = dir.path().join(&request.lock);
        fs::write(&lock_path, "{\n  \"artifacts\": {}\n}\n").expect("lock");
        assert_eq!(lock(&tools, &request, &Files), Ok(Outcome::Stale));
        let digest = dx_digest::sha256_hex(MANIFEST.as_bytes());
        let fresh = format!("{{\n  \"{MARKER}\": \"{digest}\",\n  \"artifacts\": {{}}\n}}\n");
        fs::write(&lock_path, &fresh).expect("lock");
        assert_eq!(lock(&tools, &request, &Files), Ok(Outcome::Fresh));
        assert_eq!(
            lock(&tools, &set_request(dir.path(), false), &Files),
            Ok(Outcome::Fresh)
        );
        fs::write(dir.path().join(&request.manifest), format!("{MANIFEST}\n")).expect("edit");
        assert_eq!(lock(&tools, &request, &Files), Ok(Outcome::Stale));
        assert_eq!(fs::read_to_string(&lock_path).expect("lock"), fresh);
    }
}
