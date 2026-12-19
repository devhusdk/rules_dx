#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::io::{BufRead as _, BufReader};
    use std::process::{Child, Command, Stdio};

    use dx_testing::{assert_success, env_file, read_json, run};

    struct Registry {
        child: Child,
        host: String,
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
            let _drained = std::thread::spawn(move || log.for_each(drop));
            Self {
                child,
                host: format!("localhost:{port}"),
            }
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
        let index = read_json(&env_file("IMAGE").join("index.json")).expect("image index");
        let digest = index["manifests"][0]["digest"].as_str().expect("digest");
        for tag in tags.lines() {
            assert_eq!(
                crane(&["digest", &format!("{repository}:{tag}")]).trim(),
                digest
            );
        }
    }
}
