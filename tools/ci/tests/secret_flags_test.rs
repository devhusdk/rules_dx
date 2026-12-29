#[cfg(test)]
mod tests {
    use dx_testing::CommandExt as _;
    use std::env;
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt as _;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    type HelperCase<'case> = (
        &'case str,
        &'case [(&'case str, &'case str)],
        i32,
        Option<&'case str>,
    );
    type CacheCase<'case> = (
        &'case str,
        &'case [(&'case str, &'case str)],
        Option<&'case str>,
        i32,
        Option<&'case str>,
    );

    fn keep_system_vars(command: &mut Command) {
        for (key, value) in env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_lowercase()
                .starts_with("system")
            {
                let _unused = command.env(key, value);
            }
        }
    }

    fn run_node(dir: &Path, env: &[(&str, &str)]) -> (i32, String) {
        let mut command = Command::new(dx_testing::env_file("DX_NODE"));
        let _unused = command
            .arg(dx_testing::env_file("DX_SCAN_CJS"))
            .current_dir(dir)
            .env_clear();
        keep_system_vars(&mut command);
        for &(key, value) in env {
            let name = if key == "DX_UPLOAD_PATH" {
                "INPUT_PATH"
            } else {
                key
            };
            let _with_env = command.env(name, value);
        }
        let done = command.run_output().expect("run node");
        let mut output = String::from_utf8_lossy(&done.stdout).into_owned();
        output.push_str(&String::from_utf8_lossy(&done.stderr));
        (done.status.code().unwrap_or(-1), output)
    }

    fn run_scans(dir: &Path, env: &[(&str, &str)]) -> Vec<(&'static str, i32, String)> {
        let (code, output) = run_node(dir, env);
        vec![("node", code, output)]
    }

    fn assert_no_secret_printed(name: &str, output: &str) {
        for secret in ["k3y", "s3cr3t"] {
            assert!(
                !output.contains(secret),
                "{name} printed {secret}: {output}"
            );
        }
    }

    #[test]
    fn scan_finds_every_cache_secret() {
        let key = ("BUILDBUDDY_API_KEY", "k3y");
        let header = ("REMOTE_CACHE_HEADER", "x-t=s3cr3t");
        let empty = ("REMOTE_CACHE_HEADER", "x-t=");
        let no_equals = ("REMOTE_CACHE_HEADER", "novalue");
        let no_value = Some("has no value");
        let cases: &[CacheCase<'_>] = &[
            ("nothing set", &[], Some("k3y s3cr3t"), 0, None),
            ("key found", &[key], Some("has k3y"), 1, None),
            ("key clean", &[key], Some("clean"), 0, None),
            ("header value found", &[header], Some("has s3cr3t"), 1, None),
            ("header name only", &[header], Some("x-t"), 0, None),
            ("header empty value", &[empty], Some("x"), 1, no_value),
            ("header without =", &[no_equals], Some("x"), 1, no_value),
            ("key with header", &[key, header], Some("has k3y"), 1, None),
            ("path missing", &[key, header], None, 0, None),
        ];
        for &(name, env, content, status, expected) in cases {
            let dir = dx_test_scratch::tempdir("secret-scan");
            let upload = dir.path().join("upload");
            if let Some(body) = content {
                fs::create_dir_all(&upload).expect("create upload dir");
                fs::write(upload.join("report.txt"), body).expect("write upload");
            }
            let upload_path = upload.to_str().expect("utf-8 path");
            let mut vars = env.to_vec();
            vars.push(("DX_UPLOAD_PATH", upload_path));
            for (runner, code, output) in run_scans(dir.path(), &vars) {
                assert_eq!(code, status, "{runner} {name}: {output}");
                if let Some(text) = expected {
                    assert!(output.contains(text), "{runner} {name}: {output}");
                }
                assert_no_secret_printed(name, &output);
            }
        }
    }

    fn compress_with_node(jobs: &[(&str, &str)]) -> Vec<Vec<u8>> {
        let mut command = Command::new(dx_testing::env_file("DX_NODE"));
        let _unused = command
            .args([
                "-e",
                "const noise = Array.from({ length: 16 }, (_, i) => require('crypto').createHash('sha256').update(String(i)).digest('hex')).join(''); for (const job of process.argv.slice(1)) { const [method, text] = JSON.parse(job); console.log(require('zlib')[method](text + ' ' + noise).toString('hex')); }",
            ])
            .args(
                jobs.iter()
                    .map(|&(method, text)| format!("[{method:?},{text:?}]")),
            )
            .env_clear();
        keep_system_vars(&mut command);
        let done = command.run_output().expect("run node");
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        let lines = String::from_utf8_lossy(&done.stdout).into_owned();
        let packed: Vec<Vec<u8>> = lines
            .lines()
            .map(|line| {
                (0..line.len())
                    .step_by(2)
                    .map(|at| u8::from_str_radix(&line[at..at + 2], 16).expect("hex byte"))
                    .collect()
            })
            .collect();
        assert_eq!(packed.len(), jobs.len(), "one result per compression job");
        packed
    }

    #[test]
    fn scan_reads_inside_gzip_and_zstd_files() {
        let corrupt = |magic: &[u8], text: &str| [magic, &[0xff], text.as_bytes()].concat();
        let gzip = [0x1f, 0x8b];
        let zstd = [0x28, 0xb5, 0x2f, 0xfd];
        let mut compressed = compress_with_node(&[
            ("gzipSync", "has k3y"),
            ("zstdCompressSync", "has k3y"),
            ("zstdCompressSync", "cut off"),
            ("gzipSync", "clean"),
            ("zstdCompressSync", "clean"),
        ])
        .into_iter();
        let mut next = || compressed.next().expect("compressed data");
        let gzip_key = next();
        let zstd_key = next();
        let zstd_cut = next();
        let gzip_clean = next();
        let zstd_clean = next();
        for packed in [&gzip_key, &zstd_key] {
            assert!(
                !packed.windows(3).any(|bytes| bytes == b"k3y"),
                "the compressed data holds the key as plain bytes"
            );
        }
        let cut_zstd = [zstd_key.clone(), zstd_cut[..6].to_vec()].concat();
        let cases = [
            ("gzip with key", gzip_key, 1i32),
            ("gzip clean", gzip_clean, 0i32),
            ("corrupt gzip with key", corrupt(&gzip, "has k3y"), 1i32),
            ("corrupt gzip clean", corrupt(&gzip, "clean"), 0i32),
            ("zstd with key", zstd_key, 1i32),
            ("zstd clean", zstd_clean, 0i32),
            ("cut zstd with key", cut_zstd, 1i32),
            ("corrupt zstd clean", corrupt(&zstd, "clean"), 0i32),
        ];
        for (name, content, status) in cases {
            let dir = dx_test_scratch::tempdir("secret-scan-gzip");
            let upload = dir.path().join("upload");
            fs::create_dir_all(&upload).expect("create upload dir");
            fs::write(upload.join("trace.json.gz"), content).expect("write gzip");
            let env = [
                ("BUILDBUDDY_API_KEY", "k3y"),
                ("DX_UPLOAD_PATH", upload.to_str().expect("utf-8 path")),
            ];
            for (runner, code, output) in run_scans(dir.path(), &env) {
                assert_eq!(code, status, "{runner} {name}: {output}");
                assert_no_secret_printed(name, &output);
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn scan_follows_symlinks() {
        let cases = [
            ("link to a secret", "../outside.txt", None),
            ("dangling link", "../missing", Some("failed")),
        ];
        for (name, target, expected) in cases {
            let dir = dx_test_scratch::tempdir("secret-scan-link");
            let upload = dir.path().join("upload");
            fs::create_dir_all(&upload).expect("create upload dir");
            fs::write(dir.path().join("outside.txt"), "has k3y").expect("write outside");
            symlink(target, upload.join("link")).expect("symlink");
            let env = [
                ("BUILDBUDDY_API_KEY", "k3y"),
                ("DX_UPLOAD_PATH", upload.to_str().expect("utf-8 path")),
            ];
            for (runner, code, output) in run_scans(dir.path(), &env) {
                assert_eq!(code, 1i32, "{runner} {name}: {output}");
                if let Some(text) = expected {
                    assert!(output.contains(text), "{runner} {name}: {output}");
                }
                assert_no_secret_printed(name, &output);
            }
        }
    }

    fn helper_path(written: &str) -> String {
        written
            .trim()
            .rsplit('=')
            .next()
            .expect("helper path")
            .to_owned()
    }

    fn run_helper_node(dir: &Path, env: &[(&str, &str)]) -> (i32, String, String) {
        let temp = dir.join("temp");
        fs::create_dir_all(&temp).expect("create temp");
        let github_env = dir.join("github_env");
        let mut command = Command::new(dx_testing::env_file("DX_NODE"));
        let _unused = command
            .arg(dx_testing::env_file("DX_HELPER_JS"))
            .current_dir(dir)
            .env_clear()
            .env("RUNNER_OS", if cfg!(windows) { "Windows" } else { "Linux" })
            .env("RUNNER_TEMP", &temp)
            .env("GITHUB_ENV", &github_env);
        keep_system_vars(&mut command);
        for &(key, value) in env {
            let _with_env = command.env(key, value);
        }
        let done = command.run_output().expect("run node");
        let mut output = String::from_utf8_lossy(&done.stdout).into_owned();
        output.push_str(&String::from_utf8_lossy(&done.stderr));
        let written = fs::read_to_string(&github_env).unwrap_or_default();
        (done.status.code().unwrap_or(-1), output, written)
    }

    #[test]
    fn helper_action_writes_a_working_helper() {
        let key = ("BUILDBUDDY_API_KEY", "k3y");
        let cache = (
            "DX_REMOTE_CACHE_ARG",
            "--remote_cache=grpcs://remote.example.com",
        );
        let header = ("REMOTE_CACHE_HEADER", "x-t=s3cr3t");
        let own_host = (
            "DX_REMOTE_CACHE_ARG",
            "--remote_cache=grpcs://u@cache.example.com:443",
        );
        let cases: &[HelperCase<'_>] = &[
            ("key only", &[key], 0, Some("remote.buildbuddy.io=")),
            (
                "key with a custom cache",
                &[key, cache],
                0,
                Some(
                    "--remote_cache=grpcs://remote.example.com --credential_helper=remote.buildbuddy.io=",
                ),
            ),
            (
                "header",
                &[header, own_host],
                0,
                Some("--credential_helper=cache.example.com="),
            ),
            (
                "header wins over key",
                &[key, header, own_host],
                0,
                Some("--credential_helper=cache.example.com="),
            ),
            ("no equals", &[("REMOTE_CACHE_HEADER", "novalue")], 1, None),
            ("quote", &[("REMOTE_CACHE_HEADER", "x=a\"b")], 1, None),
            ("percent", &[("REMOTE_CACHE_HEADER", "x=a%b")], 1, None),
            ("nothing set", &[], 0, None),
        ];
        for &(name, env, status, args) in cases {
            let dir = dx_test_scratch::tempdir("helper-action-node");
            let (code, output, written) = run_helper_node(dir.path(), env);
            assert_eq!(code, status, "{name}: {output}");
            assert_no_secret_printed(name, &output);
            if status != 0i32 {
                assert!(output.contains("::error::"), "{name}: {output}");
            }
            let Some(wanted) = args else {
                assert!(written.is_empty(), "{name} wrote {written:?}");
                continue;
            };
            assert!(
                written.starts_with("BB_ARGS=") && written.contains(wanted),
                "{name}: {written}"
            );
            assert_eq!(
                helper_json(Path::new(&helper_path(&written)), env),
                helper_json(&repo_helper(), env),
                "{name}: the action's helper and the contributor helper disagree"
            );
        }
    }

    fn repo_helper() -> PathBuf {
        dx_testing::env_file(if cfg!(windows) {
            "DX_BUILDBUDDY_HELPER_BAT"
        } else {
            "DX_BUILDBUDDY_HELPER_SH"
        })
    }

    fn helper_json(helper: &Path, env: &[(&str, &str)]) -> String {
        let done = Command::new(helper)
            .env_remove("BUILDBUDDY_API_KEY")
            .env_remove("REMOTE_CACHE_HEADER")
            .envs(env.iter().copied())
            .run_output()
            .expect("run helper");
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
        String::from_utf8_lossy(&done.stdout).trim().to_owned()
    }

    #[test]
    fn every_helper_prints_the_header_json_bazel_reads() {
        let dir = dx_test_scratch::tempdir("helper-action-run");
        let header = [("REMOTE_CACHE_HEADER", "x-t=s3cr3t")];
        let (code, output, written) = run_helper_node(
            dir.path(),
            &[
                header[0],
                (
                    "DX_REMOTE_CACHE_ARG",
                    "--remote_cache=grpcs://cache.example.com",
                ),
            ],
        );
        assert_eq!(code, 0i32, "{output}");
        let want = r#"{"headers":{"x-t":["s3cr3t"]}}"#;
        let written_helper = PathBuf::from(helper_path(&written));
        assert_eq!(helper_json(&written_helper, &header), want);
        assert_eq!(
            helper_json(&written_helper, &[]),
            want,
            "a nested Bazel gets no key in its env, so the helper reads the saved header"
        );
        let saved = written_helper.with_file_name("header");
        assert_eq!(
            fs::read_to_string(&saved).expect("saved header"),
            "x-t=s3cr3t\n"
        );
        #[cfg(unix)]
        {
            let mode = fs::metadata(&saved)
                .expect("saved header")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "{}", saved.display());
        }
        let repo_helper = repo_helper();
        assert_eq!(helper_json(&repo_helper, &header), want);
        assert_eq!(
            helper_json(&repo_helper, &[("BUILDBUDDY_API_KEY", "k3y")]),
            r#"{"headers":{"x-buildbuddy-api-key":["k3y"]}}"#
        );
    }

    #[test]
    fn the_helper_action_gives_nested_builds_the_cache_without_the_key() {
        let cache = (
            "DX_REMOTE_CACHE_ARG",
            "--remote_cache=grpcs://remote.example.com",
        );
        let key = ("BUILDBUDDY_API_KEY", "k3y");
        for (env, url) in [
            (&[][..], None),
            (&[key][..], Some("grpcs://remote.buildbuddy.io")),
            (&[key, cache][..], Some("grpcs://remote.example.com")),
        ] {
            let dir = dx_test_scratch::tempdir("helper-action-nested");
            let nested = dir.path().join("nested");
            fs::create_dir_all(&nested).expect("nested root");
            let root = nested.display().to_string();
            let mut all = vec![("INPUT_NESTED-ROOT", root.as_str())];
            all.extend(env);
            let (code, output, written) = run_helper_node(dir.path(), &all);
            assert_eq!(code, 0i32, "{output}");
            let rc = fs::read_to_string(nested.join("remote.bazelrc")).ok();
            let expected = url.map(|remote| {
                format!(
                    "common --remote_cache={remote}\ncommon --credential_helper=remote.buildbuddy.io={}\ncommon --remote_upload_local_results\n",
                    helper_path(&written)
                )
            });
            assert_eq!(rc, expected, "{env:?}");
        }
    }
}
