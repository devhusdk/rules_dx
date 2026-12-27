#[cfg(test)]
mod tests {
    use std::env;

    use dx_import::{Imported, Request};
    use dx_test_scratch::{tempdir, write_file};
    use dx_testing::resolve_runfiles;

    const APP: &str = "--index-url https://user:secret@pypi.example.com/simple
--no-binary :all:
Requests[socks]>=2.31  # why
Flask_Login==0.6 \\
    --hash=sha256:58cd2187c01e70e6e26505bca751777aa9f2ee0b7f4300988b709f44e013003f
-r more/base.txt
-c limits.txt
-e .[test]
./libs/a
git+https://github.com/example/unnamed@1.0
named @ git+https://token@github.com/example/named@1.0#subdirectory=python
https://example.com/wheel_only-1.0-py3-none-any.whl
old==1.0 ; python_version < \"3.9\"
old==2.0 ; python_version >= \"3.9\"
";

    const APP_OUT: &str = "[project]
name = \"workspace\"
version = \"0.0.0\"
dependencies = [
    \"flask-login==0.6\",
    \"named @ git+https://github.com/example/named@1.0#subdirectory=python\",
    \"old==1.0 ; python_version < '3.9'\",
    \"old==2.0 ; python_version >= '3.9'\",
    \"requests[socks]<3,>=2.31\",
    \"six\",
    \"wheel-only @ https://example.com/wheel_only-1.0-py3-none-any.whl\",
]

[[tool.uv.index]]
url = \"https://pypi.example.com/simple\"
default = true
";

    const COMPILED_OUT: &str = "[project]
name = \"workspace\"
version = \"0.0.0\"
dependencies = [
    \"django==5.1\",
    \"numpy==2.0 ; sys_platform != 'win32'\",
    \"numpy==1.0 ; sys_platform == 'win32'\",
]

[dependency-groups]
dev = [
    \"pytest==8.0\",
]
docs = [
    \"sphinx>=8\",
]
";

    const TWO_OUT: &str = "[project]
name = \"workspace\"
version = \"0.0.0\"
dependencies = [
    \"rich[jupyter]==14.0\",
]

[dependency-groups]
dev = [
    \"mypy==1.0\",
]
test = [
    \"mypy==1.0\",
]

[[tool.uv.index]]
url = \"https://one.example.com/simple\"
";

    fn import(files: &[(&str, &str)], asked: &[&str]) -> Result<Imported, String> {
        let dir = tempdir("python-import-");
        for (rel, text) in files {
            write_file(dir.path(), rel, text);
        }
        let driver = resolve_runfiles(&env::var("DRIVER").unwrap());
        let request = Request {
            files: asked.iter().map(|&file| file.to_owned()).collect(),
            root: dir.path().to_path_buf(),
        };
        python_import::import(&driver, &request).map_err(|error| error.to_string())
    }

    #[test]
    fn pip_reads_the_packages_and_dx_writes_one_pyproject() {
        for (files, asked, manifest, left) in [
            (
                &[
                    ("app/requirements.txt", APP),
                    ("app/more/base.txt", "six\n../local\n"),
                    ("app/limits.txt", "requests<3\nidna<4\n"),
                ][..],
                &["app/requirements.txt"][..],
                APP_OUT,
                &[
                    "app/requirements.txt: ../local in base.txt:2",
                    "app/requirements.txt: constraint idna<4 in limits.txt:2",
                    "app/requirements.txt:1: the login for https://pypi.example.com/simple",
                    "app/requirements.txt:2: --no-binary or --only-binary",
                    "app/requirements.txt:8: .[test]",
                    "app/requirements.txt:9: ./libs/a",
                    "app/requirements.txt:10: git+https://github.com/example/unnamed@1.0",
                    "app/requirements.txt:11: the login for git+https://github.com/example/named@1.0",
                ][..],
            ),
            (
                &[
                    ("requirements.in", "Django\nnumpy\n"),
                    (
                        "requirements.txt",
                        "asgiref==3.8\ndjango==5.1\nnumpy==1.0 ; sys_platform == \"win32\"\nnumpy==2.0 ; sys_platform != \"win32\"\n",
                    ),
                    ("dev-requirements.in", "-r requirements.in\npytest\n"),
                    (
                        "dev-requirements.txt",
                        "asgiref==3.8\ndjango==5.1\niniconfig==2.0\nnumpy==1.0 ; sys_platform == \"win32\"\nnumpy==2.0 ; sys_platform != \"win32\"\npytest==8.0\n",
                    ),
                    ("requirements-docs.in", "sphinx>=8\n"),
                ],
                &["dev-requirements.txt", "requirements.txt"],
                COMPILED_OUT,
                &[],
            ),
            (
                &[
                    (
                        "a/requirements.txt",
                        "--index-url https://one.example.com/simple\nrich[jupyter]==13.0\n",
                    ),
                    (
                        "b/requirements.txt",
                        "--extra-index-url https://pypi.org/simple\nrich==14.0\n",
                    ),
                    ("b/requirements-dev.txt", "mypy==1.0\n"),
                    ("b/requirements_test.txt", "mypy==1.0\n"),
                ],
                &[
                    "a/requirements.txt",
                    "b/requirements-dev.txt",
                    "b/requirements.txt",
                    "b/requirements_test.txt",
                ],
                TWO_OUT,
                &["a/requirements.txt:2: rich[jupyter] ==13.0"],
            ),
        ] {
            let imported = import(files, asked).unwrap();
            assert_eq!(imported.manifest, manifest);
            let mut unmoved = imported.unmoved;
            unmoved.sort();
            let unmoved: Vec<String> = unmoved
                .iter()
                .map(|entry| {
                    let line = entry
                        .line
                        .map_or_else(String::new, |line| format!(":{line}"));
                    format!("{}{line}: {}", entry.file, entry.what)
                })
                .collect();
            assert_eq!(unmoved, left);
        }
    }

    #[test]
    fn a_file_that_pip_refuses_is_an_error_that_names_it() {
        for (text, reason) in [
            ("flask = 3\n", "flask = 3"),
            ("-r missing.txt\n", "missing.txt"),
            ("--nope\n", "--nope"),
        ] {
            let file = "app/requirements.txt";
            let error = import(&[(file, text)], &[file]).unwrap_err();
            assert!(error.starts_with("app/requirements.txt: "), "{error}");
            assert!(error.contains(reason), "{error}");
        }
    }
}
