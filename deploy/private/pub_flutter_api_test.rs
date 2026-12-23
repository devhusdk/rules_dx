#[cfg(test)]
mod tests {
    use dx_archive::{TarWriter, gzip};
    use dx_testing::http::{Reply, serve};
    use dx_testing::{
        CommandExt as _, assert_exit_code, assert_success, env_file, env_text, hermetic_env,
        path_text, read, read_json, rlocation, write_json,
    };
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::sync::{Arc, OnceLock};

    const PACKAGE: &str = "dx_pub_flutter_fixture";
    const LIBRARY: &str = "lib/dx_pub_flutter_fixture.dart";
    const PREVIOUS: &str = "1.0.0";

    struct Package {
        files: Vec<(&'static str, String)>,
        pubspec: Value,
    }

    fn runfile(config: &Value, key: &str) -> PathBuf {
        rlocation(config[key].as_str().expect(key)).expect(key)
    }

    fn fixture_text(config: &Value, name: &str) -> String {
        let rloc = config["package_rlocs"]
            .as_array()
            .expect("package_rlocs")
            .iter()
            .filter_map(Value::as_str)
            .find(|rloc| rloc.ends_with(name))
            .expect(name);
        read(&rlocation(rloc).expect(name))
    }

    fn previous_release(config: &Value, extra: &str) -> Package {
        let pubspec = json!({
            "name": PACKAGE,
            "version": PREVIOUS,
            "environment": {"sdk": "^3.0.0"},
            "dependencies": {"flutter": {"sdk": "flutter"}},
        });
        Package {
            files: vec![(LIBRARY, format!("{}{extra}", fixture_text(config, LIBRARY)))],
            pubspec,
        }
    }

    fn flutter_dependencies(config: &Value) -> Vec<(String, String)> {
        let manifest = runfile(config, "flutter_root_rloc");
        let root = manifest.ancestors().nth(3).expect("flutter root");
        read(&root.join("packages/flutter/pubspec.yaml"))
            .lines()
            .skip_while(|line| *line != "dependencies:")
            .take_while(|line| *line != "dev_dependencies:")
            .filter_map(|line| line.strip_prefix("  ")?.split_once(": "))
            .filter(|&(name, _)| !name.starts_with(['#', ' ']))
            .map(|(name, version)| (name.to_owned(), version.trim_start_matches('^').to_owned()))
            .collect()
    }

    fn empty_package(name: &str, version: &str) -> Package {
        Package {
            files: Vec::new(),
            pubspec: json!({
                "name": name,
                "version": version,
                "environment": {"sdk": "^3.0.0"},
            }),
        }
    }

    fn archive(package: &Package) -> Vec<u8> {
        let mut tar = TarWriter::new();
        let manifest = package.pubspec.to_string();
        tar.add_file("pubspec.yaml", manifest.as_bytes(), 0o644)
            .expect("pubspec");
        for file in &package.files {
            tar.add_file(file.0, file.1.as_bytes(), 0o644)
                .expect("package file");
        }
        gzip(&tar.finish_tar().expect("tar")).expect("gzip")
    }

    fn registry(packages: Vec<Package>) -> String {
        let origin = Arc::new(OnceLock::<String>::new());
        let known = Arc::clone(&origin);
        let served: HashMap<String, Package> = packages
            .into_iter()
            .map(|package| {
                let name = package.pubspec["name"].as_str().expect("name").to_owned();
                (name, package)
            })
            .collect();
        let (url, _log) = serve(move |target| {
            if let Some(name) = target.strip_prefix("/archives/") {
                return Some(Reply {
                    body: archive(served.get(name)?),
                    content_type: "application/gzip",
                });
            }
            let name = target.strip_prefix("/api/packages/")?;
            let release = json!({
                "version": served.get(name)?.pubspec["version"],
                "pubspec": served.get(name)?.pubspec,
                "archive_url": format!("{}/archives/{name}", known.get()?),
            });
            Some(Reply {
                body: json!({"name": name, "latest": release, "versions": [release]})
                    .to_string()
                    .into_bytes(),
                content_type: "application/json",
            })
        })
        .expect("registry");
        origin.set(url.clone()).expect("one origin");
        url
    }

    fn staged_against(extra: &str, scratch: &Path) -> Output {
        let mut document =
            read_json(&rlocation(&env_text("DX_PUB_CONFIG")).expect("config")).expect("config");
        let config = &mut document["config"];
        let mut packages = vec![previous_release(config, extra)];
        packages.extend(
            flutter_dependencies(config)
                .iter()
                .map(|dependency| empty_package(&dependency.0, &dependency.1)),
        );
        config["registry_url"] = Value::String(registry(packages));
        let local = scratch.join("config.json");
        write_json(&local, &document).expect("local config");
        let mut command = Command::new(env_file("DX_DEPLOY_TOOL"));
        hermetic_env(&mut command, scratch)
            .arg("deploy_tool")
            .arg(scratch.join("out"))
            .env("DX_DEPLOY_CONFIG", path_text(&local))
            .env("PATH", scratch.join("empty"))
            .run_output()
            .expect("the deploy tool runs")
    }

    fn stdout(run: &Output) -> String {
        String::from_utf8_lossy(&run.stdout).into_owned()
    }

    #[test]
    fn a_removed_class_of_a_flutter_package_is_breaking() {
        let scratch = dx_test_scratch::tempdir("pub-flutter-breaking");
        let run = staged_against("\nclass Gone {}\n", scratch.path());
        assert_exit_code(&run, 1);
        let text = stdout(&run);
        assert!(
            text.contains("api compat: 1 breaking change(s) against 1.0.0 (1.0.0 -> 1.1.0)")
                && text.contains("\"Gone\" removed"),
            "{text}"
        );
    }

    #[test]
    fn an_unchanged_flutter_package_is_clean() {
        let scratch = dx_test_scratch::tempdir("pub-flutter-clean");
        let run = staged_against("", scratch.path());
        assert_success(&run);
        let text = stdout(&run);
        assert!(
            text.contains("api compat: 0 breaking change(s) against 1.0.0 (1.0.0 -> 1.1.0)"),
            "{text}"
        );
    }
}
