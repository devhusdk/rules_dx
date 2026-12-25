#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{BufReader, Read as _, Write as _};
    use std::path::Path;
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

    use dx_testing::{canonical_tempdir, env_file, read_bytes, write};
    use serde_json::{Value, json};

    const TARGETS: &[&str] = &[
        "aarch64-unknown-windows-msvc",
        "arm64-apple-macosx13.0",
        "x86_64-unknown-linux-gnu",
        "x86_64-unknown-windows-msvc",
    ];

    struct Worker {
        child: Child,
        requests: ChildStdin,
        responses: BufReader<ChildStdout>,
    }

    impl Worker {
        fn start(dir: &Path) -> Self {
            let mut child = Command::new(env_file("SWIFT_WORKER"))
                .arg(env_file("SWIFTC"))
                .arg("--persistent_worker")
                .current_dir(dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .expect("the worker starts");
            let requests = child.stdin.take().expect("piped stdin");
            let responses = BufReader::new(child.stdout.take().expect("piped stdout"));
            Self {
                child,
                requests,
                responses,
            }
        }

        fn compile(&mut self, target: &str, bin: &str, dependency: &str) {
            let request = json!({
                "arguments": [
                    "-target", target,
                    "-module-name", "Greet",
                    "-emit-object",
                    "-output-file-map", format!("{bin}/greet.output_file_map.json"),
                    "-Xfrontend", "-parse-stdlib",
                    "-Xwrapped-swift=-no-module-hash",
                    "greet.swift",
                ],
                "inputs": [
                    {"path": "greet.swift", "digest": "source"},
                    {"path": "dependency.txt", "digest": dependency},
                ],
            });
            writeln!(self.requests, "{request}").expect("the worker reads the request");
            let mut response = Vec::new();
            loop {
                let mut byte = [0u8; 1];
                self.responses
                    .read_exact(&mut byte)
                    .expect("the worker answers");
                response.push(byte[0]);
                if let Ok(response) = serde_json::from_slice::<Value>(&response) {
                    assert_eq!(response["exitCode"], 0, "{target}: {response}");
                    return;
                }
            }
        }
    }

    impl Drop for Worker {
        fn drop(&mut self) {
            drop(self.child.kill());
            drop(self.child.wait());
        }
    }

    #[test]
    fn objects_omit_their_path_and_unchanged_ones_skip_code_generation() {
        for target in TARGETS {
            let (_scratch, dir) = canonical_tempdir("swift-worker");
            write(
                &dir.join("greet.swift"),
                "@_cdecl(\"greet\") public func greet() {}\n",
            );
            let bins = ["bazel-out/first/bin", "bazel-out/second/bin"];
            let mut worker = Worker::start(&dir);
            for bin in bins {
                let map = json!({"greet.swift": {"object": format!("{bin}/greet.o")}});
                write(
                    &dir.join(bin).join("greet.output_file_map.json"),
                    map.to_string(),
                );
                worker.compile(target, bin, "old");
            }
            let object = |bin: &str| read_bytes(&dir.join(bin).join("greet.o"));
            let kept = |bin: &str| dir.join(bin).join("_swift_incremental/greet.o");
            assert!(
                object(bins[0]) == object(bins[1]),
                "{target}: the objects of two output directories differ"
            );
            assert!(
                read_bytes(&kept(bins[0])) != read_bytes(&kept(bins[1])),
                "{target}: the compiler no longer hashes the path of an object"
            );

            let written = || {
                fs::metadata(kept(bins[0]))
                    .and_then(|metadata| metadata.modified())
                    .expect("the object has a modification time")
            };
            let before = (written(), object(bins[0]));
            worker.compile(target, bins[0], "new");
            assert!(
                (written(), object(bins[0])) == before,
                "{target}: the compiler wrote an unchanged object again"
            );
        }
    }
}
