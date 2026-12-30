#[cfg(test)]
mod tests {
    use core::cell::RefCell;
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    use std::path::Path;
    use std::thread;

    use dx_lock::{Download, Error};
    use java_lock::{
        MARKER, Outcome, Repositories, Request, Tools, config, declared_repositories, lock,
        own_repositories, run_process, with_junit_runner,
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
            let Some(path) = url.strip_prefix("file:") else {
                return Err(Error::missing("not a file"));
            };
            let path = path
                .strip_prefix('/')
                .filter(|rest| Path::new(rest).is_absolute())
                .unwrap_or(path);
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
            repositories: Repositories::Own(vec![repository()]),
        }
    }

    fn manifest_dir() -> dx_lock_testing::TempDir {
        let hub = dx_families::hub("maven").expect("maven is registered");
        dx_lock_testing::dir_with(&[(&hub.manifest, MANIFEST)])
    }

    #[test]
    fn declared_repositories_are_listed_with_the_public_ones_a_lock_needs() {
        let central = [
            "https://maven-central.storage-download.googleapis.com/maven2/",
            "https://repo1.maven.org/maven2/",
        ];
        let own = "https://repo.example/maven2/";
        let google = "https://dl.google.com/dl/android/maven2/";
        let portal = "https://plugins.gradle.org/m2/";
        for (declared, module, extra) in [
            (vec![], "androidx.core:core", None),
            (
                vec!["file:///repo", "https://u:p@repo.example/"],
                "a:b",
                None,
            ),
            (vec![own], "a:b", Some(vec![own])),
            (
                vec![central[0], "https://repo1.maven.org/maven2", own],
                "a:b",
                Some(vec![own]),
            ),
            (
                vec![own],
                "androidx.core:core",
                Some(vec![own, "https://maven.google.com/"]),
            ),
            (vec![google], "androidx.core:core", Some(vec![google])),
            (
                vec![own],
                "me.champeau.jmh:jmh-gradle-plugin",
                Some(vec![own, portal]),
            ),
            (vec![portal], "a:some-gradle-plugin", Some(vec![portal])),
        ] {
            let want: Vec<&str> = extra
                .map(|extra| central.into_iter().chain(extra).collect())
                .unwrap_or_default();
            assert_eq!(
                own_repositories(declared.iter().copied(), [module]),
                want,
                "{declared:?} {module}"
            );
        }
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
        let written = written.replace(&repository(), CANONICAL).replace(
            &dx_digest::sha256_hex(format!("{MANIFEST}\n{}", repository()).as_bytes()),
            &dx_digest::sha256_hex(MANIFEST.as_bytes()),
        );
        fs::write(&canonical, written).expect("canonical lock");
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

    fn crc32(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(u32::MAX, |crc, &byte| {
            (0..8).fold(crc ^ u32::from(byte), |crc, _| {
                (crc >> 1) ^ (0xEDB8_8320 & 0_u32.wrapping_sub(crc & 1))
            })
        })
    }

    fn stored_zip(name: &str, content: &[u8]) -> Vec<u8> {
        let size = u32::try_from(content.len()).expect("size").to_le_bytes();
        let length = u16::try_from(name.len()).expect("name").to_le_bytes();
        let mut sizes = crc32(content).to_le_bytes().to_vec();
        sizes.extend([size, size].concat());
        sizes.extend(length);
        let mut zip = b"PK\x03\x04\x14\0\0\0\0\0\0\0!\0".to_vec();
        zip.extend([sizes.as_slice(), &[0; 2], name.as_bytes(), content].concat());
        let directory = u32::try_from(zip.len()).expect("offset");
        zip.extend(b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0!\0");
        zip.extend([sizes.as_slice(), &[0; 14], name.as_bytes()].concat());
        let end = u32::try_from(zip.len()).expect("offset");
        zip.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
        zip.extend((end - directory).to_le_bytes());
        zip.extend(directory.to_le_bytes());
        zip.extend([0; 2]);
        zip
    }

    fn serve(files: BTreeMap<String, Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("address");
        drop(thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.expect("connection");
                let mut request = BufReader::new(stream.try_clone().expect("clone")).lines();
                let line = request.next().expect("request").expect("request line");
                while request
                    .next()
                    .is_some_and(|header| !header.expect("header").is_empty())
                {}
                let mut words = line.split(' ');
                let method = words.next().expect("method");
                let path = words.next().expect("path");
                let body = files.get(path);
                let status = if body.is_some() {
                    "200 OK"
                } else {
                    "404 Not Found"
                };
                let length = body.map_or(0, Vec::len);
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                );
                stream.write_all(head.as_bytes()).expect("head");
                if method == "GET"
                    && let Some(body) = body
                {
                    stream.write_all(body).expect("body");
                }
            }
        }));
        format!("http://{address}/")
    }

    #[test]
    fn a_downloaded_aar_is_locked_with_its_packages() {
        let hub = dx_families::hub("maven").expect("maven is registered");
        let dir = dx_lock_testing::dir_with(&[(
            &hub.manifest,
            "[libraries]\ndroid = \"com.example:droid:1.0\"\n",
        )]);
        let classes = stored_zip("com/example/droid/Widget.class", b"");
        let pom = "<project><modelVersion>4.0.0</modelVersion><groupId>com.example</groupId><artifactId>droid</artifactId><version>1.0</version><packaging>aar</packaging></project>";
        let url = serve(BTreeMap::from([
            (
                "/com/example/droid/1.0/droid-1.0.pom".to_owned(),
                pom.into(),
            ),
            (
                "/com/example/droid/1.0/droid-1.0.aar".to_owned(),
                stored_zip("classes.jar", &classes),
            ),
        ]));
        let request = Request {
            repositories: Repositories::Own(vec![url]),
            ..set_request(dir.path(), false)
        };
        let tools = Tools {
            jar: dx_testing::env_file("DX_MAVEN_RESOLVER"),
            java: dx_testing::env_file("DX_MAVEN_JAVA"),
        };
        assert_eq!(lock(&tools, &request, &Files), Ok(Outcome::Written));
        let written = fs::read_to_string(dir.path().join(&request.lock)).expect("lock");
        let parsed: Value = from_str(&written).expect("json");
        assert_eq!(
            parsed["packages"]["com.example:droid:aar"],
            json!(["com.example.droid"]),
            "{written}"
        );
    }

    #[test]
    fn a_dependency_without_a_jar_is_found_over_http() {
        let hub = dx_families::hub("maven").expect("maven is registered");
        let dir = dx_lock_testing::dir_with(&[(
            &hub.manifest,
            "[libraries]\nplugin = \"com.example:plugin:1.0\"\n",
        )]);
        let pom = "<project><modelVersion>4.0.0</modelVersion><groupId>com.example</groupId><artifactId>plugin</artifactId><version>1.0</version><packaging>pom</packaging></project>";
        let url = serve(BTreeMap::from([(
            "/com/example/plugin/1.0/plugin-1.0.pom".to_owned(),
            pom.into(),
        )]));
        let request = Request {
            repositories: Repositories::Own(vec![url]),
            ..set_request(dir.path(), false)
        };
        let tools = Tools {
            jar: dx_testing::env_file("DX_MAVEN_RESOLVER"),
            java: dx_testing::env_file("DX_MAVEN_JAVA"),
        };
        assert_eq!(lock(&tools, &request, &Files), Ok(Outcome::Written));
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
                repositories: Repositories::Own(vec![format!(
                    "file:/{}/",
                    url.trim_start_matches('/')
                )]),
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
                repositories: Repositories::Own(vec![format!(
                    "file:/{}/",
                    url.trim_start_matches('/')
                )]),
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

    struct Asked {
        broken: Option<String>,
        urls: RefCell<Vec<String>>,
    }

    impl Download for Asked {
        fn bytes(&self, url: &str) -> Result<Vec<u8>, Error> {
            self.urls.borrow_mut().push(url.to_owned());
            if self
                .broken
                .as_ref()
                .is_some_and(|broken| url.starts_with(broken))
            {
                return Err(Error::new("HTTP 503"));
            }
            Files.bytes(url)
        }
    }

    fn publish(root: &Path, name: &str, jar: Option<&[u8]>, body: &str) {
        let version = root.join(format!("com/example/{name}/1.0"));
        fs::create_dir_all(&version).expect("version directory");
        fs::write(
            version.join(format!("{name}-1.0.pom")),
            format!("<project><modelVersion>4.0.0</modelVersion><groupId>com.example</groupId><artifactId>{name}</artifactId><version>1.0</version>{body}</project>"),
        )
        .expect("pom");
        if let Some(jar) = jar {
            fs::write(version.join(format!("{name}-1.0.jar")), jar).expect("jar");
        }
    }

    fn needs(names: &[&str]) -> String {
        let listed = names.join("</artifactId><version>1.0</version></dependency><dependency><groupId>com.example</groupId><artifactId>");
        format!(
            "<dependencies><dependency><groupId>com.example</groupId><artifactId>{listed}</artifactId><version>1.0</version></dependency></dependencies>"
        )
    }

    type Named<'name> = (&'name str, &'name str);
    type Published<'name> = (&'name str, &'name str, &'name [Named<'name>]);

    fn write_pom(root: &Path, name: &str, version: &str, needs: &[Named<'_>]) {
        let directory = root.join(format!("com/example/{name}/{version}"));
        fs::create_dir_all(&directory).expect("version directory");
        let listed = needs
            .iter()
            .map(|(needed, asked)| format!("<dependency><groupId>com.example</groupId><artifactId>{needed}</artifactId><version>{asked}</version></dependency>"))
            .collect::<Vec<_>>()
            .concat();
        fs::write(
            directory.join(format!("{name}-{version}.pom")),
            format!("<project><modelVersion>4.0.0</modelVersion><groupId>com.example</groupId><artifactId>{name}</artifactId><version>{version}</version><dependencies>{listed}</dependencies></project>"),
        )
        .expect("pom");
        fs::write(directory.join(format!("{name}-{version}.jar")), EMPTY_JAR).expect("jar");
    }

    fn locked_versions(
        published: &[Published<'_>],
        builds: &[&str],
        libraries: &str,
    ) -> Result<Value, String> {
        let hub = dx_families::hub("maven").expect("maven is registered");
        let dir =
            dx_lock_testing::dir_with(&[(&hub.manifest, &format!("[libraries]\n{libraries}\n"))]);
        for build in builds {
            fs::write(dir.path().join(build), "").expect("build file");
        }
        let root = dir.path().join("maven");
        for &(name, version, needed) in published {
            write_pom(&root, name, version, needed);
            if let Some(library) = name.strip_suffix("-jvm") {
                let module = json!({"variants": [{
                    "attributes": {"org.jetbrains.kotlin.platform.type": "jvm"},
                    "available-at": {"group": "com.example", "module": name, "version": version},
                }]});
                fs::write(
                    root.join(format!(
                        "com/example/{library}/{version}/{library}-{version}.module"
                    )),
                    module.to_string(),
                )
                .expect("module metadata");
            }
        }
        publish(
            &root,
            "all",
            None,
            &format!(
                "<packaging>pom</packaging><dependencyManagement>{}</dependencyManagement>",
                needs(&["old"])
            ),
        );
        publish(
            &root,
            "moved",
            None,
            "<distributionManagement><relocation><artifactId>target</artifactId></relocation></distributionManagement>",
        );
        let url = dx_path::posix(&root);
        let request = Request {
            repositories: Repositories::Own(vec![format!(
                "file:/{}/",
                url.trim_start_matches('/')
            )]),
            ..set_request(dir.path(), false)
        };
        let tools = Tools {
            jar: dx_testing::env_file("DX_MAVEN_RESOLVER"),
            java: dx_testing::env_file("DX_MAVEN_JAVA"),
        };
        assert_eq!(lock(&tools, &request, &Files)?, Outcome::Written);
        let written = fs::read_to_string(dir.path().join(&request.lock)).expect("lock");
        let parsed: Value = from_str(&written).expect("json");
        assert_eq!(
            parsed["repositories"].as_object().map(serde_json::Map::len),
            Some(1)
        );
        Ok(parsed["artifacts"]
            .as_object()
            .expect("artifacts")
            .iter()
            .map(|(name, artifact)| {
                (
                    name.trim_start_matches("com.example:").to_owned(),
                    artifact["version"].clone(),
                )
            })
            .collect())
    }

    #[test]
    fn exact_ranges_of_different_versions_take_the_highest() {
        let published: &[Published<'_>] = &[
            ("base", "1.9", &[]),
            ("base", "1.10", &[("leaf", "1.0")]),
            ("leaf", "1.0", &[]),
            ("plain", "1.0", &[("base", "1.9")]),
            ("old", "1.0", &[("base", "[1.9,1.9]")]),
            ("new", "1.0", &[("base", "[1.10]")]),
            ("deep", "1.0", &[("new", "1.0")]),
        ];
        for (libraries, want) in [
            (
                "old = \"com.example:old:1.0\"\nnew = \"com.example:new:1.0\"",
                json!({"base": "1.10", "leaf": "1.0", "new": "1.0", "old": "1.0"}),
            ),
            (
                "plain = \"com.example:plain:1.0\"\ndeep = \"com.example:deep:1.0\"",
                json!({"base": "1.10", "deep": "1.0", "leaf": "1.0", "new": "1.0", "plain": "1.0"}),
            ),
            (
                "old = \"com.example:old:1.0\"\nnew = \"com.example:new:1.0\"\nbase = \"com.example:base:1.9\"",
                json!({"base": "1.9", "new": "1.0", "old": "1.0"}),
            ),
            (
                "all = { module = \"com.example:all\", version = \"1.0\", is_bom = \"true\" }\nold = { module = \"com.example:old\" }\nnew = \"com.example:new:1.0\"",
                json!({"base": "1.10", "leaf": "1.0", "new": "1.0", "old": "1.0"}),
            ),
        ] {
            for builds in [&[][..], &["pom.xml"]] {
                assert_eq!(
                    locked_versions(published, builds, libraries),
                    Ok(want.clone()),
                    "{libraries} {builds:?}"
                );
            }
        }
    }

    #[test]
    fn a_maven_project_takes_the_nearest_version_and_others_the_highest() {
        let published: &[Published<'_>] = &[
            ("std", "1.9", &[]),
            ("std", "1.10", &[]),
            ("std", "1.11", &[]),
            ("mid", "1.0", &[("std", "1.9")]),
            ("mid", "2.0", &[("std", "1.11")]),
            ("old", "1.0", &[("std", "1.9"), ("mid", "1.0")]),
            ("new", "1.0", &[("wrap", "1.0")]),
            ("wrap", "1.0", &[("std", "1.10"), ("mid", "2.0")]),
            ("multi", "1.0", &[("part", "1.0")]),
            ("multi-jvm", "1.0", &[("part", "2.0")]),
            ("part", "1.0", &[]),
            ("part", "2.0", &[]),
            ("part-jvm", "1.0", &[]),
            ("part-jvm", "2.0", &[]),
            ("moved", "0.9", &[]),
            ("target", "1.0", &[]),
            ("first", "1.0", &[("moved", "0.9")]),
            ("second", "1.0", &[("moved", "1.0")]),
            ("third", "1.0", &[("moved", "0.9")]),
        ];
        let both = "old = \"com.example:old:1.0\"\nnew = \"com.example:new:1.0\"";
        let highest =
            json!({"mid": "2.0", "new": "1.0", "old": "1.0", "std": "1.11", "wrap": "1.0"});
        let nearest =
            json!({"mid": "1.0", "new": "1.0", "old": "1.0", "std": "1.9", "wrap": "1.0"});
        let with_std = format!("{both}\nstd = \"com.example:std:1.9\"");
        for (builds, libraries, want) in [
            (&[][..], both, &highest),
            (&["build.gradle.kts", "pom.xml"], both, &highest),
            (&["build.sbt"], both, &highest),
            (&["pom.xml"], both, &nearest),
            (
                &[],
                with_std.as_str(),
                &json!({"mid": "2.0", "new": "1.0", "old": "1.0", "std": "1.9", "wrap": "1.0"}),
            ),
            (
                &[],
                "multi = \"com.example:multi:1.0\"",
                &json!({"multi": "1.0", "multi-jvm": "1.0", "part": "2.0", "part-jvm": "2.0"}),
            ),
            (
                &[],
                "first = \"com.example:first:1.0\"\nsecond = \"com.example:second:1.0\"",
                &json!({"first": "1.0", "second": "1.0", "target": "1.0"}),
            ),
            (
                &[],
                "second = \"com.example:second:1.0\"\nthird = \"com.example:third:1.0\"",
                &json!({"second": "1.0", "target": "1.0", "third": "1.0"}),
            ),
        ] {
            assert_eq!(
                locked_versions(published, builds, libraries).as_ref(),
                Ok(want),
                "{builds:?} {libraries}"
            );
        }
    }

    struct Hosts {
        central: String,
        dir: dx_lock_testing::TempDir,
        portal: String,
    }

    impl Hosts {
        fn new(library: &str) -> Self {
            let hub = dx_families::hub("maven").expect("maven is registered");
            let dir = dx_lock_testing::dir_with(&[(
                &hub.manifest,
                &format!("[libraries]\nown = \"com.example:{library}:1.0\"\n"),
            )]);
            let central = dir.path().join("central");
            let portal = dir.path().join("portal");
            let jar = fs::read(dx_testing::env_file("REPO").with_extension("jar")).expect("jar");
            let other = EMPTY_JAR.as_slice();
            publish(&central, "lib", Some(&jar), "");
            publish(
                &central,
                "central-gradle-plugin",
                Some(&jar),
                &needs(&["lib"]),
            );
            publish(&portal, "lib", Some(other), "");
            publish(&portal, "central-gradle-plugin", Some(other), "");
            publish(
                &portal,
                "own-gradle-plugin",
                Some(&jar),
                "<parent><groupId>com.example</groupId><artifactId>parent</artifactId><version>1.0</version></parent>",
            );
            publish(
                &portal,
                "parent",
                None,
                &format!("<packaging>pom</packaging>{}", needs(&["lib", "helper"])),
            );
            publish(&portal, "helper", Some(&jar), "");
            publish(&portal, "upgradle", Some(&jar), "");
            let url =
                |root: &Path| format!("file:/{}/", dx_path::posix(root).trim_start_matches('/'));
            Self {
                central: url(&central),
                portal: url(&portal),
                dir,
            }
        }

        fn public(&self) -> Repositories {
            Repositories::Public {
                central: vec![self.central.clone()],
                gradle_plugins: self.portal.clone(),
            }
        }

        fn lock(
            &self,
            repositories: Repositories,
            broken: Option<&String>,
        ) -> (Result<Value, String>, Vec<String>) {
            let request = Request {
                repositories,
                ..set_request(self.dir.path(), false)
            };
            let tools = Tools {
                jar: dx_testing::env_file("DX_MAVEN_RESOLVER"),
                java: dx_testing::env_file("DX_MAVEN_JAVA"),
            };
            let downloads = Asked {
                broken: broken.cloned(),
                urls: RefCell::default(),
            };
            let written = lock(&tools, &request, &downloads).map(|outcome| {
                assert_eq!(outcome, Outcome::Written);
                let lock = fs::read_to_string(self.dir.path().join(&request.lock)).expect("lock");
                from_str(&lock).expect("json")
            });
            let mut asked = downloads.urls.into_inner();
            asked.retain(|url| url.starts_with(&self.portal));
            (written, asked)
        }
    }

    #[test]
    fn the_plugin_portal_serves_only_what_no_other_repository_has() {
        let hosts = Hosts::new("own-gradle-plugin");
        let (written, asked) = hosts.lock(hosts.public(), None);
        let written = written.expect("lock");
        let jar = fs::read(dx_testing::env_file("REPO").with_extension("jar")).expect("jar");
        let checksum = json!(dx_digest::sha256_hex(&jar));
        for module in ["lib", "helper", "own-gradle-plugin"] {
            assert_eq!(
                written["artifacts"][format!("com.example:{module}")]["shasums"]["jar"],
                checksum,
                "{module}"
            );
        }
        assert_eq!(
            written["repositories"],
            json!({
                hosts.central.as_str(): ["com.example:lib"],
                hosts.portal.as_str(): ["com.example:helper", "com.example:own-gradle-plugin"],
            })
        );
        assert_eq!(
            written["dependencies"],
            json!({"com.example:own-gradle-plugin": ["com.example:helper", "com.example:lib"]})
        );
        assert!(!asked.iter().any(|url| url.contains("/lib/")), "{asked:?}");
    }

    #[test]
    fn the_plugin_portal_serves_a_classifier_that_no_other_repository_has() {
        let hosts = Hosts::new("own-gradle-plugin");
        let portal = hosts.dir.path().join("portal");
        let hub = dx_families::hub("maven").expect("maven is registered");
        fs::write(
            hosts.dir.path().join(&hub.manifest),
            "[libraries]\nown = { module = \"com.example:own-gradle-plugin\", version = \"1.0\", classifier = \"all\" }\nshared = { module = \"com.example:central-gradle-plugin\", version = \"1.0\", classifier = \"all\" }\n",
        )
        .expect("catalog");
        let jar = fs::read(dx_testing::env_file("REPO").with_extension("jar")).expect("jar");
        for (root, name) in [
            (&portal, "own-gradle-plugin"),
            (&portal, "central-gradle-plugin"),
            (&portal, "helper"),
        ] {
            fs::write(
                root.join(format!("com/example/{name}/1.0/{name}-1.0-all.jar")),
                &jar,
            )
            .expect("classifier jar");
        }
        publish(
            &portal,
            "parent",
            None,
            "<packaging>pom</packaging><dependencies><dependency><groupId>com.example</groupId><artifactId>helper</artifactId><version>1.0</version><classifier>all</classifier></dependency></dependencies>",
        );
        let (written, _) = hosts.lock(hosts.public(), None);
        let written = written.expect("lock");
        let checksum = json!(dx_digest::sha256_hex(&jar));
        for module in ["own-gradle-plugin", "central-gradle-plugin", "helper"] {
            assert_eq!(
                written["artifacts"][format!("com.example:{module}")]["shasums"]["all"],
                checksum,
                "{module}: {written:#}"
            );
            assert!(
                written["repositories"][hosts.portal.as_str()]
                    .as_array()
                    .is_some_and(
                        |listed| listed.contains(&json!(format!("com.example:{module}:jar:all")))
                    ),
                "{module}: {written:#}"
            );
        }
    }

    #[test]
    fn a_lock_that_needs_no_plugin_portal_does_not_ask_it() {
        let hosts = Hosts::new("central-gradle-plugin");
        let (written, asked) = hosts.lock(hosts.public(), Some(&hosts.portal));
        assert_eq!(
            written.expect("lock")["repositories"],
            json!({hosts.central.as_str(): ["com.example:central-gradle-plugin", "com.example:lib"]})
        );
        assert_eq!(asked, Vec::<String>::new());
    }

    #[test]
    fn a_missing_artifact_fails_the_lock_without_the_plugin_portal() {
        for (library, own) in [("upgradle", false), ("own-gradle-plugin", true)] {
            let hosts = Hosts::new(library);
            let repositories = if own {
                Repositories::Own(vec![hosts.central.clone()])
            } else {
                hosts.public()
            };
            let (written, asked) = hosts.lock(repositories, None);
            let error = written.expect_err(library);
            assert!(
                error.contains(&format!("Could not find artifact com.example:{library}")),
                "{error}"
            );
            assert_eq!(asked, Vec::<String>::new(), "{library}");
        }
    }

    #[test]
    fn a_library_that_cannot_be_read_ends_the_error_with_the_reason() {
        for (library, is_broken) in [
            ("absent", false),
            ("absent", true),
            ("absent-gradle-plugin", false),
        ] {
            let hosts = Hosts::new(library);
            let (written, _) = hosts.lock(hosts.public(), is_broken.then_some(&hosts.central));
            let error = written.expect_err(library);
            let central = &hosts.central;
            let asked = if library == "absent" {
                central.clone()
            } else {
                format!("{central}, {}", hosts.portal)
            };
            let want = if is_broken {
                format!("{central}com/example/{library}/1.0/{library}-1.0.pom: HTTP 503")
            } else {
                format!(
                    "com.example:{library}:1.0 is in none of the repositories that the lock reads: {asked}"
                )
            };
            assert_eq!(error.lines().last(), Some(want.as_str()), "{error}");
        }
    }

    #[test]
    fn a_repository_that_cannot_be_read_does_not_count_as_one_without_the_artifact() {
        for is_central in [true, false] {
            let hosts = Hosts::new("own-gradle-plugin");
            let broken = if is_central {
                &hosts.central
            } else {
                &hosts.portal
            };
            let (written, _) = hosts.lock(hosts.public(), Some(broken));
            assert_eq!(
                written,
                Err(format!(
                    "{broken}com/example/own-gradle-plugin/1.0/own-gradle-plugin-1.0.pom: HTTP 503"
                ))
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
        let rendered = config(MANIFEST, &Repositories::default()).expect("config");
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
            let rendered = config(
                &format!("[libraries]\nx = {library}\n"),
                &Repositories::default(),
            )
            .expect(library);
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
            let parsed: Value =
                from_str(&config(&manifest, &Repositories::default()).expect("config"))
                    .expect("json");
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
                "[libraries]\ncompose-bom = { module = \"a:compose-bom\", version = \"1\" }\nx = { module = \"a:b\" }\n",
                "library x has no version, and no library has is_bom = \"true\": add is_bom = \"true\" to compose-bom if it holds x, or give x a version",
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
            assert_eq!(
                config(manifest, &Repositories::default()),
                Err(want.to_owned()),
                "{manifest}"
            );
        }
        let error = config("[libraries\n", &Repositories::default()).expect_err("no catalog");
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
            repositories: Repositories::default(),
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
        let rendered = config(&manifest, &Repositories::default()).expect("config");
        let parsed: Value = from_str(&rendered).expect("json");
        assert_eq!(parsed["globalExclusions"], json!(["org.example:skip"]));
    }

    #[test]
    fn google_is_asked_only_for_its_own_libraries() {
        for (library, asked) in [
            ("androidx.test:runner:1.7.0", true),
            ("com.android.tools.build:gradle:9.5.3", true),
            ("com.google.firebase:firebase-common:22.0.0", true),
            ("com.google.guava:guava:33.4.0-jre", false),
            ("androidxtra:lib:1.0", false),
        ] {
            let manifest = format!("{MANIFEST}own = \"{library}\"\n");
            let rendered = config(&manifest, &Repositories::default()).expect("config");
            let parsed: Value = from_str(&rendered).expect("json");
            let urls = parsed["repositories"].as_array().expect("repositories");
            assert_eq!(
                urls.iter()
                    .position(|url| url == "https://maven.google.com/"),
                asked.then_some(2),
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
        let old = json!({"version": "1.8.2"});
        let mixed = json!({"org.junit.jupiter:junit-jupiter-api": api, "org.junit.jupiter:junit-jupiter-engine": api, "org.junit.platform:junit-platform-commons": commons, "org.junit.platform:junit-platform-launcher": old});
        let other = json!({"group": "a"});
        let own = json!({"group": "org.junit.platform", "artifact": "junit-platform-launcher", "version": "1.8.2"});
        let newer = json!({"group": "org.junit.platform", "artifact": "junit-platform-launcher", "version": "6.0.1"});
        for (listed, artifacts, want) in [
            (&other, mixed.clone(), Some(json!([other, launcher]))),
            (&own, mixed.clone(), Some(json!([launcher]))),
            (&newer, mixed, None),
            (
                &other,
                json!({"org.junit.jupiter:junit-jupiter-api": api, "org.junit.platform:junit-platform-commons": commons}),
                Some(json!([other, engine, launcher])),
            ),
            (
                &other,
                json!({"org.junit.jupiter:junit-jupiter-api": api, "org.junit.jupiter:junit-jupiter-engine": api, "org.junit.platform:junit-platform-commons": commons}),
                Some(json!([other, launcher])),
            ),
            (
                &other,
                json!({"org.junit.jupiter:junit-jupiter-api": api, "org.junit.jupiter:junit-jupiter-engine": api, "org.junit.platform:junit-platform-commons": commons, "org.junit.platform:junit-platform-launcher": commons}),
                None,
            ),
            (
                &other,
                json!({"org.junit.platform:junit-platform-commons": commons}),
                None,
            ),
            (&other, json!({"junit:junit": {"version": "4.13.2"}}), None),
        ] {
            let resolved = json!({"artifacts": artifacts}).to_string();
            let added = with_junit_runner(
                &json!({"artifacts": [listed]}).to_string(),
                resolved.as_bytes(),
            )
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
    fn the_lock_reads_the_repositories_maven_install_lists() {
        const PROXY: &str =
            "maven = use_extension(\"@rules_dx//java:extensions.bzl\", \"maven\")\n";
        let listed = Repositories::Own(vec!["https://repo.example/m2/".to_owned()]);
        let install = |arguments: &str| format!("{PROXY}maven.install({arguments})\n");
        for (module, wanted) in [
            (None, Ok(Repositories::default())),
            (Some(PROXY.to_owned()), Ok(Repositories::default())),
            (
                Some(install("repositories = [\"https://repo.example/m2/\"]")),
                Ok(listed),
            ),
            (
                Some(install(
                    "name = \"other\", repositories = [\"https://repo.example/m2/\"]",
                )),
                Ok(Repositories::default()),
            ),
            (Some(install("repositories = URLS")), Err(())),
        ] {
            let dir = manifest_dir();
            if let Some(text) = &module {
                fs::write(dir.path().join("MODULE.bazel"), text).expect("module");
            }
            assert_eq!(
                declared_repositories(dir.path(), "maven").map_err(|_error| ()),
                wanted,
                "{module:?}"
            );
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
        let digest = dx_digest::sha256_hex(format!("{MANIFEST}\n{}", repository()).as_bytes());
        let fresh = format!("{{\n  \"{MARKER}\": \"{digest}\",\n  \"artifacts\": {{}}\n}}\n");
        fs::write(&lock_path, &fresh).expect("lock");
        assert_eq!(lock(&tools, &request, &Files), Ok(Outcome::Fresh));
        assert_eq!(
            lock(&tools, &set_request(dir.path(), false), &Files),
            Ok(Outcome::Fresh)
        );
        let elsewhere = Request {
            repositories: Repositories::default(),
            ..set_request(dir.path(), true)
        };
        assert_eq!(lock(&tools, &elsewhere, &Files), Ok(Outcome::Stale));
        let runnerless = json!({MARKER: digest, "artifacts": {"org.junit.jupiter:junit-jupiter-api": {"version": "5.14.4"}, "org.junit.platform:junit-platform-commons": {"version": "1.14.4"}}});
        fs::write(&lock_path, runnerless.to_string()).expect("lock");
        assert_eq!(lock(&tools, &request, &Files), Ok(Outcome::Stale));
        fs::write(&lock_path, &fresh).expect("lock");
        fs::write(dir.path().join(&request.manifest), format!("{MANIFEST}\n")).expect("edit");
        assert_eq!(lock(&tools, &request, &Files), Ok(Outcome::Stale));
        assert_eq!(fs::read_to_string(&lock_path).expect("lock"), fresh);
    }
}
