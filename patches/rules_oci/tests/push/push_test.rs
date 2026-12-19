#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::io::{BufRead as _, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::thread::{JoinHandle, spawn};

    use dx_testing::{assert_success, env_file, read_json, run, sha256_file};

    struct Registry {
        child: Child,
        host: String,
        log: Option<JoinHandle<Vec<String>>>,
    }

    impl Registry {
        fn start() -> Self {
            let mut child = Command::new(env_file("CRANE"))
                .args(["registry", "serve", "--address=127.0.0.1:0"])
                .stderr(Stdio::piped())
                .spawn()
                .expect("registry process");
            let mut log = BufReader::new(child.stderr.take().expect("registry log")).lines();
            let port = log
                .by_ref()
                .map(|line| line.expect("registry log line"))
                .find_map(|line| {
                    line.rsplit_once("serving on port ")
                        .map(|(_, port)| port.to_owned())
                })
                .expect("registry port");
            Self {
                child,
                host: format!("localhost:{port}"),
                log: Some(spawn(move || log.map_while(Result::ok).collect())),
            }
        }

        fn requests(mut self) -> Vec<String> {
            self.child.kill().expect("stop the registry");
            let log = self.log.take().expect("registry log");
            log.join().expect("registry log")
        }
    }

    impl Drop for Registry {
        fn drop(&mut self) {
            self.child.kill().expect("stop the registry");
            let _status = self.child.wait().expect("registry exit");
        }
    }

    fn crane(args: &[&str]) -> String {
        let output = run(&env_file("CRANE"), args, &[]).expect("crane");
        assert_success(&output);
        output.stdout
    }

    fn image_digest() -> String {
        let index = read_json(&env_file("IMAGE").join("index.json")).expect("image index");
        let digest = index["manifests"][0]["digest"].as_str().expect("digest");
        digest.to_owned()
    }

    #[test]
    fn push_uploads_the_image_under_its_remote_tags_and_the_given_tag() {
        let registry = Registry::start();
        let repository = format!("{}/image", registry.host);

        let pushed = run(
            &env_file("PUSH"),
            &["--repository", &repository, "--tag", "custom"],
            &[],
        )
        .expect("oci_push");
        assert_success(&pushed);

        let tags = crane(&["ls", &repository]);
        assert_eq!(
            tags.lines().collect::<BTreeSet<_>>(),
            BTreeSet::from(["custom", "latest", "nightly"])
        );
        for tag in tags.lines() {
            assert_eq!(
                crane(&["digest", &format!("{repository}:{tag}")]).trim(),
                image_digest()
            );
        }
    }

    #[test]
    fn push_uploads_the_remote_tags_with_a_large_environment() {
        let registry = Registry::start();
        let repository = format!("{}/image", registry.host);

        let pushed = run(
            &env_file("PUSH"),
            &["--repository", &repository],
            &[("DX_LARGE_VARIABLE", &"x".repeat(30_000))],
        )
        .expect("oci_push");
        assert_success(&pushed);

        let tags = crane(&["ls", &repository]);
        assert_eq!(
            tags.lines().collect::<BTreeSet<_>>(),
            BTreeSet::from(["latest", "nightly"])
        );
    }

    #[test]
    fn push_reads_the_repository_from_a_file_with_windows_line_endings() {
        let registry = Registry::start();
        let proxy = format!("http://{}", registry.host);

        let pushed = run(
            &env_file("PUSH_REPOSITORY_FILE"),
            &["--tag", "custom"],
            &[("HTTP_PROXY", &proxy), ("HTTPS_PROXY", &proxy)],
        )
        .expect("oci_push");
        assert_success(&pushed);

        let image = format!("{}/repository-file:custom", registry.host);
        assert_eq!(crane(&["digest", &image]).trim(), image_digest());
    }

    #[test]
    fn push_with_the_index_flag_tags_the_index_of_the_layout() {
        let registry = Registry::start();
        let repository = format!("{}/image", registry.host);

        let pushed = run(
            &env_file("PUSH"),
            &["--repository", &repository, "--tag", "custom", "--index"],
            &[],
        )
        .expect("oci_push");

        let digest = sha256_file(&env_file("IMAGE").join("index.json")).expect("digest");
        let tagged = format!("GET /v2/image/manifests/sha256:{digest}");
        let requests = registry.requests();
        assert!(
            requests.iter().any(|request| request.contains(&tagged)),
            "no {tagged} in {requests:#?}\n{}",
            pushed.combined()
        );
    }
}
